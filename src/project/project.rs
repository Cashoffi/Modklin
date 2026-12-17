use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;

use crate::folder_snapshot::Snapshot;
use crate::jar::{self, Metadata, Side};
use crate::prism;

pub struct Project {
    pub profile: crate::mc_version_profile::VersionProfile,
    pub name: String,
    pub source: PathBuf,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
    pub files: Vec<ProjectFile>,
    pub diagnostics: Option<Diagnostics>,
    pub prism_game: Option<PathBuf>,
    pub snapshot: Option<Arc<Snapshot>>,
}

pub struct ProjectFile {
    pub path: String,
    pub bytes: u64,
    pub mods: Vec<jar::Mod>,
    pub editable: bool,
    pub enabled: Option<bool>,
    pub index: Option<prism::IndexedMod>,
    pub catalog: Option<&'static str>,
}

pub fn has_mod(project: &Project, mod_id: &str) -> bool {
    project
        .files
        .iter()
        .any(|file| file.enabled == Some(true) && file.mods.iter().any(|entry| entry.id == mod_id))
}

impl ProjectFile {
    pub fn key(&self) -> &str {
        if self.enabled == Some(false) {
            self.path.strip_suffix(".disabled").unwrap_or(&self.path)
        } else {
            &self.path
        }
    }

    pub fn name(&self) -> &str {
        self.mods
            .first()
            .map(jar::Mod::name)
            .or_else(|| self.index.as_ref()?.name.as_deref())
            .unwrap_or_else(|| self.key().rsplit('/').next().unwrap_or(&self.path))
    }

    pub fn version(&self) -> Option<&str> {
        self.mods
            .first()
            .and_then(|entry| entry.version.as_deref())
            .or_else(|| self.index.as_ref()?.version.as_deref())
    }

    pub fn side(&self) -> Option<Side> {
        match self.index.as_ref().and_then(|index| index.side.as_deref()) {
            Some("both") => Some(Side::Both),
            Some("client") => Some(Side::Client),
            Some("server") => Some(Side::Server),
            _ => self.mods.first()?.side,
        }
    }
}

#[derive(Default)]
pub struct Diagnostics {
    pub connector: bool,
    pub forgified_api: bool,
    pub findings: Vec<crate::diagnostics::Finding>,
    pub unchecked: usize,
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
    #[serde(default)]
    downloads: Vec<String>,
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
    let loader_hint = instance.as_ref().and_then(|instance| instance.mod_loader);
    let source = instance
        .as_ref()
        .map_or(source, |instance| instance.root.clone());
    let game = instance
        .as_ref()
        .map_or(source.as_path(), |instance| instance.game.as_path());
    let snapshot = Arc::new(Snapshot::capture(&source, game)?);
    let mod_index = instance
        .as_ref()
        .map(|instance| prism::mod_index(&instance.game));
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
        ("resourcepacks", &["zip", "disabled"][..]),
        ("shaderpacks", &["zip", "disabled"][..]),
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
                let filename = entry.file_name();
                let label = filename.to_string_lossy();
                let path = format!("{folder}/{label}");
                let Some(active) = prism::file_enabled(folder, &filename) else {
                    continue;
                };
                let enabled = Some(active);
                let index = if folder == "mods" {
                    mod_index
                        .as_ref()
                        .and_then(|index| {
                            index.get(label.strip_suffix(".disabled").unwrap_or(&label))
                        })
                        .cloned()
                } else {
                    None
                };
                let mods = if folder == "mods" {
                    match jar::read(&disk_path, loader_hint) {
                        Ok(Metadata {
                            other_loader,
                            mods,
                            bundled: nested,
                        }) => {
                            if active {
                                if let Some(found) = other_loader {
                                    diagnostics
                                        .findings
                                        .push(crate::diagnostics::Finding::loader(&path, found));
                                }
                                if mods.is_empty() && nested.is_empty() {
                                    diagnostics.unrecognized_jars += 1;
                                } else {
                                    diagnostics.recognized_jars += 1;
                                }
                                bundled
                                    .extend(nested.into_iter().map(|entry| (path.clone(), entry)));
                            }
                            mods
                        }
                        Err(error) => {
                            if active {
                                diagnostics
                                    .unreadable
                                    .push((path.clone(), error.to_string()));
                            }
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
                    editable: cfg!(windows) && instance.is_some() && filename.to_str().is_some(),
                    enabled,
                    catalog: index.as_ref().and_then(prism::IndexedMod::source),
                    index,
                });
            }
        }
    }

    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    diagnostics.unreadable.sort_unstable();
    diagnostics.check(&files, &bundled, instance.as_ref());
    let (name, minecraft, loader, prism_game) = match instance {
        Some(instance) => (
            instance.name.unwrap_or_else(folder_name),
            instance.minecraft,
            instance.loader,
            Some(instance.game),
        ),
        None => (folder_name(), None, None, None),
    };
    let (minecraft, loader, profile) = crate::project_profile::detect(
        &source,
        prism_game.as_deref().unwrap_or(&source),
        minecraft,
        loader,
        &files,
    );
    Ok(Project {
        profile,
        name,
        source,
        minecraft,
        loader,
        files,
        diagnostics: Some(diagnostics),
        prism_game,
        snapshot: Some(snapshot),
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
    if archive.len() > 100_000 {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let mr = archive
        .file_names()
        .any(|name| name == "modrinth.index.json");
    let mut content = Vec::new();
    archive
        .by_name(if mr {
            "modrinth.index.json"
        } else {
            "manifest.json"
        })?
        .take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut content)?;
    if content.len() as u64 > MAX_INDEX_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let (name, minecraft, loader, index_files) = if mr {
        let index: PackIndex = serde_json::from_slice(&content)?;
        if index.format_version != 1 || index.game != "minecraft" {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let loader = index
            .dependencies
            .iter()
            .find(|(k, _)| {
                matches!(
                    k.as_str(),
                    "forge" | "neoforge" | "fabric-loader" | "quilt-loader"
                )
            })
            .map(|(k, v)| format!("{k} {v}"));
        (
            index.name,
            index.dependencies.get("minecraft").cloned(),
            loader,
            index.files,
        )
    } else {
        let cf: serde_json::Value = serde_json::from_slice(&content)?;
        if cf["manifestType"] != "minecraftModpack" {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let (mc, l) = crate::project_profile::curse(&cf);
        (
            cf["name"].as_str().unwrap_or_default().to_owned(),
            mc,
            l,
            vec![],
        )
    };
    let mut files: Vec<_> = index_files
        .into_iter()
        .map(|file| ProjectFile {
            path: file.path,
            bytes: file.file_size,
            mods: Vec::new(),
            editable: false,
            enabled: None,
            index: None,
            catalog: file.downloads.iter().find_map(|url| {
                if url.starts_with("https://cdn.modrinth.com/") {
                    Some("Modrinth")
                } else {
                    None
                }
            }),
        })
        .collect();
    files.sort_unstable_by(|left, right| left.path.cmp(&right.path));

    let profile = crate::project_profile::archive(
        minecraft.as_deref(),
        loader.as_deref(),
        files
            .iter()
            .map(|f| f.path.as_str())
            .chain(archive.file_names()),
    );
    Ok(Project {
        profile,
        name,
        source,
        minecraft,
        loader: crate::project_profile::loader_label(loader, profile),
        files,
        diagnostics: None,
        prism_game: None,
        snapshot: None,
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
        let change = |game: &Path, name: &str| {
            prism::apply(
                game,
                &prism::Edit {
                    action: prism::Action::SetEnabled(name.ends_with(".disabled")),
                    paths: vec![format!("mods/{name}")],
                },
            )
        };

        let directory = tempfile::tempdir()?;
        let game = directory.path();
        let mods = game.join("mods");
        fs::create_dir(&mods)?;
        let enabled = mods.join("Мод.JAR");
        let disabled = mods.join("Мод.JAR.disabled");
        fs::write(&enabled, b"enabled")?;
        fs::write(&disabled, b"another file")?;
        assert!(change(game, "Мод.JAR").is_err());
        assert_eq!(fs::read(&enabled)?, b"enabled");
        assert_eq!(fs::read(&disabled)?, b"another file");
        fs::remove_file(&disabled)?;

        change(game, "Мод.JAR")?;
        assert!(!enabled.exists());
        assert_eq!(fs::read(&disabled)?, b"enabled");
        change(game, "Мод.JAR.disabled")?;
        assert!(!disabled.exists());
        assert_eq!(fs::read(&enabled)?, b"enabled");
        assert!(change(game, "../Мод.JAR").is_err());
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
    fn reports_loader_versions_duplicates_and_conflicts() -> Result<(), Box<dyn std::error::Error>>
    {
        use crate::diagnostics::Issue;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mods = root.join("minecraft/mods");
        fs::create_dir_all(&mods)?;
        let pack = root.join("mmc-pack.json");
        fs::write(&pack,br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.fabricmc.fabric-loader","version":"0.16"}]}"#)?;
        for (name, json) in [
            (
                "app.jar",
                r#"{"id":"app","version":"1","depends":{"minecraft":"1.21","api":">=2","fabricloader":">=0.17","preview":"^1"},"breaks":{"api":"<2"},"conflicts":{"api":"*","other":"*"}}"#,
            ),
            ("lib.jar", r#"{"id":"api","version":"1"}"#),
            ("duplicate.jar", r#"{"id":"api","version":"1"}"#),
            ("test.jar", r#"{"id":"preview","version":"1-beta"}"#),
            ("off.jar.disabled", r#"{"id":"other","version":"1"}"#),
        ] {
            write_jar(
                File::create(mods.join(name))?,
                &[("fabric.mod.json", json.as_bytes())],
            )?;
        }
        write_jar(
            File::create(mods.join("neo.jar"))?,
            &[(
                "META-INF/neoforge.mods.toml",
                br#"
            [[mods]]
            modId="neo"
            [[dependencies.neo]]
            modId="minecraft"
            type="required"
            versionRange="[1.20,1.21)"
            [[dependencies.neo]]
            modId="neoforge"
            type="incompatible"
            versionRange="[21,22)"
        "#,
            )],
        )?;
        let report = open(root.into())?.diagnostics.unwrap();
        assert_eq!(report.count(), 7);
        assert_eq!(report.unchecked, 1);
        let issues = || report.findings.iter().map(|f| &f.issue);
        assert_eq!(
            issues()
                .filter(|i| matches!(i, Issue::Version { .. }))
                .count(),
            3
        );
        assert!(issues().any(|i| matches!(i, Issue::Loader(jar::Loader::NeoForge))));
        assert!(issues().any(|i| matches!(i,Issue::Duplicate(id,_) if id=="api")));
        for soft in [true, false] {
            assert!(issues().any(|i| matches!(i,Issue::Conflict{warning,..} if *warning==soft)));
        }
        fs::write(pack,br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1"}]}"#)?;
        let report = open(root.into())?.diagnostics.unwrap();
        assert!(
            report
                .findings
                .iter()
                .any(|f| matches!(&f.issue,Issue::Version{id,..} if id=="minecraft"))
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| matches!(&f.issue, Issue::Conflict { warning: false, .. }))
        );
        Ok(())
    }

    #[test]
    fn connector_checks_foreign_mod_and_only_accepts_enabled_api()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mods = root.join("minecraft/mods");
        fs::create_dir_all(&mods)?;
        fs::write(root.join("mmc-pack.json"),br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1.233"}]}"#)?;
        write_jar(File::create(mods.join("sample.jar"))?,&[("fabric.mod.json",br#"{"id":"demo","name":"Example","version":"2","depends":{"fabric":"*","minecraft":"1.21.*"}}"#)])?;
        write_jar(
            File::create(mods.join("bridge.jar"))?,
            &[(
                "META-INF/neoforge.mods.toml",
                br#"
            [[mods]]
            modId="connector"
            [[dependencies.connector]]
            modId="minecraft"
            versionRange="[1.21,1.21.1)"
        "#,
            )],
        )?;
        let api = mods.join("api.jar.disabled");
        write_jar(
            File::create(&api)?,
            &[(
                "META-INF/neoforge.mods.toml",
                b"[[mods]]\nmodId='forgified_fabric_api'",
            )],
        )?;
        let project = open(root.into())?;
        assert_eq!(project.files[2].name(), "Example");
        let report = project.diagnostics.unwrap();
        assert!(report.connector && !report.forgified_api);
        assert_eq!(report.count(), 2);
        assert_eq!(report.missing[0].dependency_id, "fabric");
        fs::rename(api, mods.join("api.jar"))?;
        let report = open(root.into())?.diagnostics.unwrap();
        assert!(report.forgified_api);
        assert!(report.missing.is_empty());
        assert_eq!(report.count(), 1);
        Ok(())
    }

    #[test]
    fn scans_fabric_dependencies_and_respects_prism_loader()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let mods = root.join("minecraft/mods");
        fs::create_dir_all(&mods)?;
        let pack = root.join("mmc-pack.json");
        fs::write(
            &pack,
            br#"{"components":[{"uid":"net.fabricmc.fabric-loader","version":"0.16"}]}"#,
        )?;
        let nested = write_jar(
            io::Cursor::new(Vec::new()),
            &[(
                "fabric.mod.json",
                br#"{"id":"lib","version":"2","provides":["alias"]}"#,
            )],
        )?
        .into_inner();
        write_jar(File::create(mods.join("app.jar"))?, &[
            ("fabric.mod.json", br#"{"id":"app","name":"Example","version":"1.0","environment":"client",
                "jars":[{"file":"lib.jar"}],"depends":{"minecraft":"*","fabricloader":"*","java":"*",
                "lib":"*","alias":"*","api":["1","2"]}}"#),
            ("lib.jar", &nested),
            ("META-INF/neoforge.mods.toml", b"[[mods]]\nmodId='neo'"),
        ])?;
        let disabled = mods.join("api.jar.disabled");
        write_jar(
            File::create(&disabled)?,
            &[("fabric.mod.json", br#"{"id":"api","version":"2"}"#)],
        )?;
        let project = open(root.into())?;
        assert_eq!(project.files[0].version(), Some("2"));
        let app = &project.files[1];
        assert_eq!(app.name(), "Example");
        assert_eq!(app.version(), Some("1.0"));
        assert!(app.side() == Some(Side::Client));
        let report = project.diagnostics.unwrap();
        assert_eq!(report.recognized_jars, 1);
        assert_eq!(report.missing.len(), 1);
        assert_eq!(report.missing[0].dependency_id, "api");
        assert_eq!(report.missing[0].version_range.as_deref(), Some("1 || 2"));
        fs::rename(disabled, mods.join("api.jar"))?;
        let report = open(root.into())?.diagnostics.unwrap();
        assert_eq!(report.recognized_jars, 2);
        assert!(report.missing.is_empty());
        fs::write(
            pack,
            br#"{"components":[{"uid":"net.neoforged","version":"21"}]}"#,
        )?;
        let project = open(root.into())?;
        assert_eq!(project.files[1].name(), "neo");
        let report = project.diagnostics.unwrap();
        assert_eq!(report.unrecognized_jars, 0);
        assert_eq!(report.recognized_jars, 2);
        Ok(())
    }

    #[test]
    fn prism_rename_changes_snapshot_but_preserves_disabled_mod_details()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let mods = root.join("minecraft/mods");
        fs::create_dir_all(mods.join(".index"))?;
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        let enabled = mods.join("example.jar");
        let disabled = mods.join("example.jar.disabled");
        write_jar(
            File::create(&enabled)?,
            &[(
                "META-INF/neoforge.mods.toml",
                br#"
            license = "MIT"
            [[mods]]
            modId = "example"
            displayName = "Example"
            version = "1.2"
            authors = "Sample Author"
            description = "Sample description"
            [[dependencies.example]]
            modId = "library"
        "#,
            )],
        )?;
        fs::write(
            mods.join(".index/example.pw.toml"),
            r#"
            filename = "example.jar"
            side = "client"
            x-prismlauncher-release-type = "Beta"
            [update.modrinth]
            mod-id = "example"
        "#,
        )?;

        let before = open(root.to_owned())?;
        assert_eq!(before.files[0].enabled, Some(true));
        assert_eq!(before.diagnostics.unwrap().missing.len(), 1);
        fs::rename(enabled, disabled)?;
        let after = open(root.to_owned())?;
        assert!(before.snapshot != after.snapshot);
        let file = &after.files[0];
        assert_eq!(file.enabled, Some(false));
        assert_eq!(file.key(), "mods/example.jar");
        assert_eq!(file.name(), "Example");
        assert_eq!(file.version(), Some("1.2"));
        assert_eq!(file.catalog, Some("Modrinth"));
        assert!(file.side() == Some(Side::Client));
        assert_eq!(
            file.index
                .as_ref()
                .and_then(|entry| entry.channel.as_deref()),
            Some("Beta")
        );
        assert_eq!(file.mods[0].authors.as_deref(), Some("Sample Author"));
        assert_eq!(
            file.mods[0].description.as_deref(),
            Some("Sample description")
        );
        assert_eq!(file.mods[0].license.as_deref(), Some("MIT"));
        let diagnostics = after.diagnostics.unwrap();
        assert!(diagnostics.missing.is_empty());
        assert_eq!(diagnostics.recognized_jars, 0);
        Ok(())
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
