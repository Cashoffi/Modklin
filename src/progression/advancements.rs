use crate::{
    loot_tables::{self, SaveMode},
    pack_lang::{self, Entries, LocalizedText, Settings},
    recipe_assets::Source,
};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};
use zip::ZipArchive;

const MAX_JSON: u64 = 1024 * 1024;
const MAX_JAR_ENTRIES: usize = 120_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameType {
    #[default]
    Task,
    Goal,
    Challenge,
}

impl FrameType {
    pub const ALL: [Self; 3] = [Self::Task, Self::Goal, Self::Challenge];

    pub fn mc_str(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Goal => "goal",
            Self::Challenge => "challenge",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "goal" => Self::Goal,
            "challenge" => Self::Challenge,
            _ => Self::Task,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CriterionKind {
    InventoryChanged,
    ConsumeItem,
    KillEntity,
    ChangedDimension,
    Impossible,
    Tick,
    Custom,
}

impl CriterionKind {
    pub const ALL: [Self; 7] = [
        Self::InventoryChanged,
        Self::ConsumeItem,
        Self::KillEntity,
        Self::ChangedDimension,
        Self::Impossible,
        Self::Tick,
        Self::Custom,
    ];

    pub fn from_trigger(s: &str) -> Self {
        match s {
            "minecraft:inventory_changed" | "inventory_changed" => Self::InventoryChanged,
            "minecraft:consume_item" | "consume_item" => Self::ConsumeItem,
            "minecraft:player_killed_entity" | "player_killed_entity" => Self::KillEntity,
            "minecraft:changed_dimension" | "changed_dimension" => Self::ChangedDimension,
            "minecraft:impossible" | "impossible" => Self::Impossible,
            "minecraft:tick" | "tick" => Self::Tick,
            _ => Self::Custom,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CriterionEdit {
    pub key: String,
    pub kind: CriterionKind,
    pub item_id: String,
    pub entity_id: String,
    pub dimension: String,
    pub raw_json: String,
    pub show_raw: bool,
}

impl CriterionEdit {
    pub fn from_json(key: String, val: &Value) -> Self {
        let trigger = val.get("trigger").and_then(Value::as_str).unwrap_or("");
        let kind = CriterionKind::from_trigger(trigger);
        let conds = val.get("conditions").and_then(Value::as_object);
        let mut item_id = String::new();
        let mut entity_id = String::new();
        let mut dimension = "minecraft:the_nether".to_string();

        match kind {
            CriterionKind::InventoryChanged => {
                if let Some(items) = conds.and_then(|c| c.get("items")).and_then(Value::as_array)
                    && let Some(first) = items.first()
                {
                    item_id = extract_item_id(first);
                }
            }
            CriterionKind::ConsumeItem => {
                if let Some(item) = conds.and_then(|c| c.get("item")) {
                    item_id = extract_item_id(item);
                }
            }
            CriterionKind::KillEntity => {
                if let Some(entity) = conds.and_then(|c| c.get("entity"))
                    && let Some(t) = entity.get("type").and_then(Value::as_str)
                {
                    entity_id = t.to_string();
                }
            }
            CriterionKind::ChangedDimension => {
                if let Some(to) = conds.and_then(|c| c.get("to")).and_then(Value::as_str) {
                    dimension = to.to_string();
                }
            }
            _ => {}
        }

        Self {
            key,
            kind,
            item_id,
            entity_id,
            dimension,
            raw_json: serde_json::to_string_pretty(val).unwrap_or_else(|_| "{}".into()),
            show_raw: false,
        }
    }

    pub fn to_json(&self) -> Value {
        if self.kind == CriterionKind::Custom
            && let Ok(val) = serde_json::from_str::<Value>(&self.raw_json)
        {
            return val;
        }
        match self.kind {
            CriterionKind::InventoryChanged => {
                let item = if self.item_id.trim().is_empty() {
                    "minecraft:stone"
                } else {
                    self.item_id.trim()
                };
                json!({
                    "trigger": "minecraft:inventory_changed",
                    "conditions": { "items": [{ "items": item }] }
                })
            }
            CriterionKind::ConsumeItem => {
                let item = if self.item_id.trim().is_empty() {
                    "minecraft:apple"
                } else {
                    self.item_id.trim()
                };
                json!({
                    "trigger": "minecraft:consume_item",
                    "conditions": { "item": { "items": item } }
                })
            }
            CriterionKind::KillEntity => {
                let ent = if self.entity_id.trim().is_empty() {
                    "minecraft:zombie"
                } else {
                    self.entity_id.trim()
                };
                json!({
                    "trigger": "minecraft:player_killed_entity",
                    "conditions": { "entity": { "type": ent } }
                })
            }
            CriterionKind::ChangedDimension => {
                let dim = if self.dimension.trim().is_empty() {
                    "minecraft:the_nether"
                } else {
                    self.dimension.trim()
                };
                json!({
                    "trigger": "minecraft:changed_dimension",
                    "conditions": { "to": dim }
                })
            }
            CriterionKind::Impossible => json!({ "trigger": "minecraft:impossible" }),
            CriterionKind::Tick => json!({ "trigger": "minecraft:tick" }),
            CriterionKind::Custom => serde_json::from_str(&self.raw_json)
                .unwrap_or_else(|_| json!({ "trigger": "minecraft:impossible" })),
        }
    }
}

fn extract_item_id(val: &Value) -> String {
    if let Some(s) = val.get("items").and_then(Value::as_str) {
        return s.to_string();
    }
    if let Some(arr) = val.get("items").and_then(Value::as_array)
        && let Some(s) = arr.first().and_then(Value::as_str)
    {
        return s.to_string();
    }
    if let Some(s) = val.get("item").and_then(Value::as_str) {
        return s.to_string();
    }
    String::new()
}

const LANG: &str = ".modklin/advancements_lang.json";
pub fn saved_texts(root: &Path) -> io::Result<Entries> {
    pack_lang::decode(root, LANG)
}
fn key(id: &str, field: &str) -> String {
    format!("modklin.advancement.{id}.{field}")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdvText {
    pub values: LocalizedText,
    pub original: Option<Value>,
}
impl AdvText {
    pub fn new(code: &str, value: String) -> Self {
        let mut text = Self::default();
        text.values.set(code, value);
        text
    }
    fn component(&self, id: &str, field: &str) -> Value {
        if let Some(raw) = &self.original {
            return raw.clone();
        }
        if self.values.is_empty() {
            return json!("");
        }
        json!({"translate":key(id,field)})
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvDoc {
    pub id: String,
    pub source_label: String,
    pub title: AdvText,
    pub description: AdvText,
    pub icon_id: String,
    pub frame: FrameType,
    pub background: Option<String>,
    pub show_toast: bool,
    pub announce_to_chat: bool,
    pub hidden: bool,
    pub parent: String,
    pub criteria: Vec<CriterionEdit>,
    pub reward_xp: i32,
    pub reward_loot: String,
    pub reward_recipes: String,
    pub reward_function: String,
    pub disabled: bool,
    pub is_custom: bool,
    pub is_override: bool,
    pub extra: Map<String, Value>,
}

impl AdvDoc {
    pub fn to_json(&self, is_1_21: bool) -> Value {
        let mut obj = self.extra.clone();
        if self.parent.trim().is_empty() {
            obj.remove("parent");
        } else {
            obj.insert("parent".into(), Value::String(self.parent.trim().into()));
        }

        let icon_val = if is_1_21 {
            json!({ "id": self.icon_id })
        } else {
            json!({ "item": self.icon_id })
        };
        let mut display = Map::new();
        display.insert("title".into(), self.title.component(&self.id, "title"));
        display.insert(
            "description".into(),
            self.description.component(&self.id, "description"),
        );
        display.insert("icon".into(), icon_val);
        display.insert("frame".into(), Value::String(self.frame.mc_str().into()));
        if let Some(bg) = &self.background {
            display.insert("background".into(), Value::String(bg.clone()));
        }
        display.insert("show_toast".into(), Value::Bool(self.show_toast));
        display.insert(
            "announce_to_chat".into(),
            Value::Bool(self.announce_to_chat),
        );
        display.insert("hidden".into(), Value::Bool(self.hidden || self.disabled));
        obj.insert("display".into(), Value::Object(display));

        let mut crit_map = Map::new();
        if self.disabled {
            crit_map.insert(
                "disabled_by_modklin".into(),
                json!({ "trigger": "minecraft:impossible" }),
            );
        } else if self.criteria.is_empty() {
            crit_map.insert(
                "manual".into(),
                json!({ "trigger": "minecraft:impossible" }),
            );
        } else {
            for c in &self.criteria {
                let k = if c.key.trim().is_empty() {
                    "req"
                } else {
                    c.key.trim()
                };
                crit_map.insert(k.to_string(), c.to_json());
            }
        }
        obj.insert("criteria".into(), Value::Object(crit_map));

        let mut rewards = Map::new();
        if self.reward_xp > 0 {
            rewards.insert("experience".into(), json!(self.reward_xp));
        }
        let loot: Vec<Value> = split_csv(&self.reward_loot);
        if !loot.is_empty() {
            rewards.insert("loot".into(), Value::Array(loot));
        }
        let recipes: Vec<Value> = split_csv(&self.reward_recipes);
        if !recipes.is_empty() {
            rewards.insert("recipes".into(), Value::Array(recipes));
        }
        if !self.reward_function.trim().is_empty() {
            rewards.insert(
                "function".into(),
                Value::String(self.reward_function.trim().into()),
            );
        }
        if rewards.is_empty() {
            obj.remove("rewards");
        } else {
            obj.insert("rewards".into(), Value::Object(rewards));
        }

        Value::Object(obj)
    }
}

fn split_csv(s: &str) -> Vec<Value> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| Value::String(x.to_string()))
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct AdvScan {
    pub settings: Settings,
    pub positions: HashMap<String, [f32; 2]>,
    pub local_ids: HashSet<String>,
    pub docs: HashMap<String, AdvDoc>,
    pub originals: HashMap<String, AdvDoc>,
    pub tabs: Vec<String>,
}

pub fn scan_sources(
    assets: &Source,
    jar_paths: &[String],
    project_root: &Path,
    mode: SaveMode,
) -> AdvScan {
    let settings = Settings::load(project_root).unwrap_or_default();
    let mut translations = Translations {
        settings: &settings,
        entries: Entries::new(),
    };
    let mut sources: Vec<(PathBuf, String)> = Vec::new();
    if let Some(client) = &assets.client {
        sources.push((client.clone(), "Minecraft".to_string()));
    }
    for rel in jar_paths {
        let full = assets.game.join(rel);
        if full.is_file() {
            let label = jar_mod_label(&full).unwrap_or_else(|| "Mod".into());
            sources.push((full, label));
        }
    }

    for (path, _) in &sources {
        collect_lang_from_jar(path, &mut translations);
    }
    let mut originals: HashMap<String, AdvDoc> = HashMap::new();
    for (path, label) in &sources {
        collect_adv_from_jar(path, label, &translations, &mut originals);
    }

    let mut docs = originals.clone();
    // Overlay local overrides from Modklin pack
    let pack = pack_root(project_root, mode);
    for folder in ["advancement", "advancements"] {
        let data_dir = pack.join("data");
        if data_dir.is_dir() {
            collect_adv_from_fs(&data_dir, folder, &originals, &translations, &mut docs);
        }
    }

    let stored = saved_texts(project_root).unwrap_or_default();
    for doc in docs.values_mut() {
        for (field, text) in [
            ("title", &mut doc.title),
            ("description", &mut doc.description),
        ] {
            let k = key(&doc.id, field);
            if text.original.as_ref().and_then(|v| v["translate"].as_str()) == Some(&k)
                && let Some(values) = stored.get(&k)
            {
                text.values = values.clone();
                text.original = None;
            }
        }
    }
    let mut tabs: Vec<String> = docs
        .values()
        .filter(|d| d.parent.is_empty() && d.background.is_some())
        .map(|d| d.id.clone())
        .collect();
    tabs.sort_by(|a, b| {
        let ta = docs
            .get(a)
            .map(|d| settings.display(&d.title.values))
            .unwrap_or(a);
        let tb = docs
            .get(b)
            .map(|d| settings.display(&d.title.values))
            .unwrap_or(b);
        ta.cmp(tb).then_with(|| a.cmp(b))
    });

    let positions = load_positions(project_root).unwrap_or_default();
    let local_ids = docs
        .values()
        .filter(|d| d.is_custom || d.is_override)
        .map(|d| d.id.clone())
        .collect();
    AdvScan {
        settings,
        positions,
        local_ids,
        docs,
        originals,
        tabs,
    }
}

fn jar_mod_label(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_str()?;
    let short = name.split(['-', '_']).next().unwrap_or(name);
    let mut chars = short.chars();
    let first = chars.next()?;
    Some(format!("{}{}", first.to_uppercase(), chars.as_str()))
}

struct Translations<'a> {
    settings: &'a Settings,
    entries: Entries,
}
fn collect_lang_from_jar(path: &Path, out: &mut Translations<'_>) {
    let mut remaining = 32 * 1024 * 1024;
    let Ok(file) = File::open(path) else {
        return;
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return;
    };
    let len = zip.len().min(MAX_JAR_ENTRIES);
    for i in 0..len {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        let name = entry.name().to_string();
        let Some((_, file)) = name.rsplit_once("/lang/") else {
            continue;
        };
        let Some(code) = file.strip_suffix(".json") else {
            continue;
        };
        if !name.starts_with("assets/") || !out.settings.locales.iter().any(|c| c == code) {
            continue;
        }
        if entry.size() > 4 * MAX_JSON || entry.size() > remaining {
            continue;
        }
        let mut raw = String::new();
        remaining -= entry.size();
        if entry
            .by_ref()
            .take(4 * MAX_JSON + 1)
            .read_to_string(&mut raw)
            .is_ok()
            && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw)
        {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    out.entries.entry(k).or_default().set(code, s.to_string());
                }
            }
        }
    }
}

fn collect_adv_from_jar(
    path: &Path,
    label: &str,
    lang: &Translations<'_>,
    out: &mut HashMap<String, AdvDoc>,
) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return;
    };
    let len = zip.len().min(MAX_JAR_ENTRIES);
    for i in 0..len {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        let name = entry.name().to_string();
        if let Some(id) = parse_adv_jar_path(&name) {
            if entry.size() > MAX_JSON {
                continue;
            }
            let mut buf = Vec::new();
            if (&mut entry)
                .take(MAX_JSON + 1)
                .read_to_end(&mut buf)
                .is_ok()
                && buf.len() as u64 <= MAX_JSON
                && let Ok(val) = serde_json::from_slice::<Value>(&buf)
                && let Some(doc) = parse_adv_doc(id, label, &val, lang, false, false)
            {
                out.insert(doc.id.clone(), doc);
            }
        }
    }
}

fn parse_adv_jar_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix("data/")?;
    let (ns, tail) = rest.split_once('/')?;
    let rel = tail
        .strip_prefix("advancement/")
        .or_else(|| tail.strip_prefix("advancements/"))?;
    let stem = rel.strip_suffix(".json")?;
    if stem.starts_with("recipes/") || stem == "root" && ns == "modklin" {
        return None;
    }
    Some(format!("{ns}:{stem}"))
}

fn collect_adv_from_fs(
    data_dir: &Path,
    folder: &str,
    originals: &HashMap<String, AdvDoc>,
    lang: &Translations<'_>,
    out: &mut HashMap<String, AdvDoc>,
) {
    let Ok(namespaces) = fs::read_dir(data_dir) else {
        return;
    };
    for ns_entry in namespaces.flatten() {
        let ns_path = ns_entry.path();
        if !ns_path.is_dir() {
            continue;
        }
        let Some(ns) = ns_path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let adv_root = ns_path.join(folder);
        if adv_root.is_dir() {
            walk_adv_fs(&adv_root, &adv_root, ns, originals, lang, out);
        }
    }
}

fn walk_adv_fs(
    root: &Path,
    dir: &Path,
    ns: &str,
    originals: &HashMap<String, AdvDoc>,
    lang: &Translations<'_>,
    out: &mut HashMap<String, AdvDoc>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p
            .symlink_metadata()
            .is_ok_and(|m| crate::config_files::regular(&m))
        {
            continue;
        }
        if p.is_dir() {
            walk_adv_fs(root, &p, ns, originals, lang, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("json")
            && let Ok(rel) = p.strip_prefix(root)
            && let Some(rel_str) = rel.to_str()
        {
            let stem = rel_str.replace('\\', "/");
            let stem = stem.strip_suffix(".json").unwrap_or(&stem);
            if ns == "modklin" && stem == "starter_kit" {
                continue;
            }
            let id = format!("{ns}:{stem}");
            if let Ok(raw) = fs::read_to_string(&p)
                && let Ok(val) = serde_json::from_str::<Value>(&raw)
            {
                let is_override = originals.contains_key(&id);
                let is_custom = !is_override && ns == "modklin";
                let source_label = originals
                    .get(&id)
                    .map(|d| d.source_label.clone())
                    .unwrap_or_else(|| "Modklin".into());
                if let Some(doc) =
                    parse_adv_doc(id, &source_label, &val, lang, is_custom, is_override)
                {
                    out.insert(doc.id.clone(), doc);
                }
            }
        }
    }
}

fn resolve_text(val: Option<&Value>, lang: &Translations<'_>) -> AdvText {
    let Some(v) = val else {
        return AdvText::default();
    };
    let mut text = AdvText {
        original: Some(v.clone()),
        ..Default::default()
    };
    if let Some(k) = v["translate"].as_str() {
        text.values = lang.entries.get(k).cloned().unwrap_or_default();
    } else if let Some(s) = v.as_str().or_else(|| v["text"].as_str()) {
        text.values.set(&lang.settings.active_locale, s.into());
    } else if let Some(arr) = v.as_array() {
        for part in arr {
            let child = resolve_text(Some(part), lang);
            for code in &lang.settings.locales {
                let s = child.values.get(code);
                if !s.is_empty() {
                    text.values
                        .set(code, format!("{}{s}", text.values.get(code)))
                }
            }
        }
    }
    text
}

fn parse_adv_doc(
    id: String,
    source_label: &str,
    val: &Value,
    lang: &Translations<'_>,
    is_custom: bool,
    is_override: bool,
) -> Option<AdvDoc> {
    let obj = val.as_object()?;
    let display = obj.get("display")?.as_object()?;
    let title = resolve_text(display.get("title"), lang);
    let description = resolve_text(display.get("description"), lang);
    let icon_obj = display.get("icon").and_then(Value::as_object);
    let icon_id = icon_obj
        .and_then(|i| i.get("id").or_else(|| i.get("item")))
        .and_then(Value::as_str)
        .unwrap_or("minecraft:book")
        .to_string();
    let frame = display
        .get("frame")
        .and_then(Value::as_str)
        .map(FrameType::from_str)
        .unwrap_or(FrameType::Task);
    let background = display
        .get("background")
        .and_then(Value::as_str)
        .map(String::from);
    let show_toast = display
        .get("show_toast")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let announce_to_chat = display
        .get("announce_to_chat")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let hidden = display
        .get("hidden")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let parent = obj
        .get("parent")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut criteria = Vec::new();
    let mut disabled = false;
    if let Some(crit_map) = obj.get("criteria").and_then(Value::as_object) {
        if crit_map.contains_key("disabled_by_modklin") {
            disabled = true;
        } else {
            for (k, v) in crit_map {
                criteria.push(CriterionEdit::from_json(k.clone(), v));
            }
        }
    }

    let rewards = obj.get("rewards").and_then(Value::as_object);
    let reward_xp = rewards
        .and_then(|r| r.get("experience"))
        .and_then(Value::as_i64)
        .unwrap_or(0) as i32;
    let reward_loot = rewards
        .and_then(|r| r.get("loot"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let reward_recipes = rewards
        .and_then(|r| r.get("recipes"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let reward_function = rewards
        .and_then(|r| r.get("function"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut extra = obj.clone();
    for k in ["parent", "display", "criteria", "rewards"] {
        extra.remove(k);
    }

    Some(AdvDoc {
        id,
        source_label: source_label.to_string(),
        title,
        description,
        icon_id,
        frame,
        background,
        show_toast,
        announce_to_chat,
        hidden,
        parent,
        criteria,
        reward_xp,
        reward_loot,
        reward_recipes,
        reward_function,
        disabled,
        is_custom,
        is_override,
        extra,
    })
}

pub fn pack_root(project_root: &Path, mode: SaveMode) -> PathBuf {
    match mode {
        SaveMode::KubeJs => project_root.join("kubejs"),
        SaveMode::Paxi => project_root.join("config/paxi/datapacks/Modklin"),
        SaveMode::Datapack => project_root.join("datapacks/Modklin"),
    }
}

pub fn output_rel_dir(mode: SaveMode) -> &'static str {
    match mode {
        SaveMode::KubeJs => "kubejs/data",
        SaveMode::Paxi => "config/paxi/datapacks/Modklin",
        SaveMode::Datapack => "datapacks/Modklin",
    }
}

fn adv_folder(minecraft: &str) -> &'static str {
    if loot_tables::loot_folder(Some(minecraft)) == "loot_table" {
        "advancement"
    } else {
        "advancements"
    }
}

const LAYOUT: &str = ".modklin/advancements_layout.json";

pub fn load_positions(root: &Path) -> io::Result<HashMap<String, [f32; 2]>> {
    let Some(path) = crate::tooltips::existing_safe_path(root, LAYOUT)? else {
        return Ok(HashMap::new());
    };
    let file = File::open(path)?;
    if file.metadata()?.len() > 4 * MAX_JSON {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_reader(file.take(4 * MAX_JSON))?)
}

pub fn save_positions(root: &Path, positions: &HashMap<String, [f32; 2]>) -> io::Result<()> {
    crate::tooltips::existing_safe_path(root, LAYOUT)?;
    let bytes = serde_json::to_vec_pretty(positions)?;
    if bytes.len() as u64 > 4 * MAX_JSON {
        return Err(io::ErrorKind::InvalidData.into());
    }
    crate::loot_rules::write_file(&root.join(LAYOUT), &bytes)
}

fn parse_namespaced_path(id: &str) -> Option<(&str, &str)> {
    crate::recipes::valid_id(id)
        .then(|| id.split_once(':'))
        .flatten()
}

pub fn save_changes(
    project_root: &Path,
    mode: SaveMode,
    minecraft: &str,
    modified: &[AdvDoc],
    removed_ids: &HashSet<String>,
    settings: &Settings,
) -> io::Result<()> {
    let pack = pack_root(project_root, mode);
    let is_1_21 = loot_tables::loot_folder(Some(minecraft)) == "loot_table";
    let folder = adv_folder(minecraft);

    for id in removed_ids.iter().chain(modified.iter().map(|d| &d.id)) {
        let (ns, path) = parse_namespaced_path(id).ok_or(io::ErrorKind::InvalidInput)?;
        let target = pack
            .join("data")
            .join(ns)
            .join(folder)
            .join(format!("{path}.json"));
        let rel = target
            .strip_prefix(project_root)
            .map_err(io::Error::other)?
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        crate::tooltips::existing_safe_path(project_root, &rel)?;
    }
    let mut entries = saved_texts(project_root)?;
    let mut changes = pack_lang::Changes::new();
    let mut stage = |target: PathBuf, bytes: Vec<u8>| -> io::Result<()> {
        let rel = target
            .strip_prefix(project_root)
            .map_err(io::Error::other)?
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let old = pack_lang::read(project_root, &rel)?;
        if !bytes.is_empty() || old.is_some() {
            changes.push((target, bytes, old))
        }
        Ok(())
    };
    if !modified.is_empty() && mode != SaveMode::KubeJs && !pack.join("pack.mcmeta").try_exists()? {
        stage(
            pack.join("pack.mcmeta"),
            serde_json::to_vec_pretty(
                &json!({"pack":{"pack_format":if is_1_21{48}else{15},"description":"Modklin generated advancements"}}),
            )?,
        )?;
    }
    for (id, doc) in modified
        .iter()
        .map(|d| (&d.id, Some(d)))
        .chain(removed_ids.iter().map(|id| (id, None)))
    {
        let (ns, path) = parse_namespaced_path(id).ok_or(io::ErrorKind::InvalidInput)?;
        let target = pack
            .join("data")
            .join(ns)
            .join(folder)
            .join(format!("{path}.json"));
        for field in ["title", "description"] {
            entries.remove(&key(id, field));
        }
        let mut bytes = Vec::new();
        if let Some(d) = doc {
            for (field, text) in [("title", &d.title), ("description", &d.description)] {
                if text.original.is_none() && !text.values.is_empty() {
                    entries.insert(key(id, field), text.values.clone());
                }
            }
            bytes = serde_json::to_vec_pretty(&d.to_json(is_1_21))?;
        }
        stage(target, bytes)?;
    }
    stage(
        project_root.join(LANG),
        serde_json::to_vec_pretty(&entries)?,
    )?;
    if mode == SaveMode::KubeJs {
        return pack_lang::sync_modklin_lang_files(
            project_root,
            settings,
            pack_lang::Export {
                advancements: Some(entries),
                changes,
                ..Default::default()
            },
        );
    }
    // A data pack cannot provide client language files.
    let resources = project_root.join("resourcepacks/modklin_advancements");
    if !entries.is_empty() || resources.exists() {
        let format = match crate::mc_version_profile::parse_version(minecraft).map(|v| v.1) {
            Some(12) => 3,
            Some(16) => 6,
            Some(17) => 7,
            Some(18) => 8,
            Some(19) => 9,
            Some(20) => 15,
            _ => 34,
        };
        stage(
            resources.join("pack.mcmeta"),
            serde_json::to_vec_pretty(
                &json!({"pack":{"pack_format":format,"description":"Modklin Advancements"}}),
            )?,
        )?;
        let order = settings
            .locales
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        for code in &settings.locales {
            if !pack_lang::valid(code) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let mut map = Map::new();
            for (k, v) in &entries {
                let value = if code == "en_us" && !v.has_locale(code) {
                    v.first_non_empty(&order).map_or("", |(_, s)| s)
                } else {
                    v.get(code)
                };
                if !value.trim().is_empty() {
                    map.insert(k.clone(), json!(value));
                }
            }
            if format == 3 {
                let mut data = String::from("\n");
                for (key, value) in map {
                    let value = value
                        .as_str()
                        .unwrap_or_default()
                        .replace('\r', "")
                        .replace('\n', "\\n");
                    data.push_str(&format!("{key}={value}\n"));
                }
                stage(
                    resources.join(format!("assets/modklin/lang/{code}.lang")),
                    data.into_bytes(),
                )?;
            } else {
                stage(
                    resources.join(format!("assets/modklin/lang/{code}.json")),
                    serde_json::to_vec_pretty(&map)?,
                )?;
            }
        }
    }
    settings.stage_settings(project_root, &mut changes)?;
    pack_lang::commit(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn multilingual_advancements_round_trip() -> io::Result<()> {
        for mode in [SaveMode::KubeJs, SaveMode::Datapack, SaveMode::Paxi] {
            let tmp = tempfile::tempdir()?;
            let root = tmp.path();
            let mut settings = Settings::default();
            settings.include("de_de");
            let id = "modklin:chapter/root";
            let source = json!({"display":{"title":{"translate":"example.title","color":"red"},"description":"Start","icon":{"id":"minecraft:book"},"background":"example:bg"},"criteria":{"tick":{"trigger":"minecraft:tick"}}});
            let mut title = AdvText::new("ru_ru", "Начало".into());
            title.values.set("en_us", "Beginning".into());
            let translations = Translations {
                settings: &settings,
                entries: Entries::from([("example.title".into(), title.values.clone())]),
            };
            let mut doc =
                parse_adv_doc(id.into(), "Modklin", &source, &translations, true, false).unwrap();
            assert_eq!(
                doc.to_json(true)["display"]["title"],
                source["display"]["title"]
            );
            assert_eq!(doc.title.values, title.values);
            doc.title = title;
            doc.description = AdvText::new("ru_ru", "Первая строка\nВторая".into());
            let save = |docs: &[AdvDoc], removed: &HashSet<String>| {
                save_changes(root, mode, "1.21.1", docs, removed, &settings)
            };
            save(std::slice::from_ref(&doc), &HashSet::new())?;
            let read = |path: PathBuf| -> io::Result<Value> {
                Ok(serde_json::from_slice(&fs::read(path)?)?)
            };
            let json =
                read(pack_root(root, mode).join("data/modklin/advancement/chapter/root.json"))?;
            let k = key(id, "title");
            let desc = key(id, "description");
            assert_eq!(json["display"]["title"]["translate"], k);
            let assets = Source {
                game: root.into(),
                client: None,
                asset_sources: Default::default(),
            };
            let scan = scan_sources(&assets, &[], root, mode);
            assert_eq!(scan.docs[id].title, doc.title);
            assert_eq!(scan.docs[id].description, doc.description);
            let base = if mode == SaveMode::KubeJs {
                pack_lang::sync_modklin_lang_files(root, &settings, Default::default())?;
                root.join("kubejs")
            } else {
                root.join("resourcepacks/modklin_advancements")
            }
            .join("assets/modklin/lang");
            let en = read(base.join("en_us.json"))?;
            assert_eq!(en[&k], "Beginning");
            assert_eq!(en[&desc], "Первая строка\nВторая");
            assert_eq!(read(base.join("ru_ru.json"))?[&k], "Начало");
            if base.join("de_de.json").exists() {
                assert!(read(base.join("de_de.json"))?.get(&k).is_none())
            }
            save(&[], &HashSet::from([id.into()]))?;
            assert!(saved_texts(root)?.is_empty());
            if base.join("en_us.json").exists() {
                assert!(read(base.join("en_us.json"))?.get(&k).is_none())
            }
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_removal_paths_before_writing() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        for id in [
            "../outside:root",
            "modklin:../root",
            "modklin:other:root",
            "modklin:/root",
        ] {
            let removed = HashSet::from([id.to_string()]);
            assert!(
                save_changes(
                    tmp.path(),
                    SaveMode::Datapack,
                    "1.21.1",
                    &[],
                    &removed,
                    &Settings::default()
                )
                .is_err()
            );
        }
        assert_eq!(fs::read_dir(tmp.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn scans_jar_saves_override_and_reverts() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("mods"))?;
        let jar_path = root.join("mods/test.jar");
        let file = File::create(&jar_path)?;
        let mut zip = zip::ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        zip.start_file("assets/minecraft/lang/ru_ru.json", opts)?;
        zip.write_all(br#"{"advancements.story.root.title":"Minecraft"}"#)?;
        zip.start_file("data/minecraft/advancement/story/root.json", opts)?;
        zip.write_all(
            br#"{
                "display": {
                    "icon": {"id": "minecraft:grass_block"},
                    "title": {"translate": "advancements.story.root.title"},
                    "description": "Start",
                    "background": "minecraft:textures/gui/advancements/backgrounds/stone.png"
                },
                "criteria": {"crafting_table": {"trigger": "minecraft:inventory_changed"}}
            }"#,
        )?;
        zip.finish()?;

        let assets = Source {
            game: root.to_path_buf(),
            asset_sources: Default::default(),
            client: None,
        };
        let scan = scan_sources(
            &assets,
            &["mods/test.jar".to_string()],
            root,
            SaveMode::Datapack,
        );
        assert_eq!(scan.tabs, vec!["minecraft:story/root".to_string()]);
        let mut doc = scan.docs.get("minecraft:story/root").unwrap().clone();
        assert_eq!(doc.title.values.get("ru_ru"), "Minecraft");

        doc.title = AdvText::new("ru_ru", "Custom MC".into());
        save_changes(
            root,
            SaveMode::Datapack,
            "1.21.1",
            &[doc],
            &HashSet::new(),
            &Settings::default(),
        )?;
        let override_path =
            root.join("datapacks/Modklin/data/minecraft/advancement/story/root.json");
        assert!(override_path.is_file());

        let removed = HashSet::from(["minecraft:story/root".to_string()]);
        save_changes(
            root,
            SaveMode::Datapack,
            "1.21.1",
            &[],
            &removed,
            &Settings::default(),
        )?;
        assert!(!override_path.exists());
        Ok(())
    }
}
