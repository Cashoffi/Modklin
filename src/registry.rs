use crate::config_files::{open_mod, regular};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;
use zip::ZipArchive;

const MAX_IDS: usize = 100_000;
const MAX_ARCHIVE_ENTRIES: usize = 200_000;
const MAX_LOCAL_ENTRIES: usize = 25_000;
const MAX_DEPTH: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Item,
    Block,
    Tag,
    Recipe,
}

pub struct Entry {
    pub kind: Kind,
    pub id: String,
    pub tag_registry: Option<String>,
    pub source: Arc<str>,
}

#[derive(Default)]
pub struct Registry {
    pub entries: Vec<Entry>,
    pub asset_sources: Arc<BTreeMap<String, Vec<Arc<str>>>>,
    pub missing_client: bool,
    pub limited: bool,
    pub unreadable: Vec<String>,
}

#[derive(Default)]
struct Builder {
    ids: BTreeMap<(Kind, String, Option<String>), Arc<str>>,
    report: Registry,
}

impl Builder {
    fn add(&mut self, resource: &str, source: &Arc<str>, modern: &HashSet<&str>) {
        if self.ids.len() >= MAX_IDS {
            self.report.limited = true;
            return;
        }
        let Some((kind, namespace, path, tag_registry)) = parse_resource(resource, modern) else {
            return;
        };
        let prefix = if kind == Kind::Tag { "#" } else { "" };
        self.ids
            .entry((
                kind,
                format!("{prefix}{namespace}:{path}"),
                tag_registry.map(str::to_owned),
            ))
            .or_insert_with(|| Arc::clone(source));
    }

    fn archive(&mut self, archive: ZipArchive<File>, source: Arc<str>) {
        if archive.len() > MAX_ARCHIVE_ENTRIES {
            self.report.limited = true;
            return;
        }
        let modern: HashSet<_> = archive.file_names().filter_map(modern_namespace).collect();
        let mut namespaces = HashSet::new();
        for resource in archive.file_names() {
            if self.report.limited && self.ids.len() >= MAX_IDS {
                break;
            }
            self.add(resource, &source, &modern);
            if let Some((namespace, _)) = resource
                .strip_prefix("assets/")
                .and_then(|path| path.split_once('/'))
                && valid_component(namespace)
            {
                namespaces.insert(namespace);
            }
        }
        let assets = Arc::make_mut(&mut self.report.asset_sources);
        for namespace in namespaces {
            assets
                .entry(namespace.into())
                .or_default()
                .push(source.clone());
        }
    }

    fn local_data(&mut self, game: &Path) {
        let kubejs = game.join("kubejs");
        match kubejs.symlink_metadata() {
            Ok(meta) if regular(&meta) && meta.is_dir() => {}
            Ok(_) => return,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(_) => {
                self.report.unreadable.push("kubejs".into());
                return;
            }
        }
        let mut files = Vec::new();
        let mut remaining = MAX_LOCAL_ENTRIES;
        for folder in ["assets", "data"] {
            if let Err(error) = walk(
                &kubejs,
                folder,
                &mut remaining,
                &mut files,
                &mut self.report.limited,
            ) && error.kind() != io::ErrorKind::NotFound
            {
                self.report.unreadable.push(format!("kubejs/{folder}"));
            }
        }
        let modern = files
            .iter()
            .filter_map(|path| modern_namespace(path))
            .collect();
        for resource in &files {
            self.add(resource, &Arc::from(format!("kubejs/{resource}")), &modern);
        }
        let namespaces: HashSet<_> = files
            .iter()
            .filter_map(|path| {
                path.strip_prefix("assets/")?
                    .split_once('/')
                    .map(|(ns, _)| ns)
            })
            .collect();
        let assets = Arc::make_mut(&mut self.report.asset_sources);
        for namespace in namespaces {
            assets
                .entry(namespace.into())
                .or_default()
                .insert(0, Arc::from("kubejs/"));
        }
    }

    fn finish(mut self) -> Registry {
        self.report.entries = self
            .ids
            .into_iter()
            .map(|((kind, id, tag_registry), source)| Entry {
                kind,
                id,
                tag_registry,
                source,
            })
            .collect();
        self.report
    }
}

fn modern_namespace(resource: &str) -> Option<&str> {
    let (namespace, rest) = resource.strip_prefix("assets/")?.split_once('/')?;
    let item = rest.strip_prefix("items/")?.strip_suffix(".json")?;
    (valid_component(namespace) && valid_path(item)).then_some(namespace)
}

fn valid_component(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')
        })
}

fn valid_path(path: &str) -> bool {
    path.len() <= 300 && path.split('/').all(valid_component)
}

fn parse_resource<'a>(
    resource: &'a str,
    modern: &HashSet<&str>,
) -> Option<(Kind, &'a str, &'a str, Option<&'a str>)> {
    let (root, rest) = resource.strip_suffix(".json")?.split_once('/')?;
    let (namespace, rest) = rest.split_once('/')?;
    let (folder, path) = rest.split_once('/')?;
    if namespace.len() > 80 || !valid_component(namespace) || !valid_path(path) {
        return None;
    }
    let (kind, id, registry) = match (root, folder) {
        ("assets", "items") => (Kind::Item, path, None),
        ("assets", "blockstates") => (Kind::Block, path, None),
        ("assets", "models") if !modern.contains(namespace) => {
            let item = path.strip_prefix("item/")?;
            if item.contains('/') {
                return None;
            }
            (Kind::Item, item, None)
        }
        ("data", "recipe" | "recipes") => (Kind::Recipe, path, None),
        ("data", "tags") => {
            // These registries renamed their tag folders in 1.21.
            let (category, id) = path.split_once('/')?;
            let (category, id) = if category == "worldgen" {
                let (registry, _) = id.split_once('/')?;
                (
                    &path[..category.len() + 1 + registry.len()],
                    id.split_once('/')?.1,
                )
            } else {
                (category, id)
            };
            let category = match category {
                "items" => "item",
                "blocks" => "block",
                "entity_types" => "entity_type",
                "fluids" => "fluid",
                "game_events" => "game_event",
                other => other,
            };
            (Kind::Tag, id, Some(category))
        }
        _ => return None,
    };
    Some((kind, namespace, id, registry))
}

fn walk(
    root: &Path,
    relative: &str,
    remaining: &mut usize,
    output: &mut Vec<String>,
    limited: &mut bool,
) -> io::Result<()> {
    if *remaining == 0 || relative.matches('/').count() >= MAX_DEPTH {
        *limited = true;
        return Ok(());
    }
    let path = root.join(relative);
    let meta = path.symlink_metadata()?;
    if !regular(&meta) {
        return Ok(());
    }
    if meta.is_file() {
        if relative.ends_with(".json") {
            output.push(relative.into());
        }
    } else if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            if *remaining == 0 {
                *limited = true;
                break;
            }
            *remaining -= 1;
            let name = entry?.file_name();
            if let Some(name) = name.to_str().filter(|name| valid_component(name)) {
                match walk(
                    root,
                    &format!("{relative}/{name}"),
                    remaining,
                    output,
                    limited,
                ) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    result => result?,
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn client_jar(
    prism_instance: Option<&Path>,
    minecraft: Option<&str>,
) -> Option<std::path::PathBuf> {
    prism_instance
        .and_then(Path::parent)
        .filter(|instances| {
            instances
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("instances"))
        })
        .and_then(Path::parent)
        .zip(minecraft.filter(|version| valid_component(version)))
        .map(|(root, version)| {
            root.join("libraries/com/mojang/minecraft")
                .join(version)
                .join(format!("minecraft-{version}-client.jar"))
        })
}

pub fn build(
    game: &Path,
    prism_instance: Option<&Path>,
    minecraft: Option<&str>,
    mods: &[String],
) -> Registry {
    let mut builder = Builder::default();
    let client = client_jar(prism_instance, minecraft);
    let mut has_client = false;
    if let Some(client) = client
        && let Ok(file) = File::open(&client)
    {
        match ZipArchive::new(file) {
            Ok(archive) => {
                has_client = true;
                builder.archive(
                    archive,
                    Arc::from(
                        client
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .as_ref(),
                    ),
                );
            }
            Err(_) => builder
                .report
                .unreadable
                .push(client.to_string_lossy().into_owned()),
        }
    }
    builder.report.missing_client = !has_client;
    for path in mods {
        if builder.ids.len() >= MAX_IDS {
            builder.report.limited = true;
            break;
        }
        match open_mod(game, path) {
            Ok(archive) => builder.archive(archive, Arc::from(path.as_str())),
            Err(_) => builder.report.unreadable.push(path.clone()),
        }
    }
    builder.local_data(game);
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn write_archive(path: &Path, names: &[&str]) -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let mut archive = zip::ZipWriter::new(File::create(path)?);
        for &name in names {
            archive.start_file(name, SimpleFileOptions::default())?;
            archive.write_all(b"{}")?;
        }
        archive.finish()?;
        Ok(())
    }

    #[test]
    fn indexes_prism_client_mods_and_kubejs_without_extracting() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let prism = temp.path();
        let instance = prism.join("instances/demo");
        let game = instance.join("minecraft");
        write_archive(
            &prism.join("libraries/com/mojang/minecraft/1.21.1/minecraft-1.21.1-client.jar"),
            &[
                "assets/minecraft/models/item/apple.json",
                "assets/minecraft/blockstates/stone.json",
                "data/minecraft/tags/items/logs.json",
                "data/minecraft/tags/block/logs.json",
                "data/minecraft/recipe/oak_planks.json",
            ],
        )?;
        write_archive(
            &game.join("mods/sample.jar"),
            &[
                "assets/example/items/hammer.json",
                "assets/example/models/item/hammer_variant.json",
                "assets/example/items/../fake.json",
                "data/example/recipes/smelt.json",
            ],
        )?;
        write_archive(
            &game.join("mods/disabled.jar.disabled"),
            &["assets/off/items/off.json"],
        )?;
        fs::write(game.join("mods/broken.jar"), b"broken")?;
        let folder = game.join("kubejs/data/example/tags/item");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("tools.json"), "{}")?;
        let index = build(
            &game,
            Some(&instance),
            Some("1.21.1"),
            &["mods/sample.jar".into(), "mods/broken.jar".into()],
        );
        assert!(!index.missing_client);
        assert_eq!(index.unreadable, ["mods/broken.jar"]);
        let ids: Vec<_> = index
            .entries
            .iter()
            .map(|entry| (entry.kind, entry.id.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                (Kind::Item, "example:hammer"),
                (Kind::Item, "minecraft:apple"),
                (Kind::Block, "minecraft:stone"),
                (Kind::Tag, "#example:tools"),
                (Kind::Tag, "#minecraft:logs"),
                (Kind::Tag, "#minecraft:logs"),
                (Kind::Recipe, "example:smelt"),
                (Kind::Recipe, "minecraft:oak_planks"),
            ]
        );
        assert_ne!(index.entries[4].tag_registry, index.entries[5].tag_registry);
        assert!(!game.join("assets").exists());
        assert!(build(&game, Some(&instance), Some("../.."), &[]).missing_client);
        Ok(())
    }
}
