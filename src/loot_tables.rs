use crate::{
    config_files::regular,
    project::{Project, has_mod},
    recipe_assets,
    recipes::valid_id,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_JSON: u64 = 512 * 1024;
const MAX_LOCAL_FILES: usize = 5_000;
const MAX_DEPTH: usize = 12;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub enum Category {
    #[default]
    Mobs,
    Blocks,
    Chests,
    Other,
    Edited,
}

impl Category {
    pub const ALL: [Self; 5] = [
        Self::Mobs,
        Self::Blocks,
        Self::Chests,
        Self::Other,
        Self::Edited,
    ];
}

pub fn classify(id: &str) -> Category {
    let path = id.split_once(':').map_or(id, |(_, rest)| rest);
    if path.starts_with("entities/") {
        Category::Mobs
    } else if path.starts_with("blocks/") {
        Category::Blocks
    } else if path.starts_with("chests/") {
        Category::Chests
    } else {
        Category::Other
    }
}

pub fn display_id(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveMode {
    KubeJs,
    Paxi,
    Datapack,
}

pub fn save_mode(project: &Project) -> SaveMode {
    if has_mod(project, "kubejs") {
        SaveMode::KubeJs
    } else if has_mod(project, "paxi") {
        SaveMode::Paxi
    } else {
        SaveMode::Datapack
    }
}

pub fn loot_folder(minecraft: Option<&str>) -> &'static str {
    let Some(version) = minecraft else {
        return "loot_table";
    };
    let mut parts = version.split('.');
    let major = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    let minor = parts
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(21);
    if (major, minor) >= (1, 21) {
        "loot_table"
    } else {
        "loot_tables"
    }
}

pub fn save_relative_path(mode: SaveMode, minecraft: Option<&str>, id: &str) -> io::Result<String> {
    if !valid_id(id) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (namespace, path) = id.split_once(':').unwrap();
    let folder = loot_folder(minecraft);
    let prefix = match mode {
        SaveMode::KubeJs => "kubejs/data",
        SaveMode::Paxi => "config/paxi/datapacks/modklin/data",
        SaveMode::Datapack => "datapacks/modklin/data",
    };
    Ok(format!("{prefix}/{namespace}/{folder}/{path}.json"))
}

pub fn local_overrides(root: &Path) -> BTreeMap<String, String> {
    let mut overrides = BTreeMap::new();
    let mut remaining = MAX_LOCAL_FILES;
    if let Some(kubejs_data) = safe_dir(root, "kubejs/data") {
        scan_data_dir(&kubejs_data, "kubejs/data", &mut remaining, &mut overrides);
    }
    for pack_root in ["config/paxi/datapacks", "datapacks"] {
        let Some(packs_dir) = safe_dir(root, pack_root) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(&packs_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if remaining == 0 {
                break;
            }
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
            if !regular(&meta) || !meta.is_dir() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let data = entry.path().join("data");
            let Ok(data_meta) = data.symlink_metadata() else {
                continue;
            };
            if regular(&data_meta) && data_meta.is_dir() {
                let prefix = format!("{pack_root}/{name}/data");
                scan_data_dir(&data, &prefix, &mut remaining, &mut overrides);
            }
        }
    }
    overrides
}

fn safe_dir(root: &Path, relative: &str) -> Option<PathBuf> {
    let mut current = root.to_path_buf();
    for part in relative.split('/') {
        current.push(part);
        let meta = current.symlink_metadata().ok()?;
        if !regular(&meta) || !meta.is_dir() {
            return None;
        }
    }
    Some(current)
}

fn scan_data_dir(
    data_dir: &Path,
    prefix: &str,
    remaining: &mut usize,
    out: &mut BTreeMap<String, String>,
) {
    let Ok(namespaces) = fs::read_dir(data_dir) else {
        return;
    };
    for entry in namespaces.flatten() {
        if *remaining == 0 {
            return;
        }
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !regular(&meta) || !meta.is_dir() {
            continue;
        }
        let Some(namespace) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        for folder in ["loot_table", "loot_tables"] {
            let loot_dir = entry.path().join(folder);
            let Ok(loot_meta) = loot_dir.symlink_metadata() else {
                continue;
            };
            if regular(&loot_meta) && loot_meta.is_dir() {
                let base_rel = format!("{prefix}/{namespace}/{folder}");
                walk_loot(&loot_dir, &namespace, "", &base_rel, 0, remaining, out);
            }
        }
    }
}

fn walk_loot(
    dir: &Path,
    namespace: &str,
    subpath: &str,
    rel_prefix: &str,
    depth: usize,
    remaining: &mut usize,
    out: &mut BTreeMap<String, String>,
) {
    if depth >= MAX_DEPTH || *remaining == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *remaining == 0 {
            return;
        }
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !regular(&meta) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if meta.is_dir() {
            let next_sub = if subpath.is_empty() {
                name.clone()
            } else {
                format!("{subpath}/{name}")
            };
            let next_rel = format!("{rel_prefix}/{name}");
            walk_loot(
                &entry.path(),
                namespace,
                &next_sub,
                &next_rel,
                depth + 1,
                remaining,
                out,
            );
        } else if meta.is_file()
            && let Some(stem) = name.strip_suffix(".json")
        {
            *remaining -= 1;
            let table_path = if subpath.is_empty() {
                stem.to_owned()
            } else {
                format!("{subpath}/{stem}")
            };
            let id = format!("{namespace}:{table_path}");
            if valid_id(&id) {
                out.insert(id, format!("{rel_prefix}/{name}"));
            }
        }
    }
}

pub fn load_table(
    root: Option<&Path>,
    assets: &recipe_assets::Source,
    id: &str,
    local_path: Option<&str>,
    registry_source: Option<&str>,
) -> io::Result<String> {
    if let (Some(root), Some(rel)) = (root, local_path) {
        let mut path = root.to_path_buf();
        for part in rel.split('/') {
            if part.is_empty() || matches!(part, "." | "..") || part.contains(['\\', ':']) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            path.push(part);
            let meta = path.symlink_metadata()?;
            if !regular(&meta) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
        }
        let file = File::open(&path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > MAX_JSON {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_JSON + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_JSON {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let value: Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
        return serde_json::to_string_pretty(&value).map_err(io::Error::other);
    }
    if let Some(source) = registry_source {
        return assets.loot_table(source, id);
    }
    Err(io::ErrorKind::NotFound.into())
}

pub fn save_table(
    root: &Path,
    mode: SaveMode,
    minecraft: Option<&str>,
    id: &str,
    raw_json: &str,
) -> io::Result<String> {
    if raw_json.len() as u64 > MAX_JSON {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let value: Value = serde_json::from_str(raw_json)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if !value.is_object() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Loot table must be a JSON object",
        ));
    }
    let formatted = serde_json::to_string_pretty(&value).map_err(io::Error::other)?;
    let relative = save_relative_path(mode, minecraft, id)?;
    let target = prepare_safe_path(root, &relative)?;
    if matches!(mode, SaveMode::Paxi | SaveMode::Datapack) {
        let pack_rel = match mode {
            SaveMode::Paxi => "config/paxi/datapacks/modklin/pack.mcmeta",
            SaveMode::Datapack => "datapacks/modklin/pack.mcmeta",
            SaveMode::KubeJs => unreachable!(),
        };
        let pack_path = prepare_safe_path(root, pack_rel)?;
        if !pack_path.exists() {
            let pack_format = if loot_folder(minecraft) == "loot_table" {
                48
            } else {
                15
            };
            let mcmeta = serde_json::to_string_pretty(&json!({
                "pack": {
                    "pack_format": pack_format,
                    "description": "Modklin loot tables"
                }
            }))
            .map_err(io::Error::other)?;
            let mut file = File::create(pack_path)?;
            file.write_all(mcmeta.as_bytes())?;
            file.write_all(b"\n")?;
        }
    }
    let mut file = File::create(target)?;
    file.write_all(formatted.as_bytes())?;
    file.write_all(b"\n")?;
    Ok(relative)
}

pub fn remove_override(root: &Path, relative: &str) -> io::Result<()> {
    let base_parts = if relative.starts_with("kubejs/data/") {
        2usize
    } else if relative.starts_with("config/paxi/datapacks/") {
        3
    } else if relative.starts_with("datapacks/") {
        1
    } else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    if !relative.ends_with(".json") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut current = root.to_path_buf();
    let mut parts = Vec::new();
    for part in relative.split('/') {
        if part.is_empty() || matches!(part, "." | "..") || part.contains(['\\', ':']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        current.push(part);
        let meta = current.symlink_metadata()?;
        if !regular(&meta) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        parts.push((current.clone(), meta));
    }
    let Some((file_path, file_meta)) = parts.pop() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    if !file_meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    fs::remove_file(&file_path)?;
    // Prune empty subdirectories inside the override root without touching root folders.
    for (dir_path, dir_meta) in parts.into_iter().skip(base_parts).rev() {
        if dir_meta.is_dir() && fs::remove_dir(dir_path).is_err() {
            break;
        }
    }
    Ok(())
}

fn prepare_safe_path(root: &Path, relative: &str) -> io::Result<PathBuf> {
    let mut current = root.to_path_buf();
    let parts: Vec<_> = relative.split('/').collect();
    let Some((file_name, dirs)) = parts.split_last() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    for dir in dirs {
        if dir.is_empty() || matches!(*dir, "." | "..") || dir.contains(['\\', ':']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        current.push(dir);
        match current.symlink_metadata() {
            Ok(meta) => {
                if !regular(&meta) || !meta.is_dir() {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
            }
            Err(error) => return Err(error),
        }
    }
    if file_name.is_empty() || matches!(*file_name, "." | "..") || file_name.contains(['\\', ':']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    current.push(file_name);
    if let Ok(meta) = current.symlink_metadata()
        && (!regular(&meta) || meta.is_dir())
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(current)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Item(String),
    Tag(String),
    Empty,
    Other(String),
}

#[derive(Clone, Debug)]
pub struct LootEntry {
    pub kind: EntryKind,
    pub weight: i64,
    pub count_min: i64,
    pub count_max: i64,
}

#[derive(Clone, Debug)]
pub struct LootPool {
    pub rolls_min: i64,
    pub rolls_max: i64,
    pub chance_pct: f64,
    pub entries: Vec<LootEntry>,
}

#[derive(Clone, Debug)]
pub struct ParsedTable {
    pub pools: Vec<LootPool>,
}

fn read_number_range(value: Option<&Value>, default: i64) -> (i64, i64) {
    match value {
        Some(Value::Number(num)) => {
            let v = num
                .as_i64()
                .or_else(|| num.as_f64().map(|f| f.round() as i64))
                .unwrap_or(default);
            (v, v)
        }
        Some(Value::Object(map)) => {
            let min = map
                .get("min")
                .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64)))
                .unwrap_or(default);
            let max = map
                .get("max")
                .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64)))
                .unwrap_or(min);
            (min.min(max), min.max(max))
        }
        _ => (default, default),
    }
}

fn range_value(min: i64, max: i64) -> Value {
    let lo = min.min(max);
    let hi = min.max(max);
    if lo == hi {
        json!(lo)
    } else {
        json!({
            "type": "minecraft:uniform",
            "min": lo,
            "max": hi,
        })
    }
}

fn same_mc_id(value: Option<&Value>, expected_path: &str) -> bool {
    let Some(raw) = value.and_then(Value::as_str) else {
        return false;
    };
    raw == expected_path || raw == format!("minecraft:{expected_path}")
}

pub fn parse_table(value: &Value) -> Option<ParsedTable> {
    let Value::Object(root) = value else {
        return None;
    };
    let pools_raw = match root.get("pools") {
        Some(Value::Array(list)) => list.as_slice(),
        None => &[],
        _ => return None,
    };
    let mut pools = Vec::with_capacity(pools_raw.len());
    for pool in pools_raw {
        let Value::Object(pool_map) = pool else {
            continue;
        };
        let (rolls_min, rolls_max) = read_number_range(pool_map.get("rolls"), 1);
        let chance_pct = pool_map
            .get("conditions")
            .and_then(Value::as_array)
            .and_then(|conds| {
                conds.iter().find_map(|cond| {
                    let obj = cond.as_object()?;
                    if same_mc_id(obj.get("condition"), "random_chance") {
                        obj.get("chance")
                            .and_then(Value::as_f64)
                            .map(|c| (c * 100.0).clamp(0.0, 100.0))
                    } else {
                        None
                    }
                })
            })
            .unwrap_or(100.0);

        let mut entries = Vec::new();
        if let Some(Value::Array(raw_entries)) = pool_map.get("entries") {
            for entry in raw_entries {
                let Some(entry_map) = entry.as_object() else {
                    continue;
                };
                let entry_type = entry_map
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("minecraft:item");
                let kind = if same_mc_id(Some(&Value::String(entry_type.into())), "item") {
                    EntryKind::Item(
                        entry_map
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    )
                } else if same_mc_id(Some(&Value::String(entry_type.into())), "tag") {
                    let raw = entry_map.get("name").and_then(Value::as_str).unwrap_or("");
                    EntryKind::Tag(raw.strip_prefix('#').unwrap_or(raw).to_owned())
                } else if same_mc_id(Some(&Value::String(entry_type.into())), "empty") {
                    EntryKind::Empty
                } else {
                    EntryKind::Other(entry_type.to_owned())
                };
                let weight = entry_map
                    .get("weight")
                    .and_then(Value::as_i64)
                    .unwrap_or(1)
                    .max(1);
                let (count_min, count_max) = entry_map
                    .get("functions")
                    .and_then(Value::as_array)
                    .and_then(|funcs| {
                        funcs.iter().find_map(|func| {
                            let obj = func.as_object()?;
                            if same_mc_id(obj.get("function"), "set_count") {
                                Some(read_number_range(obj.get("count"), 1))
                            } else {
                                None
                            }
                        })
                    })
                    .unwrap_or((1, 1));
                entries.push(LootEntry {
                    kind,
                    weight,
                    count_min,
                    count_max,
                });
            }
        }
        pools.push(LootPool {
            rolls_min,
            rolls_max,
            chance_pct,
            entries,
        });
    }
    Some(ParsedTable { pools })
}

pub fn new_table(category: Category) -> Value {
    let table_type = match category {
        Category::Mobs => "minecraft:entity",
        Category::Blocks => "minecraft:block",
        Category::Chests => "minecraft:chest",
        Category::Other | Category::Edited => "minecraft:generic",
    };
    json!({
        "type": table_type,
        "pools": [
            {
                "rolls": 1,
                "entries": []
            }
        ]
    })
}

pub fn add_pool(table: &mut Value) -> usize {
    let Some(root) = table.as_object_mut() else {
        return 0;
    };
    let pools = root
        .entry("pools")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(list) = pools.as_array_mut() else {
        return 0;
    };
    list.push(json!({
        "rolls": 1,
        "entries": []
    }));
    list.len().saturating_sub(1)
}

pub fn remove_pool(table: &mut Value, pool_idx: usize) -> bool {
    let Some(list) = table.get_mut("pools").and_then(Value::as_array_mut) else {
        return false;
    };
    if pool_idx >= list.len() {
        return false;
    }
    list.remove(pool_idx);
    true
}

pub fn set_pool_rolls(table: &mut Value, pool_idx: usize, min: i64, max: i64) -> bool {
    let Some(pool) = table
        .get_mut("pools")
        .and_then(Value::as_array_mut)
        .and_then(|list| list.get_mut(pool_idx))
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    pool.insert("rolls".into(), range_value(min.max(0), max.max(0)));
    true
}

pub fn set_pool_chance(table: &mut Value, pool_idx: usize, chance_pct: f64) -> bool {
    let Some(pool) = table
        .get_mut("pools")
        .and_then(Value::as_array_mut)
        .and_then(|list| list.get_mut(pool_idx))
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    let pct = chance_pct.clamp(0.0, 100.0);
    if pct >= 99.995 {
        if let Some(Value::Array(conds)) = pool.get_mut("conditions") {
            conds.retain(|c| !same_mc_id(c.get("condition"), "random_chance"));
            if conds.is_empty() {
                pool.remove("conditions");
            }
        }
        return true;
    }
    let fraction = ((pct / 100.0) * 10000.0).round() / 10000.0;
    let conds = pool
        .entry("conditions")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(list) = conds.as_array_mut() else {
        return false;
    };
    if let Some(existing) = list
        .iter_mut()
        .find(|c| same_mc_id(c.get("condition"), "random_chance"))
        && let Some(obj) = existing.as_object_mut()
    {
        obj.insert("chance".into(), json!(fraction));
    } else {
        list.push(json!({
            "condition": "minecraft:random_chance",
            "chance": fraction
        }));
    }
    true
}

pub fn add_item_entry(table: &mut Value, pool_idx: usize, id: &str) -> bool {
    let trimmed = id.trim();
    let bare = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !valid_id(bare) {
        return false;
    }
    let entry = if trimmed.starts_with('#') {
        json!({
            "type": "minecraft:tag",
            "name": bare,
            "expand": true,
            "weight": 1
        })
    } else {
        json!({
            "type": "minecraft:item",
            "name": bare,
            "weight": 1
        })
    };
    push_entry(table, pool_idx, entry)
}

pub fn add_empty_entry(table: &mut Value, pool_idx: usize) -> bool {
    push_entry(
        table,
        pool_idx,
        json!({
            "type": "minecraft:empty",
            "weight": 1
        }),
    )
}

fn push_entry(table: &mut Value, pool_idx: usize, entry: Value) -> bool {
    let Some(pool) = table
        .get_mut("pools")
        .and_then(Value::as_array_mut)
        .and_then(|list| list.get_mut(pool_idx))
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    let entries = pool
        .entry("entries")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(list) = entries.as_array_mut() else {
        return false;
    };
    list.push(entry);
    true
}

pub fn remove_entry(table: &mut Value, pool_idx: usize, entry_idx: usize) -> bool {
    let Some(entries) = table
        .get_mut("pools")
        .and_then(Value::as_array_mut)
        .and_then(|list| list.get_mut(pool_idx))
        .and_then(|pool| pool.get_mut("entries"))
        .and_then(Value::as_array_mut)
    else {
        return false;
    };
    if entry_idx >= entries.len() {
        return false;
    }
    entries.remove(entry_idx);
    true
}

pub fn set_entry_weight(table: &mut Value, pool_idx: usize, entry_idx: usize, weight: i64) -> bool {
    let Some(entry) = entry_mut(table, pool_idx, entry_idx) else {
        return false;
    };
    entry.insert("weight".into(), json!(weight.max(1)));
    true
}

pub fn set_entry_count(
    table: &mut Value,
    pool_idx: usize,
    entry_idx: usize,
    min: i64,
    max: i64,
) -> bool {
    let Some(entry) = entry_mut(table, pool_idx, entry_idx) else {
        return false;
    };
    let lo = min.max(0);
    let hi = max.max(0);
    if lo == 1 && hi == 1 {
        if let Some(Value::Array(funcs)) = entry.get_mut("functions") {
            funcs.retain(|f| !same_mc_id(f.get("function"), "set_count"));
            if funcs.is_empty() {
                entry.remove("functions");
            }
        }
        return true;
    }
    let funcs = entry
        .entry("functions")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(list) = funcs.as_array_mut() else {
        return false;
    };
    let count = range_value(lo, hi);
    if let Some(existing) = list
        .iter_mut()
        .find(|f| same_mc_id(f.get("function"), "set_count"))
        && let Some(obj) = existing.as_object_mut()
    {
        obj.insert("count".into(), count);
    } else {
        list.push(json!({
            "function": "minecraft:set_count",
            "count": count
        }));
    }
    true
}

fn entry_mut(
    table: &mut Value,
    pool_idx: usize,
    entry_idx: usize,
) -> Option<&mut serde_json::Map<String, Value>> {
    table
        .get_mut("pools")?
        .as_array_mut()?
        .get_mut(pool_idx)?
        .get_mut("entries")?
        .as_array_mut()?
        .get_mut(entry_idx)?
        .as_object_mut()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn parses_and_mutates_pools_preserving_extra_conditions_and_functions() {
        let mut table = json!({
            "type": "minecraft:entity",
            "random_sequence": "ecologics:entities/coconut_crab",
            "pools": [
                {
                    "rolls": 1,
                    "conditions": [{"condition": "minecraft:killed_by_player"}],
                    "entries": [
                        {
                            "type": "minecraft:item",
                            "name": "ecologics:crab_claw",
                            "weight": 1,
                            "functions": [
                                {"function": "minecraft:enchanted_count_increase", "count": 1}
                            ]
                        }
                    ]
                }
            ]
        });

        let parsed = parse_table(&table).unwrap();
        assert_eq!(parsed.pools.len(), 1);
        assert_eq!(parsed.pools[0].chance_pct, 100.0);
        assert_eq!(
            parsed.pools[0].entries[0].kind,
            EntryKind::Item("ecologics:crab_claw".into())
        );

        assert!(set_pool_rolls(&mut table, 0, 1, 2));
        assert!(set_pool_chance(&mut table, 0, 50.0));
        assert!(set_entry_count(&mut table, 0, 0, 0, 2));
        assert!(set_entry_weight(&mut table, 0, 0, 4));
        assert!(add_item_entry(&mut table, 0, "#c:gems"));
        assert!(add_empty_entry(&mut table, 0));

        let updated = parse_table(&table).unwrap();
        assert_eq!(updated.pools[0].rolls_min, 1);
        assert_eq!(updated.pools[0].rolls_max, 2);
        assert_eq!(updated.pools[0].chance_pct, 50.0);
        assert_eq!(updated.pools[0].entries.len(), 3);
        assert_eq!(updated.pools[0].entries[0].count_min, 0);
        assert_eq!(updated.pools[0].entries[0].count_max, 2);
        assert_eq!(updated.pools[0].entries[0].weight, 4);
        assert_eq!(
            updated.pools[0].entries[1].kind,
            EntryKind::Tag("c:gems".into())
        );
        assert_eq!(updated.pools[0].entries[2].kind, EntryKind::Empty);

        // Unknown fields, conditions and functions remain intact.
        assert_eq!(
            table["random_sequence"],
            json!("ecologics:entities/coconut_crab")
        );
        assert_eq!(
            table["pools"][0]["conditions"][0]["condition"],
            json!("minecraft:killed_by_player")
        );
        assert_eq!(
            table["pools"][0]["entries"][0]["functions"][0]["function"],
            json!("minecraft:enchanted_count_increase")
        );
    }

    #[test]
    fn saves_and_discovers_local_overrides_across_modes_and_jars() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();

        let saved_kube = save_table(
            root,
            SaveMode::KubeJs,
            Some("1.21.1"),
            "ecologics:entities/coconut_crab",
            r#"{"type":"minecraft:entity","pools":[]}"#,
        )?;
        assert_eq!(
            saved_kube,
            "kubejs/data/ecologics/loot_table/entities/coconut_crab.json"
        );

        let saved_paxi = save_table(
            root,
            SaveMode::Paxi,
            Some("1.20.1"),
            "minecraft:chests/simple_dungeon",
            r#"{"type":"minecraft:chest","pools":[]}"#,
        )?;
        assert_eq!(
            saved_paxi,
            "config/paxi/datapacks/modklin/data/minecraft/loot_tables/chests/simple_dungeon.json"
        );
        assert!(
            root.join("config/paxi/datapacks/modklin/pack.mcmeta")
                .exists()
        );

        let overrides = local_overrides(root);
        assert_eq!(
            overrides
                .get("ecologics:entities/coconut_crab")
                .map(String::as_str),
            Some("kubejs/data/ecologics/loot_table/entities/coconut_crab.json")
        );
        assert_eq!(
            overrides
                .get("minecraft:chests/simple_dungeon")
                .map(String::as_str),
            Some(
                "config/paxi/datapacks/modklin/data/minecraft/loot_tables/chests/simple_dungeon.json"
            )
        );

        // Also test reading a loot table directly from a mod JAR.
        fs::create_dir_all(root.join("mods"))?;
        let jar = File::create(root.join("mods/example.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        zip.start_file(
            "data/example/loot_table/blocks/ore.json",
            SimpleFileOptions::default(),
        )?;
        zip.write_all(br#"{"type":"minecraft:block","pools":[]}"#)?;
        zip.finish()?;

        let assets = recipe_assets::Source {
            game: root.to_path_buf(),
            client: None,
            asset_sources: Default::default(),
        };
        let loaded = load_table(
            Some(root),
            &assets,
            "example:blocks/ore",
            None,
            Some("mods/example.jar"),
        )?;
        assert!(loaded.contains("minecraft:block"));

        remove_override(root, &saved_kube)?;
        assert!(!root.join(&saved_kube).exists());
        assert!(root.join("kubejs/data").is_dir());
        assert!(!root.join("kubejs/data/ecologics").exists());
        assert!(remove_override(root, "../escape.json").is_err());
        assert!(remove_override(root, "mods/example.jar").is_err());
        Ok(())
    }
}
