use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub struct Project {
    pub name: String,
    pub source: PathBuf,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
    pub files: Vec<ProjectFile>,
}

pub struct ProjectFile {
    pub path: String,
    pub bytes: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackIndex {
    format_version: u32,
    game: String,
    name: String,
    dependencies: std::collections::BTreeMap<String, String>,
    files: Vec<PackFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackFile {
    path: String,
    file_size: u64,
}

pub fn open(source: PathBuf) -> io::Result<Project> {
    if source.is_dir() {
        open_folder(source)
    } else {
        open_archive(source)
    }
}

fn open_folder(source: PathBuf) -> io::Result<Project> {
    let name = source
        .file_name()
        .unwrap_or(source.as_os_str())
        .to_string_lossy()
        .into_owned();
    let mut files = Vec::new();

    for (folder, extensions) in [
        ("mods", &["jar", "disabled"][..]),
        ("resourcepacks", &["zip"][..]),
        ("shaderpacks", &["zip"][..]),
    ] {
        let entries = match fs::read_dir(source.join(folder)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if metadata.is_file() && has_extension(&entry.path(), extensions) {
                files.push(ProjectFile {
                    path: format!("{folder}/{}", entry.file_name().to_string_lossy()),
                    bytes: metadata.len(),
                });
            }
        }
    }

    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    Ok(Project {
        name,
        source,
        minecraft: None,
        loader: None,
        files,
    })
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
}

fn open_archive(source: PathBuf) -> io::Result<Project> {
    const MAX_INDEX_BYTES: u64 = 16 * 1024 * 1024;
    let mut archive = zip::ZipArchive::new(File::open(&source)?)?;
    let index = archive.by_name("modrinth.index.json")?;
    let mut content = Vec::new();
    index.take(MAX_INDEX_BYTES + 1).read_to_end(&mut content)?;
    if content.len() as u64 > MAX_INDEX_BYTES {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }

    let index: PackIndex = serde_json::from_slice(&content)?;
    if index.format_version != 1 || index.game != "minecraft" {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }

    let loader = index
        .dependencies
        .iter()
        .find(|(name, _)| name.as_str() != "minecraft")
        .map(|(name, version)| format!("{name} {version}"));
    let mut files: Vec<_> = index
        .files
        .into_iter()
        .map(|file| ProjectFile {
            path: file.path,
            bytes: file.file_size,
        })
        .collect();
    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));

    Ok(Project {
        name: index.name,
        source,
        minecraft: index.dependencies.get("minecraft").cloned(),
        loader,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn reads_modrinth_index_without_extracting() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("example.mrpack");
        let mut archive = zip::ZipWriter::new(File::create(&path)?);
        archive.start_file("modrinth.index.json", SimpleFileOptions::default())?;
        archive.write_all(
            br#"{
            "formatVersion": 1,
            "game": "minecraft",
            "name": "Sample",
            "dependencies": {"minecraft": "1.21.1", "fabric-loader": "0.16.0"},
            "files": [{"path": "mods/example.jar", "fileSize": 128}]
        }"#,
        )?;
        archive.finish()?;

        let project = open(path)?;
        assert_eq!(project.name, "Sample");
        assert_eq!(project.minecraft.as_deref(), Some("1.21.1"));
        assert_eq!(project.loader.as_deref(), Some("fabric-loader 0.16.0"));
        assert_eq!(project.files[0].path, "mods/example.jar");
        assert_eq!(project.files[0].bytes, 128);
        assert!(!directory.path().join("mods").exists());
        Ok(())
    }

    #[test]
    fn scans_supported_files_and_handles_cyrillic_paths() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("Сборка");
        fs::create_dir_all(root.join("mods"))?;
        fs::write(root.join("mods/Пример.JAR"), b"jar")?;
        fs::write(root.join("mods/ignored.txt"), b"txt")?;
        let project = open(root)?;

        assert_eq!(project.name, "Сборка");
        assert_eq!(project.files.len(), 1);
        assert_eq!(project.files[0].path, "mods/Пример.JAR");
        assert_eq!(project.files[0].bytes, 3);
        Ok(())
    }
}
