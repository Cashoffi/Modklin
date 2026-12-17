use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(PartialEq, Eq)]
pub struct Snapshot {
    paths: Vec<(PathBuf, u64, Option<SystemTime>)>,
}

impl Snapshot {
    pub fn capture(source: &Path, game: &Path) -> io::Result<Self> {
        fs::metadata(source)?;
        let mut paths = Vec::new();
        for folder in ["mods", "mods/.index", "resourcepacks", "shaderpacks"] {
            let entries = match fs::read_dir(game.join(folder)) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                add_file(&mut paths, entry?.path())?;
            }
        }
        for name in ["instance.cfg", "mmc-pack.json"] {
            add_file(&mut paths, source.join(name))?;
        }
        for name in ["manifest.json", "meta.json"] {
            add_file(&mut paths, game.join(".modklin/dump").join(name))?;
        }
        paths.sort_unstable();
        Ok(Self { paths })
    }
}

fn add_file(paths: &mut Vec<(PathBuf, u64, Option<SystemTime>)>, path: PathBuf) -> io::Result<()> {
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => {
            paths.push((path, metadata.len(), metadata.modified().ok()));
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
