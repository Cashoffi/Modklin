use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::neoforge::{self, Metadata, Side};
use crate::prism;

pub struct Project {
    pub name: String,
    pub source: PathBuf,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
    pub files: Vec<ProjectFile>,
    pub diagnostics: Option<Diagnostics>,
    pub prism_game: Option<PathBuf>,
}

pub struct ProjectFile {
    pub path: String,
    pub bytes: u64,
    pub mods: Vec<neoforge::Mod>,
    pub editable_mod: Option<OsString>,
}

#[derive(Default)]
pub struct Diagnostics {
    pub recognized_jars: usize,
    pub unrecognized_jars: usize,
    pub unreadable: Vec<(String, String)>,
    pub missing: Vec<MissingDependency>,
}

pub struct MissingDependency {
    pub source: String,
    pub mod_name: String,
    pub mod_id: String,
    pub dependency_id: String,
    pub version_range: Option<String>,
    pub side: Side,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackIndex {
    format_version: u32,
    game: String,
    name: String,
    dependencies: BTreeMap<String, String>,
    files: Vec<PackFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackFile {
    path: String,
    file_size: u64,
}

pub fn open(source: PathBuf) -> io::Result<Project> {
    let source = std::path::absolute(source)?;
    if source.is_dir() {
        open_folder(source)
    } else {
        open_archive(source)
    }
}

fn open_folder(source: PathBuf) -> io::Result<Project> {
    let instance = prism::find(&source)?;
    let source = instance
        .as_ref()
        .map_or(source, |instance| instance.root.clone());
    let game = instance
        .as_ref()
        .map_or(source.as_path(), |instance| instance.game.as_path());
    let folder_name = || {
        source
            .file_name()
            .unwrap_or(source.as_os_str())
            .to_string_lossy()
            .into_owned()
    };
    let mut files = Vec::new();
    let mut bundled = Vec::new();
    let mut diagnostics = Diagnostics::default();

    for (folder, extensions) in [
        ("mods", &["jar", "disabled"][..]),
        ("resourcepacks", &["zip"][..]),
        ("shaderpacks", &["zip"][..]),
    ] {
        let entries = match fs::read_dir(game.join(folder)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let metadata = entry.metadata()?;
            let disk_path = entry.path();
            if metadata.is_file() && has_extension(&disk_path, extensions) {
                let path = format!("{folder}/{}", entry.file_name().to_string_lossy());
                let mods = if folder == "mods" && has_extension(&disk_path, &["jar"]) {
                    match neoforge::read(&disk_path) {
                        Ok(Metadata {
                            mods,
                            bundled: nested,
                        }) => {
                            if mods.is_empty() && nested.is_empty() {
                                diagnostics.unrecognized_jars += 1;
                            } else {
                                diagnostics.recognized_jars += 1;
                            }
                            bundled.extend(nested.into_iter().map(|entry| (path.clone(), entry)));
                            mods
                        }
                        Err(error) => {
                            diagnostics
                                .unreadable
                                .push((path.clone(), error.to_string()));
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                files.push(ProjectFile {
                    path,
                    bytes: metadata.len(),
                    mods,
                    editable_mod: (cfg!(windows)
                        && folder == "mods"
                        && instance.is_some()
                        && prism::mod_enabled(&entry.file_name()).is_some())
                    .then(|| entry.file_name()),
                });
            }
        }
    }

    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    diagnostics.unreadable.sort_unstable();
    diagnostics.missing = missing_dependencies(&files, &bundled);
    let (name, minecraft, loader, prism_game) = match instance {
        Some(instance) => (
            instance.name.unwrap_or_else(folder_name),
            instance.minecraft,
            instance.loader,
            Some(instance.game),
        ),
        None => (folder_name(), None, None, None),
    };
    Ok(Project {
        name,
        source,
        minecraft,
        loader,
        files,
        diagnostics: Some(diagnostics),
        prism_game,
    })
}

fn missing_dependencies(
    files: &[ProjectFile],
    bundled: &[(String, neoforge::Mod)],
) -> Vec<MissingDependency> {
    let mods = files
        .iter()
        .flat_map(|file| file.mods.iter().map(|entry| (file.path.as_str(), entry)))
        .chain(bundled.iter().map(|(path, entry)| (path.as_str(), entry)));
    let installed: HashSet<_> = mods.clone().map(|(_, entry)| entry.id.as_str()).collect();
    let mut missing = Vec::new();
    for (source, entry) in mods {
        for dependency in &entry.dependencies {
            if dependency.required()
                && !matches!(dependency.id.as_str(), "minecraft" | "neoforge")
                && !installed.contains(dependency.id.as_str())
            {
                missing.push(MissingDependency {
                    source: source.to_owned(),
                    mod_name: entry.name().to_owned(),
                    mod_id: entry.id.clone(),
                    dependency_id: dependency.id.clone(),
                    version_range: dependency.version_range.clone(),
                    side: dependency.side,
                });
            }
        }
    }
    missing.sort_unstable_by(|left, right| {
        (&left.source, &left.mod_id, &left.dependency_id).cmp(&(
            &right.source,
            &right.mod_id,
            &right.dependency_id,
        ))
    });
    missing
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
            mods: Vec::new(),
            editable_mod: None,
        })
        .collect();
    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));

    Ok(Project {
        name: index.name,
        source,
        minecraft: index.dependencies.get("minecraft").cloned(),
        loader,
        files,
        diagnostics: None,
        prism_game: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn opens_prism_instance_and_game_folder_as_the_same_project() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let game = root.join(".minecraft");
        fs::create_dir_all(game.join("mods"))?;
        fs::write(root.join("instance.cfg"), "[General]\nname=Сборка Prism\n")?;
        fs::write(
            root.join("mmc-pack.json"),
            br#"{
            "components":[
                {"uid":"net.minecraft","version":"1.21.1"},
                {"uid":"net.neoforged","version":"21.1.233"}
            ]
        }"#,
        )?;
        fs::write(game.join("mods/Example.jar.disabled"), b"disabled")?;
        let from_instance = open(root.to_owned())?;
        let from_game = open(game.clone())?;
        assert_eq!(from_instance.name, "Сборка Prism");
        assert_eq!(from_instance.minecraft.as_deref(), Some("1.21.1"));
        assert_eq!(from_instance.loader.as_deref(), Some("NeoForge 21.1.233"));
        assert_eq!(from_instance.prism_game.as_deref(), Some(game.as_path()));
        assert_eq!(from_game.source, from_instance.source);
        assert_eq!(from_game.files[0].path, "mods/Example.jar.disabled");
        assert_eq!(from_game.diagnostics.unwrap().unreadable.len(), 0);

        fs::create_dir(root.join("minecraft"))?;
        assert_eq!(
            open(root.to_owned())?.prism_game,
            Some(root.join("minecraft"))
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn toggles_prism_mod_without_replacing_existing_file() -> io::Result<()> {
        use std::ffi::OsStr;

        let directory = tempfile::tempdir()?;
        let game = directory.path();
        let mods = game.join("mods");
        fs::create_dir(&mods)?;
        let enabled = mods.join("Мод.JAR");
        let disabled = mods.join("Мод.JAR.disabled");
        fs::write(&enabled, b"enabled")?;
        fs::write(&disabled, b"another file")?;
        assert!(prism::toggle_mod(game, OsStr::new("Мод.JAR")).is_err());
        assert_eq!(fs::read(&enabled)?, b"enabled");
        assert_eq!(fs::read(&disabled)?, b"another file");
        fs::remove_file(&disabled)?;

        prism::toggle_mod(game, OsStr::new("Мод.JAR"))?;
        assert!(!enabled.exists());
        assert_eq!(fs::read(&disabled)?, b"enabled");
        prism::toggle_mod(game, OsStr::new("Мод.JAR.disabled"))?;
        assert!(!disabled.exists());
        assert_eq!(fs::read(&enabled)?, b"enabled");
        assert!(prism::toggle_mod(game, OsStr::new("../Мод.JAR")).is_err());
        Ok(())
    }

    fn write_jar<W: Write + io::Seek>(
        writer: W,
        entries: &[(&str, &[u8])],
    ) -> zip::result::ZipResult<W> {
        let mut archive = zip::ZipWriter::new(writer);
        for &(name, data) in entries {
            archive.start_file(name, SimpleFileOptions::default())?;
            archive.write_all(data)?;
        }
        archive.finish()
    }

    #[test]
    fn diagnoses_neoforge_presence_without_counting_disabled_jars()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let mods = root.join("mods");
        fs::create_dir(&mods)?;
        let embedded = write_jar(
            io::Cursor::new(Vec::new()),
            &[(
                "META-INF/neoforge.mods.toml",
                b"[[mods]]\nmodId = 'bundled_api'\n",
            )],
        )?
        .into_inner();
        let descriptor = br#"
            [[mods]]
            modId = 'consumer'
            displayName = 'Consumer'
            version = '${file.jarVersion}'
            [[mods]]
            modId = 'sibling'
            [[dependencies.consumer]]
            modId = 'bundled_api'
            type = 'REQUIRED'
            [[dependencies.consumer]]
            modId = 'sibling'
            [[dependencies.consumer]]
            modId = 'missing_api'
            type = 'REQUIRED'
            side = 'CLIENT'
            versionRange = '[2,)'
            [[dependencies.consumer]]
            modId = 'other_api'
            type = 'OPTIONAL'
            [[dependencies.consumer]]
            modId = 'legacy_optional'
            mandatory = false
            [[dependencies.consumer]]
            modId = 'neoforge'
            [[dependencies.some.other.release]]
            modId = 'ignore'
        "#;
        write_jar(
            File::create(mods.join("consumer.jar"))?,
            &[
                ("META-INF/neoforge.mods.toml", descriptor),
                (
                    "META-INF/MANIFEST.MF",
                    b"Manifest-Version: 1.0\r\nImplementation-Version: 1.\r\n 2\r\n\r\n",
                ),
                (
                    "META-INF/jarjar/metadata.json",
                    br#"{"jars":[{"path":"META-INF/jarjar/api.jar"}]}"#,
                ),
                ("META-INF/jarjar/api.jar", &embedded),
            ],
        )?;
        write_jar(
            File::create(mods.join("missing.jar.disabled"))?,
            &[(
                "META-INF/neoforge.mods.toml",
                b"[[mods]]\nmodId = 'missing_api'\n",
            )],
        )?;
        write_jar(
            File::create(mods.join("forge.jar"))?,
            &[("META-INF/mods.toml", b"[[mods]]\nmodId = 'forge_mod'\n")],
        )?;
        fs::write(mods.join("broken.jar"), b"broken")?;

        let project = open(root.to_owned())?;
        assert_eq!(project.files[1].mods[0].version.as_deref(), Some("1.2"));
        let report = project.diagnostics.expect("folder diagnostics");
        assert_eq!(report.recognized_jars, 1);
        assert_eq!(report.unrecognized_jars, 1);
        assert_eq!(report.unreadable[0].0, "mods/broken.jar");
        assert_eq!(report.missing.len(), 1);
        let issue = &report.missing[0];
        assert_eq!(issue.mod_id, "consumer");
        assert_eq!(issue.dependency_id, "missing_api");
        assert_eq!(issue.version_range.as_deref(), Some("[2,)"));
        assert!(issue.side == Side::Client);
        Ok(())
    }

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
        assert!(project.diagnostics.is_none());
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
