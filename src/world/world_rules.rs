use crate::loot_tables::{self, SaveMode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyMode {
    #[default]
    OnceNewWorld,
    EveryLoad,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DifficultyOpt {
    #[default]
    Unchanged,
    Peaceful,
    Easy,
    Normal,
    Hard,
}

impl DifficultyOpt {
    pub const ALL: [Self; 5] = [
        Self::Unchanged,
        Self::Peaceful,
        Self::Easy,
        Self::Normal,
        Self::Hard,
    ];

    pub fn mc_value(self) -> Option<&'static str> {
        match self {
            Self::Unchanged => None,
            Self::Peaceful => Some("peaceful"),
            Self::Easy => Some("easy"),
            Self::Normal => Some("normal"),
            Self::Hard => Some("hard"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoolRule {
    #[default]
    Unchanged,
    Yes,
    No,
}

impl BoolRule {
    pub const ALL: [Self; 3] = [Self::Unchanged, Self::Yes, Self::No];

    pub fn as_bool(self) -> Option<bool> {
        match self {
            Self::Unchanged => None,
            Self::Yes => Some(true),
            Self::No => Some(false),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldRulesConfig {
    pub apply_mode: ApplyMode,
    pub difficulty: DifficultyOpt,
    pub world_border: Option<i64>,

    // Player
    pub keep_inventory: BoolRule,
    pub natural_regeneration: BoolRule,
    pub do_immediate_respawn: BoolRule,
    pub players_sleeping_percentage: Option<i32>,
    pub spawn_radius: Option<i32>,
    pub fall_damage: BoolRule,
    pub fire_damage: BoolRule,
    pub drowning_damage: BoolRule,
    pub freeze_damage: BoolRule,
    pub ender_pearls_vanish_on_death: BoolRule,

    // Mobs
    pub do_mob_spawning: BoolRule,
    pub mob_griefing: BoolRule,
    pub do_insomnia: BoolRule,
    pub do_patrol_spawning: BoolRule,
    pub do_trader_spawning: BoolRule,
    pub do_warden_spawning: BoolRule,
    pub raids_enabled: BoolRule,
    pub forgive_dead_players: BoolRule,
    pub universal_anger: BoolRule,
    pub max_entity_cramming: Option<i32>,

    // World
    pub do_daylight_cycle: BoolRule,
    pub do_weather_cycle: BoolRule,
    pub do_fire_tick: BoolRule,
    pub do_vines_spread: BoolRule,
    pub random_tick_speed: Option<i32>,

    // Drops
    pub do_tile_drops: BoolRule,
    pub do_mob_loot: BoolRule,
    pub do_entity_drops: BoolRule,

    // Chat & UI
    pub announce_advancements: BoolRule,
    pub show_death_messages: BoolRule,
    pub do_limited_crafting: BoolRule,
    pub reduced_debug_info: BoolRule,
}

impl WorldRulesConfig {
    pub fn changed_count(&self) -> usize {
        let mut count = 0usize;
        if self.difficulty != DifficultyOpt::Unchanged {
            count += 1;
        }
        if self.world_border.is_some() {
            count += 1;
        }
        let bools = [
            self.keep_inventory,
            self.natural_regeneration,
            self.do_immediate_respawn,
            self.fall_damage,
            self.fire_damage,
            self.drowning_damage,
            self.freeze_damage,
            self.ender_pearls_vanish_on_death,
            self.do_mob_spawning,
            self.mob_griefing,
            self.do_insomnia,
            self.do_patrol_spawning,
            self.do_trader_spawning,
            self.do_warden_spawning,
            self.raids_enabled,
            self.forgive_dead_players,
            self.universal_anger,
            self.do_daylight_cycle,
            self.do_weather_cycle,
            self.do_fire_tick,
            self.do_vines_spread,
            self.do_tile_drops,
            self.do_mob_loot,
            self.do_entity_drops,
            self.announce_advancements,
            self.show_death_messages,
            self.do_limited_crafting,
            self.reduced_debug_info,
        ];
        count += bools.iter().filter(|b| **b != BoolRule::Unchanged).count();
        let ints = [
            self.players_sleeping_percentage,
            self.spawn_radius,
            self.max_entity_cramming,
            self.random_tick_speed,
        ];
        count += ints.iter().filter(|v| v.is_some()).count();
        count
    }

    pub fn build_commands(&self) -> Vec<String> {
        let mut cmds = Vec::new();
        if let Some(diff) = self.difficulty.mc_value() {
            cmds.push(format!("difficulty {diff}"));
        }
        if let Some(border) = self.world_border {
            cmds.push(format!("worldborder set {}", border.max(1)));
        }

        fn push_bool(cmds: &mut Vec<String>, name: &str, rule: BoolRule, invert: bool) {
            if let Some(val) = rule.as_bool() {
                let effective = if invert { !val } else { val };
                cmds.push(format!("gamerule {name} {effective}"));
            }
        }
        fn push_int(cmds: &mut Vec<String>, name: &str, val: Option<i32>) {
            if let Some(v) = val {
                cmds.push(format!("gamerule {name} {}", v.max(0)));
            }
        }

        push_bool(&mut cmds, "keepInventory", self.keep_inventory, false);
        push_bool(
            &mut cmds,
            "naturalRegeneration",
            self.natural_regeneration,
            false,
        );
        push_bool(
            &mut cmds,
            "doImmediateRespawn",
            self.do_immediate_respawn,
            false,
        );
        push_int(
            &mut cmds,
            "playersSleepingPercentage",
            self.players_sleeping_percentage,
        );
        push_int(&mut cmds, "spawnRadius", self.spawn_radius);
        push_bool(&mut cmds, "fallDamage", self.fall_damage, false);
        push_bool(&mut cmds, "fireDamage", self.fire_damage, false);
        push_bool(&mut cmds, "drowningDamage", self.drowning_damage, false);
        push_bool(&mut cmds, "freezeDamage", self.freeze_damage, false);
        push_bool(
            &mut cmds,
            "enderPearlsVanishOnDeath",
            self.ender_pearls_vanish_on_death,
            false,
        );

        push_bool(&mut cmds, "doMobSpawning", self.do_mob_spawning, false);
        push_bool(&mut cmds, "mobGriefing", self.mob_griefing, false);
        push_bool(&mut cmds, "doInsomnia", self.do_insomnia, false);
        push_bool(
            &mut cmds,
            "doPatrolSpawning",
            self.do_patrol_spawning,
            false,
        );
        push_bool(
            &mut cmds,
            "doTraderSpawning",
            self.do_trader_spawning,
            false,
        );
        push_bool(
            &mut cmds,
            "doWardenSpawning",
            self.do_warden_spawning,
            false,
        );
        push_bool(&mut cmds, "disableRaids", self.raids_enabled, true);
        push_bool(
            &mut cmds,
            "forgiveDeadPlayers",
            self.forgive_dead_players,
            false,
        );
        push_bool(&mut cmds, "universalAnger", self.universal_anger, false);
        push_int(&mut cmds, "maxEntityCramming", self.max_entity_cramming);

        push_bool(&mut cmds, "doDaylightCycle", self.do_daylight_cycle, false);
        push_bool(&mut cmds, "doWeatherCycle", self.do_weather_cycle, false);
        push_bool(&mut cmds, "doFireTick", self.do_fire_tick, false);
        push_bool(&mut cmds, "doVinesSpread", self.do_vines_spread, false);
        push_int(&mut cmds, "randomTickSpeed", self.random_tick_speed);

        push_bool(&mut cmds, "doTileDrops", self.do_tile_drops, false);
        push_bool(&mut cmds, "doMobLoot", self.do_mob_loot, false);
        push_bool(&mut cmds, "doEntityDrops", self.do_entity_drops, false);

        push_bool(
            &mut cmds,
            "announceAdvancements",
            self.announce_advancements,
            false,
        );
        push_bool(
            &mut cmds,
            "showDeathMessages",
            self.show_death_messages,
            false,
        );
        push_bool(
            &mut cmds,
            "doLimitedCrafting",
            self.do_limited_crafting,
            false,
        );
        push_bool(
            &mut cmds,
            "reducedDebugInfo",
            self.reduced_debug_info,
            false,
        );

        cmds
    }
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
        SaveMode::KubeJs => "kubejs/data/modklin",
        SaveMode::Paxi => "config/paxi/datapacks/Modklin",
        SaveMode::Datapack => "datapacks/Modklin",
    }
}

fn fn_folder(minecraft: &str) -> &'static str {
    if loot_tables::loot_folder(Some(minecraft)) == "loot_table" {
        "function"
    } else {
        "functions"
    }
}

fn pack_format(minecraft: &str) -> u32 {
    if loot_tables::loot_folder(Some(minecraft)) == "loot_table" {
        48
    } else {
        15
    }
}

fn config_path(pack: &Path) -> PathBuf {
    pack.join("data/modklin/modklin_world_rules.json")
}

pub fn load(project_root: &Path, mode: SaveMode) -> io::Result<WorldRulesConfig> {
    let primary = config_path(&pack_root(project_root, mode));
    if primary.is_file() {
        return read_config(&primary);
    }
    for fallback_mode in [SaveMode::KubeJs, SaveMode::Paxi, SaveMode::Datapack] {
        let p = config_path(&pack_root(project_root, fallback_mode));
        if p.is_file() {
            return read_config(&p);
        }
    }
    Ok(WorldRulesConfig::default())
}

fn read_config(path: &Path) -> io::Result<WorldRulesConfig> {
    let raw = fs::read_to_string(path)?;
    let cfg: WorldRulesConfig = serde_json::from_str(&raw)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    Ok(cfg)
}

pub fn save(
    project_root: &Path,
    mode: SaveMode,
    minecraft: &str,
    config: &WorldRulesConfig,
) -> io::Result<()> {
    let pack = pack_root(project_root, mode);
    let fn_dir_name = fn_folder(minecraft);
    let fn_dir = pack.join("data/modklin").join(fn_dir_name);
    let tag_dir = pack.join("data/minecraft/tags").join(fn_dir_name);
    let cfg_file = config_path(&pack);
    let main_fn = fn_dir.join("world_rules.mcfunction");
    let apply_fn = fn_dir.join("apply_world_rules.mcfunction");
    let load_tag = tag_dir.join("load.json");

    if config.changed_count() == 0 {
        for p in [&cfg_file, &main_fn, &apply_fn] {
            if p.exists() {
                let _ = fs::remove_file(p);
            }
        }
        remove_from_load_tag(&load_tag)?;
        return Ok(());
    }

    fs::create_dir_all(&fn_dir)?;
    fs::create_dir_all(&tag_dir)?;
    if let Some(parent) = cfg_file.parent() {
        fs::create_dir_all(parent)?;
    }

    if mode != SaveMode::KubeJs {
        let mcmeta = pack.join("pack.mcmeta");
        if !mcmeta.exists() {
            let body = json!({
                "pack": {
                    "pack_format": pack_format(minecraft),
                    "description": "Modklin generated world rules"
                }
            });
            fs::write(mcmeta, serde_json::to_string_pretty(&body).unwrap())?;
        }
    }

    let cfg_json =
        serde_json::to_string_pretty(config).map_err(|e| io::Error::other(e.to_string()))?;
    fs::write(&cfg_file, cfg_json)?;

    let cmds = config.build_commands();
    match config.apply_mode {
        ApplyMode::OnceNewWorld => {
            let main_body = [
                "# Generated by Modklin (apply once per world)".to_string(),
                "scoreboard objectives add modklin_rules dummy".to_string(),
                "execute unless score #applied modklin_rules matches 1 run function modklin:apply_world_rules".to_string(),
            ]
            .join("\n")
                + "\n";
            let mut apply_lines = vec!["# Generated by Modklin (applied once)".to_string()];
            apply_lines.extend(cmds);
            apply_lines.push("scoreboard players set #applied modklin_rules 1".to_string());
            fs::write(&main_fn, main_body)?;
            fs::write(&apply_fn, apply_lines.join("\n") + "\n")?;
        }
        ApplyMode::EveryLoad => {
            if apply_fn.exists() {
                let _ = fs::remove_file(&apply_fn);
            }
            let mut lines = vec!["# Generated by Modklin (every load)".to_string()];
            lines.extend(cmds);
            fs::write(&main_fn, lines.join("\n") + "\n")?;
        }
    }

    upsert_load_tag(&load_tag)?;
    Ok(())
}

fn upsert_load_tag(path: &Path) -> io::Result<()> {
    let entry = "modklin:world_rules";
    let mut values: Vec<Value> = if path.is_file() {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|v| v.get("values").and_then(Value::as_array).cloned())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let exists = values.iter().any(|v| v.as_str() == Some(entry));
    if !exists {
        values.push(Value::String(entry.to_string()));
    }
    let body = json!({ "values": values });
    fs::write(path, serde_json::to_string_pretty(&body).unwrap())
}

fn remove_from_load_tag(path: &Path) -> io::Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let raw = fs::read_to_string(path)?;
    let Ok(mut val) = serde_json::from_str::<Value>(&raw) else {
        return Ok(());
    };
    let Some(arr) = val.get_mut("values").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    arr.retain(|v| v.as_str() != Some("modklin:world_rules"));
    if arr.is_empty() {
        fs::remove_file(path)?;
    } else {
        fs::write(path, serde_json::to_string_pretty(&val).unwrap())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_once_and_every_load_modes() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();

        let mut cfg = WorldRulesConfig {
            apply_mode: ApplyMode::OnceNewWorld,
            difficulty: DifficultyOpt::Hard,
            world_border: Some(2500),
            keep_inventory: BoolRule::Yes,
            raids_enabled: BoolRule::No,
            random_tick_speed: Some(6),
            ..Default::default()
        };
        assert_eq!(cfg.changed_count(), 5);

        save(root, SaveMode::Datapack, "1.21.1", &cfg)?;
        let main_fn = root.join("datapacks/Modklin/data/modklin/function/world_rules.mcfunction");
        let apply_fn =
            root.join("datapacks/Modklin/data/modklin/function/apply_world_rules.mcfunction");
        let tag = root.join("datapacks/Modklin/data/minecraft/tags/function/load.json");
        assert!(main_fn.is_file());
        assert!(apply_fn.is_file());
        assert!(tag.is_file());
        assert!(root.join("datapacks/Modklin/pack.mcmeta").is_file());

        let apply_text = fs::read_to_string(&apply_fn)?;
        assert!(apply_text.contains("difficulty hard"));
        assert!(apply_text.contains("worldborder set 2500"));
        assert!(apply_text.contains("gamerule keepInventory true"));
        assert!(apply_text.contains("gamerule disableRaids true"));
        assert!(apply_text.contains("gamerule randomTickSpeed 6"));

        let loaded = load(root, SaveMode::Datapack)?;
        assert_eq!(loaded, cfg);

        // Switch to EveryLoad on 1.20.1 (plural functions)
        cfg.apply_mode = ApplyMode::EveryLoad;
        save(root, SaveMode::KubeJs, "1.20.1", &cfg)?;
        let kube_fn = root.join("kubejs/data/modklin/functions/world_rules.mcfunction");
        assert!(kube_fn.is_file());
        let kube_text = fs::read_to_string(&kube_fn)?;
        assert!(!kube_text.contains("scoreboard"));
        assert!(kube_text.contains("gamerule keepInventory true"));

        // Clearing all changes removes generated files
        let empty = WorldRulesConfig::default();
        save(root, SaveMode::Datapack, "1.21.1", &empty)?;
        assert!(!main_fn.exists());
        assert!(!apply_fn.exists());
        assert!(!tag.exists());
        Ok(())
    }
}
