//! An experiment on completed, local .sc saves. Never edit the original or extract ZIP paths.
use crate::Result;
use crate::publication::{create, sync_directory};
use serde::{Deserialize, Serialize};
use solidcraft_format::container::{Limits, Reader, digest};
use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::{ZipArchive, ZipWriter};

const MAX: usize = 256 << 20;
const HEADER: usize = 2 << 20;
const SHARE: u64 = 16 << 10;
const LIMITS: Limits = Limits {
    max_entries: 65_534,
    max_expanded: || 768 << 20,
    part_limit: |_| 512 << 20,
    level: |_, _| 1,
    check_size: |n| if n <= MAX as u64 { Ok(()) } else { Err("file over 256 MiB".into()) },
    cancelled: None,
};

pub fn reader(bytes: &[u8]) -> Result<Reader<Cursor<&[u8]>>> {
    let source = Reader::new(Cursor::new(bytes), LIMITS)?;
    if !source.has_part("document.json") || !source.has_part("container.json") {
        return Err("expected a packaged SolidCraft design".into());
    }
    Ok(source)
}

pub fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("file exceeds benchmark limit".into());
    }
    Ok(bytes)
}

// Publish only complete files. A restore must never replace an existing design.
pub fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    Ok(create(path, bytes)?)
}

fn checked(path: &Path, id: &str, limit: usize) -> Result<Vec<u8>> {
    if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid object id".into());
    }
    let bytes = read(&path.join(id), limit)?;
    if digest(&bytes) != id {
        return Err("damaged history object".into());
    }
    Ok(bytes)
}

fn put(dir: &Path, bytes: &[u8]) -> Result<String> {
    let id = digest(bytes);
    let path = dir.join(&id);
    if !path.try_exists()? {
        match create(&path, bytes) {
            Ok(()) => return Ok(id),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    // A concurrent writer may have renamed the file but not yet synced the directory.
    checked(dir, &id, bytes.len())?;
    sync_directory(dir)?;
    Ok(id)
}

#[derive(Serialize, Deserialize)]
struct SnapshotHeader {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    format: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    rebuild: bool,
    // Absolute byte offset and object id, in file order. All gaps follow the JSON line verbatim.
    parts: Vec<(usize, String)>,
}

// Legacy records combine a commit and snapshot. Their snapshot ID is the record ID.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commit {
    pub format: u32,
    pub snapshot: String,
    pub parents: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked_from: Option<String>,
    pub author: String,
    pub unix_ms: u128,
    pub description: String,
    pub label: Option<String>,
    pub rebuild: bool,
}

fn decode(record: &[u8]) -> Result<(SnapshotHeader, &[u8])> {
    let end = record.iter().take(HEADER).position(|b| *b == b'\n').ok_or("missing history header")?;
    let (header, bytes) = record.split_at(end);
    Ok((serde_json::from_slice(header)?, bytes.strip_prefix(b"\n").ok_or("missing delimiter")?))
}

pub(super) fn omit_cache(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut source = ZipArchive::new(Cursor::new(bytes))?;
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let mut budget = bytes.len() as u64;
    for index in 0..source.len() {
        let file = source.by_index_raw(index)?;
        // Even aliased entries must never cause unbounded copies of the same compressed bytes.
        budget = budget.checked_sub(file.compressed_size()).ok_or("impossible compressed size")?;
        if !file.name()?.starts_with("cache/") {
            out.raw_copy_file(file)?;
        }
    }
    Ok(out.finish()?.into_inner())
}

// Only a successfully written snapshot can be used to create a commit.
// Preservation mode belongs to the snapshot. Pins are independent refs.
pub struct Snapshot {
    id: String,
    rebuild: bool,
}

pub struct Store<'a>(pub &'a Path);

impl Store<'_> {
    pub fn init(&self) -> Result<()> {
        for name in ["objects", "versions", "snapshots"] {
            fs::create_dir_all(self.0.join(name))?;
        }
        sync_directory(self.0)?;
        sync_directory(crate::publication::parent(self.0))?;
        Ok(())
    }

    fn record(&self, id: &str) -> Result<Vec<u8>> {
        checked(&self.0.join("versions"), id, MAX + HEADER)
    }

    pub fn commit(&self, id: &str) -> Result<Commit> {
        let bytes = self.record(id)?;
        if bytes.contains(&b'\n') {
            let (old, _) = decode(&bytes)?;
            if old.format.is_some() {
                return Err("unsupported legacy history header".into());
            }
            return Ok(Commit {
                format: 0,
                snapshot: id.into(),
                parents: old.parent.into_iter().collect(),
                picked_from: None,
                author: String::new(),
                unix_ms: 0,
                description: old.label.clone().unwrap_or_default(),
                label: old.label,
                rebuild: old.rebuild,
            });
        }
        let commit: Commit = serde_json::from_slice(&bytes)?;
        if commit.format != 1 || commit.parents.len() > 2 {
            return Err("unsupported commit".into());
        }
        Ok(commit)
    }

    pub fn record_commit(
        &self,
        snapshot: &Snapshot,
        parents: &[&str],
        description: &str,
        label: Option<&str>,
        picked_from: Option<&str>,
    ) -> Result<String> {
        let author = std::env::var("HISTORY_AUTHOR").unwrap_or_else(|_| "local".into());
        if parents.len() > 2 || description.trim().is_empty() || description.len() > 1024 || author.trim().is_empty() || author.len() > 256 {
            return Err("invalid commit metadata".into());
        }
        if picked_from.is_some() && parents.len() != 1 {
            return Err("a pick must have one parent".into());
        }
        for parent in parents.iter().chain(picked_from.iter()) {
            self.commit(parent)?;
        }
        let commit = Commit {
            format: 1,
            snapshot: snapshot.id.clone(),
            parents: parents.iter().map(|p| p.to_string()).collect(),
            picked_from: picked_from.map(String::from),
            author,
            unix_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis(),
            description: description.into(),
            label: label.map(String::from),
            rebuild: snapshot.rebuild,
        };
        put(&self.0.join("versions"), &serde_json::to_vec(&commit)?)
    }

    pub fn list(&self, mut out: impl Write) -> Result<()> {
        for entry in fs::read_dir(self.0.join("versions"))? {
            let id = entry?.file_name().into_string().map_err(|_| "invalid filename")?;
            if id.starts_with('.') {
                continue; // An unpublished temporary file.
            }
            // Independent snapshots can still be restored even when their parent is unreadable.
            let row = match self.commit(&id) {
                Ok(v) => {
                    let mut row = serde_json::to_value(&v)?;
                    row["id"] = id.into();
                    row["parent"] = serde_json::to_value(v.parents.first())?;
                    row
                }
                Err(error) => serde_json::json!({"id":id, "error":error.to_string()}),
            };
            writeln!(out, "{row}")?;
        }
        Ok(())
    }

    pub fn save(&self, source: &[u8], parent: Option<&str>, label: Option<&str>, rebuild: bool) -> Result<String> {
        if label.is_some_and(|s| s.len() > 256 || s.trim().is_empty() || rebuild) {
            return Err("a named version needs a full save and a label of 1–256 bytes".into());
        }
        let snapshot = self.snapshot(source, rebuild)?;
        self.record_commit(&snapshot, parent.as_slice(), label.unwrap_or("Checkpoint"), label, None)
    }

    pub fn snapshot(&self, source: &[u8], rebuild: bool) -> Result<Snapshot> {
        reader(source)?;
        let bytes = if rebuild { Cow::Owned(omit_cache(source)?) } else { Cow::Borrowed(source) };
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_ref()))?;
        let mut ranges = Vec::new();
        for index in 0..archive.len() {
            let file = archive.by_index_raw(index)?;
            if file.compressed_size() >= SHARE {
                let start = file.data_start().ok_or("missing ZIP offset")?;
                let end = start.checked_add(file.compressed_size()).ok_or("invalid ZIP size")?;
                ranges.push((usize::try_from(start)?, usize::try_from(end)?));
            }
        }
        ranges.sort_unstable();
        let objects = self.0.join("objects");
        let mut version = SnapshotHeader { format: Some(1), parent: None, label: None, rebuild, parts: Vec::new() };
        let mut rest = Vec::new();
        let mut pos = 0;
        for (start, end) in ranges {
            rest.extend_from_slice(bytes.get(pos..start).ok_or("overlapping ZIP entries")?);
            let id = put(&objects, bytes.get(start..end).ok_or("truncated ZIP entry")?)?;
            version.parts.push((start, id));
            pos = end;
        }
        rest.extend_from_slice(bytes.get(pos..).ok_or("truncated ZIP")?);
        let mut record = serde_json::to_vec(&version)?;
        if record.len() >= HEADER || bytes.len() > MAX {
            return Err("version too large".into());
        }
        record.push(b'\n');
        record.extend_from_slice(&rest);
        // Objects precede their references, so a failed save can't publish a partial version.
        Ok(Snapshot { id: put(&self.0.join("snapshots"), &record)?, rebuild })
    }

    pub fn restore(&self, id: &str) -> Result<Vec<u8>> {
        let commit = self.commit(id)?;
        let record = if commit.format == 0 { self.record(id)? } else { checked(&self.0.join("snapshots"), &commit.snapshot, MAX + HEADER)? };
        let (version, mut rest) = decode(&record)?;
        if version.format != (commit.format == 1).then_some(1) || version.rebuild != commit.rebuild {
            return Err("unsupported or inconsistent snapshot".into());
        }
        let mut bytes = Vec::new();
        for (start, key) in version.parts {
            let gap = start.checked_sub(bytes.len()).ok_or("overlapping parts")?;
            let (prefix, tail) = rest.split_at_checked(gap).ok_or("truncated version")?;
            let limit = MAX.checked_sub(start).ok_or("version too large")?;
            bytes.extend_from_slice(prefix);
            bytes.extend(checked(&self.0.join("objects"), &key, limit)?);
            rest = tail;
        }
        if rest.len() > MAX - bytes.len() {
            return Err("version too large".into());
        }
        bytes.extend_from_slice(rest);
        reader(&bytes)?;
        Ok(bytes)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use solidcraft_format::container::Writer;

    pub(crate) fn package(value: u8) -> Result<Vec<u8>> {
        package_with_blob(value, 7)
    }

    pub(crate) fn package_with_blob(value: u8, blob: u8) -> Result<Vec<u8>> {
        let mut writer = Writer::new(LIMITS);
        writer.part("document.json", &[value], true)?;
        writer.part("container.json", b"{}", false)?;
        writer.part("blobs/shared.mesh", &[blob; 50_000], false)?;
        writer.part("cache/model.json", b"{}", true)?;
        writer.part("unknown/future", b"preserve", false)?;
        writer.finish().map_err(Into::into)
    }

    #[test]
    fn legacy_parent_and_new_commits_share_exact_saves() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let bytes = package(b'0')?;
        let mut old = br#"{"parent":null,"label":"old","rebuild":false,"parts":[]}
"#
        .to_vec();
        old.extend(&bytes);
        let id = put(&dir.path().join("versions"), &old)?;
        assert_eq!(store.restore(&id)?, bytes);
        let a = store.save(&bytes, Some(&id), Some("A"), false)?;
        let b = store.save(&bytes, Some(&a), Some("B"), false)?;
        assert_ne!(a, b);
        assert_eq!(store.commit(&a)?.parents, [id]);
        assert_eq!(store.commit(&a)?.snapshot, store.commit(&b)?.snapshot);
        assert_eq!(store.restore(&b)?, bytes);
        let mut future = store.commit(&b)?;
        future.format = 2;
        let bad = put(&dir.path().join("versions"), &serde_json::to_vec(&future)?)?;
        assert!(store.restore(&bad).is_err());
        Ok(())
    }

    #[test]
    fn siblings_share_one_payload_and_restore_without_parent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let root = store.save(&package(b'0')?, None, Some("Base"), false)?;
        let a = store.save(&package(b'1')?, Some(&root), Some("A"), false)?;
        let b = store.save(&package(b'2')?, Some(&root), None, true)?;
        assert_eq!(fs::read_dir(dir.path().join("objects"))?.count(), 1);
        assert_eq!(store.restore(&root)?, package(b'0')?);
        fs::remove_file(dir.path().join("versions").join(root))?;
        assert_eq!(store.restore(&a)?, package(b'1')?);
        let rebuilt = store.restore(&b)?;
        let mut doc = reader(&rebuilt)?;
        assert!(!doc.has_part("cache/model.json"));
        assert_eq!(doc.limited_part("document.json", 10)?, b"2");
        assert_eq!(doc.limited_part("unknown/future", 10)?, b"preserve");
        assert_eq!(doc.limited_part("blobs/shared.mesh", 50_000)?, vec![7; 50_000]);
        Ok(())
    }

    #[test]
    fn unreadable_record_does_not_hide_its_neighbors() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let root = store.save(&package(b'0')?, None, Some("Base"), false)?;
        let middle = store.save(&package(b'1')?, Some(&root), None, true)?;
        let tip = store.save(&package(b'2')?, Some(&middle), Some("Tip"), false)?;
        fs::write(dir.path().join("versions").join(&middle), b"truncated")?;

        let mut out = Vec::new();
        store.list(&mut out)?;
        let rows = serde_json::Deserializer::from_slice(&out).into_iter::<serde_json::Value>().collect::<std::result::Result<Vec<_>, _>>()?;
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().any(|r| r["id"] == root && r["label"] == "Base"));
        assert!(rows.iter().any(|r| r["id"] == middle && r["error"].is_string()));
        assert!(rows.iter().any(|r| r["id"] == tip && r["parent"] == middle && r["label"] == "Tip"));
        assert!(store.restore(&middle).is_err());
        assert_eq!(store.restore(&root)?, package(b'0')?);
        assert_eq!(store.restore(&tip)?, package(b'2')?);
        Ok(())
    }

    #[test]
    fn damaged_parts_are_never_reused_or_restored() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let file = package(b'1')?;
        let id = store.save(&file, None, Some("A"), false)?;
        let object = dir.path().join("objects").join(digest(&[7; 50_000]));
        fs::write(&object, [8; 50_000])?;
        assert!(store.restore(&id).is_err());
        assert!(store.save(&file, Some(&id), Some("B"), false).is_err());
        assert_eq!(fs::read_dir(dir.path().join("versions"))?.count(), 1);
        fs::remove_file(object)?;
        assert!(store.restore(&id).is_err());
        Ok(())
    }

    #[test]
    fn invalid_inputs_and_existing_destinations_are_refused() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let file = package(b'1')?;
        assert!(store.save(b"oops", None, None, true).is_err());
        assert!(store.save(&file, Some("../x"), None, true).is_err());
        assert!(store.save(&file, None, Some("Named"), true).is_err());
        let target = dir.path().join("original.sc");
        publish(&target, &file)?;
        assert!(publish(&target, b"overwrite").is_err());
        assert_eq!(read(&target, MAX)?, file);
        Ok(())
    }

    #[test]
    fn check_tracked_packages() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let files = std::process::Command::new("git").current_dir(&root).args(["ls-files", "-z", "*.sc", "*.solidcraft"]).output()?;
        assert!(files.status.success());
        let dir = tempfile::tempdir()?;
        let store = Store(dir.path());
        store.init()?;
        let mut count = 0;
        for path in std::str::from_utf8(&files.stdout)?.split_terminator('\0') {
            let bytes = read(&root.join(path), MAX)?;
            if !solidcraft_format::container::is_container(&bytes) {
                continue;
            }
            let mut original = reader(&bytes)?;
            let id = store.save(&bytes, None, Some("Saved"), false)?;
            assert!(store.restore(&id)? == bytes, "{path}");
            let id = store.save(&bytes, None, None, true)?;
            let restored = store.restore(&id)?;
            let mut stripped = reader(&restored)?;
            let mut expected = original.part_names();
            expected.retain(|name| !name.starts_with("cache/"));
            let mut got = stripped.part_names();
            expected.sort();
            got.sort();
            assert_eq!(expected, got, "{path}");
            for name in expected {
                assert!(original.limited_part(&name, MAX)? == stripped.limited_part(&name, MAX)?, "{path} {name}");
            }
            count += 1;
        }
        assert!(count > 0);
        eprintln!("checked {count} tracked packages");
        Ok(())
    }
}
