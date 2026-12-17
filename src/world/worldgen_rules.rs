use crate::{
    config_files::regular,
    dump_registries::{self, Registries},
    loot_rules::write_file,
    recipe_dump::parse,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorldgenPatchset {
    #[serde(default)]
    pub mobs: Vec<MobSpawnRule>,
    #[serde(default)]
    pub ores: Vec<OreGenRule>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BiomeSelector {
    Ids(Vec<String>),
    Tag(String),
    All,
    Dimensions(Vec<String>),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct MobSpawnRule {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub biomes: BiomeSelector,
    pub action: MobSpawnAction,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobSpawnAction {
    AddSpawn {
        entity_id: String,
        weight: u32,
        min_count: u32,
        max_count: u32,
    },
    RemoveSpawn {
        entity_ids: Vec<String>,
        entity_tag: Option<String>,
    },
    ReplaceSpawn {
        entity_id: String,
        weight: u32,
        min_count: u32,
        max_count: u32,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct OreGenRule {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub biomes: BiomeSelector,
    #[serde(default)]
    pub step: GenerationStep,
    pub action: OreGenAction,
}
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationStep {
    RawGeneration,
    Lakes,
    LocalModifications,
    UndergroundStructures,
    SurfaceStructures,
    Strongholds,
    #[default]
    UndergroundOres,
    UndergroundDecoration,
    FluidSprings,
    VegetalDecoration,
    TopLayerModification,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OreGenAction {
    RemoveFeature {
        feature_ids: Vec<String>,
    },
    AddStandardOre {
        feature_id: String,
        #[serde(flatten)]
        ore: StandardOre,
    },
    OverrideStandardOre {
        original_feature_id: String,
        #[serde(flatten)]
        ore: StandardOre,
    },
    RawFeatureOverride {
        target_feature_id: String,
        configured_json: Option<String>,
        placed_json: Option<String>,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct StandardOre {
    pub block_id: String,
    pub replace_targets: Vec<OreTargetSpec>,
    pub vein_size: u32,
    pub discard_air_chance: f32,
    pub count: OreCountSpec,
    pub min_y: i32,
    pub max_y: i32,
    pub distribution: HeightDistribution,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OreTargetSpec {
    Tag(String),
    Block(String),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OreCountSpec {
    Count(u32),
    Rarity(u32),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeightDistribution {
    Uniform,
    Trapezoid,
}

const RULES: &str = ".modklin/worldgen_rules.json";
pub(super) fn checked(game: &Path, rel: &str) -> io::Result<PathBuf> {
    let mut path = game.to_owned();
    for part in rel.split('/') {
        if part.is_empty() || part.ends_with(['.', ' ']) || part.contains([':', '\\']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        path.push(part);
        match path.symlink_metadata() {
            Ok(m) if !regular(&m) => return Err(io::ErrorKind::InvalidInput.into()),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(path)
}
impl WorldgenPatchset {
    pub fn load(game: &Path) -> Result<Self, String> {
        let p = checked(game, RULES).map_err(|e| e.to_string())?;
        if !p.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self::default());
        }
        parse(&p, &mut (16 * 1024 * 1024))
    }
    pub fn save(&self, game: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        write_file(&checked(game, RULES)?, &bytes)
    }
}

#[derive(Debug)]
pub enum FeatureOrigin {
    StandardOre(OreFeatureParams),
    CustomPlacedFeature {
        feature_type: Option<String>,
    },
    ExternalModConfig {
        mod_id: String,
        config_hints: Vec<String>,
    },
}
#[derive(Debug, Deserialize)]
pub struct OreFeatureParams {
    pub size: u32,
    #[serde(default)]
    pub discard_chance_on_air_exposure: f32,
    pub targets: Vec<Value>,
    #[serde(skip)]
    pub count: Option<OreCountSpec>,
    // Preserve relative anchors without guessing world bounds.
    #[serde(skip)]
    pub min_y: Option<Value>,
    #[serde(skip)]
    pub max_y: Option<Value>,
    #[serde(skip)]
    pub distribution: Option<HeightDistribution>,
}
#[derive(Debug, Default)]
pub struct Catalog {
    pub scan_error: Option<String>,
    pub registries: Option<Registries>,
    pub features: BTreeMap<String, FeatureOrigin>,
    pub external: Vec<FeatureOrigin>,
    pub mods: BTreeSet<String>,
    pub configured_ids: BTreeMap<String, String>,
}

const EXTERNAL: &[(&str, &[&str])] = &[
    (
        "industrialupgrade",
        &["config/industrialupgrade/", "config/industrialupgrade.cfg"],
    ),
    ("gtceu", &["config/gtceu/"]),
    ("gregtech", &["config/gregtech/"]),
    (
        "geolosys",
        &["config/geolosys/", "config/geolosys-common.toml"],
    ),
];

/// Snapshot the project inputs before passing the filesystem work to a worker.
pub fn project_scan(
    project: &crate::project::Project,
    game: PathBuf,
) -> impl FnOnce() -> Result<Catalog, String> + Send + use<> {
    let client = crate::registry::client_jar(
        project
            .prism_game
            .as_ref()
            .map(|_| project.source.as_path()),
        project.minecraft.as_deref(),
    );
    let jars: Vec<_> = project
        .files
        .iter()
        .filter(|f| {
            f.enabled == Some(true)
                && f.path.starts_with("mods/")
                && f.path.to_ascii_lowercase().ends_with(".jar")
        })
        .map(|f| game.join(&f.path))
        .collect();
    let installed: Vec<_> = EXTERNAL
        .iter()
        .map(|(id, _)| *id)
        .chain(["kubejs", "paxi"])
        .filter(|id| crate::recipe_export::installed(&project.files, id))
        .map(String::from)
        .collect();
    move || {
        let mut sources: Vec<_> = client
            .filter(|p| p.is_file())
            .into_iter()
            .chain(jars)
            .collect();
        for dir in ["datapacks", "config/paxi/datapacks"] {
            let path = checked(&game, dir).map_err(|e| e.to_string())?;
            if !path.is_dir() {
                continue;
            }
            let mut packs = Vec::new();
            for entry in fs::read_dir(path).map_err(|e| e.to_string())?.take(4096) {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.is_dir()
                    || path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
                {
                    packs.push(path)
                }
            }
            packs.sort();
            sources.extend(packs);
        }
        let kube = game.join("kubejs");
        if kube.is_dir() {
            sources.push(kube)
        }
        inspect(&game, &sources, installed)
    }
}

/// Worker entry point. Enabled JARs, ZIPs and unpacked packs in increasing priority.
pub fn inspect(
    game: &Path,
    sources: &[PathBuf],
    installed: impl IntoIterator<Item = String>,
) -> Result<Catalog, String> {
    let mut mods: BTreeSet<_> = installed.into_iter().collect();
    let meta = game.join(".modklin/dump/meta.json");
    if meta.try_exists().map_err(|e| e.to_string())? {
        let m: Value = parse(&meta, &mut (8 * 1024 * 1024))?;
        if let Some(list) = m["mods"].as_array() {
            mods.extend(
                list.iter()
                    .filter_map(|v| v["id"].as_str().or(v.as_str()))
                    .map(String::from),
            );
        }
    }
    let external = EXTERNAL
        .iter()
        .filter(|(id, _)| mods.contains(*id))
        .map(|(id, hints)| FeatureOrigin::ExternalModConfig {
            mod_id: id.to_string(),
            config_hints: hints.iter().map(|s| s.to_string()).collect(),
        })
        .collect();
    let mut catalog = Catalog {
        registries: dump_registries::load(game)?,
        mods,
        external,
        ..Default::default()
    };
    let mut index = Index::default();
    for source in sources {
        if let Err(e) = index.scan(source) {
            catalog
                .scan_error
                .get_or_insert_with(|| format!("{} — {e}", source.display()));
            if index.entries > 500_000 || index.bytes > 64 * 1024 * 1024 {
                break;
            }
        }
    }
    let ids = match &catalog.registries {
        Some(r) if !r.placed_features.is_empty() => r.placed_features.clone(),
        _ => index.placed.keys().cloned().collect(),
    };
    for id in ids {
        let placed = index.placed.get(&id).unwrap_or(&Value::Null);
        let configured = match placed["feature"].as_str() {
            Some(key) => {
                let key = if key.contains(':') {
                    key.to_owned()
                } else {
                    format!("minecraft:{key}")
                };
                catalog.configured_ids.insert(id.clone(), key.clone());
                index.configured.get(&key).unwrap_or(&Value::Null)
            }
            None => &placed["feature"],
        };
        catalog.features.insert(id, classify(placed, configured));
    }
    Ok(catalog)
}

fn classify(placed: &Value, cfg: &Value) -> FeatureOrigin {
    let kind = cfg["type"].as_str();
    if matches!(kind, Some("minecraft:ore" | "minecraft:scattered_ore"))
        && let Ok(mut ore) = serde_json::from_value::<OreFeatureParams>(cfg["config"].clone())
    {
        for p in placed["placement"].as_array().into_iter().flatten() {
            let number = |key: &str| p[key].as_u64().and_then(|n| u32::try_from(n).ok());
            match p["type"].as_str() {
                Some("minecraft:count") => ore.count = number("count").map(OreCountSpec::Count),
                Some("minecraft:rarity_filter") => {
                    ore.count = number("chance").map(OreCountSpec::Rarity)
                }
                Some("minecraft:height_range") => {
                    let h = &p["height"];
                    ore.min_y = h.get("min_inclusive").cloned();
                    ore.max_y = h.get("max_inclusive").cloned();
                    ore.distribution = match h["type"].as_str() {
                        Some("minecraft:uniform") => Some(HeightDistribution::Uniform),
                        Some("minecraft:trapezoid") => Some(HeightDistribution::Trapezoid),
                        _ => None,
                    };
                }
                _ => {}
            }
        }
        return FeatureOrigin::StandardOre(ore);
    }
    FeatureOrigin::CustomPlacedFeature {
        feature_type: kind.map(String::from),
    }
}

#[derive(Default)]
struct Index {
    placed: BTreeMap<String, Value>,
    configured: BTreeMap<String, Value>,
    entries: usize,
    bytes: u64,
}
impl Index {
    fn charge(&mut self, n: usize) -> io::Result<()> {
        self.entries += n;
        if self.entries > 500_000 {
            return Err(io::Error::other("worldgen entry limit"));
        }
        Ok(())
    }
    fn scan(&mut self, path: &Path) -> io::Result<()> {
        self.charge(1)?;
        let meta = path.symlink_metadata()?;
        if !regular(&meta) {
            return Ok(());
        }
        if meta.is_dir() {
            return self.walk(path, path, 0);
        }
        let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
        if zip.len() > 120_000 {
            return Err(io::Error::other("JAR entry limit"));
        }
        self.charge(zip.len())?;
        for i in 0..zip.len() {
            let name = zip.name_for_index(i).unwrap_or_default().to_owned();
            self.add(&name, || zip.by_index(i).map_err(io::Error::other))?;
        }
        Ok(())
    }
    fn walk(&mut self, root: &Path, path: &Path, depth: u8) -> io::Result<()> {
        if depth > 40 {
            return Err(io::Error::other("worldgen depth limit"));
        }
        for item in fs::read_dir(path)? {
            self.charge(1)?;
            let p = item?.path();
            let m = p.symlink_metadata()?;
            if !regular(&m) {
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if m.is_dir() {
                if depth != 0 || rel == "data" {
                    self.walk(root, &p, depth + 1)?
                }
            } else if m.is_file() {
                self.add(&rel, || fs::File::open(&p))?
            }
        }
        Ok(())
    }
    fn add<R: Read>(&mut self, path: &str, open: impl FnOnce() -> io::Result<R>) -> io::Result<()> {
        let Some(path) = path
            .strip_prefix("data/")
            .and_then(|p| p.strip_suffix(".json"))
        else {
            return Ok(());
        };
        let mut parts = path.splitn(4, '/');
        let (Some(ns), Some("worldgen"), Some(kind), Some(name)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Ok(());
        };
        let map = match kind {
            "placed_feature" => &mut self.placed,
            "configured_feature" => &mut self.configured,
            _ => return Ok(()),
        };
        let mut data = Vec::new();
        open()?.take(512 * 1024 + 1).read_to_end(&mut data)?;
        self.bytes += data.len() as u64;
        if data.len() > 512 * 1024 || self.bytes > 64 * 1024 * 1024 {
            return Err(io::Error::other("worldgen JSON limit"));
        }
        map.insert(
            format!("{ns}:{name}"),
            serde_json::from_slice(&data).unwrap_or(Value::Null),
        );
        Ok(())
    }
}
