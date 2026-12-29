//! Rotate policies on each pass. Time persistence and materialization separately from CAD evaluation.
use crate::Result;
use crate::store::{Store, publish, read};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::time::Instant;

fn size(dir: &Path) -> Result<(u64, u64)> {
    let (mut bytes, mut allocated) = (0, 0);
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let meta = path.metadata()?;
        if meta.is_dir() {
            let (len, blocks) = size(&path)?;
            bytes += len;
            allocated += blocks;
        } else {
            bytes += meta.len();
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                allocated += meta.blocks() * 512;
            }
        }
    }
    Ok((bytes, allocated))
}

fn checkpoint(policy: &str, index: usize, len: usize) -> bool {
    match policy {
        "rebuild" => true,
        "mixed" => index != 0 && index + 1 < len,
        "tenth" => !index.is_multiple_of(10) && index + 1 < len,
        _ => false,
    }
}

fn trial(case: &str, inputs: &[Vec<u8>], policy: &str, pass: usize, depth: bool) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store(dir.path());
    store.init()?;
    let mut ids = Vec::new();
    let mut saves = Vec::new();
    let mut restores = Vec::new();
    let mut growth = Vec::new();
    let mut original_bytes = 0;
    for (index, input) in inputs.iter().enumerate() {
        let start = Instant::now();
        let id = if policy == "copies" {
            let name = format!("{index}.sc");
            publish(&dir.path().join(&name), input)?;
            name
        } else {
            let rebuild = checkpoint(policy, index, inputs.len());
            let label = format!("Version {index}");
            store.save(input, ids.last().map(String::as_str), (!rebuild).then_some(label.as_str()), rebuild)?
        };
        saves.push(start.elapsed().as_micros());
        ids.push(id);
        original_bytes += input.len();
        if depth && (matches!(index, 10 | 50 | 100) || index + 1 == inputs.len()) {
            let start = Instant::now();
            let mut list = Vec::new();
            store.list(&mut list)?;
            let list_us = start.elapsed().as_micros();
            if list.iter().filter(|&&b| b == 10).count() != ids.len() {
                return Err("missing history entries".into());
            }
            growth.push(json!({"edits":index, "list_us":list_us, "bytes":size(dir.path())?.0, "copies":original_bytes}));
        }
    }
    let (bytes, allocated) = size(dir.path())?;
    // Alternate direction in the depth test so early and late versions each get read first.
    let mut order: Vec<_> = ids.iter().zip(inputs).enumerate().collect();
    let reverse = !depth || pass.is_multiple_of(2);
    if reverse {
        order.reverse();
    }
    let output = tempfile::tempdir()?;
    for (index, (id, original)) in order {
        let start = Instant::now();
        let data = if policy == "copies" { read(&dir.path().join(id), 256 << 20)? } else { store.restore(id)? };
        publish(&output.path().join(format!("{index}.sc")), &data)?;
        restores.push(start.elapsed().as_micros());
        if checkpoint(policy, index, inputs.len()) {
            if depth && data != crate::store::omit_cache(original)? {
                return Err("checkpoint failed byte comparison".into());
            }
        } else if data != *original {
            return Err("full version failed byte comparison".into());
        }
    }
    if reverse {
        restores.reverse();
    }
    if pass > 0 {
        println!(
            "{}",
            json!({"case":case,"pass":pass,"policy":policy,"bytes":bytes,"allocated":allocated,
                              "save_us":saves,"restore_us":restores,"growth":growth})
        );
    }
    Ok(())
}

pub fn run(dir: &Path, depth: bool) -> Result<()> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "sc") {
            paths.push(path);
        }
    }
    paths.sort();
    let case = dir.file_name().and_then(|s| s.to_str()).ok_or("expected a case directory")?;
    let mut inputs = Vec::new();
    for path in paths {
        let input = read(&path, 256 << 20)?;
        inputs.push(input);
        if inputs.iter().map(Vec::len).sum::<usize>() > 512 << 20 {
            return Err("benchmark input over 512 MiB".into());
        }
    }
    if inputs.is_empty() {
        return Err("no .sc inputs".into());
    }
    let mut policies = if depth { vec!["full", "tenth"] } else { vec!["copies", "full", "mixed", "rebuild"] };
    let passes = if depth { 4 } else { 12 };
    for pass in 0..=passes {
        for policy in &policies {
            trial(case, &inputs, policy, pass, depth)?;
        }
        policies.rotate_left(1);
    }
    Ok(())
}
