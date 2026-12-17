use crate::{
    config_files::regular,
    project::{Project, has_mod},
    recipe_assets,
    recipes::valid_id,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn parses_pools_with_extra_conditions_and_functions() {
        let table = json!({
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
    }

    #[test]
    fn discovers_local_overrides_and_reads_jar_tables() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for rel in [
            "kubejs/data/ecologics/loot_table/entities/coconut_crab.json",
            "config/paxi/datapacks/modklin/data/minecraft/loot_tables/chests/simple_dungeon.json",
        ] {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, br#"{"pools":[]}"#)?;
        }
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

        for (id, rel) in overrides {
            let local = load_table(Some(root), &assets, &id, Some(&rel), None)?;
            assert!(parse_table(&serde_json::from_str(&local)?).is_some());
        }
        Ok(())
    }
}
