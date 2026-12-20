use crate::config_files::{open_mod, regular};
use crate::item_names::{self, Languages, MAX_LANGUAGE_BYTES, Names};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Cursor};
use std::path::Path;
use std::sync::Arc;
use zip::ZipArchive;

const MAX_IDS: usize = 100_000;
const MAX_ARCHIVE_ENTRIES: usize = 200_000;
const MAX_LOCAL_ENTRIES: usize = 25_000;
const MAX_DEPTH: usize = 24;
pub(crate) const MAX_EMBEDDED_ASSET_JAR: u64 = 32 * 1024 * 1024;
const MAX_EMBEDDED_ASSET_BYTES: u64 = 128 * 1024 * 1024;
const MAX_EMBEDDED_ASSET_JARS: usize = 48;

pub(crate) fn asset_archive_path(source: &str) -> &str {
    source.split_once("!/").map_or(source, |(outer, _)| outer)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Item,
    Block,
    Tag,
    Recipe,
    LootTable,
}

pub struct Entry {
    pub kind: Kind,
    pub id: String,
    pub tag_registry: Option<String>,
    pub source: Arc<str>,
    pub names: Names,
}

impl Entry {
    pub fn display_name(&self, russian: bool) -> &str {
        self.names.display(russian).unwrap_or(&self.id)
    }

    pub fn search_score(&self, needle: &str) -> Option<u8> {
        if needle.is_empty() {
            return Some(0);
        }
        item_names::score(&self.id, needle)
            .into_iter()
            .chain(self.names.score(needle))
            .chain(
                self.id
                    .split_once(':')
                    .and_then(|(_, part)| item_names::score(part, needle)),
            )
            .min()
    }
}

#[derive(Default)]
pub struct Registry {
    pub(crate) ritual_names: BTreeMap<String, Names>,
    pub(crate) pentacles: std::sync::RwLock<BTreeMap<String, serde_json::Value>>,
    pub(crate) enchantment_names: BTreeMap<String, Names>,
    pub(crate) entity_names: BTreeMap<String, Names>,
    pub entries: Vec<Entry>,
    pub(crate) materials: [Vec<Entry>; 2],
    pub(crate) recipe_search: std::sync::Mutex<Option<crate::item_picker::RecipeSearch>>,
    pub(crate) picker_order: [Vec<usize>; 3],
    pub asset_sources: Arc<BTreeMap<String, Vec<Arc<str>>>>,
    pub missing_client: bool,
    pub limited: bool,
    pub unreadable: Vec<String>,
}

#[derive(Default)]
struct Builder {
    ids: BTreeMap<(Kind, String, Option<String>), Arc<str>>,
    report: Registry,
    languages: Languages,
    embedded_bytes: u64,
    embedded_jars: usize,
}

const PENTACLE_DIR: &str = "data/occultism/modonomicon/multiblocks/";

fn multiblock_id(path: &str) -> Option<String> {
    if path.len() > 256 {
        return None;
    }
    let (namespace, tail) = path.strip_prefix("data/")?.split_once('/')?;
    let name = tail
        .strip_prefix("modonomicon/multiblocks/")?
        .strip_suffix(".json")?;
    (valid_component(namespace) && valid_path(name)).then(|| format!("{namespace}:{name}"))
}

fn pentacle(bytes: &[u8]) -> Option<serde_json::Value> {
    let data = serde_json::from_slice(bytes).ok()?;
    pentacle_grid(&data)?;
    Some(data)
}

pub(crate) fn pentacle_grid(data: &serde_json::Value) -> Option<Vec<Vec<Option<String>>>> {
    let layer = data["pattern"][0].as_array()?;
    if data["type"] != "modonomicon:dense" || !(1..=31).contains(&layer.len()) {
        return None;
    }
    let mut grid = Vec::new();
    for row in layer {
        let text = row.as_str()?;
        if text.chars().count() != layer.len() {
            return None;
        }
        grid.push(
            text.chars()
                .map(|ch| {
                    let cell = &data["mapping"][ch.to_string()];
                    let id = cell["display"]
                        .as_str()
                        .or_else(|| cell["block"].as_str())
                        .or_else(|| cell["tag"].as_str())?;
                    (id.len() <= 160 && crate::recipes::valid_id(id.trim_start_matches('#')))
                        .then(|| id.to_owned())
                })
                .collect(),
        );
    }
    Some(grid)
}

pub(crate) fn pentacle_path(name: &str) -> Option<String> {
    (name.len() <= 48
        && !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')))
    .then(|| format!("kubejs/{PENTACLE_DIR}modklin_{name}.json"))
}

impl Registry {
    pub(crate) fn save_pentacle(
        &self,
        game: &Path,
        name: &str,
        data: &serde_json::Value,
    ) -> io::Result<String> {
        use std::io::Write;
        let relative = pentacle_path(name).ok_or(io::ErrorKind::InvalidInput)?;
        let bytes = serde_json::to_vec_pretty(data)?;
        if bytes.len() > 32768
            || pentacle_grid(data).is_none()
            || !game.is_absolute()
            || !regular(&game.symlink_metadata()?)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let id = format!("occultism:modklin_{name}");
        let mut entries = self.pentacles.write().unwrap();
        if entries.contains_key(&id) || entries.len() >= 128 {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let mut parent = game.to_owned();
        for part in relative.rsplit_once('/').unwrap().0.split('/') {
            parent.push(part);
            match fs::create_dir(&parent) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
            let meta = parent.symlink_metadata()?;
            if !regular(&meta) || !meta.is_dir() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
        }
        let path = game.join(relative);
        let mut file = File::create_new(&path)?;
        if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        entries.insert(id.clone(), data.clone());
        Ok(id)
    }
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
            .and_modify(|previous| {
                if kind == Kind::Recipe
                    && (source.starts_with("datapacks/") || source.starts_with("kubejs/"))
                {
                    *previous = source.clone()
                }
            })
            .or_insert_with(|| Arc::clone(source));
    }

    fn archive(&mut self, mut archive: ZipArchive<File>, source: Arc<str>) {
        if archive.len() > MAX_ARCHIVE_ENTRIES {
            self.report.limited = true;
            return;
        }
        let modern: HashSet<_> = archive.file_names().filter_map(modern_namespace).collect();
        let mut namespaces = HashSet::new();
        for resource in archive.file_names() {
            // The ID budget must not hide later archives' asset namespaces,
            // translations or multiblock definitions.
            if self.ids.len() < MAX_IDS {
                self.add(resource, &source, &modern);
            } else {
                self.report.limited = true;
            }
            if let Some((namespace, _)) = resource
                .strip_prefix("assets/")
                .and_then(|path| path.split_once('/'))
                && valid_component(namespace)
                && !namespaces.contains(namespace)
            {
                namespaces.insert(namespace.to_owned());
            }
        }
        // A data-only pack can define layouts for any namespace.
        let remaining = 64usize.saturating_sub(self.report.pentacles.get_mut().unwrap().len());
        let paths: Vec<_> = archive
            .file_names()
            .filter_map(|path| Some((multiblock_id(path)?, path.to_owned())))
            .take(remaining)
            .collect();
        for (id, path) in paths {
            if let Ok(Some(bytes)) = crate::jar::read_entry(&mut archive, &path, 32768)
                && let Some(pattern) = pentacle(&bytes)
            {
                self.report.pentacles.get_mut().unwrap().insert(id, pattern);
            }
        }
        let assets = Arc::make_mut(&mut self.report.asset_sources);
        for namespace in namespaces {
            for language in ["en_us", "ru_ru"] {
                if let Ok(file) =
                    archive.by_name(&format!("assets/{namespace}/lang/{language}.json"))
                    && file.is_file()
                    && file.size() <= MAX_LANGUAGE_BYTES
                {
                    self.languages.merge(language, file);
                }
            }
            assets.entry(namespace).or_default().push(source.clone());
        }
        if source.starts_with("mods/") {
            self.embedded_assets(&mut archive, &source);
        }
    }

    fn embedded_assets(&mut self, archive: &mut ZipArchive<File>, source: &str) {
        let paths = if archive
            .index_for_name("META-INF/jarjar/metadata.json")
            .is_some()
        {
            crate::neoforge::read_archive(archive).map(|(_, paths)| paths)
        } else if archive.index_for_name(crate::fabric::METADATA).is_some() {
            crate::fabric::read_archive(archive).map(|(_, paths)| paths)
        } else {
            return;
        };
        for path in paths.unwrap_or_default() {
            let remaining = MAX_EMBEDDED_ASSET_BYTES.saturating_sub(self.embedded_bytes);
            if remaining == 0 || self.embedded_jars >= MAX_EMBEDDED_ASSET_JARS {
                self.report.limited = true;
                break;
            }
            self.embedded_jars += 1;
            let limit = remaining.min(MAX_EMBEDDED_ASSET_JAR);
            if archive
                .by_name(&path)
                .is_ok_and(|entry| entry.size() > limit)
            {
                self.report.limited = true;
                continue;
            }
            let Ok(Some(bytes)) = crate::jar::read_entry(archive, &path, limit) else {
                continue;
            };
            self.embedded_bytes += bytes.len() as u64;
            let Ok(nested) = ZipArchive::new(Cursor::new(bytes)) else {
                continue;
            };
            if nested.len() > MAX_ARCHIVE_ENTRIES {
                self.report.limited = true;
                continue;
            }
            let namespaces: HashSet<_> = nested
                .file_names()
                .filter_map(|resource| {
                    let (namespace, _) = resource.strip_prefix("assets/")?.split_once('/')?;
                    valid_component(namespace).then_some(namespace)
                })
                .collect();
            let provider: Arc<str> = format!("{source}!/{path}").into();
            let assets = Arc::make_mut(&mut self.report.asset_sources);
            for namespace in namespaces {
                assets
                    .entry(namespace.into())
                    .or_default()
                    .push(provider.clone());
            }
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
            if let Some(id) = multiblock_id(resource)
                && self.report.pentacles.get_mut().unwrap().len() < 128
                && let Ok(file) = File::open(kubejs.join(resource))
            {
                use std::io::Read;
                let mut bytes = Vec::new();
                if file.take(32769).read_to_end(&mut bytes).is_ok()
                    && bytes.len() <= 32768
                    && let Some(data) = pentacle(&bytes)
                {
                    self.report.pentacles.get_mut().unwrap().insert(id, data);
                }
            }
            for language in ["en_us", "ru_ru"] {
                if resource.starts_with("assets/")
                    && resource.ends_with(&format!("/lang/{language}.json"))
                    && let Ok(file) = File::open(kubejs.join(resource))
                {
                    self.languages.merge(language, file);
                }
            }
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

    fn finish(mut self, bridge: Option<&crate::bridge_v1::Snapshot>) -> Registry {
        let mut localized = BTreeMap::new();
        if let Some(snapshot) = bridge {
            localized = snapshot.names();
            self.report.materials =
                [("fluids", "fluid"), ("chemicals", "chemical")].map(|(key, kind)| {
                    let catalog = snapshot.substances(key, kind);
                    let mut entries: Vec<_> = catalog
                        .entries
                        .into_iter()
                        .take(MAX_IDS)
                        .map(|(id, value)| {
                            let mut names = Names::default();
                            names.insert_bridge("en_us", &value.en);
                            names.insert_bridge("ru_ru", &value.ru);
                            Entry {
                                id,
                                kind: Kind::Item,
                                names,
                                source: "Bridge".into(),
                                tag_registry: None,
                            }
                        })
                        .collect();
                    entries.sort_by_key(|e| !e.id.starts_with("minecraft:"));
                    entries
                });
            let source: Arc<str> = "Bridge".into();
            for id in snapshot.items() {
                if self.ids.len() >= MAX_IDS {
                    self.report.limited = true;
                    break;
                }
                let base = crate::bridge_v1::base_item(&id);
                let origin = self
                    .ids
                    .get(&(Kind::Item, base.into(), None))
                    .cloned()
                    .unwrap_or_else(|| source.clone());
                self.ids.insert((Kind::Item, id, None), origin);
            }
            for id in snapshot.tags("item").into_keys() {
                if self.ids.len() >= MAX_IDS {
                    self.report.limited = true;
                    break;
                }
                self.ids
                    .entry((
                        Kind::Tag,
                        format!("#{}", id.trim_start_matches('#')),
                        Some("item".into()),
                    ))
                    .or_insert_with(|| source.clone());
            }
        }
        self.report.entries = self
            .ids
            .into_iter()
            .filter_map(|((kind, id, tag_registry), source)| {
                let names = (kind == Kind::Item)
                    .then(|| localized.remove(&id))
                    .flatten()
                    .unwrap_or_else(|| self.languages.names(kind, &id, tag_registry.as_deref()));
                if kind == Kind::Item
                    && id.starts_with("minecraft:")
                    && names.display(false).is_none()
                    && self.languages.knows_vanilla()
                    && source.starts_with("minecraft-")
                {
                    return None;
                }
                Some(Entry {
                    kind,
                    id,
                    tag_registry,
                    source,
                    names,
                })
            })
            .collect();
        let entries = &self.report.entries;
        let mut emi: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                (matches!(entry.kind, Kind::Item | Kind::Block)
                    || entry.kind == Kind::Tag && entry.tag_registry.as_deref() == Some("item"))
                .then_some(index)
            })
            .collect();
        let ranks = bridge.map(|b| b.item_order()).unwrap_or_default();
        emi.sort_by_cached_key(|&index| {
            let id = &entries[index].id;
            let rank = ranks.get(id);
            (
                rank.is_none(),
                rank.copied(),
                !id.starts_with("minecraft:"),
                crate::item_sort::emi_sort_key(id),
            )
        });
        let alphabetical = |russian| {
            let mut order = emi.clone();
            order.sort_by_cached_key(|&index| {
                item_names::normalize(entries[index].display_name(russian))
            });
            order
        };
        let english = alphabetical(false);
        let russian = alphabetical(true);
        self.report.picker_order = [emi, english, russian];
        self.report.enchantment_names = self.languages.prefixed_names("enchantment.");
        for prefix in [
            "multiblock.",
            "job.occultism.",
            "occultism.jei.",
            "ritual.occultism.sacrifice.",
        ] {
            self.report.ritual_names.extend(
                self.languages
                    .prefixed_names(prefix)
                    .into_iter()
                    .map(|(key, n)| (format!("{prefix}{key}"), n)),
            );
        }
        self.report.entity_names = self.languages.into_entity_names();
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
        ("assets", "recipes") | ("data", "recipe" | "recipes") => (Kind::Recipe, path, None),
        ("data", "loot_table" | "loot_tables") => (Kind::LootTable, path, None),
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
        if relative.ends_with(".json") || relative.ends_with(".zip") {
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
            if let Some(name) = name.to_str().filter(|name| {
                valid_component(name)
                    || (relative == "datapacks" && !name.contains(['/', '\\', ':']))
            }) {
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
    prism_root(prism_instance)
        .zip(minecraft.filter(|version| valid_component(version)))
        .map(|(root, version)| {
            root.join("libraries/com/mojang/minecraft")
                .join(version)
                .join(format!("minecraft-{version}-client.jar"))
        })
}

fn prism_root(prism_instance: Option<&Path>) -> Option<&Path> {
    prism_instance
        .and_then(Path::parent)
        .filter(|instances| {
            instances
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("instances"))
        })
        .and_then(Path::parent)
}

pub fn open_pack(game: &Path, path: &str) -> io::Result<ZipArchive<File>> {
    let name = path
        .strip_prefix("datapacks/")
        .ok_or(io::ErrorKind::InvalidInput)?;
    if !name.ends_with(".zip")
        || name.contains(['/', '\\', ':'])
        || !regular(&game.join("datapacks").symlink_metadata()?)
        || !regular(&game.join(path).symlink_metadata()?)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(ZipArchive::new(File::open(game.join(path))?)?)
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
    if let Some((prism, version)) =
        prism_root(prism_instance).zip(minecraft.filter(|version| valid_component(version)))
    {
        builder.languages.prism_russian(prism, version);
    }
    for path in mods {
        match open_mod(game, path) {
            Ok(archive) => builder.archive(archive, Arc::from(path.as_str())),
            Err(_) => builder.report.unreadable.push(path.clone()),
        }
    }

    let mut packs = vec![];
    let mut remaining = MAX_LOCAL_ENTRIES;
    if let Err(e) = walk(
        game,
        "datapacks",
        &mut remaining,
        &mut packs,
        &mut builder.report.limited,
    ) && e.kind() != io::ErrorKind::NotFound
    {
        builder.report.unreadable.push("datapacks".into())
    }
    packs.sort();
    let empty = HashSet::new();
    for path in packs {
        if path.ends_with(".zip") && path.matches('/').count() == 1 {
            let Ok(zip) = open_pack(game, &path) else {
                builder.report.unreadable.push(path);
                continue;
            };
            if zip.len() > MAX_ARCHIVE_ENTRIES {
                builder.report.limited = true;
                continue;
            }
            let source = Arc::from(path);
            for name in zip.file_names() {
                if matches!(parse_resource(name, &empty), Some((Kind::Recipe, ..))) {
                    builder.add(name, &source, &empty)
                }
            }
        } else if let Some((_, tail)) = path.split_once('/')
            && let Some((_, resource)) = tail.split_once('/')
            && matches!(parse_resource(resource, &empty), Some((Kind::Recipe, ..)))
        {
            builder.add(resource, &Arc::from(path.clone()), &empty);
        }
    }
    builder.local_data(game);
    let root = game.join(".modklin/dump");
    let bridge = if root.join("manifest.json").is_file() {
        crate::bridge_v1::load_catalog_metadata(&root)
            .map_err(|e| builder.report.unreadable.push(e))
            .ok()
    } else {
        None
    };
    builder.finish(bridge.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn russian_search_uses_prism_assets_and_mod_translations() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let prism = temp.path();
        let instance = prism.join("instances/test");
        let game = instance.join("minecraft");
        let mods = game.join("mods");
        fs::create_dir_all(&mods)?;
        let client =
            prism.join("libraries/com/mojang/minecraft/1.21.1/minecraft-1.21.1-client.jar");
        fs::create_dir_all(client.parent().unwrap())?;
        let options = SimpleFileOptions::default();
        let mut archive = zip::ZipWriter::new(File::create(client)?);
        for path in [
            "assets/minecraft/models/item/bow.json",
            "assets/minecraft/models/item/bow_pulling_0.json",
        ] {
            archive.start_file(path, options)?;
            archive.write_all(b"{}")?;
        }
        archive.start_file("assets/minecraft/lang/en_us.json", options)?;
        archive.write_all(br#"{"item.minecraft.bow":"Bow"}"#)?;
        archive.finish()?;

        let mut archive = zip::ZipWriter::new(File::create(mods.join("food.jar"))?);
        archive.start_file("assets/food/models/item/onion.json", options)?;
        archive.write_all(b"{}")?;
        archive.start_file("assets/food/lang/ru_ru.json", options)?;
        archive.write_all(
            r#"{"item.food.onion":"Лук","item.food.onion_soup":"Луковый суп"}"#.as_bytes(),
        )?;
        archive.finish()?;
        let metadata = prism.join("meta/net.minecraft");
        fs::create_dir_all(&metadata)?;
        fs::write(
            metadata.join("1.21.1.json"),
            br#"{"assetIndex":{"id":"17"}}"#,
        )?;
        let indexes = prism.join("assets/indexes");
        fs::create_dir_all(&indexes)?;
        let hash = "1234567890123456789012345678901234567890";
        fs::write(
            indexes.join("17.json"),
            format!(r#"{{"objects":{{"minecraft/lang/ru_ru.json":{{"hash":"{hash}"}}}}}}"#),
        )?;
        let assets = prism.join("assets/objects/12");
        fs::create_dir_all(&assets)?;
        fs::write(assets.join(hash), r#"{"item.minecraft.bow":"Лук"}"#)?;

        let report = build(
            &game,
            Some(&instance),
            Some("1.21.1"),
            &["mods/food.jar".into()],
        );
        let search = item_names::normalize("ЛУК");
        let matches: Vec<_> = report
            .entries
            .iter()
            .filter(|entry| entry.search_score(&search) == Some(0))
            .collect();
        assert_eq!(
            matches
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["food:onion", "minecraft:bow"]
        );
        assert_eq!(matches[1].display_name(true), "Лук");
        assert_eq!(matches[1].display_name(false), "Bow");
        assert_eq!(matches[1].search_score("bow"), Some(0));
        assert!(
            !report
                .entries
                .iter()
                .any(|entry| entry.id.ends_with("bow_pulling_0"))
        );
        Ok(())
    }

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

#[test]
fn jei_order_with_legacy_tail() {
    let snapshot=crate::bridge_v1::Snapshot{manifest:serde_json::Value::Null,sections:[("registries",serde_json::json!([
        {"kind":"item","id":"a:later"},{"kind":"item","id":"minecraft:stone"},{"kind":"item","id":"a:second","sort_order":4},{"kind":"item","id":"z:first","sort_order":0}
    ]))].into()};
    let reg = Builder::default().finish(Some(&snapshot));
    assert_eq!(
        reg.picker_order[0]
            .iter()
            .map(|&i| reg.entries[i].id.as_str())
            .collect::<Vec<_>>(),
        ["z:first", "a:second", "minecraft:stone", "a:later"]
    );
}

#[test]
fn data_only_multiblocks_keep_namespace_and_path() -> std::io::Result<()> {
    use std::io::Write;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    std::fs::create_dir(root.join("mods"))?;
    let mut zip = zip::ZipWriter::new(File::create(root.join("mods/example.jar"))?);
    let path = "data/example/modonomicon/multiblocks/ritual/alpha.json";
    zip.start_file(path, zip::write::SimpleFileOptions::default())?;
    zip.write_all(br#"{"type":"modonomicon:dense","pattern":[["A"]],"mapping":{"A":{"display":"demo:chalk"}}}"#)?;
    zip.finish()?;
    let r = build(root, None, None, &["mods/example.jar".into()]);
    assert!(
        r.pentacles
            .read()
            .unwrap()
            .contains_key("example:ritual/alpha")
    );
    assert!(multiblock_id("data/demo/modonomicon/multiblocks/../bad.json").is_none());
    Ok(())
}
