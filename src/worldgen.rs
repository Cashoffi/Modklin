use crate::{
    config_files::regular, loot_tables::SaveMode, recipe_assets::Source, recipes::valid_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

const MAX_JAR_ENTRIES: usize = 120_000;
const MAX_JSON_BYTES: u64 = 512 * 1024;
const STATE_REL_SUFFIX: &str = "data/modklin/modklin_worldgen.json";

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    #[default]
    Overworld,
    Nether,
    End,
    Other,
}

impl Dimension {
    pub const ALL: [Self; 4] = [Self::Overworld, Self::Nether, Self::End, Self::Other];

    pub fn biome_tag(self) -> &'static str {
        match self {
            Self::Overworld | Self::Other => "#minecraft:is_overworld",
            Self::Nether => "#minecraft:is_nether",
            Self::End => "#minecraft:is_end",
        }
    }

    pub fn default_target(self) -> &'static str {
        match self {
            Self::Overworld | Self::Other => "#minecraft:stone_ore_replaceables",
            Self::Nether => "#minecraft:nether_ore_replaceables",
            Self::End => "minecraft:end_stone",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FrequencyMode {
    #[default]
    PerChunk,
    Rarity,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Distribution {
    #[default]
    Uniform,
    Triangle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScannedOre {
    pub feature_id: String,
    pub block_id: String,
    pub dimension: Dimension,
    pub vein_size: i64,
    pub frequency: FrequencyMode,
    pub count: i64,
    pub min_y: i64,
    pub max_y: i64,
    pub distribution: Distribution,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobBiomeSpawn {
    pub biome: String,
    pub weight: i64,
    pub min_count: i64,
    pub max_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedMob {
    pub entity_id: String,
    pub biomes: Vec<MobBiomeSpawn>,
}

#[derive(Clone, Debug, Default)]
pub struct WorldgenScan {
    pub ores: Vec<ScannedOre>,
    pub mobs: Vec<ScannedMob>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CustomOre {
    pub block_id: String,
    pub dimension: Dimension,
    pub vein_size: i64,
    #[serde(default)]
    pub frequency: FrequencyMode,
    pub count_per_chunk: i64,
    pub min_y: i64,
    pub max_y: i64,
    #[serde(default)]
    pub distribution: Distribution,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces_feature: Option<String>,
}

impl Default for CustomOre {
    fn default() -> Self {
        Self {
            block_id: String::new(),
            dimension: Dimension::Overworld,
            vein_size: 8,
            frequency: FrequencyMode::PerChunk,
            count_per_chunk: 8,
            min_y: -64,
            max_y: 64,
            distribution: Distribution::Uniform,
            replaces_feature: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomSpawn {
    pub entity_id: String,
    pub biome: String,
    pub weight: i64,
    pub min_count: i64,
    pub max_count: i64,
}

impl Default for CustomSpawn {
    fn default() -> Self {
        Self {
            entity_id: String::new(),
            biome: "#minecraft:is_overworld".to_owned(),
            weight: 10,
            min_count: 1,
            max_count: 3,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct WorldgenConfig {
    #[serde(default)]
    pub removed_ores: BTreeSet<String>,
    #[serde(default)]
    pub custom_ores: Vec<CustomOre>,
    #[serde(default)]
    pub removed_spawns: BTreeSet<String>,
    #[serde(default)]
    pub custom_spawns: Vec<CustomSpawn>,
}

impl WorldgenConfig {
    pub fn is_empty(&self) -> bool {
        self.removed_ores.is_empty()
            && self.custom_ores.is_empty()
            && self.removed_spawns.is_empty()
            && self.custom_spawns.is_empty()
    }
}

struct ConfiguredOreInfo {
    block_id: String,
    dimension: Dimension,
    vein_size: i64,
}

pub fn scan_sources(assets: &Source, jar_paths: &[String]) -> WorldgenScan {
    let mut configured: BTreeMap<String, ConfiguredOreInfo> = BTreeMap::new();
    let mut placed: BTreeMap<String, Value> = BTreeMap::new();
    let mut mobs: BTreeMap<String, BTreeMap<String, MobBiomeSpawn>> = BTreeMap::new();

    let mut archives = Vec::new();
    if let Some(client) = &assets.client {
        archives.push(client.clone());
    }
    for rel in jar_paths {
        if rel.ends_with(".jar") {
            archives.push(assets.game.join(rel));
        }
    }

    for jar_path in archives {
        let Ok(file) = File::open(&jar_path) else {
            continue;
        };
        let Ok(mut zip) = ZipArchive::new(file) else {
            continue;
        };
        let count = zip.len().min(MAX_JAR_ENTRIES);
        for idx in 0..count {
            let Ok(mut entry) = zip.by_index(idx) else {
                continue;
            };
            if !entry.is_file() || entry.size() > MAX_JSON_BYTES {
                continue;
            }
            let name = entry.name().to_owned();
            if !name.starts_with("data/") || !name.ends_with(".json") {
                continue;
            }
            let Some((ns, rest)) = name.strip_prefix("data/").and_then(|s| s.split_once('/'))
            else {
                continue;
            };
            if let Some(feat) = rest
                .strip_prefix("worldgen/configured_feature/")
                .and_then(|s| s.strip_suffix(".json"))
            {
                if let Some(val) = read_zip_json(&mut entry)
                    && let Some(ore) = extract_configured_ore(&val, feat)
                {
                    configured.insert(format!("{ns}:{feat}"), ore);
                }
            } else if let Some(feat) = rest
                .strip_prefix("worldgen/placed_feature/")
                .and_then(|s| s.strip_suffix(".json"))
            {
                if let Some(val) = read_zip_json(&mut entry) {
                    placed.insert(format!("{ns}:{feat}"), val);
                }
            } else if let Some(biome_name) = rest
                .strip_prefix("worldgen/biome/")
                .and_then(|s| s.strip_suffix(".json"))
            {
                if let Some(val) = read_zip_json(&mut entry) {
                    let biome_id = format!("{ns}:{biome_name}");
                    collect_biome_spawns(&val, &biome_id, &mut mobs);
                }
            } else if (rest.starts_with("neoforge/biome_modifier/")
                || rest.starts_with("forge/biome_modifier/"))
                && let Some(val) = read_zip_json(&mut entry)
            {
                collect_modifier_spawns(&val, &mut mobs);
            }
        }
    }

    let mut ores = Vec::new();
    for (feature_id, val) in placed {
        let info = if let Some(cfg_id) = val.get("feature").and_then(Value::as_str) {
            configured
                .get(cfg_id)
                .map(|c| (c.block_id.clone(), c.dimension, c.vein_size))
        } else if let Some(inline) = val.get("feature").filter(|v| v.is_object()) {
            extract_configured_ore(inline, &feature_id)
                .map(|c| (c.block_id, c.dimension, c.vein_size))
        } else {
            None
        };
        let Some((block_id, mut dim, vein_size)) = info else {
            continue;
        };
        if dim == Dimension::Overworld {
            if feature_id.contains("nether") {
                dim = Dimension::Nether;
            } else if feature_id.contains("end") {
                dim = Dimension::End;
            }
        }
        let (frequency, count, min_y, max_y, distribution) = extract_placement(&val);
        ores.push(ScannedOre {
            feature_id,
            block_id,
            dimension: dim,
            vein_size,
            frequency,
            count,
            min_y,
            max_y,
            distribution,
        });
    }
    ores.sort_by(|a, b| {
        a.block_id
            .cmp(&b.block_id)
            .then(a.feature_id.cmp(&b.feature_id))
    });

    let mut mob_list: Vec<ScannedMob> = mobs
        .into_iter()
        .map(|(entity_id, biome_map)| ScannedMob {
            entity_id,
            biomes: biome_map.into_values().collect(),
        })
        .collect();
    mob_list.sort_by(|a, b| {
        b.biomes
            .len()
            .cmp(&a.biomes.len())
            .then_with(|| a.entity_id.cmp(&b.entity_id))
    });

    WorldgenScan {
        ores,
        mobs: mob_list,
    }
}

fn read_zip_json(entry: &mut zip::read::ZipFile<'_, File>) -> Option<Value> {
    let mut buf = Vec::new();
    entry.take(MAX_JSON_BYTES + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_JSON_BYTES {
        return None;
    }
    serde_json::from_slice(&buf).ok()
}

fn extract_configured_ore(val: &Value, feat_name: &str) -> Option<ConfiguredOreInfo> {
    let kind = val.get("type").and_then(Value::as_str)?;
    if !matches!(kind, "minecraft:ore" | "minecraft:scattered_ore") {
        return None;
    }
    let targets = val.pointer("/config/targets").and_then(Value::as_array)?;
    let first = targets.first()?;
    let block_id = first
        .pointer("/state/Name")
        .and_then(Value::as_str)?
        .to_owned();
    let vein_size = val
        .pointer("/config/size")
        .and_then(Value::as_i64)
        .unwrap_or(8)
        .clamp(1, 64);
    let target_str = first
        .pointer("/target/tag")
        .or_else(|| first.pointer("/target/block"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let dim = if target_str.contains("nether")
        || target_str.contains("soul")
        || target_str.contains("basalt")
        || feat_name.contains("nether")
    {
        Dimension::Nether
    } else if target_str.contains("end_stone") || feat_name.contains("end") {
        Dimension::End
    } else {
        Dimension::Overworld
    };
    Some(ConfiguredOreInfo {
        block_id,
        dimension: dim,
        vein_size,
    })
}

fn extract_placement(val: &Value) -> (FrequencyMode, i64, i64, i64, Distribution) {
    let mut frequency = FrequencyMode::PerChunk;
    let mut count = 1i64;
    let mut min_y = -64i64;
    let mut max_y = 64i64;
    let mut distribution = Distribution::Uniform;
    if let Some(arr) = val.get("placement").and_then(Value::as_array) {
        for item in arr {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            if kind == "minecraft:count" {
                frequency = FrequencyMode::PerChunk;
                if let Some(c) = item.get("count").and_then(Value::as_i64) {
                    count = c.max(1);
                } else if let Some(max_c) = item
                    .pointer("/count/value/max_inclusive")
                    .or_else(|| item.pointer("/count/max_inclusive"))
                    .and_then(Value::as_i64)
                {
                    count = max_c.max(1);
                }
            } else if kind == "minecraft:rarity_filter" {
                frequency = FrequencyMode::Rarity;
                if let Some(chance) = item.get("chance").and_then(Value::as_i64) {
                    count = chance.max(1);
                }
            } else if kind == "minecraft:height_range" {
                if let Some(ht) = item.pointer("/height/type").and_then(Value::as_str)
                    && ht.contains("trapezoid")
                {
                    distribution = Distribution::Triangle;
                }
                if let Some(min) = item
                    .pointer("/height/min_inclusive/absolute")
                    .and_then(Value::as_i64)
                {
                    min_y = min;
                } else if let Some(above) = item
                    .pointer("/height/min_inclusive/above_bottom")
                    .and_then(Value::as_i64)
                {
                    min_y = -64 + above;
                }
                if let Some(max) = item
                    .pointer("/height/max_inclusive/absolute")
                    .and_then(Value::as_i64)
                {
                    max_y = max;
                } else if let Some(below) = item
                    .pointer("/height/max_inclusive/below_top")
                    .and_then(Value::as_i64)
                {
                    max_y = 320 - below;
                }
            }
        }
    }
    (frequency, count, min_y, max_y, distribution)
}

fn collect_biome_spawns(
    val: &Value,
    biome_id: &str,
    out: &mut BTreeMap<String, BTreeMap<String, MobBiomeSpawn>>,
) {
    let Some(spawners) = val.get("spawners").and_then(Value::as_object) else {
        return;
    };
    let short_biome = biome_id.split_once(':').map_or(biome_id, |(_, b)| b);
    for entries in spawners.values() {
        let Some(arr) = entries.as_array() else {
            continue;
        };
        for item in arr {
            push_spawner_entry(item, short_biome, out);
        }
    }
}

fn collect_modifier_spawns(
    val: &Value,
    out: &mut BTreeMap<String, BTreeMap<String, MobBiomeSpawn>>,
) {
    let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
    if !kind.ends_with("add_spawns") {
        return;
    }
    let biome_label = match val.get("biomes") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .first()
            .and_then(Value::as_str)
            .unwrap_or("custom")
            .to_owned(),
        _ => "custom".to_owned(),
    };
    if let Some(spawners) = val.get("spawners") {
        match spawners {
            Value::Array(arr) => {
                for item in arr {
                    push_spawner_entry(item, &biome_label, out);
                }
            }
            Value::Object(_) => push_spawner_entry(spawners, &biome_label, out),
            _ => {}
        }
    }
}

fn push_spawner_entry(
    item: &Value,
    biome: &str,
    out: &mut BTreeMap<String, BTreeMap<String, MobBiomeSpawn>>,
) {
    let Some(entity) = item.get("type").and_then(Value::as_str) else {
        return;
    };
    if !valid_id(entity) {
        return;
    }
    let weight = item.get("weight").and_then(Value::as_i64).unwrap_or(10);
    let min_count = item.get("minCount").and_then(Value::as_i64).unwrap_or(1);
    let max_count = item
        .get("maxCount")
        .and_then(Value::as_i64)
        .unwrap_or(min_count);
    out.entry(entity.to_owned()).or_default().insert(
        biome.to_owned(),
        MobBiomeSpawn {
            biome: biome.to_owned(),
            weight,
            min_count,
            max_count,
        },
    );
}

fn mode_prefix(mode: SaveMode) -> &'static str {
    match mode {
        SaveMode::KubeJs => "kubejs",
        SaveMode::Paxi => "config/paxi/datapacks/modklin",
        SaveMode::Datapack => "datapacks/modklin",
    }
}

pub fn load_config(root: &Path, mode: SaveMode) -> io::Result<WorldgenConfig> {
    let rel = format!("{}/{STATE_REL_SUFFIX}", mode_prefix(mode));
    let Some(path) = existing_safe_path(root, &rel)? else {
        return Ok(WorldgenConfig::default());
    };
    let file = File::open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_JSON_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buf = Vec::new();
    file.take(MAX_JSON_BYTES + 1).read_to_end(&mut buf)?;
    serde_json::from_slice(&buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn save_config(
    root: &Path,
    mode: SaveMode,
    config: &WorldgenConfig,
) -> io::Result<Option<String>> {
    let prefix = mode_prefix(mode);
    let state_rel = format!("{prefix}/{STATE_REL_SUFFIX}");
    let remove_ores_rel = format!("{prefix}/data/modklin/neoforge/biome_modifier/remove_ores.json");
    let add_ores_rel = format!("{prefix}/data/modklin/neoforge/biome_modifier/add_ores.json");
    let add_nether_rel =
        format!("{prefix}/data/modklin/neoforge/biome_modifier/add_ores_nether.json");
    let add_end_rel = format!("{prefix}/data/modklin/neoforge/biome_modifier/add_ores_end.json");
    let remove_spawns_rel =
        format!("{prefix}/data/modklin/neoforge/biome_modifier/remove_spawns.json");
    let add_spawns_rel = format!("{prefix}/data/modklin/neoforge/biome_modifier/add_spawns.json");

    if config.is_empty() {
        for rel in [
            &state_rel,
            &remove_ores_rel,
            &add_ores_rel,
            &add_nether_rel,
            &add_end_rel,
            &remove_spawns_rel,
            &add_spawns_rel,
        ] {
            if let Some(p) = existing_safe_path(root, rel)? {
                let _ = fs::remove_file(p);
            }
        }
        return Ok(None);
    }

    if matches!(mode, SaveMode::Paxi | SaveMode::Datapack) {
        let mcmeta_rel = format!("{prefix}/pack.mcmeta");
        let mcmeta_path = prepare_safe_path(root, &mcmeta_rel)?;
        if !mcmeta_path.exists() {
            let mcmeta = serde_json::to_string_pretty(&json!({
                "pack": {
                    "pack_format": 48,
                    "description": "Modklin worldgen overrides"
                }
            }))
            .map_err(io::Error::other)?;
            let mut file = File::create(mcmeta_path)?;
            file.write_all(mcmeta.as_bytes())?;
        }
    }

    write_json(root, &state_rel, config)?;

    let mut features_to_remove: Vec<String> = config.removed_ores.iter().cloned().collect();
    for ore in &config.custom_ores {
        if let Some(rep) = &ore.replaces_feature
            && !features_to_remove.contains(rep)
        {
            features_to_remove.push(rep.clone());
        }
    }
    if features_to_remove.is_empty() {
        remove_if_exists(root, &remove_ores_rel)?;
    } else {
        write_json(
            root,
            &remove_ores_rel,
            &json!({
                "type": "neoforge:remove_features",
                "biomes": "#minecraft:is_overworld",
                "features": features_to_remove,
                "steps": "underground_ores"
            }),
        )?;
    }

    let mut added_by_tag: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for (idx, ore) in config.custom_ores.iter().enumerate() {
        if !valid_id(&ore.block_id) {
            continue;
        }
        let name = format!("modklin_ore_{idx}");
        let cfg_rel = format!("{prefix}/data/modklin/worldgen/configured_feature/{name}.json");
        let plc_rel = format!("{prefix}/data/modklin/worldgen/placed_feature/{name}.json");
        write_json(
            root,
            &cfg_rel,
            &json!({
                "type": "minecraft:ore",
                "config": {
                    "discard_chance_on_air_exposure": 0.0,
                    "size": ore.vein_size.clamp(1, 64),
                    "targets": [{
                        "state": { "Name": ore.block_id },
                        "target": {
                            "predicate_type": "minecraft:tag_match",
                            "tag": ore.dimension.default_target().trim_start_matches('#')
                        }
                    }]
                }
            }),
        )?;
        let min_y = ore.min_y.min(ore.max_y);
        let max_y = ore.max_y.max(ore.min_y);
        let count_placement = match ore.frequency {
            FrequencyMode::PerChunk => json!({
                "type": "minecraft:count",
                "count": ore.count_per_chunk.clamp(1, 128)
            }),
            FrequencyMode::Rarity => json!({
                "type": "minecraft:rarity_filter",
                "chance": ore.count_per_chunk.clamp(1, 256)
            }),
        };
        let dist_type = match ore.distribution {
            Distribution::Uniform => "minecraft:uniform",
            Distribution::Triangle => "minecraft:trapezoid",
        };
        write_json(
            root,
            &plc_rel,
            &json!({
                "feature": format!("modklin:{name}"),
                "placement": [
                    count_placement,
                    { "type": "minecraft:in_square" },
                    {
                        "type": "minecraft:height_range",
                        "height": {
                            "type": dist_type,
                            "min_inclusive": { "absolute": min_y },
                            "max_inclusive": { "absolute": max_y }
                        }
                    },
                    { "type": "minecraft:biome" }
                ]
            }),
        )?;
        added_by_tag
            .entry(ore.dimension.biome_tag())
            .or_default()
            .push(format!("modklin:{name}"));
    }
    for (tag, rel) in [
        ("#minecraft:is_overworld", &add_ores_rel),
        ("#minecraft:is_nether", &add_nether_rel),
        ("#minecraft:is_end", &add_end_rel),
    ] {
        if let Some(feats) = added_by_tag.get(tag) {
            write_json(
                root,
                rel,
                &json!({
                    "type": "neoforge:add_features",
                    "biomes": tag,
                    "features": feats,
                    "step": "underground_ores"
                }),
            )?;
        } else {
            remove_if_exists(root, rel)?;
        }
    }

    let removed_entities: Vec<&str> = config.removed_spawns.iter().map(String::as_str).collect();
    if removed_entities.is_empty() {
        remove_if_exists(root, &remove_spawns_rel)?;
    } else {
        write_json(
            root,
            &remove_spawns_rel,
            &json!({
                "type": "neoforge:remove_spawns",
                "biomes": "#minecraft:is_overworld",
                "entity_types": removed_entities
            }),
        )?;
    }

    let spawners: Vec<Value> = config
        .custom_spawns
        .iter()
        .filter(|s| valid_id(&s.entity_id))
        .map(|s| {
            json!({
                "type": s.entity_id,
                "weight": s.weight.clamp(1, 1000),
                "minCount": s.min_count.clamp(1, 32),
                "maxCount": s.max_count.max(s.min_count).clamp(1, 32)
            })
        })
        .collect();
    if spawners.is_empty() {
        remove_if_exists(root, &add_spawns_rel)?;
    } else {
        write_json(
            root,
            &add_spawns_rel,
            &json!({
                "type": "neoforge:add_spawns",
                "biomes": "#minecraft:is_overworld",
                "spawners": spawners
            }),
        )?;
    }

    Ok(Some(state_rel))
}

fn write_json(root: &Path, relative: &str, val: &impl Serialize) -> io::Result<()> {
    let target = prepare_safe_path(root, relative)?;
    let text = serde_json::to_string_pretty(val).map_err(io::Error::other)?;
    let mut file = File::create(target)?;
    file.write_all(text.as_bytes())?;
    file.write_all(b"\n")
}

fn remove_if_exists(root: &Path, relative: &str) -> io::Result<()> {
    if let Some(p) = existing_safe_path(root, relative)? {
        fs::remove_file(p)?;
    }
    Ok(())
}

fn existing_safe_path(root: &Path, relative: &str) -> io::Result<Option<PathBuf>> {
    let mut current = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || matches!(part, "." | "..") || part.contains(['\\', ':']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        current.push(part);
        match current.symlink_metadata() {
            Ok(meta) => {
                if !regular(&meta) {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
    }
    Ok(Some(current))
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

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn scans_jars_and_saves_neoforge_biome_modifiers() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let jar = File::create(root.join("minecraft/mods/ores-test.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        let opts = SimpleFileOptions::default();
        zip.start_file(
            "data/create/worldgen/configured_feature/zinc_ore.json",
            opts,
        )?;
        zip.write_all(
            br#"{"type":"minecraft:ore","config":{"size":12,"targets":[{"state":{"Name":"create:zinc_ore"},"target":{"tag":"minecraft:stone_ore_replaceables"}}]}}"#,
        )?;
        zip.start_file("data/create/worldgen/placed_feature/zinc_ore.json", opts)?;
        zip.write_all(
            br#"{"feature":"create:zinc_ore","placement":[{"type":"minecraft:count","count":8},{"type":"minecraft:height_range","height":{"min_inclusive":{"absolute":-63},"max_inclusive":{"absolute":70}}}]}"#,
        )?;
        zip.start_file("data/minecraft/worldgen/biome/plains.json", opts)?;
        zip.write_all(
            br#"{"spawners":{"creature":[{"type":"minecraft:cow","weight":8,"minCount":4,"maxCount":4}]}}"#,
        )?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;
        let game = root.join("minecraft");
        let assets = Source {
            game: game.clone(),
            asset_sources: Default::default(),
            client: None,
        };
        let scan = scan_sources(&assets, &["mods/ores-test.jar".into()]);
        assert_eq!(scan.ores.len(), 1);
        assert_eq!(scan.ores[0].block_id, "create:zinc_ore");
        assert_eq!(scan.ores[0].vein_size, 12);
        assert_eq!(scan.ores[0].min_y, -63);
        assert_eq!(scan.mobs.len(), 1);
        assert_eq!(scan.mobs[0].entity_id, "minecraft:cow");
        assert_eq!(scan.mobs[0].biomes[0].weight, 8);

        let mut cfg = WorldgenConfig::default();
        cfg.removed_ores.insert("create:zinc_ore".into());
        cfg.custom_ores.push(CustomOre {
            block_id: "minecraft:diamond_ore".into(),
            dimension: Dimension::Overworld,
            vein_size: 10,
            frequency: FrequencyMode::PerChunk,
            count_per_chunk: 4,
            min_y: -64,
            max_y: 16,
            distribution: Distribution::Triangle,
            replaces_feature: None,
        });
        cfg.removed_spawns.insert("minecraft:cow".into());
        cfg.custom_spawns.push(CustomSpawn {
            entity_id: "minecraft:wolf".into(),
            biome: "#minecraft:is_overworld".into(),
            weight: 12,
            min_count: 1,
            max_count: 4,
        });

        let mode = crate::loot_tables::save_mode(&project);
        assert!(save_config(&game, mode, &cfg)?.is_some());
        assert!(
            game.join("datapacks/modklin/data/modklin/neoforge/biome_modifier/remove_ores.json")
                .exists()
        );
        assert!(
            game.join("datapacks/modklin/data/modklin/worldgen/placed_feature/modklin_ore_0.json")
                .exists()
        );
        let loaded = load_config(&game, mode)?;
        assert_eq!(loaded, cfg);

        assert_eq!(save_config(&game, mode, &WorldgenConfig::default())?, None);
        Ok(())
    }
}
