//! One local design per refs file. Only publication takes the lock, never CAD evaluation.
use crate::Result;
use crate::store::{Store, publish, read};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::OpenOptions;
use std::path::Path;

const LIMIT: usize = 2 << 20;
const MAIN: &str = "Main";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Refs {
    format: u32,
    design: String,
    heads: BTreeMap<String, String>,
    pins: BTreeMap<String, String>,
}

impl Refs {
    fn check(&self, branch: &str, expected: &str) -> Result<()> {
        if self.heads.get(branch).map(String::as_str) != Some(expected) {
            return Err(format!("missing or stale branch {branch}").into());
        }
        Ok(())
    }
}

fn insert(map: &mut BTreeMap<String, String>, name: &str, id: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > 256 || map.contains_key(name) {
        return Err("invalid or duplicate name".into());
    }
    map.insert(name.into(), id.into());
    Ok(())
}

impl Store<'_> {
    fn refs(&self) -> Result<Refs> {
        let refs: Refs = serde_json::from_slice(&read(&self.0.join("refs.json"), LIMIT)?)?;
        if refs.format != 1 || !refs.heads.contains_key(MAIN) {
            return Err("invalid or unsupported refs".into());
        }
        Ok(refs)
    }

    fn update(&self, change: impl FnOnce(&mut Refs) -> Result<()>) -> Result<()> {
        // A separate stable inode survives atomic replacement of refs.json.
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(self.0.join("refs.lock"))?;
        lock.lock()?;
        let mut refs = self.refs()?;
        change(&mut refs)?;
        let bytes = serde_json::to_vec(&refs)?;
        if bytes.len() > LIMIT {
            return Err("too many refs".into());
        }
        crate::publication::replace_refs(self.0, &bytes)?;
        Ok(())
    }

    fn start(&self, id: &str) -> Result<()> {
        self.init()?; // A legacy store has no snapshots directory yet.
        self.full(id)?;
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let design = format!("{:032x}", u128::from_le_bytes(random));
        let refs = Refs { format: 1, design, heads: BTreeMap::from([(MAIN.into(), id.into())]), pins: BTreeMap::new() };
        publish(&self.0.join("refs.json"), &serde_json::to_vec(&refs)?)
    }

    fn full(&self, id: &str) -> Result<Vec<u8>> {
        if self.commit(id)?.rebuild {
            return Err("requires a full save".into());
        }
        self.restore(id)
    }

    // Capture one consistent set of roots. Immutable history can then be checked
    // without holding the writer lock. Pick provenance matters for retention
    // even though it must not participate in merge-base selection.
    fn verify(&self) -> Result<serde_json::Value> {
        let refs = self.refs()?;
        let mut pending = refs.heads.values().chain(refs.pins.values()).cloned().collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        let mut verified = BTreeSet::new();
        let mut errors = BTreeMap::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            if seen.len() > 100_000 {
                return Err("history traversal limit reached".into());
            }
            let commit = match self.commit(&id) {
                Ok(commit) => commit,
                Err(error) => {
                    errors.insert(id, error.to_string());
                    continue;
                }
            };
            pending.extend(commit.parents);
            pending.extend(commit.picked_from);
            // An exact save and a checkpoint with mismatched flags must never
            // validate one another just because their records name the same bytes.
            let key = (commit.format, commit.snapshot, commit.rebuild);
            if !verified.contains(&key) {
                match self.restore(&id) {
                    Ok(_) => {
                        verified.insert(key);
                    }
                    Err(error) => {
                        errors.insert(id, error.to_string());
                    }
                }
            }
        }
        Ok(serde_json::json!({
            "refs":refs, "visited":seen.len(), "verified_snapshots":verified.len(),"errors":errors
        }))
    }

    fn ancestors(&self, tip: &str) -> Result<BTreeSet<String>> {
        let mut seen = BTreeSet::new();
        let mut pending = vec![tip.to_owned()];
        while let Some(id) = pending.pop() {
            if seen.insert(id.clone()) {
                if seen.len() > 100_000 {
                    return Err("history traversal limit reached".into());
                }
                pending.extend(self.commit(&id)?.parents);
            }
        }
        Ok(seen)
    }

    pub fn base(&self, a: &str, b: &str) -> Result<String> {
        let left = self.ancestors(a)?;
        let right = self.ancestors(b)?;
        // Every parent of a common ancestor is common too. Remove all such parents
        // to find the maximal common ancestors, independent of dates and distances.
        let mut best: BTreeSet<_> = left.intersection(&right).cloned().collect();
        for id in left.intersection(&right) {
            for parent in self.commit(id)?.parents {
                best.remove(&parent);
            }
        }
        if best.len() > 1 {
            return Err("multiple merge bases".into());
        }
        best.pop_first().ok_or_else(|| "unrelated histories".into())
    }

    fn editable(&self, branch: &str, expected: &str) -> Result<()> {
        if branch == MAIN {
            return Err("Main is protected; review a branch and fast-forward".into());
        }
        self.refs()?.check(branch, expected)
    }

    fn advance(&self, branch: &str, expected: &str, source: Option<(&str, &str)>, next: &str) -> Result<()> {
        self.update(|refs| {
            refs.check(branch, expected)?;
            if let Some((name, id)) = source {
                refs.check(name, id)?;
            }
            refs.heads.insert(branch.into(), next.into());
            Ok(())
        })
    }

    fn commit_file(&self, branch: &str, expected: &str, bytes: &[u8], description: &str) -> Result<String> {
        self.editable(branch, expected)?;
        let snapshot = self.snapshot(bytes, false)?;
        let id = self.record_commit(&snapshot, &[expected], description, None, None)?;
        self.advance(branch, expected, None, &id)?;
        Ok(id)
    }

    fn accept(&self, branch: &str, expected: &str, from: &str, reviewed: &str) -> Result<()> {
        if !self.ancestors(reviewed)?.contains(expected) {
            return Err("not a fast-forward".into());
        }
        self.full(reviewed)?;
        self.advance(branch, expected, Some((from, reviewed)), reviewed)
    }
}

pub fn run(store: Store<'_>, cmd: &str, args: &[String]) -> Result<()> {
    match (cmd, args) {
        #[cfg(feature = "solidcraft-engine")]
        ("geometry", [a, b]) => {
            let comparison = solidcraft_engine::version_compare::compare_design_bytes(
                &store.restore(a)?,
                &store.restore(b)?,
                None,
                std::time::Duration::from_secs(120),
            )?;
            // Keep the summary and any accuracy warnings. Display meshes stay out of the report.
            println!(
                "{}",
                serde_json::json!({
                    "left":a, "right":b, "bodies":comparison.bodies, "tolerance":comparison.tolerance,
                    "limited":comparison.limited, "warnings":comparison.warnings
                })
            );
        }
        #[cfg(not(feature = "solidcraft-engine"))]
        ("geometry", _) => return Err("geometry requires building with --features solidcraft-engine".into()),
        ("compare", [a, b]) => println!("{}", crate::merge::compare(&store, a, b)?),
        ("merge" | "pick", [branch, a, source, b, names @ ..]) if (cmd == "merge") == names.is_empty() => {
            store.editable(branch, a)?;
            store.refs()?.check(source, b)?;
            let bytes = crate::merge::merge(&store, a, b, names)?;
            let snapshot = store.snapshot(&bytes, false)?;
            let id = if names.is_empty() {
                store.record_commit(&snapshot, &[a, b], &format!("Merge {source}"), None, None)?
            } else {
                store.record_commit(&snapshot, &[a], &format!("Pick {} from {source}", names.join(", ")), None, Some(b))?
            };
            store.advance(branch, a, Some((source, b)), &id)?;
            println!("{id}");
        }
        ("init", [id]) => store.start(id)?,
        ("verify", []) => {
            let report = store.verify()?;
            println!("{report}");
            if report["errors"] != serde_json::json!({}) {
                return Err("history verification failed".into());
            }
        }
        ("refs", []) => println!("{}", serde_json::to_string(&store.refs()?)?),
        ("branch" | "pin", [name, id]) => {
            store.full(id)?;
            // Heads only advance, so reachable commits stay reachable while we lock.
            let refs = store.refs()?;
            if !refs.heads.values().any(|tip| tip == id) {
                let mut found = false;
                for tip in refs.heads.values() {
                    if store.ancestors(tip)?.contains(id) {
                        found = true;
                        break;
                    }
                }
                if !found {
                    return Err("unknown design commit".into());
                }
            }
            store.update(|refs| insert(if cmd == "pin" { &mut refs.pins } else { &mut refs.heads }, name, id))?;
        }
        ("checkout", [branch, file]) => {
            let refs = store.refs()?;
            let id = refs.heads.get(branch).ok_or("unknown branch")?;
            publish(Path::new(file), &store.full(id)?)?;
            println!("{id}");
        }
        ("commit", [branch, expected, description, file]) => {
            println!("{}", store.commit_file(branch, expected, &read(Path::new(file), 256 << 20)?, description)?);
        }
        ("revert", [branch, expected, id]) => {
            store.editable(branch, expected)?;
            if !store.ancestors(expected)?.contains(id) {
                return Err("not an ancestor".into());
            }
            println!("{}", store.commit_file(branch, expected, &store.full(id)?, &format!("Restore {id}"))?);
        }
        ("accept", [branch, expected, from, reviewed]) => store.accept(branch, expected, from, reviewed)?,
        ("base", [a, b]) => println!("{}", store.base(a, b)?),
        ("log", [id]) => {
            for key in store.ancestors(id)? {
                println!("{}", serde_json::json!({"id":key,"commit":store.commit(&key)?}));
            }
        }
        _ => return Err("unknown history command or arguments; see tools/bench/history/README.md".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::package;

    fn prepared(path: &Path) -> Result<String> {
        let store = Store(path);
        store.init()?;
        let root = store.save(&package(b'0')?, None, Some("root"), false)?;
        store.start(&root)?;
        run(Store(path), "branch", &["agent".into(), root.clone()])?;
        Ok(root)
    }

    #[test]
    fn verify_checks_pins_and_pick_sources_and_continues_after_damage() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = prepared(dir.path())?;
        let store = Store(dir.path());
        let pinned = store.save(&package(b'1')?, None, Some("independent"), false)?;
        let source = store.save(&package(b'2')?, Some(&root), Some("source"), false)?;
        let snapshot = store.snapshot(&package(b'3')?, false)?;
        let pick = store.record_commit(&snapshot, &[&root], "pick", None, Some(&source))?;
        store.update(|refs| {
            refs.heads.insert("agent".into(), pick.clone());
            refs.pins.insert("keep".into(), pinned.clone());
            Ok(())
        })?;
        let clean = store.verify()?;
        assert_eq!(clean["verified_snapshots"], 4);
        std::fs::write(dir.path().join("snapshots").join(store.commit(&source)?.snapshot), b"bad")?;
        std::fs::remove_file(dir.path().join("versions").join(&pinned))?;
        let report = store.verify()?;
        assert_eq!(report["visited"], 4);
        assert_eq!(report["verified_snapshots"], 2);
        assert!(report["errors"][&source].is_string());
        assert!(report["errors"][&pinned].is_string());
        assert_eq!(report["refs"], clean["refs"]);
        assert_eq!(store.restore(&pick)?, package(b'3')?);
        Ok(())
    }

    #[test]
    fn failed_publication_keeps_complete_readable_heads() -> Result<()> {
        use crate::publication::FAILURE;
        let edited = crate::store::tests::package_with_blob(b'1', 8)?;
        for target in ["objects", "snapshots", "versions", "refs.json"] {
            for stage in ["write", "sync", "rename", "directory"] {
                let dir = tempfile::tempdir()?;
                let root = prepared(dir.path())?;
                FAILURE.set(Some((dir.path().join(target), stage, false)));
                let result = Store(dir.path()).commit_file("agent", &root, &edited, "candidate");
                FAILURE.set(None);
                assert!(result.is_err(), "{target} {stage}");
                let reopened = Store(dir.path());
                let refs = reopened.refs()?;
                refs.check(MAIN, &root)?;
                assert_eq!(reopened.restore(&root)?, package(b'0')?);
                if target == "refs.json" && stage == "directory" {
                    // The rename succeeded. Never claim the old head is still current.
                    assert_eq!(reopened.restore(&refs.heads["agent"])?, edited);
                } else {
                    refs.check("agent", &root)?;
                    let retry = reopened.commit_file("agent", &root, &edited, "retry")?;
                    assert_eq!(reopened.restore(&retry)?, edited);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn interrupted_writer_releases_lock_and_leaves_valid_refs() -> Result<()> {
        const CHILD: &str = "HISTORY_TEST_INTERRUPT";
        if let Some(path) = std::env::var_os(CHILD) {
            let store = Store(Path::new(&path));
            let root = store.refs()?.heads[MAIN].clone();
            let stage = match std::env::var("HISTORY_TEST_STAGE")?.as_str() {
                "rename" => "rename",
                "directory" => "directory",
                _ => return Err("unknown interruption stage".into()),
            };
            crate::publication::FAILURE.set(Some((store.0.join("refs.json"), stage, true)));
            store.commit_file("agent", &root, &package(b'1')?, "interrupted")?;
            return Err("interruption did not fire".into());
        }
        for stage in ["rename", "directory"] {
            let dir = tempfile::tempdir()?;
            let root = prepared(dir.path())?;
            let child = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", "branches::tests::interrupted_writer_releases_lock_and_leaves_valid_refs"])
                .env(CHILD, dir.path())
                .env("HISTORY_TEST_STAGE", stage)
                .status()?;
            assert_eq!(child.code(), Some(86));
            let store = Store(dir.path());
            let refs = store.refs()?;
            refs.check(MAIN, &root)?;
            let head = &refs.heads["agent"];
            if stage == "rename" {
                assert_eq!(head, &root);
            } else {
                // The writer exited after replacement but before syncing the directory.
                assert_eq!(store.restore(head)?, package(b'1')?);
                assert!(store.commit_file("agent", &root, &package(b'2')?, "stale").is_err());
            }
            assert_eq!(store.verify()?["errors"], serde_json::json!({}));
            let retry = store.commit_file("agent", head, &package(b'2')?, "retry")?;
            store.refs()?.check("agent", &retry)?;
            assert_eq!(store.restore(&root)?, package(b'0')?);
        }
        Ok(())
    }

    #[test]
    fn race_protection_pins_and_non_destructive_restore() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let bytes = package(b'0')?;
        let root = store.save(&bytes, None, Some("root"), false)?;
        store.start(&root)?;
        let design = store.refs()?.design;
        assert!(store.start(&root).is_err());
        assert!(store.commit_file(MAIN, &root, &bytes, "direct").is_err());
        run(Store(dir.path()), "branch", &["agent".into(), root.clone()])?;
        run(Store(dir.path()), "pin", &["original".into(), root.clone()])?;
        let barrier = std::sync::Barrier::new(2);
        let write = |name: &str| {
            barrier.wait();
            store.commit_file("agent", &root, &bytes, name).map_err(|e| e.to_string())
        };
        let (a, b) = std::thread::scope(|scope| {
            let other = scope.spawn(|| write("one"));
            (write("two"), other.join().unwrap())
        });
        assert_ne!(a.is_ok(), b.is_ok());
        let winner = a.or(b)?;
        store.refs()?.check("agent", &winner)?;
        assert!(store.accept(MAIN, &root, "agent", &root).is_err());
        store.accept(MAIN, &root, "agent", &winner)?;
        let tip = store.commit_file("agent", &winner, &package(b'1')?, "edit")?;
        assert!(store.accept(MAIN, &root, "agent", &tip).is_err());
        run(Store(dir.path()), "revert", &["agent".into(), tip.clone(), root.clone()])?;
        let refs = store.refs()?;
        let restored = &refs.heads["agent"];
        assert_eq!(store.commit(restored)?.parents, std::slice::from_ref(&tip));
        assert_eq!(store.restore(restored)?, bytes);
        assert_eq!(store.restore(&tip)?, package(b'1')?);
        assert_eq!(refs.design, design);
        assert_eq!(refs.pins["original"], root);
        assert!(run(Store(dir.path()), "pin", &["original".into(), tip]).is_err());
        refs.check(MAIN, &winner)
    }

    #[test]
    fn criss_cross_has_no_unique_base() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let bytes = package(b'0')?;
        let root = store.save(&bytes, None, Some("root"), false)?;
        let a = store.save(&bytes, Some(&root), Some("a"), false)?;
        let b = store.save(&bytes, Some(&root), Some("b"), false)?;
        let snap = store.snapshot(&bytes, false)?;
        let x = store.record_commit(&snap, &[&a, &b], "x", None, None)?;
        let y = store.record_commit(&snap, &[&b, &a], "y", None, None)?;
        assert_eq!(store.base(&x, &b)?, b);
        assert!(store.base(&x, &y).is_err());
        Ok(())
    }
}
