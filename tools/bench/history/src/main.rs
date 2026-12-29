//! Local history experiment. Keep separate from the application and its saved file format.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
mod bench;
mod branches;
mod merge;
mod publication;
mod store;

use std::path::Path;
use store::{Store, publish, read};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, dir] if cmd == "bench" || cmd == "depth" => bench::run(Path::new(dir), cmd == "depth")?,
        [cmd, dir, parent, rest @ ..] if cmd == "save" || cmd == "checkpoint" => {
            let (label, file) = match (cmd.as_str(), rest) {
                ("save", [label, file]) => (Some(label.as_str()), file),
                ("checkpoint", [file]) => (None, file),
                _ => return Err("use save DIR PARENT LABEL FILE | checkpoint DIR PARENT FILE".into()),
            };
            let store = Store(Path::new(dir));
            store.init()?;
            let id = store.save(&read(Path::new(file), 256 << 20)?, (parent != "-").then_some(parent.as_str()), label, label.is_none())?;
            println!("{id}");
        }
        [cmd, dir] if cmd == "list" => Store(Path::new(dir)).list(std::io::stdout().lock())?,
        [cmd, dir, id, path] if cmd == "restore" => publish(Path::new(path), &Store(Path::new(dir)).restore(id)?)?,
        [cmd, dir, rest @ ..] => branches::run(Store(Path::new(dir)), cmd, rest)?,
        _ => return Err(
            "use bench INPUT_DIR | depth INPUT_DIR | save DIR PARENT LABEL FILE | checkpoint DIR PARENT FILE | list DIR | restore DIR ID NEW_FILE"
                .into(),
        ),
    }
    Ok(())
}
