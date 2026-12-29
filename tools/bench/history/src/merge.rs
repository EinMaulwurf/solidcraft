//! Compare authored data. Only a narrow, independently verifiable subset can merge.
use crate::Result;
use crate::store::{Store, read, reader};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

fn document(bytes: &[u8], strict: bool) -> Result<Value> {
    let mut archive = reader(bytes)?;
    if strict {
        for name in archive.part_names() {
            if !matches!(name.as_str(), "document.json" | "container.json") && !name.starts_with("cache/") {
                return Err(format!("unsupported design part {name}").into());
            }
        }
        let manifest: Value = serde_json::from_slice(&archive.limited_part("container.json", 4096)?)?;
        if manifest != json!({"format":"solidcraft-container/1"}) {
            return Err("unsupported container metadata".into());
        }
    }
    Ok(serde_json::from_slice(&archive.limited_part("document.json", 32 << 20)?)?)
}

fn index<'a>(doc: &'a Value, field: &str) -> Result<BTreeMap<String, (usize, &'a Value)>> {
    let mut map = BTreeMap::new();
    for (position, row) in doc[field].as_array().ok_or("missing design array")?.iter().enumerate() {
        let key = if field == "params" {
            row["name"].as_str().ok_or("unnamed parameter")?.to_owned()
        } else {
            row["id"].as_u64().ok_or("invalid feature ID")?.to_string()
        };
        if map.insert(key, (position, row)).is_some() {
            return Err(format!("ambiguous identity in {field}").into());
        }
    }
    Ok(map)
}

fn differences(base: &Value, left: &Value, right: &Value, field: &str) -> Result<Vec<Value>> {
    let base = index(base, field)?;
    let left = index(left, field)?;
    let right = index(right, field)?;
    let mut rows = Vec::new();
    for key in base.keys().chain(left.keys()).chain(right.keys()).collect::<BTreeSet<_>>() {
        let (old, a, b) = (base.get(key), left.get(key), right.get(key));
        if old != a || old != b {
            rows.push(json!({
                "key": key,
                "base": old.map(|(_,v)|v), "left": a.map(|(_,v)|v), "right": b.map(|(_,v)|v),
                "positions": {"base":old.map(|(i,_)|i), "left":a.map(|(i,_)|i), "right":b.map(|(i,_)|i)},
                "ambiguous": old.is_none() && a.is_some() && b.is_some(),
                "conflict": a!=old && b!=old && a!=b
            }));
        }
    }
    Ok(rows)
}

pub fn compare(store: &Store<'_>, a: &str, b: &str) -> Result<Value> {
    let id = store.base(a, b)?;
    let base = document(&store.restore(&id)?, false)?;
    let left = document(&store.restore(a)?, false)?;
    let right = document(&store.restore(b)?, false)?;
    Ok(json!({"base":id,"left":a,"right":b,
        "params":differences(&base,&left,&right,"params")?,
        "features":differences(&base,&left,&right,"features")?,
        "merge_error":plan(&base, &left, &right, &[]).err().map(|e|e.to_string())}))
}

// Strip only existing user expressions. Everything else, including order, units,
// feature definitions and unknown fields, must match the common base exactly.
fn expressions(doc: &Value) -> Result<(Value, BTreeMap<String, String>)> {
    index(doc, "features")?;
    index(doc, "params")?;
    let mut shape = doc.clone();
    let mut values = BTreeMap::new();
    for p in shape["params"].as_array_mut().ok_or("missing parameters")? {
        if p["model"] == false {
            let name = p["name"].as_str().ok_or("missing name")?.to_owned();
            let expr = p["expr"].as_str().ok_or("missing expression")?.to_owned();
            values.insert(name, expr);
            p["expr"] = Value::Null;
        }
    }
    Ok((shape, values))
}

fn plan(base: &Value, left: &Value, right: &Value, names: &[String]) -> Result<(Value, BTreeMap<String, String>)> {
    let (shape, original) = expressions(base)?;
    let (a, ours) = expressions(left)?;
    let (b, theirs) = expressions(right)?;
    if shape != a || shape != b {
        return Err("only edits to existing user parameter expressions can merge".into());
    }
    let selected: BTreeSet<_> = names.iter().map(String::as_str).collect();
    let mut changes = BTreeMap::new();
    let mut expected = left.clone();
    for p in expected["params"].as_array_mut().ok_or("missing parameters")? {
        let name = p["name"].as_str().ok_or("missing name")?;
        if !selected.is_empty() && !selected.contains(name) {
            continue;
        }
        let Some(old) = original.get(name) else { continue };
        let new = theirs.get(name).ok_or("missing parameter")?;
        let current = ours.get(name).ok_or("missing parameter")?;
        if new != old && new != current {
            if current != old {
                return Err(format!("conflicting edits to {name}").into());
            }
            changes.insert(name.to_owned(), new.clone());
            p["expr"] = new.clone().into();
        }
    }
    if !names.is_empty() && changes.len() != names.len() {
        return Err("select distinct incoming parameter changes".into());
    }
    Ok((expected, changes))
}

pub fn merge(store: &Store<'_>, a: &str, b: &str, names: &[String]) -> Result<Vec<u8>> {
    let id = store.base(a, b)?;
    if (id == a && names.is_empty()) || id == b {
        return Err("already related by ancestry; use accept for a fast-forward".into());
    }
    let base = document(&store.restore(&id)?, true)?;
    let input = store.restore(a)?;
    let left = document(&input, true)?;
    let right = document(&store.restore(b)?, true)?;
    let (expected, changes) = plan(&base, &left, &right, names)?;
    let bytes = rebuild(&input, &expected, &changes)?;
    if document(&bytes, true)? != expected {
        return Err("engine save differs from the planned document".into());
    }
    Ok(bytes)
}

fn rebuild(input: &[u8], expected: &Value, changes: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    let scratch = tempfile::tempdir()?;
    let dir = scratch.path();
    // Save As takes the document name from the destination stem.
    let name = expected["name"].as_str().ok_or("missing design name")?;
    if name.is_empty() || name.len() > 160 || !name.chars().all(|c| c.is_alphanumeric() || " _-".contains(c)) {
        return Err("unsupported design name for disposable save".into());
    }
    let output = dir.join(format!("{name}.sc"));
    let source = dir.join("input");
    std::fs::create_dir(&source)?;
    let path = source.join(format!("{name}.sc"));
    std::fs::write(&path, crate::store::omit_cache(input)?)?;
    let mut commands = Vec::new();
    if !changes.is_empty() {
        commands.push(json!({"command":"parameters.change","params":{"changes":changes}}));
    }
    commands.push(json!({"command":"timeline.compute_all","params":{}}));
    commands.push(json!({"command":"inspect.check_body","params":{}}));
    let script = dir.join("edit.json");
    std::fs::write(&script, serde_json::to_vec(&json!({"commands":commands}))?)?;
    let report = dir.join("report.json");
    let cli = std::env::var_os("SOLIDCRAFT_CLI").unwrap_or_else(|| "solidcraft-cli".into());
    let status = Command::new(cli)
        .arg("run")
        .arg(script)
        .arg("--in")
        .arg(path)
        .arg("--save")
        .arg(&output)
        .args(["--quiet", "--results", "--json-out"])
        .arg(&report)
        .env("HOME", dir)
        .status()?;
    if !status.success() {
        return Err("SolidCraft rejected merge".into());
    }
    let results: Vec<Value> = serde_json::from_slice(&read(&report, 8 << 20)?)?;
    let [.., computed, checked] = results.as_slice() else { return Err("missing validation results".into()) };
    if computed["errors"] != 0 || checked["complete"] != true || checked["verdict"] != "sound" {
        return Err("merged model failed validation".into());
    }
    read(&output, 256 << 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_additions_and_non_expression_changes_are_refused() -> Result<()> {
        let base = json!({"features":[], "params":[{"name":"span","model":false,"expr":"10 mm","unit":"mm"}]});
        let mut a = base.clone();
        let mut b = base.clone();
        a["features"] = json!([{"id":2,"name":"Box"}]);
        b["features"] = json!([{"id":2,"name":"Cylinder"}]);
        assert_eq!(differences(&base, &a, &b, "features")?[0]["ambiguous"], true);
        assert!(plan(&base, &a, &b, &[]).is_err());
        b["features"] = json!([{"id":2},{"id":2}]);
        assert!(differences(&base, &a, &b, "features").is_err());
        let ordered = json!({"features":[{"id":1},{"id":2}]});
        let moved = json!({"features":[{"id":2},{"id":1}]});
        let rows = differences(&ordered, &ordered, &moved, "features")?;
        assert_eq!(rows[0]["positions"], json!({"base":0,"left":0,"right":1}));
        let mut changed = base.clone();
        changed["params"][0]["unit"] = "cm".into();
        assert!(plan(&base, &base, &changed, &[]).is_err());
        changed = base.clone();
        changed["params"][0]["expr"] = "11 mm".into();
        let (expected, changes) = plan(&base, &changed, &changed, &[])?;
        assert_eq!(expected, changed);
        assert!(changes.is_empty());
        Ok(())
    }
}
