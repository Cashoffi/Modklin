use crate::recipes::{Draft, Kind};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashMap, fs, io::Read, path::Path};
pub type Tags = HashMap<String, Vec<String>>;
#[derive(Deserialize)]
pub struct Category {
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub icon_item: Option<String>,
    #[serde(default)]
    pub workstations: Vec<String>,
    pub background_png: Option<String>,
    #[serde(skip)]
    pub recipes: Vec<Recipe>,
    #[serde(skip)]
    pub frame_slots: Vec<Slot>,
}
#[derive(Deserialize)]
pub struct ModInfo {
    pub id: String,
    pub version: String,
}
#[derive(Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Legacy,
    RecipeManager,
    #[serde(skip)]
    BridgeFurnace,
    SyntheticEmi,
    Datamap,
    #[serde(other)]
    Unknown,
}
// Keep cold Bridge payloads compact. Only opened cards need a JSON tree.
// Editing a cloned slot must never mutate the original dump.
#[derive(Clone)]
pub enum Deferred<T> {
    Ready(T),
    Packed(Box<[u8]>, std::sync::OnceLock<T>),
}

impl<T: Default> Default for Deferred<T> {
    fn default() -> Self {
        Self::Ready(T::default())
    }
}
impl<T> From<T> for Deferred<T> {
    fn from(value: T) -> Self {
        Self::Ready(value)
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Deferred<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        T::deserialize(d).map(Self::Ready)
    }
}
impl<T: serde::Serialize + serde::de::DeserializeOwned> serde::Serialize for Deferred<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (**self).serialize(s)
    }
}
impl<T: serde::Serialize> Deferred<T> {
    pub fn pack(&mut self) {
        if let Self::Ready(value) = self
            && let Ok(bytes) = serde_json::to_vec(value)
        {
            *self = Self::Packed(bytes.into_boxed_slice(), Default::default());
        }
    }
}
impl<T: serde::de::DeserializeOwned> std::ops::Deref for Deferred<T> {
    type Target = T;
    fn deref(&self) -> &T {
        match self {
            Self::Ready(value) => value,
            Self::Packed(bytes, cache) => {
                cache.get_or_init(|| serde_json::from_slice(bytes).expect("internal Bridge JSON"))
            }
        }
    }
}
impl<T: serde::de::DeserializeOwned> std::ops::DerefMut for Deferred<T> {
    fn deref_mut(&mut self) -> &mut T {
        if let Self::Packed(bytes, cache) = self {
            *self =
                Self::Ready(cache.take().unwrap_or_else(|| {
                    serde_json::from_slice(bytes).expect("internal Bridge JSON")
                }));
        }
        let Self::Ready(value) = self else {
            unreachable!()
        };
        value
    }
}

#[derive(Deserialize)]
pub struct Recipe {
    #[serde(default)]
    pub source: Source,
    #[serde(default)]
    pub layout_match: Option<String>,
    #[serde(default)]
    pub station_type: Option<String>,
    #[serde(default)]
    pub raw_json: Deferred<Option<serde_json::Value>>,
    pub raw_json_error: Option<String>,
    pub id: String,
    pub category_id: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: i32,
    pub slots: Vec<Slot>,
    #[serde(skip)]
    pub grid_fallback: bool,
}
#[derive(Deserialize, serde::Serialize, Clone)]
pub struct Slot {
    #[serde(flatten)]
    pub extra: Deferred<serde_json::Map<String, serde_json::Value>>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub role: String,
    pub kind: String,
    #[serde(default)]
    pub entries: Vec<String>,
    #[serde(default = "one")]
    pub count: u64,
    #[serde(default = "one")]
    pub chance: f64,
}
fn one<T: From<u8>>() -> T {
    1.into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Material {
    #[default]
    Item,
    Fluid,
    Chemical,
    Energy,
}
impl Material {
    pub fn catalog(self, d: &Dump) -> Option<&ResourceCatalog> {
        match self {
            Self::Fluid => Some(&d.resources[0]),
            Self::Chemical => Some(&d.resources[1]),
            _ => None,
        }
    }
    pub fn key(self, id: &str) -> String {
        match self {
            Self::Fluid => format!("fluid/{id}"),
            Self::Chemical => format!("chemical/{id}"),
            _ => id.into(),
        }
    }
}
#[derive(Default)]
pub struct ResourceCatalog {
    pub entries: std::collections::BTreeMap<String, Substance>,
    pub tags: Tags,
}
pub struct Substance {
    pub ru: String,
    pub en: String,
    pub tags: Vec<String>,
    pub tint: Option<u32>,
    pub texture: Option<String>,
}
impl Substance {
    pub fn name(&self, ru: bool) -> &str {
        if ru { &self.ru } else { &self.en }
    }
    pub fn matches(&self, id: &str, q: &str) -> bool {
        if let Some(tag) = q.strip_prefix('#') {
            return self.tags.iter().any(|t| t.contains(tag));
        }
        if let Some(ns) = q.strip_prefix('@') {
            return id.split(':').next().unwrap_or(id).contains(ns);
        }
        id.contains(q) || self.ru.to_lowercase().contains(q) || self.en.to_lowercase().contains(q)
    }
}
pub struct Dump {
    pub enchantments: std::collections::BTreeMap<String, serde_json::Value>,
    pub schema_version: u64,
    pub mods: Vec<ModInfo>,
    pub game: std::path::PathBuf,
    pub notes: Vec<String>,
    #[allow(dead_code)]
    pub viewer: String,
    pub categories: Vec<Category>,
    pub tags: Tags,
    pub resources: [ResourceCatalog; 2],
    pub fluids: std::collections::HashSet<String>,
}
impl Dump {
    pub fn bridge_v1(&self) -> bool {
        self.schema_version == 1 && self.viewer == "Bridge"
    }

    pub fn mod_version(&self, id: &str) -> Option<&str> {
        self.mods
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.version.as_str())
    }
}
pub(crate) fn read(path: &Path, budget: &mut u64) -> std::io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > *budget {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::new();
    file.take(*budget + 1).read_to_end(&mut bytes)?;
    *budget = budget
        .checked_sub(bytes.len() as u64)
        .ok_or(std::io::ErrorKind::FileTooLarge)?;
    Ok(bytes)
}
pub(crate) fn parse<T: serde::de::DeserializeOwned>(
    path: &Path,
    budget: &mut u64,
) -> Result<T, String> {
    let bytes = read(path, budget).map_err(|e| format!("{} — {e}", path.display()))?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .map_err(|e| format!("{} — {e}", path.display()))
}
pub fn load(source: &Path) -> Result<Dump, String> {
    let mut failures: Vec<(bool, String)> = Vec::new();
    let mut candidates = vec![source.join("minecraft"), source.to_owned()];
    if matches!(
        source.file_name().and_then(|n| n.to_str()),
        Some("minecraft" | ".minecraft")
    ) {
        candidates.swap(0, 1);
    }
    let legacy = source.join(".minecraft");
    if legacy.is_dir() {
        candidates.push(legacy);
    }
    for game in candidates {
        let root = game.join(".modklin/dump");
        if root
            .join("manifest.json")
            .try_exists()
            .map_err(|e| e.to_string())?
        {
            return crate::bridge_v1::load_dump(&root, &game);
        }
        match load_at(&game) {
            Ok(mut dump) => {
                dump.notes.extend(
                    failures
                        .into_iter()
                        .filter_map(|(found, reason)| found.then_some(reason)),
                );
                return Ok(dump);
            }
            Err(e) => failures.push((
                game.join(".modklin")
                    .join("dump")
                    .join("meta.json")
                    .try_exists()
                    .unwrap_or(true),
                e,
            )),
        }
    }
    Err(failures
        .into_iter()
        .map(|(_, reason)| reason)
        .collect::<Vec<_>>()
        .join("\n"))
}
fn load_at(game: &Path) -> Result<Dump, String> {
    let root = game.join(".modklin").join("dump");
    let mut budget = 128 * 1024 * 1024;
    let meta: serde_json::Value = parse(&root.join("meta.json"), &mut budget)?;
    let schema_version = meta
        .get("schema_version")
        .map_or(Some(1), |v| v.as_u64())
        .filter(|v| matches!(v, 1 | 2))
        .ok_or_else(|| format!("meta.json schema_version = {}", meta["schema_version"]))?;
    let mods = meta
        .get("mods")
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
        .map_err(|e| format!("meta.json mods — {e}"))?
        .unwrap_or_default();
    let viewer = meta["viewer"].as_str().unwrap_or("EMI").to_uppercase();
    let mut categories: Vec<Category> = parse(&root.join("categories.json"), &mut budget)?;
    let mut notes = Vec::new();
    let tags = parse(&root.join("tags.json"), &mut budget).unwrap_or_else(|error| {
        notes.push(error);
        Tags::new()
    });
    let combined = root.join("recipes.json");
    let mut paths = vec![combined.clone()];
    if !combined
        .try_exists()
        .map_err(|e| format!("{} — {e}", combined.display()))?
    {
        let dir = root.join("recipes");
        paths = fs::read_dir(&dir)
            .map_err(|e| format!("{} / {} — {e}", combined.display(), dir.display()))?
            .map(|entry| entry.map(|e| e.path()))
            .filter(|p| {
                p.as_ref()
                    .map_or(true, |p| p.extension().is_some_and(|s| s == "json"))
            })
            .take(50000)
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|e| format!("{} — {e}", dir.display()))?;
        paths.sort();
    }
    let index: HashMap<_, _> = categories
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.clone(), i))
        .collect();
    let mut fluids = std::collections::HashSet::new();
    for path in paths {
        let bytes = read(&path, &mut budget).map_err(|e| format!("{} — {e}", path.display()))?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let recipes: Vec<Recipe> = if bytes.trim_ascii_start().starts_with(b"{") {
            serde_json::from_slice(bytes).map(|r| vec![r])
        } else {
            serde_json::from_slice(bytes)
        }
        .map_err(|e| format!("{} — {e}", path.display()))?;
        for mut r in recipes {
            if schema_version == 2 && r.source == Source::Legacy {
                r.source = Source::Unknown;
            }
            if let Some(&i) = index.get(&r.category_id) {
                for s in &mut r.slots {
                    // Compact crafting layouts share the category's right-aligned result frame.
                    if is_crafting_category(&r.category_id)
                        && s.output()
                        && r.width > 0
                        && s.x
                            .checked_add_unsigned(s.width)
                            .is_some_and(|end| end as u32 == r.width)
                        && categories[i].width >= s.width
                        && categories[i].width <= 4096
                    {
                        s.x = (categories[i].width - s.width) as i32;
                    }
                    if s.fluid() {
                        fluids.extend(s.entries.iter().cloned());
                    }
                    if s.fluid()
                        && let Some(amount) =
                            s.extra.get("amount").and_then(serde_json::Value::as_u64)
                    {
                        s.count = amount;
                    }
                    s.chance = if s.output() && r.category_id.starts_with("minecraft:") {
                        1.
                    } else {
                        s.chance.max(0.)
                    };
                }
                // EMI Loot reports negative heights for empty drops. Keep the visible slot bounds.
                if r.height <= 0 {
                    r.height = r
                        .slots
                        .iter()
                        .map(|s| s.y.saturating_add_unsigned(s.height))
                        .max()
                        .unwrap_or(0)
                        .max(0);
                }
                categories[i].recipes.push(r)
            }
        }
    }
    if !categories.iter().any(|c| !c.recipes.is_empty()) {
        return Err(format!(
            "{} — recipes <-> categories.json = 0",
            root.display()
        ));
    }
    Ok(Dump {
        enchantments: Default::default(),
        schema_version,
        mods,
        game: game.to_owned(),
        notes,
        viewer,
        categories,
        resources: Default::default(),
        fluids,
        tags,
    })
}
// This candidate is usable only after finding the same ID in the static registry.
pub fn source_id(id: &str) -> Option<String> {
    let (ns, path) = id.split_once(':')?;
    let path = path.strip_prefix('/').unwrap_or(path);
    let candidate = if matches!(ns, "emi" | "toomanyrecipeviewers") {
        let (namespace, rest) = path.split_once('/')?;
        format!("{namespace}:{rest}")
    } else {
        format!("{ns}:{path}")
    };
    exact_id(&candidate).then_some(candidate)
}
pub fn exact_id(id: &str) -> bool {
    crate::recipes::valid_id(id)
        && !id.starts_with("emi:")
        && !id.starts_with("modklin_bridge:jei/")
}
pub fn icon(
    game: &Path,
    id: &str,
    fluid: bool,
    patterns: &serde_json::Value,
) -> Option<crate::recipe_assets::Icon> {
    let base = if fluid {
        id
    } else {
        crate::bridge_v1::base_item(id)
    };
    let qualified;
    let resource = if fluid && !patterns.is_null() && !base.contains(':') {
        qualified = format!("minecraft:{base}");
        &qualified
    } else {
        base
    };
    if !crate::recipes::valid_id(resource) {
        return None;
    }
    let (ns, path) = resource.split_once(':')?;
    let load = |key: &str, default: &str, meta: &str| {
        let pattern = patterns[key].as_str().unwrap_or(default);
        if pattern.len() > 1024 || !pattern.starts_with("icons/") || !pattern.ends_with(".png") {
            return None;
        }
        let name = pattern
            .replace("<namespace>", ns)
            .replace("<path>", path)
            .replace("<meta>", meta);
        let file = crate::worldgen_rules::checked(game, &format!(".modklin/dump/{name}")).ok()?;
        let icon = png(&file, 256)?;
        (!is_missing_texture_icon(&icon)).then_some(icon)
    };
    if fluid {
        return load("fluid_pattern", "icons/fluids/<namespace>/<path>.png", "");
    }
    if !patterns.is_null()
        && let Some(meta) = id[base.len()..].strip_prefix(':')
        && matches!(meta.parse::<u16>(), Ok(1..=32766))
        && let Some(icon) = load(
            "item_meta_pattern",
            "icons/items/<namespace>/<path>__meta_<meta>.png",
            meta,
        )
    {
        return Some(icon);
    }
    load("item_pattern", "icons/items/<namespace>/<path>.png", "")
}

/// Detects a pure black-and-magenta Minecraft missing-texture checkerboard so
/// callers can fall back to asset/mod-specific icon loaders instead of showing it.
fn is_missing_texture_icon(icon: &crate::recipe_assets::Icon) -> bool {
    let mut black = 0usize;
    let mut magenta = 0usize;
    for px in icon.rgba.chunks_exact(4) {
        if px[3] < 200 {
            continue;
        }
        let (r, g, b) = (px[0], px[1], px[2]);
        if r <= 2 && g <= 2 && b <= 2 {
            black += 1;
        } else if r >= 100 && g <= 8 && b >= 100 && r.abs_diff(b) <= 16 {
            magenta += 1;
        } else {
            return false;
        }
    }
    black > 0 && magenta > 0
}
pub fn background(game: &Path, name: &str) -> Option<crate::recipe_assets::Icon> {
    let file = name.strip_prefix("backgrounds/").unwrap_or(name);
    if !file.ends_with(".png") || file.contains(['/', '\\', ':']) {
        return None;
    }
    let mut icon = png(&game.join(".modklin/dump/backgrounds").join(file), 4096)?;
    // Some Fabric Bridge captures retain the wheel colors but lose their alpha.
    // Only recover a fully invisible wheel area on the known 177 x 100 layout.
    if (file == "create_crushing.png" || file.ends_with("_create_crushing.png"))
        && icon.width.is_multiple_of(177)
        && icon.height.is_multiple_of(100)
        && icon.width / 177 == icon.height / 100
    {
        let scale = icon.width / 177;
        let stride = icon.width * 4;
        let wheels = &mut icon.rgba[22 * scale * stride..75 * scale * stride];
        let columns = 40 * scale * 4..138 * scale * 4;
        if wheels.chunks_exact(stride).all(|row| {
            row[columns.clone()]
                .chunks_exact(4)
                .all(|pixel| pixel[3] == 0)
        }) {
            for row in wheels.chunks_exact_mut(stride) {
                for pixel in row[columns.clone()].chunks_exact_mut(4) {
                    if pixel[..3] != [0; 3] {
                        pixel[3] = 255;
                    }
                }
            }
        }
    }
    Some(icon)
}
pub fn substance_icon(
    game: &Path,
    id: &str,
    chemical: bool,
    texture: Option<&str>,
    patterns: Option<&serde_json::Value>,
) -> Option<crate::recipe_assets::Icon> {
    let load = |path: &str| {
        if !path.ends_with(".png") || path.contains([':', '\\']) {
            return None;
        }
        let file = crate::worldgen_rules::checked(game, &format!(".modklin/dump/{path}")).ok()?;
        png(&file, 256)
    };
    if let Some(icon) = texture.and_then(load) {
        return Some(icon);
    }
    let patterns = patterns?;
    if !chemical {
        return icon(game, id, true, patterns);
    }
    let (ns, path) = id.split_once(':')?;
    let pattern = patterns["chemical_pattern"]
        .as_str()
        .unwrap_or("icons/chemicals/<namespace>/<path>.png");
    if pattern.len() > 1024 || !pattern.starts_with("icons/") {
        return None;
    }
    load(&pattern.replace("<namespace>", ns).replace("<path>", path))
}
fn png(file: &Path, max: u32) -> Option<crate::recipe_assets::Icon> {
    let bytes = read(file, &mut (8 * 1024 * 1024)).ok()?;
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let (w, h) = reader.into_dimensions().ok()?;
    if w > max || h > max {
        return None;
    }
    let rgba = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8()
        .into_raw();
    Some(crate::recipe_assets::Icon {
        width: w as _,
        height: h as _,
        rgba,
    })
}
impl Slot {
    pub fn material(&self) -> Material {
        match self.kind.as_str() {
            "fluid" | "fluid_tag" => Material::Fluid,
            "chemical" | "chemical_tag" => Material::Chemical,
            "energy" => Material::Energy,
            _ => Material::Item,
        }
    }
    pub fn matches_resource(&self, d: &Dump, kind: Material, id: &str, uses: bool) -> bool {
        if self.material() != kind || self.output() == uses {
            return false;
        }
        let tags = kind.catalog(d).map_or(&d.tags, |c| &c.tags);
        self.matches(id, tags)
            || members(tags, id).is_some_and(|items| items.iter().any(|i| self.matches(i, tags)))
    }

    pub fn set_output_percent(&mut self, count: u64, percent: f64, bonus: bool) {
        self.count = count;
        let base = if bonus { count as f64 } else { 0. };
        let percent = if bonus {
            percent.clamp(0., 99.)
        } else {
            percent.clamp(1., 100.)
        };
        self.chance = base + (percent * 100.).round() / 10000.;
    }

    pub fn replacement_kind(&self, id: &str) -> &'static str {
        match (self.material(), id.starts_with('#')) {
            (Material::Fluid, true) => "fluid_tag",
            (Material::Fluid, false) => "fluid",
            (Material::Chemical, true) => "chemical_tag",
            (Material::Chemical, false) => "chemical",
            (_, true) => "tag",
            (_, false) => "item",
        }
    }
    pub fn fluid(&self) -> bool {
        matches!(self.kind.as_str(), "fluid" | "fluid_tag")
    }
    pub fn output(&self) -> bool {
        self.role == "output"
    }
    pub fn matches(&self, id: &str, tags: &Tags) -> bool {
        self.entries.iter().any(|e| {
            stack_matches(e, id)
                || members(tags, e).is_some_and(|items| items.iter().any(|i| stack_matches(i, id)))
        })
    }
}
pub fn members<'a>(tags: &'a Tags, id: &str) -> Option<&'a Vec<String>> {
    tags.get(id).or_else(|| tags.get(id.strip_prefix('#')?))
}
fn stack_matches(a: &str, b: &str) -> bool {
    a == b
        || ((a.ends_with(":*") || b.ends_with(":*"))
            && crate::bridge_v1::base_item(a) == crate::bridge_v1::base_item(b))
}

pub fn is_crafting_category(category: &str) -> bool {
    matches!(
        category,
        "minecraft:crafting" | "minecraft:crafting_shaped" | "minecraft:crafting_shapeless"
    )
}

pub fn crafting_grid_origin(slots: &[Slot]) -> (i32, i32) {
    let inputs: Vec<&Slot> = slots.iter().filter(|s| s.role == "input").collect();
    if inputs.is_empty() {
        return (0, 0);
    }
    let axis = |coords: Vec<i32>| -> i32 {
        let min = *coords.iter().min().unwrap_or(&0);
        let max = *coords.iter().max().unwrap_or(&0);
        if (34..=38).contains(&(max - min)) && min >= 0 {
            min
        } else {
            min.rem_euclid(18)
        }
    };
    let bx = axis(inputs.iter().map(|s| s.x).collect());
    let by = axis(inputs.iter().map(|s| s.y).collect());
    (bx, by)
}

pub fn normalize_crafting_slots(category: &str, slots: Vec<Slot>) -> Vec<Slot> {
    if !is_crafting_category(category) {
        return slots;
    }
    let (base_x, base_y) = crafting_grid_origin(&slots);
    let mut inputs = Vec::new();
    let mut others = Vec::new();
    for s in slots {
        if s.role == "input" {
            inputs.push(s);
        } else {
            others.push(s);
        }
    }
    let mut normalized = Vec::with_capacity(9 + others.len());
    for row in 0..3 {
        for col in 0..3 {
            let gx = base_x + col * 18;
            let gy = base_y + row * 18;
            if let Some(pos) = inputs
                .iter()
                .position(|s| (s.x - gx).abs() <= 2 && (s.y - gy).abs() <= 2)
            {
                normalized.push(inputs.remove(pos));
            } else {
                normalized.push(Slot {
                    extra: Default::default(),
                    x: gx,
                    y: gy,
                    width: 18,
                    height: 18,
                    role: "input".into(),
                    kind: "item".into(),
                    entries: vec![],
                    count: 1,
                    chance: 1.,
                });
            }
        }
    }
    normalized.extend(inputs);
    normalized.extend(others);
    normalized
}

pub fn empty_slots(category: &str, source: &[Slot]) -> Vec<Slot> {
    let mut slots = source.to_vec();
    for s in &mut slots {
        if s.role != "catalyst" {
            s.entries.clear();
            s.count = 1;
            s.chance = 1.;
        }
    }
    normalize_crafting_slots(category, slots)
}

// EMI describes the layout, not the serializer. Only patch fields that were
// changed in the card, keeping conditions, fluid tags and mod-specific data.
pub fn new_draft(category: &str, slots: &[Slot], modern: bool) -> Draft {
    let mut recipe = draft(category, slots, modern);
    if recipe.kind == Kind::Custom
        && (recipe.output.is_none()
            || !slots
                .iter()
                .any(|s| s.role == "input" && !s.entries.is_empty()))
    {
        recipe.custom.clear();
    }
    recipe
}

// Viewer slots describe a display, not a serializer. Keep inferred recipes as new drafts.
pub fn draft(category: &str, slots: &[Slot], modern: bool) -> Draft {
    let category = match category {
        "create:packing" => "create:compacting",
        other => other,
    };
    let kind = match category {
        "minecraft:crafting" | "minecraft:crafting_shaped" => Kind::Shaped,
        "minecraft:crafting_shapeless" => Kind::Shapeless,
        "minecraft:smelting" => Kind::Smelting,
        "minecraft:smoking" => Kind::Smoking,
        "minecraft:blasting" => Kind::Blasting,
        "minecraft:campfire_cooking" => Kind::Campfire,
        "minecraft:stonecutting" => Kind::Stonecutting,
        "minecraft:smithing" => Kind::Smithing,
        _ => Kind::Custom,
    };
    let mut draft = Draft {
        kind,
        ticks: kind.default_ticks(),
        ..Default::default()
    };
    let (base_x, base_y) = crafting_grid_origin(slots);
    let mut inputs = vec![];
    let mut results = vec![];
    for s in slots {
        let Some(id) = s.entries.first() else {
            continue;
        };
        let mut value = if s.fluid() {
            json!({"fluid":id,"amount":s.count})
        } else if s.output() {
            if modern {
                json!({"id":id,"count":s.count.max(1)})
            } else {
                json!({"item":id,"count":s.count.max(1)})
            }
        } else if let Some(tag) = id.strip_prefix('#') {
            json!({"tag":tag})
        } else {
            json!({"item":id})
        };
        if s.output() {
            if s.chance != 1. {
                value["chance"] = json!(s.chance)
            }
            if results.is_empty() {
                draft.output = Some(id.clone());
                draft.count = s.count.clamp(1, 64) as u8;
            }
            results.push(value);
        } else if s.role == "input" {
            if s.count > 1 && !s.fluid() {
                value["count"] = json!(s.count)
            }
            let index = if kind == Kind::Shaped {
                let col = ((s.x - base_x + 9).max(0) / 18).clamp(0, 2);
                let row = ((s.y - base_y + 9).max(0) / 18).clamp(0, 2);
                (row * 3 + col) as usize
            } else {
                inputs.len()
            };
            if let Some(slot) = draft.ingredients.get_mut(index) {
                *slot = Some(id.clone())
            }
            inputs.push(value);
        }
    }
    if kind == Kind::Custom {
        draft.custom = serde_json::to_string_pretty(
            &json!({"type":category,"ingredients":inputs,"results":results}),
        )
        .unwrap()
    }
    draft
}

// A static registry lacks viewer geometry. Arrange inputs and results in separate grids.
pub fn static_recipe(
    categories: &mut std::collections::BTreeMap<String, Category>,
    ir: &crate::recipe_ir::UniversalRecipe,
) {
    use crate::recipe_ir::Ingredient;
    let category = categories
        .entry(ir.recipe_type.clone())
        .or_insert_with(|| Category {
            id: ir.recipe_type.clone(),
            title: ir.recipe_type.clone(),
            width: 126,
            height: 54,
            icon_item: None,
            workstations: vec![],
            background_png: None,
            recipes: vec![],
            frame_slots: vec![],
        });
    let mut slots = vec![];
    let mechanical = ir.recipe_type == crate::recipe_patch::MECHANICAL;
    let pattern = ir.raw_json["pattern"].as_array();
    let dimension = |key: &str| ir.raw_json[key].as_u64().unwrap_or(0).min(16) as usize;
    let columns = dimension("width").max(
        pattern
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .map(|r| r.chars().take(16).count())
            .max()
            .unwrap_or(0),
    );
    let rows = dimension("height").max(pattern.map_or(0, |p| p.len().min(16)));
    let output_x = if mechanical { (columns + 1).max(4) } else { 4 };
    let mut push = |value: &Ingredient, count, chance, (x, y): (usize, usize), output: bool| {
        let entries = match value {
            Ingredient::Alternatives(xs) => xs.iter().map(Ingredient::label).collect(),
            _ => vec![value.label()],
        };
        slots.push(Slot {
            extra: Default::default(),
            x: (x * 18 + if output { output_x * 18 } else { 0 }) as i32,
            y: (y * 18) as i32,
            width: 18,
            height: 18,
            role: if output { "output" } else { "input" }.into(),
            kind: if matches!(value, Ingredient::Fluid(_)) {
                "fluid"
            } else {
                "item"
            }
            .into(),
            entries,
            count,
            chance,
        });
    };
    for (i, input) in ir.inputs.iter().enumerate() {
        push(
            &input.value,
            input.count,
            1.,
            input.grid_pos.unwrap_or((i % 3, i / 3)),
            false,
        );
    }
    for (i, out) in ir.outputs.iter().enumerate() {
        push(&out.value, out.count, out.chance, (i % 3, i / 3), true);
    }
    let height = slots.iter().map(|s| s.y + 18).max().unwrap_or(54);
    category.recipes.push(Recipe {
        source: Source::Legacy,
        layout_match: None,
        station_type: None,
        raw_json: Default::default(),
        raw_json_error: None,
        id: ir.id.clone(),
        category_id: category.id.clone(),
        grid_fallback: mechanical,
        width: ((output_x + 3) * 18) as u32,
        height: if mechanical {
            height.max(rows as i32 * 18)
        } else {
            height
        },
        slots,
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn patch_original(raw: &Value, a: &[Slot], b: &[Slot], mode: Option<Kind>) -> Option<String> {
        crate::recipe_patch::patch_original(raw, a, b, mode, &Tags::new())
    }
    use serde_json::Value;
    #[test]
    fn crushing_recovers_only_missing_wheel_alpha() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join(".modklin/dump/backgrounds");
        fs::create_dir_all(&root)?;
        for scale in [1, 2] {
            let mut image = image::RgbaImage::new(177 * scale, 100 * scale);
            image.put_pixel(66 * scale, 45 * scale, image::Rgba([89, 67, 36, 0]));
            image.put_pixel(78 * scale, 10 * scale, image::Rgba([245, 245, 245, 255]));
            for (file, alpha, expected) in [
                ("15_create_crushing.png", 0, 255),
                ("15_create_milling.png", 0, 0),
                ("29_create_crushing.png", 128, 0),
            ] {
                image.put_pixel(90 * scale, 55 * scale, image::Rgba([120, 120, 120, alpha]));
                image.save(root.join(file)).unwrap();
                let icon = background(dir.path(), &format!("backgrounds/{file}")).unwrap();
                let opacity =
                    |x: usize, y: usize| icon.rgba[(y * icon.width + x) * scale as usize * 4 + 3];
                assert_eq!(opacity(66, 45), expected);
                assert_eq!(opacity(78, 10), 255);
                assert_eq!(opacity(46, 23), 0);
                if alpha != 0 {
                    assert_eq!(icon.rgba, image.as_raw().as_slice());
                }
            }
        }
        Ok(())
    }

    #[test]
    fn bridge_icon_patterns_and_fallback() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let root = game.join(".modklin/dump");
        let patterns = json!({"status":"complete","size":64,
            "item_pattern":"icons/items/<namespace>/<path>.png",
            "item_meta_pattern":"icons/items/<namespace>/<path>__meta_<meta>.png",
            "fluid_pattern":"icons/other/<namespace>/<path>.png"});
        for (file, value) in [
            ("items/demo/tree/leaves", 1),
            ("items/demo/tree/leaves__meta_2", 2),
            ("items/demo/tree/leaves__meta_32767", 3),
            ("other/minecraft/water", 4),
            ("chemicals/demo/gas", 5),
        ] {
            let path = root.join(format!("icons/{file}.png"));
            fs::create_dir_all(path.parent().unwrap())?;
            image::RgbaImage::from_pixel(64, 64, image::Rgba([value, 0, 0, 255]))
                .save(path)
                .unwrap();
        }
        assert_eq!(
            substance_icon(game, "demo:gas", true, None, Some(&patterns))
                .unwrap()
                .rgba[0],
            5
        );
        assert_eq!(
            substance_icon(
                game,
                "demo:gas",
                true,
                Some("icons/other/minecraft/water.png"),
                None
            )
            .unwrap()
            .rgba[0],
            4
        );
        assert!(
            substance_icon(
                game,
                "demo:gas",
                true,
                Some("../dump/icons/other/minecraft/water.png"),
                None
            )
            .is_none()
        );

        fs::write(
            root.join("manifest.json"),
            json!({"bridge_schema_version":1,"capabilities":{"icons":patterns}}).to_string(),
        )?;
        let mut patterns = crate::bridge_v1::icon_patterns(game).unwrap();
        for (meta, value) in [("2", 2), ("3", 1), ("0", 1), ("*", 1), ("32767", 1)] {
            let img = icon(game, &format!("demo:tree/leaves:{meta}"), false, &patterns).unwrap();
            assert_eq!((img.width, img.height, img.rgba[0]), (64, 64, value));
        }
        assert_eq!(icon(game, "water", true, &patterns).unwrap().rgba[0], 4);
        patterns["item_pattern"] = json!("icons/../icons/items/<namespace>/<path>.png");
        assert!(icon(game, "demo:tree/leaves", false, &patterns).is_none());
        Ok(())
    }
    #[test]
    fn separate_item_and_fluid_icons() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        for (name, value) in [("items", 15), ("fluids", 37)] {
            let path = game
                .join(".modklin/dump/icons")
                .join(name)
                .join("demo/nested");
            fs::create_dir_all(&path)?;
            image::RgbaImage::from_pixel(32, 32, image::Rgba([value, 0, 0, 255]))
                .save(path.join("test.png"))
                .unwrap();
            assert_eq!(
                icon(
                    game,
                    "demo:nested/test",
                    name == "fluids",
                    &serde_json::Value::Null
                )
                .unwrap()
                .rgba[0],
                value
            );
        }
        assert!(icon(game, "demo:../test", false, &serde_json::Value::Null).is_none());
        assert!(icon(game, "demo:absent", false, &serde_json::Value::Null).is_none());
        assert!(!exact_id("emi:grouped"));
        assert!(!exact_id("demo:/grouped"));
        Ok(())
    }
    #[test]
    fn compacting_preserves_the_serializer_and_fluid_tag() {
        let raw = r#"{"type":"create:compacting","ingredients":[{"type":"neoforge:tag","amount":810,"tag":"c:molten_steel"}],"results":[{"id":"demo:steel_block"}],"heatRequirement":"heated","neoforge:conditions":[{"type":"demo:test"}]}"#;
        let slots:Vec<Slot>=serde_json::from_value(json!([
        {"role":"input","kind":"fluid","x":35,"y":50,"width":18,"height":18,"entries":["demo:molten_steel"],"count":810},
        {"role":"output","kind":"item","x":141,"y":50,"width":18,"height":18,"entries":["demo:steel_block"]}
        ])).unwrap();
        let mut edited = slots.clone();
        edited[1].entries = vec!["demo:other".into()];
        let read = |s: &[Slot]| {
            serde_json::from_str::<serde_json::Value>(
                &patch_original(&serde_json::from_str(raw).unwrap(), &slots, s, None).unwrap(),
            )
            .unwrap()
        };
        let mut expected: serde_json::Value = serde_json::from_str(raw).unwrap();
        expected["results"][0]["id"] = json!("demo:other");
        assert_eq!(read(&edited), expected);
        edited[0].count = 900;
        expected["ingredients"][0]["amount"] = json!(900);
        assert_eq!(read(&edited), expected);
        edited[1].entries.clear();
        assert!(
            patch_original(&serde_json::from_str(raw).unwrap(), &slots, &edited, None).is_none()
        );
    }
    #[test]
    fn v2_metadata_and_universal_slots() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path()).unwrap();
        let root = dir.path().join(".modklin/dump");
        fs::write(
            root.join("meta.json"),
            json!({"schema_version":2,"mods":[{"id":"kubejs","version":"7"}]}).to_string(),
        )
        .unwrap();
        let slots=["item","item_tag","fluid","fluid_tag","other"].map(|kind|json!({"x":0,"y":0,"width":18,"height":18,"role":"input","kind":kind,"entries":["demo:x"],"amount":250,"raw_type":"demo:type","variants":[{"components":{"demo:foo":42}}]}));
        let raw = json!({"type":"demo:mill","loops":2});
        fs::write(root.join("recipes.json"),json!([
            {"id":"demo:r","category_id":"demo:drops","source":"recipe_manager","slots":slots,"raw_json":raw},
            {"id":"demo:s","category_id":"demo:drops","source":"synthetic_emi","slots":[],"raw_json_error":"codec"},
            {"id":"demo:d","category_id":"demo:drops","source":"datamap","slots":[]}
        ]).to_string()).unwrap();
        let dump = load(dir.path()).unwrap();
        assert_eq!(dump.schema_version, 2);
        assert_eq!(dump.mods[0].id, "kubejs");
        assert_eq!(dump.mods[0].version, "7");
        let recipes = &dump.categories[0].recipes;
        assert_eq!(recipes[0].source, Source::RecipeManager);
        assert_eq!(recipes[0].raw_json.as_ref(), Some(&raw));
        assert_eq!(recipes[1].source, Source::SyntheticEmi);
        assert_eq!(recipes[1].raw_json_error.as_deref(), Some("codec"));
        assert_eq!(recipes[2].source, Source::Datamap);
        for (s, original) in recipes[0].slots.iter().zip(slots) {
            let serialized = json!(s);
            for (key, value) in original.as_object().unwrap() {
                assert_eq!(serialized[key], *value)
            }
        }
    }

    #[test]
    fn compact_crafting_uses_background_result_frame() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path()).unwrap();
        let root = dir.path().join(".modklin/dump");
        fs::write(
            root.join("categories.json"),
            json!([{"id":"minecraft:crafting","title":"Crafting","width":118,"height":54}])
                .to_string(),
        )
        .unwrap();
        fs::write(root.join("recipes.json"),json!([{"id":"demo:/color","category_id":"minecraft:crafting","width":76,"height":54,"slots":[
            {"x":0,"y":18,"width":18,"height":18,"role":"input","kind":"item"},
            {"x":50,"y":14,"width":26,"height":26,"role":"output","kind":"item"}
        ]}]).to_string()).unwrap();
        let dump = load(dir.path()).unwrap();
        let s = &dump.categories[0].recipes[0].slots;
        assert_eq!((s[0].x, s[0].y, s[1].x, s[1].y), (0, 18, 92, 14));
    }

    #[test]
    fn mod_grid_clears_and_splits_shared_tag() {
        let mut raw = json!({"type":"sophisticatedbackpacks:backpack_upgrade","pattern":["DDD","DBD","DDD"],"key":{"D":{"tag":"c:gems/diamond"},"B":{"item":"demo:bag"}},"neoforge:conditions":[{"type":"demo:enabled"}],"custom":42,"result":{"id":"demo:upgrade"}});
        let slots:Vec<Slot>=(0..9).map(|i|serde_json::from_value(json!({"x":18*(i%3),"y":18*(i/3),"width":18,"height":18,"role":"input","kind":"item","entries":[if i==4 {"demo:bag"} else {"minecraft:diamond"}]})).unwrap()).collect();
        let mut edited = slots.clone();
        edited[4].entries.clear();
        edited[0].entries = vec!["demo:gem".into()];
        let result = patch_original(&raw, &slots, &edited, None).unwrap();
        raw["pattern"] = json!(["ADD", "D D", "DDD"]);
        raw["key"] = json!({"A":{"item":"demo:gem"},"D":{"tag":"c:gems/diamond"}});
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap(), raw);
    }

    #[test]
    fn single_ingredient_result_preserves_cooking_fields() {
        let mut raw = json!({"type":"minecraft:smelting","ingredient":{"item":"demo:a"},"result":{"id":"demo:b"},"cookingtime":200,"experience":0.3});
        let slots: Vec<Slot> = serde_json::from_value(json!([
            {"role":"input","kind":"item","x":0,"y":0,"width":18,"height":18,"entries":["demo:a"]},
            {"role":"output","kind":"item","x":72,"y":0,"width":18,"height":18,"entries":["demo:b"]}
        ]))
        .unwrap();
        let mut edited = slots.clone();
        edited[0].entries = vec!["#demo:ore".into()];
        edited[1].entries = vec!["demo:metal".into()];
        let result = patch_original(&raw, &slots, &edited, None).unwrap();
        raw["ingredient"] = json!({"tag":"demo:ore"});
        raw["result"]["id"] = json!("demo:metal");
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap(), raw);
    }

    #[test]
    fn create_flat_slots_preserve_machine_data_and_reject_sequence() {
        let mut raw = json!({"type":"create:mixing","ingredients":[{"tag":"demo:dust"},{"type":"neoforge:single","fluid":"demo:water","amount":250}],"results":[{"id":"demo:x","components":{"demo:data":1}},{"id":"demo:y","chance":0.4}],"heat_requirement":"heated","processing_time":60,"keep_held_item":true});
        let slots:Vec<Slot>=serde_json::from_value(json!([
            {"role":"input","kind":"item","x":0,"y":0,"width":18,"height":18,"entries":["demo:a"]},
            {"role":"input","kind":"fluid","x":18,"y":0,"width":18,"height":18,"entries":["demo:water"],"count":250},
            {"role":"output","kind":"item","x":72,"y":0,"width":18,"height":18,"entries":["demo:x"]},
            {"role":"output","kind":"item","x":90,"y":0,"width":18,"height":18,"entries":["demo:y"],"chance":0.4}
        ])).unwrap();
        let mut edited = slots.clone();
        edited[0].entries = vec!["demo:b".into()];
        edited[1].count = 500;
        edited[1].entries = vec!["demo:milk".into()];
        edited[2].count = 2;
        edited[2].entries = vec!["demo:z".into()];
        edited[3].chance = 0.7;
        let tags = Tags::from([("#demo:dust".into(), vec!["demo:a".into()])]);
        let patch = |v| crate::recipe_patch::patch_original(v, &slots, &edited, None, &tags);
        let result = patch(&raw).unwrap();
        raw["ingredients"][0] = json!({"item":"demo:b"});
        raw["ingredients"][1]["amount"] = json!(500);
        raw["ingredients"][1]["fluid"] = json!("demo:milk");
        raw["results"][0]["id"] = json!("demo:z");
        raw["results"][0]["count"] = json!(2);
        raw["results"][1]["chance"] = json!(0.7);
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap(), raw);
        raw["sequence"] = json!([{"type":"create:pressing"}]);
        assert!(patch_original(&raw, &edited, &slots, None).is_none());
    }

    #[test]
    fn patch_components_chance_and_unknown_fields() {
        let mut raw = json!({"type":"create:mixing","loops":5,"processing_time":60,"heat_requirement":"heated","ingredients":[{"item":"demo:a","extra":3}],"results":[{"item":{"id":"demo:x","count":1,"components":{"demo:data":[1,2]}},"chance":0.4}]});
        let slots:Vec<Slot>=serde_json::from_value(json!([
        {"x":0,"y":0,"width":18,"height":18,"role":"input","kind":"item","entries":["demo:a"]},
        {"x":72,"y":0,"width":18,"height":18,"role":"output","kind":"item","entries":["demo:x"],"chance":0.4}])).unwrap();
        let mut edited = slots.clone();
        edited[0].entries = vec!["demo:b".into()];
        edited[1].count = 3;
        edited[1].chance = 0.8;
        let result = patch_original(&raw, &slots, &edited, None).unwrap();
        raw["ingredients"][0]["item"] = json!("demo:b");
        raw["results"][0]["item"]["count"] = json!(3);
        raw["results"][0]["chance"] = json!(0.8);
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap(), raw);
    }

    #[test]
    fn shared_key_splits_and_shapeless_preserves_components() {
        let raw = json!({"type":"minecraft:crafting_shaped","pattern":["AA"],"key":{"A":{"item":"demo:a","extra":7}},"category":"misc","result":{"id":"demo:x","components":{"demo:data":true}}});
        let slots=normalize_crafting_slots("minecraft:crafting",serde_json::from_value(json!([{"x":0,"y":0,"width":18,"height":18,"role":"input","kind":"item","entries":["demo:a"]},{"x":18,"y":0,"width":18,"height":18,"role":"input","kind":"item","entries":["demo:a"]}])).unwrap());
        let mut edited = slots.clone();
        edited[1].entries = vec!["demo:b".into()];
        let patch = |mode| {
            serde_json::from_str::<Value>(
                &patch_original(&raw, &slots, &edited, Some(mode)).unwrap(),
            )
            .unwrap()
        };
        let shaped = patch(Kind::Shaped);
        assert_eq!(shaped["pattern"], json!(["AB"]));
        assert_eq!(shaped["key"]["A"], raw["key"]["A"]);
        let shapeless = patch(Kind::Shapeless);
        assert_eq!(
            shapeless["ingredients"][1],
            json!({"item":"demo:b","extra":7})
        );
        assert_eq!(shapeless["result"], raw["result"]);
        assert_eq!(shapeless["category"], "misc");
        assert!(shapeless.get("pattern").is_none());
    }
    fn fixture(game: &Path) -> std::io::Result<()> {
        let root = game.join(".modklin").join("dump");
        fs::create_dir_all(&root)?;
        fs::write(root.join("meta.json"), r#"{"viewer":"emi"}"#)?;
        fs::write(root.join("tags.json"), "{}")?;
        fs::write(
            root.join("categories.json"),
            r#"[{"id":"demo:drops","title":"Drops","width":160,"height":18}]"#,
        )?;
        fs::write(
            root.join("recipes.json"),
            r#"[{"id":"demo:empty","category_id":"demo:drops","height":-6,"slots":[{"x":0,"y":0,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:air"]}]},{"id":"demo:other","category_id":"demo:drops","slots":[]}]"#,
        )
    }
    #[test]
    fn prism_dump_keeps_negative_height_recipes() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path().join("minecraft");
        fixture(&game)?;
        for path in [tmp.path(), game.as_path()] {
            let dump = load(path).unwrap();
            assert_eq!(dump.game, game);
            assert!(dump.notes.is_empty());
            assert_eq!(dump.categories[0].recipes.len(), 2);
            assert_eq!(dump.categories[0].recipes[0].height, 18);
        }
        Ok(())
    }
    #[test]
    fn malformed_prism_dump_reports_path_and_tries_root() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path().join("minecraft");
        fixture(&game)?;
        let broken = game.join(".modklin").join("dump").join("recipes.json");
        fs::write(&broken, "[{}]")?;
        let error = load(tmp.path()).err().unwrap();
        assert!(
            error.contains(&broken.display().to_string())
                && error.contains("missing field")
                && error.contains("column"),
            "{error}"
        );
        assert!(
            error.contains(
                &tmp.path()
                    .join(".modklin")
                    .join("dump")
                    .join("meta.json")
                    .display()
                    .to_string()
            )
        );
        fixture(tmp.path())?;
        let dump = load(tmp.path()).unwrap();
        assert_eq!(dump.game, tmp.path());
        assert!(dump.notes[0].contains("recipes.json"));
        Ok(())
    }

    #[test]
    fn normalizes_incomplete_crafting_grid_to_nine_slots() {
        // 5-slot cross crafting recipe (e.g. Sophisticated Backpacks) + 1 output
        let cross: Vec<Slot> = serde_json::from_value(json!([
            {"role":"input","kind":"item","x":18,"y":0,"width":18,"height":18,"entries":["minecraft:string"]},
            {"role":"input","kind":"item","x":0,"y":18,"width":18,"height":18,"entries":["minecraft:leather"]},
            {"role":"input","kind":"item","x":18,"y":18,"width":18,"height":18,"entries":["minecraft:chest"]},
            {"role":"input","kind":"item","x":36,"y":18,"width":18,"height":18,"entries":["minecraft:leather"]},
            {"role":"input","kind":"item","x":18,"y":36,"width":18,"height":18,"entries":["minecraft:leather"]},
            {"role":"output","kind":"item","x":94,"y":18,"width":26,"height":26,"entries":["demo:backpack"]}
        ]))
        .unwrap();
        let normalized = normalize_crafting_slots("minecraft:crafting", cross);
        let inputs: Vec<&Slot> = normalized.iter().filter(|s| s.role == "input").collect();
        assert_eq!(inputs.len(), 9);
        // Empty corners must be filled at (0,0), (36,0), (0,36), (36,36)
        assert!(inputs[0].entries.is_empty() && inputs[0].x == 0 && inputs[0].y == 0);
        assert!(inputs[2].entries.is_empty() && inputs[2].x == 36 && inputs[2].y == 0);
        assert!(inputs[6].entries.is_empty() && inputs[6].x == 0 && inputs[6].y == 36);
        assert!(inputs[8].entries.is_empty() && inputs[8].x == 36 && inputs[8].y == 36);
        assert_eq!(inputs[4].entries, vec!["minecraft:chest"]);

        let shaped = draft("minecraft:crafting", &normalized, true);
        assert_eq!(shaped.kind, Kind::Shaped);
        assert!(shaped.ingredients[0].is_none());
        assert_eq!(shaped.ingredients[1].as_deref(), Some("minecraft:string"));
        assert_eq!(shaped.ingredients[4].as_deref(), Some("minecraft:chest"));

        let shapeless = draft("minecraft:crafting_shapeless", &normalized, true);
        assert_eq!(shapeless.kind, Kind::Shapeless);
        assert_eq!(
            shapeless.ingredients.iter().filter(|x| x.is_some()).count(),
            5
        );
    }

    #[test]
    fn detects_missing_texture_checkerboard_icons() {
        let checkerboard = crate::recipe_assets::Icon {
            width: 2,
            height: 2,
            rgba: vec![
                0, 0, 0, 255, 245, 0, 245, 255, //
                126, 0, 126, 255, 0, 0, 0, 255,
            ],
        };
        assert!(is_missing_texture_icon(&checkerboard));

        let real_icon = crate::recipe_assets::Icon {
            width: 2,
            height: 2,
            rgba: vec![
                0, 0, 0, 255, 245, 0, 245, 255, //
                10, 200, 30, 255, 0, 0, 0, 255,
            ],
        };
        assert!(!is_missing_texture_icon(&real_icon));
    }
}
