//! Write and sync beside the destination, then publish. Only refs can be replaced.
use std::io::{self, Write};
use std::path::Path;
use tempfile::NamedTempFile;

pub fn parent(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

pub fn sync_directory(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

pub fn create(path: &Path, bytes: &[u8]) -> io::Result<()> {
    install(path, bytes, false)
}

pub fn replace_refs(dir: &Path, bytes: &[u8]) -> io::Result<()> {
    install(&dir.join("refs.json"), bytes, true)
}

fn install(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    let dir = parent(path);
    let mut tmp = NamedTempFile::new_in(dir)?;
    #[cfg(test)]
    if fault(path, "write") {
        tmp.write_all(&bytes[..bytes.len() / 2])?;
        return Err(io::ErrorKind::StorageFull.into());
    }
    tmp.write_all(bytes)?;
    #[cfg(test)]
    if fault(path, "sync") {
        return Err(io::ErrorKind::StorageFull.into());
    }
    tmp.as_file().sync_all()?;
    #[cfg(test)]
    if fault(path, "rename") {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if replace {
        tmp.persist(path).map_err(|e| e.error)?;
    } else {
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
    }
    // A failure here cannot safely be rolled back. Tell callers to read the refs again.
    #[cfg(test)]
    let sync = if fault(path, "directory") { Err(io::ErrorKind::StorageFull.into()) } else { sync_directory(dir) };
    #[cfg(not(test))]
    let sync = sync_directory(dir);
    sync.map_err(|e| io::Error::other(format!("{} published but durability uncertain; inspect before retrying: {e}", path.display())))
}

#[cfg(test)]
thread_local! {
    pub static FAILURE: std::cell::RefCell<Option<(std::path::PathBuf, &'static str, bool)>> = const {std::cell::RefCell::new(None)};
}

#[cfg(test)]
fn fault(path: &Path, stage: &str) -> bool {
    FAILURE.with_borrow(|failure| {
        let Some((target, point, exit)) = failure else { return false };
        if *point != stage || !(path == target || path.parent() == Some(target)) {
            return false;
        }
        if *exit {
            // In a child test process, leave the temp file and lock as a killed writer would.
            std::process::exit(86);
        }
        true
    })
}
