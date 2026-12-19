use crate::mc_version_profile::VersionProfile;
use crate::{
    config_files::{open_mod, regular},
    mc_icon_cache::IconCache,
    mc_model_renderer::{self, SIZE},
    recipes::valid_id,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use zip::ZipArchive;

const MAX_CATALOG_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CATALOG_FILES: usize = 30_000;

#[derive(Clone)]
pub struct RecipeRef {
    pub id: String,
    pub source: Arc<str>,
}

pub struct Machine {
    pub kind: String,
    pub example: RecipeRef,
    pub count: usize,
}

#[derive(Default)]
pub struct Machines {
    pub categories: BTreeMap<String, crate::recipe_dump::Category>,
    pub tags: crate::recipe_dump::Tags,
    pub entries: Vec<Machine>,
    pub limited: bool,
}

const MAX_JSON: u64 = 128 * 1024;
const MAX_PNG: u64 = 1024 * 1024;
const MAX_LOGO_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone)]
pub struct Source {
    pub game: PathBuf,
    pub client: Option<PathBuf>,
    pub asset_sources: Arc<BTreeMap<String, Vec<Arc<str>>>>,
}

#[derive(Clone)]
pub struct Icon {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

enum Files<'a> {
    Jar(ZipArchive<File>),
    Nested(ZipArchive<Cursor<Vec<u8>>>),
    Local(&'a Path),
}

impl Files<'_> {
    fn data_json_bytes(
        &mut self,
        source: &str,
        id: &str,
        modern_dir: &str,
        legacy_dir: &str,
        limit: u64,
    ) -> io::Result<Vec<u8>> {
        if !valid_id(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (namespace, name) = id.split_once(':').unwrap();
        if let Some(path) = source.strip_prefix("kubejs/") {
            return self.bytes(path, limit);
        }
        let modern = format!("data/{namespace}/{modern_dir}/{name}.json");
        let legacy = format!("data/{namespace}/{legacy_dir}/{name}.json");
        self.bytes(&modern, limit)
            .or_else(|_| self.bytes(&legacy, limit))
    }

    fn recipe_bytes(
        &mut self,
        profile: VersionProfile,
        source: &str,
        id: &str,
        limit: u64,
    ) -> io::Result<Vec<u8>> {
        if !valid_id(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if source.starts_with("datapacks/") && source.ends_with(".json") {
            return self.bytes(source, limit);
        }
        if let Some(path) = source.strip_prefix("kubejs/") {
            return self.bytes(path, limit);
        }
        let (ns, name) = id.split_once(':').unwrap();
        for (root, dir) in profile.paths() {
            let path = format!("{root}/{ns}/{dir}/{name}.json");
            if let Self::Jar(zip) = self
                && zip.index_for_name(&path).is_some()
            {
                return self.bytes(&path, limit);
            }
        }
        Err(io::ErrorKind::NotFound.into())
    }
    fn bytes(&mut self, entry: &str, limit: u64) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        match self {
            Self::Jar(archive) => {
                let file = archive.by_name(entry)?;
                if !file.is_file() || file.size() > limit {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                file.take(limit + 1).read_to_end(&mut bytes)?;
            }
            Self::Nested(archive) => {
                return crate::jar::read_entry(archive, entry, limit)?
                    .ok_or_else(|| io::ErrorKind::NotFound.into());
            }
            Self::Local(root) => {
                let mut path = root.to_path_buf();
                for part in (!entry.starts_with("datapacks/"))
                    .then_some("kubejs")
                    .into_iter()
                    .chain(entry.split('/'))
                {
                    if part.is_empty() || matches!(part, "." | "..") || part.contains(['\\', ':']) {
                        return Err(io::ErrorKind::InvalidInput.into());
                    }
                    path.push(part);
                    let metadata = path.symlink_metadata()?;
                    if !regular(&metadata) {
                        return Err(io::ErrorKind::InvalidInput.into());
                    }
                }
                let file = File::open(path)?;
                let metadata = file.metadata()?;
                if !metadata.is_file() || metadata.len() > limit {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                file.take(limit + 1).read_to_end(&mut bytes)?;
            }
        }
        if bytes.len() as u64 > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
}

struct Assets<'a> {
    source: &'a Source,
    opened: HashMap<String, Option<Files<'a>>>,
}

impl Assets<'_> {
    fn bytes(
        &mut self,
        preferred: &str,
        namespace: &str,
        path: &str,
        limit: u64,
    ) -> Option<Vec<u8>> {
        let sources = self
            .source
            .asset_sources
            .get(namespace)
            .into_iter()
            .flatten()
            .map(AsRef::as_ref);
        let vanilla = self
            .source
            .client
            .as_ref()
            .filter(|_| namespace == "minecraft")
            .and_then(|path| path.file_name()?.to_str());
        for source in std::iter::once(preferred)
            .chain(sources.filter(|source| *source != preferred))
            .take(12)
            .chain(vanilla.filter(|source| *source != preferred))
        {
            if self.opened.len() >= 64 && !self.opened.contains_key(source) {
                self.opened.clear();
            }
            if source.contains("!/")
                && !self.opened.contains_key(source)
                && self
                    .opened
                    .keys()
                    .filter(|source| source.contains("!/"))
                    .count()
                    >= 2
            {
                self.opened.retain(|source, _| !source.contains("!/"));
            }
            let files = self
                .opened
                .entry(source.into())
                .or_insert_with(|| self.source.open(source).ok());
            if let Some(files) = files
                && let Ok(bytes) = files.bytes(path, limit)
            {
                return Some(bytes);
            }
        }
        None
    }

    fn json(&mut self, preferred: &str, namespace: &str, path: &str) -> Option<Value> {
        let bytes = self.bytes(preferred, namespace, path, MAX_JSON)?;
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
    }
}

impl Source {
    fn open(&self, source: &str) -> io::Result<Files<'_>> {
        if source.starts_with("mods/") {
            let outer = crate::registry::asset_archive_path(source);
            let mut archive = open_mod(&self.game, outer)?;
            if let Some((_, entry)) = source.split_once("!/") {
                let bytes = crate::jar::read_entry(
                    &mut archive,
                    entry,
                    crate::registry::MAX_EMBEDDED_ASSET_JAR,
                )?
                .ok_or(io::ErrorKind::NotFound)?;
                Ok(Files::Nested(ZipArchive::new(Cursor::new(bytes))?))
            } else {
                Ok(Files::Jar(archive))
            }
        } else if source.starts_with("datapacks/") && source.ends_with(".zip") {
            Ok(Files::Jar(crate::registry::open_pack(&self.game, source)?))
        } else if source.starts_with("kubejs/") || source.starts_with("datapacks/") {
            Ok(Files::Local(&self.game))
        } else if let Some(client) = &self.client
            && client.file_name().is_some_and(|name| name == source)
        {
            Ok(Files::Jar(ZipArchive::new(File::open(client)?)?))
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    pub fn gui_atlas(&self, namespace: &str, path: &str, unit: u32) -> Option<Icon> {
        let mut files = Assets {
            source: self,
            opened: HashMap::new(),
        };
        let bytes = files.bytes("", namespace, path, MAX_PNG)?;
        let mut reader =
            image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(1024);
        limits.max_image_height = Some(1024);
        limits.max_alloc = Some(8 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().ok()?.into_rgba8();
        let (w, h) = image.dimensions();
        (w == h && unit > 0 && w.is_multiple_of(unit)).then(|| Icon {
            width: w as usize,
            height: h as usize,
            rgba: image.into_raw(),
        })
    }

    pub fn icons(&self, requests: Vec<(String, String)>) -> Vec<(String, Option<Icon>)> {
        let mut results = Vec::new();
        self.stream_icons(requests, |result| {
            results.push(result);
            true
        });
        results
    }

    pub fn stream_icons(
        &self,
        requests: Vec<(String, String)>,
        mut publish: impl FnMut((String, Option<Icon>)) -> bool,
    ) {
        let mut assets = Assets {
            source: self,
            opened: HashMap::new(),
        };
        let mut tacz_icons: Option<Arc<HashMap<String, Icon>>> = None;
        let cache = IconCache::for_source(self);
        for (id, source) in requests {
            let preferred = if source.starts_with("kubejs/") {
                "kubejs/"
            } else {
                &source
            };
            if let Some(sprite) = id.strip_prefix("sprite/") {
                let image = sprite.split_once(':').and_then(|(ns, path)| {
                    if !valid_id(sprite) || path.contains("..") {
                        return None;
                    }
                    let path = path
                        .trim_start_matches("textures/")
                        .trim_end_matches(".png");
                    decode_icon(
                        assets.bytes(
                            preferred,
                            ns,
                            &format!("assets/{ns}/textures/{path}.png"),
                            MAX_PNG,
                        )?,
                        true,
                    )
                });
                if !publish((id, image)) {
                    break;
                }
                continue;
            }
            let cached = cache.as_ref().and_then(|cache| cache.get(&id, preferred));
            let picture = cached
                .or_else(|| {
                    let base = match id.as_str() {
                        "minecraft:leaves:0" | "minecraft:leaves:*" => "minecraft:oak_leaves",
                        "minecraft:leaves:1" => "minecraft:spruce_leaves",
                        "minecraft:leaves:2" => "minecraft:birch_leaves",
                        "minecraft:leaves:3" => "minecraft:jungle_leaves",
                        _ => crate::bridge_v1::base_item(&id),
                    };
                    let image = mc_model_renderer::render(base, &mut |namespace, path, limit| {
                        assets.bytes(preferred, namespace, path, limit)
                    })
                    .or_else(|| {
                        let fallback = icon(&mut assets, preferred, base)
                            .or_else(|| {
                                let plain = crate::bridge_v1::base_item(&id);
                                if plain == base {
                                    return None;
                                }
                                icon(&mut assets, preferred, plain)
                            })
                            .or_else(|| {
                                let map = tacz_icons
                                    .get_or_insert_with(|| load_tacz_slot_icons(&self.game));
                                map.get(base)
                                    .cloned()
                                    .or_else(|| map.get(crate::bridge_v1::base_item(&id)).cloned())
                            })?;
                        let image = image::RgbaImage::from_raw(
                            fallback.width as u32,
                            fallback.height as u32,
                            fallback.rgba,
                        )?;
                        let ratio = SIZE as f32 / image.width().max(image.height()) as f32;
                        let width = (image.width() as f32 * ratio).round().max(1.) as u32;
                        let height = (image.height() as f32 * ratio).round().max(1.) as u32;
                        let resized = image::imageops::resize(
                            &image,
                            width,
                            height,
                            image::imageops::FilterType::Nearest,
                        );
                        let mut canvas = image::RgbaImage::new(SIZE, SIZE);
                        image::imageops::overlay(
                            &mut canvas,
                            &resized,
                            i64::from((SIZE - width) / 2),
                            i64::from((SIZE - height) / 2),
                        );
                        Some(canvas)
                    })?;
                    if let Some(cache) = &cache {
                        cache.put(&id, preferred, &image);
                    }
                    Some(image)
                })
                .map(|image| Icon {
                    width: SIZE as usize,
                    height: SIZE as usize,
                    rgba: image.into_raw(),
                });
            if !publish((id, picture)) {
                break;
            }
        }
    }

    #[cfg(test)]
    pub fn recipe(&self, source: &str, id: &str) -> io::Result<String> {
        self.profile_recipe(VersionProfile::default(), source, id)
    }
    pub fn profile_recipe(
        &self,
        profile: VersionProfile,
        source: &str,
        id: &str,
    ) -> io::Result<String> {
        let mut files = self.open(source)?;
        let bytes = files.recipe_bytes(profile, source, id, MAX_JSON)?;
        let value: Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
        serde_json::to_string_pretty(&value).map_err(io::Error::other)
    }

    pub fn loot_table(&self, source: &str, id: &str) -> io::Result<String> {
        let mut files = self.open(source)?;
        let bytes = files.data_json_bytes(source, id, "loot_table", "loot_tables", MAX_JSON)?;
        let value: Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
        serde_json::to_string_pretty(&value).map_err(io::Error::other)
    }

    #[cfg(test)]
    pub fn machines(&self, recipes: Vec<RecipeRef>) -> Machines {
        self.catalog(VersionProfile::default(), recipes, true)
    }
    pub fn item_tags(&self, refs: Vec<RecipeRef>) -> crate::recipe_dump::Tags {
        let mut tags = crate::recipe_dump::Tags::new();
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for r in refs.into_iter().take(MAX_CATALOG_FILES) {
            groups.entry(r.source).or_default().push(r.id);
        }
        let mut remaining = MAX_CATALOG_BYTES;
        for (source, ids) in groups {
            let Ok(mut files) = self.open(&source) else {
                continue;
            };
            for id in ids {
                if remaining == 0 {
                    break;
                }
                let limit = MAX_JSON.min(remaining);
                let bytes = if source.starts_with("datapacks/") && source.ends_with(".json") {
                    files.bytes(&source, limit)
                } else {
                    files.data_json_bytes(
                        &source,
                        id.trim_start_matches('#'),
                        "tags/item",
                        "tags/items",
                        limit,
                    )
                };
                let Ok(bytes) = bytes else { continue };
                remaining -= bytes.len() as u64;
                let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
                    continue;
                };
                let Some(values) = v["values"].as_array() else {
                    continue;
                };
                tags.insert(
                    id,
                    values
                        .iter()
                        .filter_map(|x| x.as_str().or_else(|| x["id"].as_str()))
                        .map(String::from)
                        .collect(),
                );
            }
        }
        // Resolve nested tags without following cycles or expanding unbounded lists.
        let mut resolved = crate::recipe_dump::Tags::new();
        let mut budget = 500000;
        for key in tags.keys() {
            let mut seen = std::collections::HashSet::new();
            let mut stack = vec![key];
            let mut items = vec![];
            while let Some(id) = stack.pop() {
                if budget == 0 {
                    break;
                }
                budget -= 1;
                if !seen.insert(id) {
                    continue;
                }
                if let Some(children) = tags.get(id) {
                    stack.extend(children.iter().rev());
                } else if !id.starts_with('#') {
                    items.push(id.clone())
                }
            }
            resolved.insert(key.clone(), items);
            if budget == 0 {
                break;
            }
        }
        resolved
    }
    pub fn catalog(
        &self,
        profile: VersionProfile,
        recipes: Vec<RecipeRef>,
        static_view: bool,
    ) -> Machines {
        let limited = recipes.len() > MAX_CATALOG_FILES;
        let mut groups: BTreeMap<&str, Vec<&RecipeRef>> = BTreeMap::new();
        for recipe in recipes.iter().take(MAX_CATALOG_FILES) {
            let source = if recipe.source.starts_with("kubejs/") {
                "kubejs/"
            } else {
                recipe.source.as_ref()
            };
            groups.entry(source).or_default().push(recipe);
        }
        let mut remaining = MAX_CATALOG_BYTES;
        let mut result = Machines {
            limited,
            ..Default::default()
        };
        let mut types: BTreeMap<String, Machine> = BTreeMap::new();
        'sources: for (source, recipes) in groups {
            let Ok(mut files) = self.open(source) else {
                continue;
            };
            for recipe in recipes {
                if remaining < MAX_JSON {
                    result.limited = true;
                    break 'sources;
                }
                let Ok(bytes) = files.recipe_bytes(profile, &recipe.source, &recipe.id, MAX_JSON)
                else {
                    continue;
                };
                remaining -= bytes.len() as u64;
                let Ok(raw) = serde_json::from_slice::<Value>(
                    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
                ) else {
                    continue;
                };
                let ir = crate::recipe_ir::UniversalRecipe::parse(recipe.id.clone(), raw);
                if static_view {
                    crate::recipe_dump::static_recipe(&mut result.categories, &ir);
                }
                let kind = ir.recipe_type;
                if kind.starts_with("minecraft:") || !valid_id(&kind) {
                    continue;
                }
                let machine = types.entry(kind.clone()).or_insert_with(|| Machine {
                    kind,
                    example: recipe.clone(),
                    count: 0,
                });
                machine.count += 1;
            }
        }
        result.entries = types.into_values().collect();
        result
            .entries
            .sort_unstable_by(|a, b| b.count.cmp(&a.count).then_with(|| a.kind.cmp(&b.kind)));
        result
    }
}

fn model_path(value: &str, default: &str) -> Option<(String, String)> {
    let id = if value.contains(':') {
        value.to_owned()
    } else {
        format!("{default}:{value}")
    };
    if !valid_id(&id) {
        return None;
    }
    let (a, b) = id.split_once(':')?;
    Some((a.into(), b.into()))
}

fn texture_paths(
    files: &mut Assets<'_>,
    preferred: &str,
    namespace: &str,
    name: &str,
) -> Vec<(String, String)> {
    let modern = files.json(
        preferred,
        namespace,
        &format!("assets/{namespace}/items/{name}.json"),
    );
    let model = modern
        .as_ref()
        .and_then(|v| v.get("model")?.get("model")?.as_str())
        .and_then(|value| model_path(value, namespace));
    fn first_model(value: &Value) -> Option<&str> {
        match value {
            Value::Object(object) => object
                .get("model")
                .and_then(Value::as_str)
                .or_else(|| object.values().find_map(first_model)),
            Value::Array(values) => values.iter().find_map(first_model),
            _ => None,
        }
    }
    let mut model = model.or_else(|| {
        let path = format!("item/{name}");
        if files
            .json(
                preferred,
                namespace,
                &format!("assets/{namespace}/models/{path}.json"),
            )
            .is_some()
        {
            return Some((namespace.into(), path));
        }
        files
            .json(
                preferred,
                namespace,
                &format!("assets/{namespace}/blockstates/{name}.json"),
            )
            .as_ref()
            .and_then(first_model)
            .and_then(|value| model_path(value, namespace))
            .or_else(|| Some((namespace.into(), format!("block/{name}"))))
    });
    let mut textures = BTreeMap::new();
    for depth in 0..8 {
        let Some((ns, path)) = model else {
            break;
        };
        let Some(value) = files
            .json(preferred, &ns, &format!("assets/{ns}/models/{path}.json"))
            .or_else(|| {
                if depth == 0 {
                    files.json(
                        preferred,
                        namespace,
                        &format!("assets/{namespace}/models/block/{name}.json"),
                    )
                } else {
                    None
                }
            })
        else {
            break;
        };
        if let Some(object) = value.get("textures").and_then(Value::as_object) {
            for (key, value) in object {
                if let Some(value) = value.as_str() {
                    textures
                        .entry(key.to_owned())
                        .or_insert_with(|| (ns.clone(), value.to_owned()));
                }
            }
        }
        model = value
            .get("parent")
            .and_then(Value::as_str)
            .and_then(|value| model_path(value, &ns));
    }
    let mut paths = Vec::new();
    for key in ["layer0", "all", "front", "side", "top", "particle"]
        .into_iter()
        .chain(textures.keys().map(String::as_str))
    {
        let mut key = key;
        for _ in 0..8 {
            let Some((ns, value)) = textures.get(key) else {
                break;
            };
            if let Some(reference) = value.strip_prefix('#') {
                key = reference;
                continue;
            }
            if let Some(texture) = model_path(value, ns) {
                paths.push(texture);
            }
            break;
        }
    }
    paths.push((namespace.into(), format!("item/{name}")));
    paths.push((namespace.into(), format!("block/{name}")));
    paths.push((namespace.into(), format!("items/{name}")));
    paths.push((namespace.into(), format!("blocks/{name}")));
    if namespace == "minecraft" && name == "planks" {
        paths.push((namespace.into(), "blocks/planks_oak".into()));
    }
    paths
}

fn icon(files: &mut Assets<'_>, preferred: &str, id: &str) -> Option<Icon> {
    if !valid_id(id) {
        return None;
    }
    let (namespace, name) = id.split_once(':')?;
    for (ns, path) in texture_paths(files, preferred, namespace, name) {
        let Some(bytes) = files.bytes(
            preferred,
            &ns,
            &format!("assets/{ns}/textures/{path}.png"),
            MAX_PNG,
        ) else {
            continue;
        };
        if let Some(icon) = decode_icon(bytes, true) {
            return Some(icon);
        }
    }
    None
}

pub fn mod_logo(root: &Path, path: &str) -> Option<Icon> {
    let mut files = Files::Jar(open_mod(root, path).ok()?);
    for metadata in [
        "fabric.mod.json",
        "quilt.mod.json",
        "META-INF/neoforge.mods.toml",
        "META-INF/mods.toml",
    ] {
        let Ok(bytes) = files.bytes(metadata, MAX_JSON) else {
            continue;
        };
        let logo = if metadata.ends_with(".toml") {
            std::str::from_utf8(&bytes)
                .ok()
                .and_then(|raw| {
                    toml::from_str::<toml::Table>(raw.trim_start_matches('\u{feff}')).ok()
                })
                .and_then(|value| {
                    value
                        .get("logoFile")
                        .and_then(toml::Value::as_str)
                        .or_else(|| {
                            value
                                .get("mods")?
                                .as_array()?
                                .first()?
                                .get("logoFile")?
                                .as_str()
                        })
                        .map(str::to_owned)
                })
        } else {
            serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|value| {
                    let icon = value
                        .get("icon")
                        .or_else(|| value.pointer("/quilt_loader/metadata/icon"))?;
                    icon.as_str()
                        .or_else(|| {
                            icon.as_object()?
                                .iter()
                                .filter_map(|(size, path)| {
                                    Some((size.parse::<u32>().ok()?.abs_diff(32), path.as_str()?))
                                })
                                .min_by_key(|(distance, _)| *distance)
                                .map(|(_, path)| path)
                        })
                        .map(str::to_owned)
                })
        };
        if let Some(logo) = logo
            && let Ok(bytes) = files.bytes(logo.trim_start_matches('/'), MAX_LOGO_BYTES)
            && let Some(icon) = decode_icon(bytes, false)
        {
            return Some(icon);
        }
    }
    let Files::Jar(archive) = &files else {
        return None;
    };
    let jar_name = path
        .rsplit('/')
        .next()?
        .trim_end_matches(".disabled")
        .trim_end_matches(".jar");
    let mut candidates: Vec<_> = archive
        .file_names()
        .filter_map(|path| {
            let name = path.rsplit('/').next()?;
            let stem = name.strip_suffix(".png")?;
            let named_after_mod = !path.contains('/')
                && jar_name
                    .strip_prefix(stem)
                    .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('-'));
            let conventional = named_after_mod
                || matches!(stem, "icon" | "logo" | "mod_icon" | "mod_logo")
                || stem.starts_with("logo_")
                || stem.ends_with("_logo");
            if !conventional {
                return None;
            }
            let depth = path.matches('/').count();
            (depth == 0
                || path.starts_with("assets/")
                    && (depth == 2 || depth == 3 && path.contains("/textures/")))
            .then_some((depth, path.to_owned()))
        })
        .collect();
    candidates.sort_unstable();
    candidates
        .into_iter()
        .take(8)
        .find_map(|(_, path)| decode_icon(files.bytes(&path, MAX_LOGO_BYTES).ok()?, false))
}

fn decode_icon(bytes: Vec<u8>, animated: bool) -> Option<Icon> {
    let mut decoder = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    if animated {
        limits.max_image_width = Some(512);
        limits.max_image_height = Some(1024);
        limits.max_alloc = Some(8 * 1024 * 1024);
    } else {
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        limits.max_alloc = Some(48 * 1024 * 1024);
    }
    decoder.limits(limits);
    let mut image = decoder.decode().ok()?;
    let (width, height) = (image.width(), image.height());
    if animated && width > 0 && height > width && height % width == 0 {
        image = image.crop_imm(0, 0, width, width);
    }
    let image = if animated {
        image.resize(SIZE, SIZE, image::imageops::FilterType::Nearest)
    } else {
        image.thumbnail(40, 40)
    }
    .into_rgba8();
    Some(Icon {
        width: image.width() as usize,
        height: image.height() as usize,
        rgba: image.into_raw(),
    })
}

fn parse_tacz_slot_key(entry_path: &str) -> Option<String> {
    let normalized = entry_path.replace('\\', "/");
    let idx = normalized.rfind("assets/")?;
    if idx > 0 && normalized.as_bytes()[idx - 1] != b'/' {
        return None;
    }
    let after_assets = &normalized[idx + "assets/".len()..];
    let mut parts = after_assets.split('/');
    let ns = parts.next()?;
    if parts.next()? != "textures" {
        return None;
    }
    let kind = parts.next()?;
    if !matches!(kind, "gun" | "ammo" | "attachment") {
        return None;
    }
    if parts.next()? != "slot" {
        return None;
    }
    let file = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let name = file.strip_suffix(".png")?;
    let id = format!("{ns}:{name}");
    valid_id(&id).then_some(id)
}

fn parse_tacz_display_key(entry_path: &str) -> Option<String> {
    let normalized = entry_path.replace('\\', "/");
    let idx = normalized.rfind("assets/")?;
    if idx > 0 && normalized.as_bytes()[idx - 1] != b'/' {
        return None;
    }
    let after_assets = &normalized[idx + "assets/".len()..];
    let mut parts = after_assets.split('/');
    let ns = parts.next()?;
    if parts.next()? != "display" {
        return None;
    }
    let kind = parts.next()?;
    if !matches!(kind, "guns" | "ammo" | "attachments") {
        return None;
    }
    let file = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let name = file.strip_suffix("_display.json")?;
    let id = format!("{ns}:{name}");
    valid_id(&id).then_some(id)
}

/// Extracts `<ns>:<tex_name>` from `"slot": "<ns>:<type>/slot/<tex_name>"` inside
/// a TaCZ display JSON (tolerating `//` comments that TaCZ ships in some files).
fn parse_tacz_display_slot(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    for line in text.lines() {
        let code = line.split("//").next().unwrap_or(line);
        let Some((_, rest)) = code.split_once("\"slot\"") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            continue;
        };
        let Some((value, _)) = rest.split_once('"') else {
            continue;
        };
        let (ns, path) = value.split_once(':')?;
        let name = path.rsplit('/').next()?;
        let id = format!("{ns}:{name}");
        return valid_id(&id).then_some(id);
    }
    None
}

fn insert_tacz_icon(icons: &mut HashMap<String, Icon>, id: String, icon: Icon, overwrite: bool) {
    if let Some(stem) = id.strip_suffix("_slot")
        && valid_id(stem)
        && (overwrite || !icons.contains_key(stem))
    {
        icons.insert(stem.to_owned(), icon.clone());
    }
    if overwrite || !icons.contains_key(&id) {
        icons.insert(id, icon);
    }
}

fn read_bounded_bytes(reader: impl Read, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn scan_tacz_archive(
    path: &Path,
    icons: &mut HashMap<String, Icon>,
    aliases: &mut HashMap<String, String>,
    total_bytes: &mut u64,
    overwrite: bool,
) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return;
    };
    let count = archive.len().min(MAX_CATALOG_FILES);
    for i in 0..count {
        if *total_bytes >= MAX_CATALOG_BYTES {
            break;
        }
        let Ok(entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        if let Some(display_id) = parse_tacz_display_key(entry.name()) {
            if let Some(bytes) = read_bounded_bytes(entry, MAX_JSON) {
                *total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                if let Some(slot_id) = parse_tacz_display_slot(&bytes)
                    && (overwrite || !aliases.contains_key(&display_id))
                {
                    aliases.insert(display_id, slot_id);
                }
            }
            continue;
        }
        let Some(id) = parse_tacz_slot_key(entry.name()) else {
            continue;
        };
        if !overwrite && icons.contains_key(&id) {
            continue;
        }
        let Some(bytes) = read_bounded_bytes(entry, MAX_PNG) else {
            continue;
        };
        *total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        if let Some(icon) = decode_icon(bytes, true) {
            insert_tacz_icon(icons, id, icon, overwrite);
        }
    }
}

fn scan_tacz_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    visited: &mut usize,
    icons: &mut HashMap<String, Icon>,
    aliases: &mut HashMap<String, String>,
    total_bytes: &mut u64,
) {
    if depth > 12 || *visited >= MAX_CATALOG_FILES || *total_bytes >= MAX_CATALOG_BYTES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if *visited >= MAX_CATALOG_FILES || *total_bytes >= MAX_CATALOG_BYTES {
            break;
        }
        *visited += 1;
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            scan_tacz_dir(root, &path, depth + 1, visited, icons, aliases, total_bytes);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let Some(rel_str) = rel.to_str() else {
            continue;
        };
        if let Some(display_id) = parse_tacz_display_key(rel_str) {
            if let Ok(file) = File::open(&path)
                && let Some(bytes) = read_bounded_bytes(file, MAX_JSON)
            {
                *total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                if let Some(slot_id) = parse_tacz_display_slot(&bytes) {
                    aliases.insert(display_id, slot_id);
                }
            }
            continue;
        }
        let Some(id) = parse_tacz_slot_key(rel_str) else {
            continue;
        };
        let Ok(file) = File::open(&path) else {
            continue;
        };
        let Some(bytes) = read_bounded_bytes(file, MAX_PNG) else {
            continue;
        };
        *total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        if let Some(icon) = decode_icon(bytes, true) {
            insert_tacz_icon(icons, id, icon, true);
        }
    }
}

fn load_tacz_slot_icons(game: &Path) -> Arc<HashMap<String, Icon>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<HashMap<String, Icon>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(hit) = guard.get(game)
    {
        return Arc::clone(hit);
    }

    let mut icons = HashMap::new();
    let mut aliases = HashMap::new();
    let mut total_bytes = 0u64;

    let mods_dir = game.join("mods");
    if let Ok(entries) = std::fs::read_dir(&mods_dir) {
        let mut jars: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
                    && p.is_file()
            })
            .collect();
        jars.sort();
        for jar in jars {
            if total_bytes >= MAX_CATALOG_BYTES {
                break;
            }
            scan_tacz_archive(&jar, &mut icons, &mut aliases, &mut total_bytes, false);
        }
    }

    let tacz_dir = game.join("tacz");
    if let Ok(entries) = std::fs::read_dir(&tacz_dir) {
        let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        items.sort();
        let mut visited = 0usize;
        for item in items {
            if total_bytes >= MAX_CATALOG_BYTES || visited >= MAX_CATALOG_FILES {
                break;
            }
            let Ok(meta) = std::fs::symlink_metadata(&item) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file()
                && item
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
            {
                scan_tacz_archive(&item, &mut icons, &mut aliases, &mut total_bytes, true);
            } else if meta.is_dir() {
                scan_tacz_dir(
                    &item,
                    &item,
                    0,
                    &mut visited,
                    &mut icons,
                    &mut aliases,
                    &mut total_bytes,
                );
            }
        }
    }

    for (display_id, slot_id) in aliases {
        if let Some(icon) = icons.get(&slot_id).cloned() {
            icons.insert(display_id, icon);
        }
    }

    let result = Arc::new(icons);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(game.to_path_buf(), Arc::clone(&result));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn loads_large_embedded_mod_logos_without_relaxing_recipe_texture_limits() -> io::Result<()> {
        use image::ImageEncoder;
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        std::fs::create_dir(root.join("mods"))?;
        let options = zip::write::SimpleFileOptions::default();
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                &vec![255; 1280 * 1280 * 4],
                1280,
                1280,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        assert!(decode_icon(bytes.clone(), true).is_none());
        for (jar, entry) in [
            ("declared.jar", "branding.png"),
            ("discovered.jar", "assets/example/icon.png"),
        ] {
            let path = format!("mods/{jar}");
            let mut archive = zip::ZipWriter::new(File::create(root.join(&path))?);
            if jar == "declared.jar" {
                archive.start_file("META-INF/neoforge.mods.toml", options)?;
                archive.write_all(b"logoFile = 'branding.png'\n[[mods]]\nmodId = 'example'\n")?;
            }
            archive.start_file(entry, options)?;
            archive.write_all(&bytes)?;
            archive.finish()?;
            let logo =
                mod_logo(root, &path).unwrap_or_else(|| panic!("missing large logo in {jar}"));
            assert_eq!((logo.width, logo.height), (40, 40));
        }
        Ok(())
    }
    #[test]
    fn groups_machine_types_from_recipe_json_across_sources() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        std::fs::create_dir(root.join("mods"))?;
        for (jar, entries) in [
            (
                "mods/create.jar",
                vec![
                    ("create:iron", "create:crushing"),
                    ("create:wood", "minecraft:crafting_shaped"),
                ],
            ),
            (
                "mods/addon.jar",
                vec![
                    ("addon:gold", "create:crushing"),
                    ("addon:flour", "create:milling"),
                ],
            ),
        ] {
            let mut archive = zip::ZipWriter::new(File::create(root.join(jar))?);
            for (id, kind) in entries {
                let (namespace, name) = id.split_once(':').unwrap();
                archive.start_file(
                    format!("data/{namespace}/recipe/{name}.json"),
                    zip::write::SimpleFileOptions::default(),
                )?;
                write!(archive, "{{\"type\":\"{kind}\"}}")?;
            }
            archive.finish()?;
        }
        let assets = Source {
            game: root.into(),
            client: None,
            asset_sources: Default::default(),
        };
        let mods = ["mods/create.jar".into(), "mods/addon.jar".into()];
        let index = crate::registry::build(root, None, None, &mods);
        let recipes = index
            .entries
            .into_iter()
            .map(|entry| RecipeRef {
                id: entry.id,
                source: entry.source,
            })
            .collect();
        let catalog = assets.machines(recipes);
        assert_eq!(catalog.entries.len(), 2);
        assert_eq!(catalog.entries[0].kind, "create:crushing");
        assert_eq!(catalog.entries[0].count, 2);
        assert_eq!(catalog.entries[1].kind, "create:milling");
        let example = &catalog.entries[0].example;
        assert!(
            assets
                .recipe(&example.source, &example.id)?
                .contains("create:crushing")
        );
        Ok(())
    }
    #[test]
    fn gui_atlas_keeps_native_pixel_coordinates() -> io::Result<()> {
        use image::ImageEncoder;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::create_dir(root.join("mods"))?;
        let mut zip = zip::ZipWriter::new(File::create(root.join("mods/demo.jar"))?);
        let path = "assets/demo/textures/gui/test.png";
        zip.start_file(path, zip::write::SimpleFileOptions::default())?;
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                &vec![128; 128 * 128 * 4],
                128,
                128,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        zip.write_all(&bytes)?;
        zip.finish()?;
        let index = crate::registry::build(root, None, None, &["mods/demo.jar".into()]);
        let source = Source {
            game: root.into(),
            client: None,
            asset_sources: index.asset_sources,
        };
        let atlas = source.gui_atlas("demo", path, 128).unwrap();
        assert_eq!((atlas.width, atlas.height), (128, 128));
        Ok(())
    }

    #[test]
    fn follows_model_texture_into_another_mod_jar() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::create_dir(root.join("mods"))?;
        let mut zip = zip::ZipWriter::new(File::create(root.join("mods/example.jar"))?);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("assets/demo/models/item/hammer.json", options)?;
        zip.write_all(br#"{"textures":{"0":"palette:item/blue_hammer"}}"#)?;
        zip.start_file("assets/demo/blockstates/anvil.json", options)?;
        zip.write_all(br#"{"variants":{"":{"model":"demo:item/hammer"}}}"#)?;
        zip.start_file("data/demo/recipe/hammer.json", options)?;
        zip.write_all(br#"{"type":"minecraft:crafting_shapeless"}"#)?;
        zip.finish()?;
        let mut zip = zip::ZipWriter::new(File::create(root.join("mods/palette.jar"))?);
        zip.start_file("fabric.mod.json", options)?;
        zip.write_all(br#"{"icon":{"32":"assets/palette/textures/item/blue_hammer.png"}}"#)?;
        zip.start_file("assets/palette/textures/item/blue_hammer.png", options)?;
        use image::ImageEncoder;
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(&[3, 7, 229, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        zip.write_all(&bytes)?;
        zip.start_file("assets/minecraft/textures/blocks/planks_oak.png", options)?;
        zip.write_all(&bytes)?;
        zip.finish()?;
        let index = crate::registry::build(
            root,
            None,
            None,
            &["mods/example.jar".into(), "mods/palette.jar".into()],
        );
        let source = Source {
            game: root.into(),
            client: None,
            asset_sources: index.asset_sources,
        };
        let icons = source.icons(vec![
            ("demo:hammer".into(), "mods/example.jar".into()),
            ("demo:missing".into(), "mods/example.jar".into()),
            ("demo:anvil".into(), "mods/example.jar".into()),
            ("demo:hammer:3".into(), "mods/example.jar".into()),
            ("minecraft:planks:*".into(), "mods/palette.jar".into()),
            ("minecraft:planks:32767".into(), "mods/palette.jar".into()),
        ]);
        assert_eq!(&icons[0].1.as_ref().unwrap().rgba[..4], &[3, 7, 229, 255]);
        assert!(icons[1].1.is_none());
        assert!(icons[4..].iter().all(|(_, icon)| icon.is_some()));
        assert_eq!(&icons[3].1.as_ref().unwrap().rgba[..4], &[3, 7, 229, 255]);
        assert_eq!(&icons[2].1.as_ref().unwrap().rgba[..4], &[3, 7, 229, 255]);
        assert_eq!(
            &mod_logo(root, "mods/palette.jar").unwrap().rgba[..4],
            &[3, 7, 229, 255]
        );
        assert!(
            source
                .recipe("mods/example.jar", "demo:hammer")?
                .contains("minecraft:crafting_shapeless")
        );
        Ok(())
    }

    #[test]
    fn renders_geometry_with_a_texture_from_a_bundled_mod() -> io::Result<()> {
        use image::ImageEncoder;
        let directory = tempfile::tempdir()?;
        let game = directory.path();
        std::fs::create_dir(game.join("mods"))?;
        let options = zip::write::SimpleFileOptions::default();
        let mut nested = zip::ZipWriter::new(Cursor::new(Vec::new()));
        nested.start_file("assets/bundled/textures/block/blue.png", options)?;
        image::codecs::png::PngEncoder::new(&mut nested)
            .write_image(&[3, 7, 229, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        let nested = nested.finish()?.into_inner();
        let mut outer = zip::ZipWriter::new(File::create(game.join("mods/bundle.jar"))?);
        outer.start_file("META-INF/jarjar/metadata.json", options)?;
        outer.write_all(br#"{"jars":[{"path":"META-INF/jarjar/bundled.jar"}]}"#)?;
        outer.start_file("META-INF/jarjar/bundled.jar", options)?;
        outer.write_all(&nested)?;
        outer.start_file("assets/example/models/item/panel.json", options)?;
        outer.write_all(
            br##"{
          "display":{"gui":{"scale":[0.5,0.5,0.5]}},
          "textures":{"side":"bundled:block/blue"},
          "elements":[{"from":[0,0,0],"to":[16,16,16],"shade":false,
            "faces":{"south":{"texture":"#side"}}}]
        }"##,
        )?;
        outer.finish()?;
        let index = crate::registry::build(game, None, None, &["mods/bundle.jar".into()]);
        let source = Source {
            game: game.into(),
            client: None,
            asset_sources: index.asset_sources,
        };
        let icons = source.icons(vec![("example:panel".into(), "mods/bundle.jar".into())]);
        let icon = icons[0].1.as_ref().expect("bundled texture should render");
        assert_eq!((icon.width, icon.height), (64, 64));
        assert_eq!(&icon.rgba[..4], &[0; 4]);
        let center = 4 * (32 * icon.width + 32);
        assert_eq!(&icon.rgba[center..center + 4], &[3, 7, 229, 255]);
        Ok(())
    }

    #[test]
    fn loads_tacz_slot_icons_from_mod_jars_and_external_gunpacks() -> io::Result<()> {
        use image::ImageEncoder;
        let encode_rect = |rgba: [u8; 4]| {
            let mut bytes = Vec::new();
            let pixels = [
                rgba[0], rgba[1], rgba[2], rgba[3], rgba[0], rgba[1], rgba[2], rgba[3],
            ];
            image::codecs::png::PngEncoder::new(&mut bytes)
                .write_image(&pixels, 2, 1, image::ExtendedColorType::Rgba8)
                .unwrap();
            bytes
        };

        assert_eq!(
            parse_tacz_slot_key(
                "assets/tacz/custom/default/assets/tacz/textures/gun/slot/kar98.png"
            )
            .as_deref(),
            Some("tacz:kar98")
        );
        assert_eq!(
            parse_tacz_slot_key("pack\\assets\\demo\\textures\\ammo\\slot\\9mm.png").as_deref(),
            Some("demo:9mm")
        );
        assert!(parse_tacz_slot_key("myassets/tacz/textures/gun/slot/kar98.png").is_none());
        assert!(parse_tacz_slot_key("assets/tacz/textures/gun/slot/sub/kar98.png").is_none());
        assert!(parse_tacz_slot_key("assets/tacz/textures/gun/hud/kar98.png").is_none());

        let directory = tempfile::tempdir()?;
        let game = directory.path();
        std::fs::create_dir_all(game.join("mods"))?;
        std::fs::create_dir_all(game.join("tacz"))?;
        let options = zip::write::SimpleFileOptions::default();

        let mut jar = zip::ZipWriter::new(File::create(game.join("mods/tacz.jar"))?);
        jar.start_file(
            "assets/tacz/custom/tacz_default_gun/assets/tacz/textures/gun/slot/kar98.png",
            options,
        )?;
        jar.write_all(&encode_rect([10, 200, 30, 255]))?;
        jar.start_file(
            "assets/tacz/custom/tacz_default_gun/assets/tacz/textures/ammo/slot/9mm.png",
            options,
        )?;
        jar.write_all(&encode_rect([20, 40, 220, 255]))?;
        jar.start_file(
            "assets/tacz/custom/tacz_default_gun/assets/tacz/textures/gun/slot/m4a1.png",
            options,
        )?;
        jar.write_all(&encode_rect([100, 100, 100, 255]))?;
        jar.start_file(
            "assets/tacz/custom/tacz_default_gun/assets/tacz/textures/gun/slot/timeless50_slot.png",
            options,
        )?;
        jar.write_all(&encode_rect([15, 180, 230, 255]))?;
        jar.start_file(
            "assets/tacz/custom/tacz_default_gun/assets/tacz/textures/gun/slot/hk416a5.png",
            options,
        )?;
        jar.write_all(&encode_rect([90, 210, 120, 255]))?;
        jar.start_file(
            "assets/tacz/custom/tacz_default_gun/assets/tacz/display/guns/hk416d_display.json",
            options,
        )?;
        jar.write_all(
            "{\"slot\": \"tacz:gun/slot/hk416a5\", // aliased slot\n\"model\": \"x\"}".as_bytes(),
        )?;
        jar.finish()?;

        let mut pack_zip = zip::ZipWriter::new(File::create(game.join("tacz/addon.zip"))?);
        pack_zip.start_file(
            "assets/addon/textures/attachment/slot/scope_lpvo.png",
            options,
        )?;
        pack_zip.write_all(&encode_rect([240, 120, 10, 255]))?;
        pack_zip.finish()?;

        let unpacked = game.join("tacz/override/assets/tacz/textures/gun/slot/m4a1.png");
        std::fs::create_dir_all(unpacked.parent().unwrap())?;
        std::fs::write(&unpacked, encode_rect([250, 10, 150, 255]))?;

        let source = Source {
            game: game.into(),
            client: None,
            asset_sources: Default::default(),
        };
        let icons = source.icons(vec![
            ("tacz:kar98".into(), "mods/tacz.jar".into()),
            ("tacz:9mm".into(), "mods/tacz.jar".into()),
            ("addon:scope_lpvo".into(), "mods/tacz.jar".into()),
            ("tacz:m4a1".into(), "mods/tacz.jar".into()),
            ("tacz:timeless50".into(), "mods/tacz.jar".into()),
            ("tacz:hk416d".into(), "mods/tacz.jar".into()),
        ]);

        let center_pixel = |icon: &Icon| -> [u8; 4] {
            let idx = 4 * ((icon.height / 2) * icon.width + icon.width / 2);
            icon.rgba[idx..idx + 4].try_into().unwrap()
        };
        assert_eq!(
            center_pixel(icons[0].1.as_ref().expect("jar gun icon")),
            [10, 200, 30, 255]
        );
        assert_eq!(
            center_pixel(icons[1].1.as_ref().expect("jar ammo icon")),
            [20, 40, 220, 255]
        );
        assert_eq!(
            center_pixel(icons[2].1.as_ref().expect("zip attachment icon")),
            [240, 120, 10, 255]
        );
        assert_eq!(
            center_pixel(icons[3].1.as_ref().expect("unpacked override icon")),
            [250, 10, 150, 255]
        );
        assert_eq!(
            center_pixel(icons[4].1.as_ref().expect("_slot suffix alias")),
            [15, 180, 230, 255]
        );
        assert_eq!(
            center_pixel(icons[5].1.as_ref().expect("display json slot alias")),
            [90, 210, 120, 255]
        );
        Ok(())
    }
}

#[test]
fn legacy_and_datapack_outputs() -> io::Result<()> {
    use std::{fs, io::Write};
    let temp = tempfile::tempdir()?;
    let game = temp.path();
    let json = br#"{"type":"crafting_shapeless","ingredients":["x:a"],"result":{"item":"x:b"}} "#;
    for (path, resource) in [
        ("mods/demo.jar", "assets/x/recipes/old.json"),
        ("datapacks/My Pack.zip", "data/x/recipe/zipped.json"),
    ] {
        let path = game.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut writer = zip::ZipWriter::new(File::create(path)?);
        writer.start_file(resource, zip::write::SimpleFileOptions::default())?;
        writer.write_all(json)?;
        writer.finish()?;
    }
    for path in [
        "datapacks/Pack A/data/x/recipes/folder.json",
        "kubejs/data/x/recipe/local.json",
    ] {
        let path = game.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, json)?;
    }
    let index = crate::registry::build(game, None, Some("1.12.2"), &["mods/demo.jar".into()]);
    let source = Source {
        game: game.into(),
        client: None,
        asset_sources: index.asset_sources,
    };
    let refs = index
        .entries
        .into_iter()
        .map(|e| RecipeRef {
            id: e.id,
            source: e.source,
        })
        .collect();
    let catalog = source.catalog(VersionProfile::detect(Some("1.12.2"), None), refs, true);
    assert_eq!(
        catalog
            .categories
            .values()
            .flat_map(|c| &c.recipes)
            .filter(|r| r.slots.iter().any(|s| s.output() && s.entries == ["x:b"]))
            .count(),
        4
    );
    Ok(())
}
