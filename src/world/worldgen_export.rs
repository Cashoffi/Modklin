use crate::{
    loot_rules::write_file,
    mc_version_profile::{McVersion, ModLoader, VersionProfile},
    recipes::valid_id,
    worldgen_rules::*,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub enum WorldgenBackendKind {
    #[default]
    Auto,
    NeoForgeDatapack,
    ForgeDatapack,
}
#[derive(Debug)]
pub enum WorldgenExportWarning {
    ExternalModConfig {
        mod_id: String,
        config_hints: Vec<String>,
    },
    UnsupportedProfile,
    InvalidRule(String),
    UnknownId(String),
    DimensionUsesBiomeTags(String),
    GlobalOverride(String),
    ReplacePhaseOrder(String),
}
#[derive(Default, Debug)]
pub struct WorldgenExportPlan {
    pub files: BTreeMap<String, String>,
    pub warnings: Vec<WorldgenExportWarning>,
}

fn backend(profile: VersionProfile, kind: WorldgenBackendKind) -> Option<(&'static str, u32)> {
    let loader = match kind {
        WorldgenBackendKind::Auto => profile.loader,
        WorldgenBackendKind::NeoForgeDatapack => ModLoader::NeoForge,
        WorldgenBackendKind::ForgeDatapack => ModLoader::Forge,
    };
    Some(match (loader, profile.version) {
        (ModLoader::Forge, McVersion(1, 19, 2)) => ("forge", 10),
        (ModLoader::Forge, McVersion(1, 19, 3)) => ("forge", 10),
        (ModLoader::Forge, McVersion(1, 19, 4)) => ("forge", 12),
        (ModLoader::Forge, McVersion(1, 20, 0..=1)) => ("forge", 15),
        (ModLoader::NeoForge, McVersion(1, 21, p)) => (
            "neoforge",
            match p {
                0 | 1 => 48,
                2 | 3 => 57,
                4 => 61,
                5 => 71,
                6 => 80,
                7 | 8 => 81,
                9 | 10 => 88,
                11 => 94,
                _ => return None,
            },
        ),
        _ => return None,
    })
}

type Files = BTreeMap<String, String>;
fn put(files: &mut Files, path: String, value: Value) {
    files.insert(path, serde_json::to_string_pretty(&value).unwrap());
}
fn tag(s: &str) -> Option<String> {
    let id = s.strip_prefix('#').unwrap_or(s);
    valid_id(id).then(|| format!("#{id}"))
}
fn ids(list: &[String]) -> Option<Value> {
    (!list.is_empty() && list.iter().all(|s| valid_id(s))).then(|| json!(list))
}
struct Builder<'a> {
    loader: &'static str,
    catalog: &'a Catalog,
    plan: WorldgenExportPlan,
}
impl Builder<'_> {
    fn check(&mut self, id: &str, known: bool) {
        if !known {
            self.plan
                .warnings
                .push(WorldgenExportWarning::UnknownId(id.into()))
        }
    }
    fn biomes(&mut self, selector: &BiomeSelector, rule: &str) -> Option<Value> {
        let reg = self.catalog.registries.as_ref();
        match selector {
            BiomeSelector::Ids(list) => {
                if let Some(r) = reg.filter(|r| !r.biomes.is_empty()) {
                    for id in list {
                        self.check(id, r.biomes.iter().any(|b| b.id == *id))
                    }
                }
                ids(list)
            }
            BiomeSelector::Tag(t) => {
                let t = tag(t)?;
                if let Some(r) = reg.filter(|r| !r.biome_tags.is_empty()) {
                    self.check(&t, r.biome_tags.contains_key(&t[1..]))
                }
                Some(json!(t))
            }
            BiomeSelector::All => {
                ids(&reg?.biomes.iter().map(|b| b.id.clone()).collect::<Vec<_>>())
            }
            BiomeSelector::Dimensions(dims) => {
                let r = reg?;
                let mut list = Vec::new();
                for d in dims {
                    if !r.dimensions.contains(d) {
                        return None;
                    }
                    let key = match d.as_str() {
                        "minecraft:overworld" => "minecraft:is_overworld",
                        "minecraft:the_nether" => "minecraft:is_nether",
                        "minecraft:the_end" => "minecraft:is_end",
                        _ => return None,
                    };
                    list.extend_from_slice(r.biome_tags.get(key)?);
                }
                list.sort();
                list.dedup();
                self.plan
                    .warnings
                    .push(WorldgenExportWarning::DimensionUsesBiomeTags(rule.into()));
                ids(&list)
            }
        }
    }
    fn modifier(&self, out: &mut Files, id: &str, kind: &str, biomes: &Value, mut body: Value) {
        body["type"] = json!(format!("{}:{kind}", self.loader));
        body["biomes"] = biomes.clone();
        put(
            out,
            format!("data/modklin/{}/biome_modifier/{id}.json", self.loader),
            body,
        );
    }
    fn mob(&mut self, r: &MobSpawnRule) -> Option<Files> {
        use MobSpawnAction::*;
        let mut out = Files::new();
        let b = self.biomes(&r.biomes, &r.id)?;
        let reg = self.catalog.registries.as_ref();
        let mut check_entity = |id: &str| {
            if let Some(reg) = reg.filter(|x| !x.entities.is_empty()) {
                self.check(id, reg.entities.iter().any(|e| e.id == id))
            }
        };
        match &r.action {
            RemoveSpawn {
                entity_ids,
                entity_tag,
            } => {
                for id in entity_ids {
                    check_entity(id)
                }
                let types = match entity_tag {
                    Some(t) if entity_ids.is_empty() => {
                        let t = tag(t)?;
                        if let Some(reg) = reg.filter(|x| !x.entity_tags.is_empty()) {
                            self.check(&t, reg.entity_tags.contains_key(&t[1..]))
                        }
                        json!(t)
                    }
                    None => ids(entity_ids)?,
                    Some(_) => return None,
                };
                self.modifier(
                    &mut out,
                    &r.id,
                    "remove_spawns",
                    &b,
                    json!({"entity_types":types}),
                );
            }
            AddSpawn {
                entity_id,
                weight,
                min_count,
                max_count,
            }
            | ReplaceSpawn {
                entity_id,
                weight,
                min_count,
                max_count,
            } => {
                if !valid_id(entity_id)
                    || *weight == 0
                    || *min_count == 0
                    || min_count > max_count
                    || *max_count > i32::MAX as u32
                    || *weight > i32::MAX as u32
                {
                    return None;
                }
                check_entity(entity_id);
                let mut id = r.id.clone();
                if matches!(r.action, ReplaceSpawn { .. }) {
                    self.modifier(
                        &mut out,
                        &format!("{id}_remove"),
                        "remove_spawns",
                        &b,
                        json!({"entity_types":[entity_id]}),
                    );
                    // Loaders can apply all removals after additions regardless of filenames.
                    self.plan
                        .warnings
                        .push(WorldgenExportWarning::ReplacePhaseOrder(id.clone()));
                    id.push_str("_add");
                }
                let spawner = json!({
                    "type": entity_id, "weight": weight,
                    "minCount": min_count, "maxCount": max_count
                });
                self.modifier(
                    &mut out,
                    &id,
                    "add_spawns",
                    &b,
                    json!({"spawners":[spawner]}),
                )
            }
        }
        Some(out)
    }
    fn ore(&mut self, r: &OreGenRule) -> Option<Files> {
        use OreGenAction::*;
        let mut out = Files::new();
        let referenced = match &r.action {
            RemoveFeature { feature_ids } => feature_ids.as_slice(),
            OverrideStandardOre {
                original_feature_id,
                ..
            } => std::slice::from_ref(original_feature_id),
            RawFeatureOverride {
                target_feature_id, ..
            } => std::slice::from_ref(target_feature_id),
            AddStandardOre { .. } => &[],
        };
        if !self.catalog.features.is_empty() {
            for id in referenced {
                self.check(id, self.catalog.features.contains_key(id));
            }
        }
        if let RawFeatureOverride {
            target_feature_id,
            configured_json,
            placed_json,
        } = &r.action
        {
            if !valid_id(target_feature_id) || !matches!(r.biomes, BiomeSelector::All) {
                return None;
            }
            let mut cfg_id = self
                .catalog
                .configured_ids
                .get(target_feature_id)
                .unwrap_or(target_feature_id)
                .clone();
            if let Some(s) = placed_json {
                let v = object(s)?;
                if let Some(key) = v["feature"].as_str() {
                    cfg_id = if key.contains(':') {
                        key.into()
                    } else {
                        format!("minecraft:{key}")
                    };
                } else if configured_json.is_some() {
                    return None;
                }
                out.insert(feature_path(target_feature_id, "placed")?, s.clone());
            }
            if let Some(s) = configured_json {
                object(s)?;
                out.insert(feature_path(&cfg_id, "configured")?, s.clone());
            }
            self.plan
                .warnings
                .push(WorldgenExportWarning::GlobalOverride(
                    target_feature_id.clone(),
                ));
            return (!out.is_empty()).then_some(out);
        }
        let b = self.biomes(&r.biomes, &r.id)?;
        let (id, ore, modifier) = match &r.action {
            RemoveFeature { feature_ids } => {
                self.modifier(
                    &mut out,
                    &r.id,
                    "remove_features",
                    &b,
                    json!({"features":ids(feature_ids)?,"steps":[r.step]}),
                );
                return Some(out);
            }
            AddStandardOre { feature_id, ore } => {
                let id = if feature_id.contains(':') {
                    feature_id.clone()
                } else {
                    format!("modklin:{feature_id}")
                };
                (id, ore, r.id.clone())
            }
            OverrideStandardOre {
                original_feature_id,
                ore,
            } => {
                if !valid_id(original_feature_id) {
                    return None;
                }
                self.modifier(
                    &mut out,
                    &format!("{}_remove", r.id),
                    "remove_features",
                    &b,
                    json!({"features":[original_feature_id],"steps":[r.step]}),
                );
                let id = format!("modklin:override_{}", r.id);
                if id == *original_feature_id {
                    return None;
                }
                (id, ore, format!("{}_add", r.id))
            }
            RawFeatureOverride { .. } => unreachable!(),
        };
        if !id.starts_with("modklin:") {
            return None;
        }
        standard(&mut out, &id, ore)?;
        self.modifier(
            &mut out,
            &modifier,
            "add_features",
            &b,
            json!({"features":[id],"step":r.step}),
        );
        Some(out)
    }
    fn merge(&mut self, id: &str, files: Option<Files>) {
        if valid_id(&format!("modklin:{id}"))
            && let Some(files) = files
            && files.keys().all(|k| !self.plan.files.contains_key(k))
        {
            self.plan.files.extend(files);
        } else {
            self.plan
                .warnings
                .push(WorldgenExportWarning::InvalidRule(id.into()))
        }
    }
}
fn object(s: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(s).ok()?;
    v.is_object().then_some(v)
}
fn feature_path(id: &str, kind: &str) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    let (ns, name) = id.split_once(':')?;
    Some(format!("data/{ns}/worldgen/{kind}_feature/{name}.json"))
}
fn standard(out: &mut Files, id: &str, ore: &StandardOre) -> Option<()> {
    if !valid_id(&ore.block_id)
        || ore.replace_targets.is_empty()
        || !(1..=64).contains(&ore.vein_size)
        || !(0.0..=1.0).contains(&ore.discard_air_chance)
        || ore.min_y > ore.max_y
    {
        return None;
    }
    let mut targets = Vec::new();
    for spec in &ore.replace_targets {
        let target = match spec {
            OreTargetSpec::Tag(t) => {
                json!({"predicate_type":"minecraft:tag_match","tag":&tag(t)?[1..]})
            }
            OreTargetSpec::Block(b) if valid_id(b) => {
                json!({"predicate_type":"minecraft:block_match","block":b})
            }
            _ => return None,
        };
        targets.push(json!({"target":target,"state":{"Name":ore.block_id}}))
    }
    let count = match ore.count {
        OreCountSpec::Count(n @ 1..=256) => json!({"type":"minecraft:count","count":n}),
        OreCountSpec::Rarity(n) if n > 0 && n <= i32::MAX as u32 => {
            json!({"type":"minecraft:rarity_filter","chance":n})
        }
        _ => return None,
    };
    let dist = match ore.distribution {
        HeightDistribution::Uniform => "minecraft:uniform",
        HeightDistribution::Trapezoid => "minecraft:trapezoid",
    };
    put(
        out,
        feature_path(id, "configured")?,
        json!({"type":"minecraft:ore","config":{
            "size":ore.vein_size,
            "discard_chance_on_air_exposure":ore.discard_air_chance,
            "targets":targets
        }}),
    );
    put(
        out,
        feature_path(id, "placed")?,
        json!({"feature":id,"placement":[
            count, {"type":"minecraft:in_square"},
            {"type":"minecraft:height_range","height":{
                "type":dist,"min_inclusive":{"absolute":ore.min_y},
                "max_inclusive":{"absolute":ore.max_y}
            }},
            {"type":"minecraft:biome"}
        ]}),
    );
    Some(())
}

pub fn export(
    p: &WorldgenPatchset,
    catalog: &Catalog,
    profile: VersionProfile,
    kind: WorldgenBackendKind,
) -> WorldgenExportPlan {
    let mut plan = WorldgenExportPlan::default();
    for item in &catalog.external {
        if let FeatureOrigin::ExternalModConfig {
            mod_id,
            config_hints,
        } = item
        {
            plan.warnings
                .push(WorldgenExportWarning::ExternalModConfig {
                    mod_id: mod_id.clone(),
                    config_hints: config_hints.clone(),
                });
        }
    }
    let Some((loader, format)) = backend(profile, kind) else {
        plan.warnings
            .push(WorldgenExportWarning::UnsupportedProfile);
        return plan;
    };
    let mut pack = json!({"pack_format":format,"description":"Modklin"});
    if format >= 88 {
        pack["min_format"] = json!(format);
        pack["max_format"] = json!(format)
    }
    put(&mut plan.files, "pack.mcmeta".into(), json!({"pack":pack}));
    let mut builder = Builder {
        loader,
        catalog,
        plan,
    };
    for rule in p.mobs.iter().filter(|r| r.enabled) {
        let files = builder.mob(rule);
        builder.merge(&rule.id, files)
    }
    for rule in p.ores.iter().filter(|r| r.enabled) {
        let files = builder.ore(rule);
        builder.merge(&rule.id, files)
    }
    builder.plan
}
const ROOTS: [&str; 3] = [
    "kubejs",
    "config/paxi/datapacks/Modklin",
    "datapacks/Modklin",
];
const MANIFEST: &str = ".modklin/worldgen_manifest.json";
fn output_path(game: &Path, path: &str) -> io::Result<std::path::PathBuf> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let rel = ROOTS
        .iter()
        .find_map(|r| path.strip_prefix(r)?.strip_prefix('/'))
        .ok_or_else(invalid)?;
    if rel != "pack.mcmeta" {
        let (ns, rest) = rel
            .strip_prefix("data/")
            .and_then(|s| s.split_once('/'))
            .ok_or_else(invalid)?;
        let name = rest
            .strip_prefix("worldgen/placed_feature/")
            .or_else(|| rest.strip_prefix("worldgen/configured_feature/"))
            .or_else(|| {
                if ns == "modklin" {
                    rest.strip_prefix("forge/biome_modifier/")
                        .or_else(|| rest.strip_prefix("neoforge/biome_modifier/"))
                } else {
                    None
                }
            })
            .and_then(|s| s.strip_suffix(".json"))
            .ok_or_else(invalid)?;
        if !valid_id(&format!("{ns}:{name}")) {
            return Err(invalid());
        }
    }
    checked(game, path)
}
pub fn output_root(catalog: &Catalog) -> &'static str {
    if catalog.mods.contains("kubejs") {
        ROOTS[0]
    } else if catalog.mods.contains("paxi") {
        ROOTS[1]
    } else {
        ROOTS[2]
    }
}
/// Explicit save only. Compare exact previous bytes before modifying any owned file.
pub fn sync(game: &Path, catalog: &Catalog, plan: &WorldgenExportPlan) -> io::Result<()> {
    if !plan.files.contains_key("pack.mcmeta")
        || plan.warnings.iter().any(|w| {
            matches!(
                w,
                WorldgenExportWarning::InvalidRule(_) | WorldgenExportWarning::UnsupportedProfile
            )
        })
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let root = output_root(catalog);
    let manifest = checked(game, MANIFEST)?;
    let old: Files = if manifest.try_exists()? {
        crate::recipe_dump::parse(&manifest, &mut (64 * 1024 * 1024)).map_err(io::Error::other)?
    } else {
        Files::new()
    };
    let mut new = Files::new();
    for (rel, data) in &plan.files {
        let key = format!("{root}/{rel}");
        let path = output_path(game, &key)?;
        if path.try_exists()? && !old.contains_key(&key) {
            if rel == "pack.mcmeta" {
                continue;
            }
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, key));
        }
        new.insert(key, data.clone());
    }
    let bytes = serde_json::to_vec_pretty(&new)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for (key, data) in &old {
        let path = output_path(game, key)?;
        if path.try_exists()?
            && (path.metadata()?.len() != data.len() as u64 || fs::read(&path)? != data.as_bytes())
        {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, key.clone()));
        }
    }
    for (key, data) in &new {
        write_file(&output_path(game, key)?, data.as_bytes())?;
    }
    for key in old.keys().filter(|k| !new.contains_key(*k)) {
        // Other tools may now share the pack metadata.
        if key.ends_with("/pack.mcmeta") {
            continue;
        }
        let path = output_path(game, key)?;
        if path.try_exists()? {
            fs::remove_file(path)?
        }
    }
    write_file(&manifest, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn rules() -> WorldgenPatchset {
        use MobSpawnAction::*;
        use OreGenAction::*;
        let mut p = WorldgenPatchset::default();
        let entity_id = String::from("a:mob");
        for (id, action) in [
            (
                "add",
                AddSpawn {
                    entity_id: entity_id.clone(),
                    weight: 3,
                    min_count: 1,
                    max_count: 2,
                },
            ),
            (
                "remove",
                RemoveSpawn {
                    entity_ids: vec![],
                    entity_tag: Some("a:hostile".into()),
                },
            ),
            (
                "replace",
                ReplaceSpawn {
                    entity_id,
                    weight: 7,
                    min_count: 2,
                    max_count: 4,
                },
            ),
        ] {
            p.mobs.push(MobSpawnRule {
                id: id.into(),
                name: id.into(),
                enabled: true,
                biomes: BiomeSelector::Tag("#minecraft:is_overworld".into()),
                action,
            })
        }
        let ore = |distribution, count| StandardOre {
            block_id: "a:ore".into(),
            replace_targets: vec![
                OreTargetSpec::Tag("a:stones".into()),
                OreTargetSpec::Block("a:stone".into()),
            ],
            vein_size: 6,
            discard_air_chance: 0.25,
            count,
            min_y: -32,
            max_y: 52,
            distribution,
        };
        for (id, action) in [
            (
                "disable",
                RemoveFeature {
                    feature_ids: vec!["a:custom".into()],
                },
            ),
            (
                "new",
                AddStandardOre {
                    feature_id: "modklin:deep".into(),
                    ore: ore(HeightDistribution::Trapezoid, OreCountSpec::Count(5)),
                },
            ),
            (
                "edit",
                OverrideStandardOre {
                    original_feature_id: "a:old".into(),
                    ore: ore(HeightDistribution::Uniform, OreCountSpec::Rarity(3)),
                },
            ),
            (
                "raw",
                RawFeatureOverride {
                    target_feature_id: "a:custom".into(),
                    configured_json: Some(r#"{"type":"a:generator","config":{"extra":1}}"#.into()),
                    placed_json: Some(r#"{"feature":"a:other","placement":[]}"#.into()),
                },
            ),
        ] {
            p.ores.push(OreGenRule {
                id: id.into(),
                name: id.into(),
                enabled: true,
                biomes: if id == "raw" {
                    BiomeSelector::All
                } else {
                    BiomeSelector::Ids(vec!["minecraft:plains".into()])
                },
                step: Default::default(),
                action,
            })
        }
        p
    }
    fn preview(p: &WorldgenPatchset, c: &Catalog, v: &str) -> WorldgenExportPlan {
        export(
            p,
            c,
            VersionProfile::detect(
                Some(v),
                Some(if v.starts_with("1.21.") {
                    "NeoForge"
                } else {
                    "Forge"
                }),
            ),
            WorldgenBackendKind::Auto,
        )
    }
    #[test]
    fn round_trip_and_export() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let p = rules();
        p.save(game).unwrap();
        assert_eq!(WorldgenPatchset::load(game).unwrap(), p);
        for (v, loader, format) in [
            ("1.21.1", "neoforge", 48),
            ("1.20.1", "forge", 15),
            ("1.19.2", "forge", 10),
        ] {
            let plan = preview(&p, &Catalog::default(), v);
            let read = |path: &str| serde_json::from_str::<Value>(&plan.files[path]).unwrap();
            assert_eq!(read("pack.mcmeta")["pack"]["pack_format"], format);
            let modifier =
                |id: &str| read(&format!("data/modklin/{loader}/biome_modifier/{id}.json"));
            for (id, kind) in [
                ("add", "add_spawns"),
                ("remove", "remove_spawns"),
                ("replace_add", "add_spawns"),
                ("replace_remove", "remove_spawns"),
                ("disable", "remove_features"),
                ("new", "add_features"),
                ("edit_remove", "remove_features"),
                ("edit_add", "add_features"),
            ] {
                assert_eq!(modifier(id)["type"], format!("{loader}:{kind}"))
            }
            assert_eq!(modifier("remove")["entity_types"], "#a:hostile");
            assert_eq!(modifier("replace_remove")["entity_types"], json!(["a:mob"]));
            assert_eq!(modifier("replace_add")["spawners"][0]["maxCount"], 4);
            assert_eq!(modifier("edit_remove")["features"][0], "a:old");
            assert_eq!(modifier("edit_add")["features"][0], "modklin:override_edit");
            assert_eq!(modifier("disable")["steps"][0], "underground_ores");
            assert_eq!(
                read("data/a/worldgen/configured_feature/other.json")["config"]["extra"],
                1
            );
            assert_eq!(
                read("data/a/worldgen/placed_feature/custom.json")["feature"],
                "a:other"
            );
            for (name, dist) in [("deep", "trapezoid"), ("override_edit", "uniform")] {
                let placed = read(&format!("data/modklin/worldgen/placed_feature/{name}.json"));
                assert_eq!(
                    placed["placement"][2]["height"]["type"],
                    format!("minecraft:{dist}")
                );
                let cfg = read(&format!(
                    "data/modklin/worldgen/configured_feature/{name}.json"
                ));
                assert_eq!(cfg["config"]["targets"][1]["target"]["block"], "a:stone");
            }
        }
    }
    #[test]
    fn bridge_and_invalid_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let dump = game.join(".modklin/dump");
        fs::create_dir_all(&dump).unwrap();
        fs::write(dump.join("registries.json"),json!({
            "source":"integrated_server","entities":[{"id":"a:mob","name":"Mob","category":"monster"}],
            "entity_tags":{"a:hostile":["a:mob"]},"biomes":[{"id":"a:land","name":"Land"}],
            "biome_tags":{"minecraft:is_overworld":["a:land"]},"dimensions":["minecraft:overworld"],
            "placed_features":["a:missing"],"structures":[],"loot_tables":[],"advancements":[],
            "mob_effects":[],"enchantments":[]
        }).to_string()).unwrap();
        let c = inspect(game, &[], []).unwrap();
        assert!(matches!(
            c.features["a:missing"],
            FeatureOrigin::CustomPlacedFeature { feature_type: None }
        ));
        let mut p = rules();
        p.ores.clear();
        p.mobs[0].biomes = BiomeSelector::Dimensions(vec!["minecraft:overworld".into()]);
        p.mobs[1].biomes = BiomeSelector::All;
        p.mobs[2].enabled = false;
        let plan = preview(&p, &c, "1.21.1");
        assert_eq!(plan.files.len(), 3);
        for (_, s) in plan.files.iter().filter(|(k, _)| k.ends_with(".json")) {
            assert_eq!(
                serde_json::from_str::<Value>(s).unwrap()["biomes"],
                json!(["a:land"])
            );
        }
        sync(game, &c, &plan).unwrap();
        for id in ["../bad", "remove"] {
            p.mobs[0].id = id.into();
            let invalid = preview(&p, &c, "1.21.1");
            assert!(sync(game, &c, &invalid).is_err());
            assert!(
                game.join(ROOTS[2])
                    .join("data/modklin/neoforge/biome_modifier/add.json")
                    .exists()
            );
        }
    }
    #[test]
    fn sync_and_inspect() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        fs::create_dir_all(game.join(".modklin/dump")).unwrap();
        fs::write(
            game.join(".modklin/dump/meta.json"),
            r#"{"mods":[{"id":"industrialupgrade"}]}"#,
        )
        .unwrap();
        let mut c = inspect(game, &[], []).unwrap();
        let plan = preview(&rules(), &c, "1.21.1");
        assert!(plan.warnings.iter().any(|w|matches!(w,WorldgenExportWarning::ExternalModConfig{mod_id,..} if mod_id=="industrialupgrade")));
        sync(game, &c, &plan).unwrap();
        let root = game.join(ROOTS[2]);
        let jar = game.join("test.jar");
        let mut zip = zip::ZipWriter::new(fs::File::create(&jar).unwrap());
        for (path, data) in &plan.files {
            zip.start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        drop(zip.finish().unwrap());
        for source in [jar, root.clone()] {
            let scan = inspect(game, &[source], []).unwrap();
            let FeatureOrigin::StandardOre(ore) = &scan.features["modklin:deep"] else {
                panic!()
            };
            assert_eq!(ore.count, Some(OreCountSpec::Count(5)));
            assert_eq!(ore.min_y, Some(json!({"absolute":-32})));
            assert_eq!(ore.distribution, Some(HeightDistribution::Trapezoid));
            assert!(
                matches!(&scan.features["a:custom"],FeatureOrigin::CustomPlacedFeature{feature_type:Some(s)} if s=="a:generator")
            );
        }
        let foreign = root.join("data/a/worldgen/placed_feature/foreign.json");
        fs::write(&foreign, "{}").unwrap();
        let raw = "data/a/worldgen/placed_feature/custom.json";
        fs::write(root.join(raw), "edited").unwrap();
        let empty = preview(&Default::default(), &c, "1.21.1");
        assert!(sync(game, &c, &empty).is_err());
        assert_eq!(fs::read_to_string(root.join(raw)).unwrap(), "edited");
        fs::write(root.join(raw), &plan.files[raw]).unwrap();
        sync(game, &c, &empty).unwrap();
        assert!(!root.join(raw).exists());
        assert!(foreign.exists());
        for (m, i) in [("paxi", 1), ("kubejs", 0)] {
            c.mods.insert(m.into());
            sync(game, &c, &plan).unwrap();
            assert!(game.join(ROOTS[i]).join(raw).exists())
        }
        assert!(!game.join(ROOTS[1]).join(raw).exists())
    }
}
