use crate::{
    loot_rules::write_file,
    mc_version_profile::VersionProfile,
    recipe_dump::{Tags, exact_id, parse},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs, io,
    path::Path,
};
const CONFIG: &str = ".modklin/unifier.json";
const SERVER: &str = "kubejs/server_scripts/modklin-unify.js";
const CLIENT: &str = "kubejs/client_scripts/modklin-unify-hide.js";
const EMI: &str = "kubejs/assets/emi/index/stacks/modklin_unify.json";
const PRIORITY: [&str; 7] = [
    "minecraft",
    "create",
    "mekanism",
    "thermal",
    "immersiveengineering",
    "alltheores",
    "kubejs",
];

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub mod_priority: Vec<String>,
    pub groups: Vec<UnifyGroupRule>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct UnifyGroupRule {
    pub tag_id: String,
    pub enabled: bool,
    pub canonical_item: String,
    pub duplicates: Vec<String>,
    pub replace_inputs: bool,
    pub replace_outputs: bool,
    pub clean_tags: bool,
    pub hide_duplicates: bool,
}
impl UnifyGroupRule {
    pub fn choose(&mut self, id: &str) {
        if let Some(i) = self.duplicates.iter().position(|v| v == id) {
            std::mem::swap(&mut self.canonical_item, &mut self.duplicates[i]);
            self.duplicates.sort();
        }
    }
}
#[derive(Default)]
pub struct Item {
    pub tags: BTreeSet<String>,
    pub inputs: usize,
    pub outputs: usize,
    pub custom: bool,
}
#[derive(Default)]
pub struct Scan {
    pub items: BTreeMap<String, Item>,
    pub groups: BTreeMap<String, Vec<String>>,
    pub config: Config,
    pub profile: VersionProfile,
}
fn namespace(id: &str) -> &str {
    id.split(':').next().unwrap()
}
pub fn category(tag: &str) -> Option<usize> {
    if !tag.contains(':') {
        return ["ingot", "ore", "plate", "dust", "nugget", "block", "gem"]
            .iter()
            .position(|k| tag.starts_with(k))
            .map(|n| n + 1);
    }
    let (kind, name) = tag.split_once(':')?.1.split_once('/')?;
    if name.is_empty() {
        return None;
    }
    Some(match kind {
        "ingots" => 1,
        "ores" => 2,
        "plates" => 3,
        "dusts" => 4,
        "nuggets" => 5,
        "storage_blocks" => 6,
        "raw_materials" | "gears" | "rods" | "wires" | "gems" => 7,
        _ => return None,
    })
}
#[derive(Deserialize)]
struct Recipe {
    recipe_type: Option<String>,
    raw_json: Option<Raw>,
    category_id: Option<String>,
    #[serde(default)]
    slots: Vec<Slot>,
}
#[derive(Deserialize)]
struct Raw {
    r#type: Option<String>,
}
#[derive(Deserialize)]
struct Slot {
    role: String,
    kind: String,
    #[serde(default)]
    entries: Vec<String>,
}
fn vanilla(ty: &str) -> bool {
    ty.strip_prefix("minecraft:").is_some_and(|s| {
        s.starts_with("crafting_")
            || s.starts_with("smithing_")
            || matches!(
                s,
                "smelting" | "blasting" | "smoking" | "campfire_cooking" | "stonecutting"
            )
    })
}
impl Scan {
    pub fn load(game: &Path, profile: VersionProfile) -> Result<Self, String> {
        let dir = game.join(".modklin/dump");
        let mut budget = 128 * 1024 * 1024;
        let (tags, recipes): (Tags, Vec<Recipe>) = if dir.join("manifest.json").is_file() {
            let s = crate::bridge_v1::load(&dir)?;
            (
                s.tags("item").into_iter().collect(),
                s.rows("recipes")
                    .iter()
                    .filter_map(|v| serde_json::from_value(v.clone()).ok())
                    .collect(),
            )
        } else {
            (
                parse(&dir.join("tags.json"), &mut budget)?,
                parse(&dir.join("recipes.json"), &mut budget)?,
            )
        };
        let path = game.join(CONFIG);
        let mut config: Config = if path.try_exists().map_err(|e| e.to_string())? {
            parse(&path, &mut budget)?
        } else {
            Config::default()
        };
        let mut index = BTreeMap::<String, BTreeSet<String>>::new();
        let mut mods = BTreeSet::new();
        for (tag, ids) in tags {
            let tag = tag.trim_start_matches('#');
            if !crate::recipes::valid_id(tag)
                && !(profile.ct() && crate::crafttweaker_gen::ore(tag))
            {
                continue;
            }
            let members = index.entry(tag.to_owned()).or_default();
            for id in ids.into_iter().filter(|id| {
                exact_id(id)
                    && !matches!(id.as_str(), "minecraft:air" | "minecraft:empty")
                    && !matches!(namespace(id), "jei" | "rei" | "virtual" | "kubejs_virtual")
            }) {
                mods.insert(namespace(&id).to_owned());
                members.insert(id);
            }
        }
        let mut seen = BTreeSet::new();
        config.mod_priority.retain(|m| seen.insert(m.clone()));
        for m in PRIORITY.into_iter().map(String::from).chain(mods) {
            if seen.insert(m.clone()) {
                config.mod_priority.push(m)
            }
        }
        let mut scan = Self {
            profile,
            ..Default::default()
        };
        let mut old: BTreeMap<_, _> = config
            .groups
            .drain(..)
            .map(|g| (g.tag_id.clone(), g))
            .collect();
        for (tag, ids) in &index {
            if !(tag.starts_with("c:")
                || profile.kube.is_some_and(|v| v <= 6) && tag.starts_with("forge:")
                || profile.ct() && crate::crafttweaker_gen::ore(tag))
                || category(tag).is_none()
                || ids
                    .iter()
                    .map(|s| namespace(s))
                    .collect::<BTreeSet<_>>()
                    .len()
                    < 2
            {
                continue;
            }
            let members: Vec<_> = ids.iter().cloned().collect();
            for id in ids {
                scan.items.entry(id.clone()).or_default();
            }
            let mut g = old.remove(tag).unwrap_or_else(|| UnifyGroupRule {
                tag_id: tag.clone(),
                enabled: false,
                canonical_item: String::new(),
                duplicates: vec![],
                replace_inputs: true,
                replace_outputs: true,
                clean_tags: true,
                hide_duplicates: true,
            });
            if !ids.contains(&g.canonical_item) {
                g.enabled = false;
                g.canonical_item = preferred(&members, &config.mod_priority).to_owned();
            }
            g.duplicates = members
                .iter()
                .filter(|id| **id != g.canonical_item)
                .cloned()
                .collect();
            config.groups.push(g);
            scan.groups.insert(tag.clone(), members);
        }
        for (tag, ids) in &index {
            for id in ids {
                if let Some(item) = scan.items.get_mut(id) {
                    item.tags.insert(tag.clone());
                }
            }
        }
        for r in recipes {
            let ty = r
                .recipe_type
                .or_else(|| r.raw_json.and_then(|x| x.r#type))
                .or(r.category_id)
                .unwrap_or_default();
            let mut used = HashSet::new();
            for slot in &r.slots {
                if !matches!(slot.kind.as_str(), "item" | "tag" | "item_tag") {
                    continue;
                }
                let output = slot.role == "output";
                for entry in &slot.entries {
                    let mut count = |id: &str| {
                        if let Some(item) = scan.items.get_mut(id)
                            && used.insert((id.to_owned(), output))
                        {
                            if output {
                                item.outputs += 1
                            } else {
                                item.inputs += 1
                            }
                            item.custom |= !vanilla(&ty);
                        }
                    };
                    if slot.kind != "item" || entry.starts_with('#') {
                        if let Some(ids) = index.get(entry.trim_start_matches('#')) {
                            for id in ids {
                                count(id)
                            }
                        }
                    } else {
                        count(entry)
                    }
                }
            }
        }
        scan.config = config;
        Ok(scan)
    }
    pub fn apply(&mut self) {
        for g in &mut self.config.groups {
            g.choose(preferred(
                &self.groups[&g.tag_id],
                &self.config.mod_priority,
            ))
        }
    }
    pub fn generate(&self) -> Scripts {
        if self.profile.disabled() {
            return Scripts::default();
        }
        if self.profile.ct() {
            return Scripts {
                server: crate::crafttweaker_gen::unify(self),
                ..Default::default()
            };
        }
        let exact = if self.profile.capabilities.supports_exact_input_replacement {
            ", true"
        } else {
            ""
        };
        let mut tags = String::new();
        let mut recipes = String::new();
        let mut hidden = BTreeSet::new();
        for g in self.config.groups.iter().filter(|g| g.enabled) {
            let tag = &g.tag_id;
            let canonical = &g.canonical_item;
            for id in &g.duplicates {
                if g.clean_tags && self.items[id].tags.contains(tag) {
                    tags += &format!("    event.remove('{tag}', '{id}')\n")
                }
                if g.replace_inputs {
                    recipes += &format!("    event.replaceInput({{}}, '{id}', '#{tag}'{exact})\n")
                }
                if g.replace_outputs {
                    recipes +=
                        &format!("    event.replaceOutput({{}}, '{id}', '{canonical}'{exact})\n")
                }
                if g.hide_duplicates {
                    hidden.insert(id);
                }
            }
            if g.clean_tags {
                tags += &format!("    event.add('{tag}', '{canonical}')\n")
            }
        }
        let mut scripts = Scripts::default();
        if !tags.is_empty() || !recipes.is_empty() {
            scripts.server = format!(
                "(() => {{\n  ServerEvents.tags('item', event => {{\n{tags}  }})\n  ServerEvents.recipes(event => {{\n{recipes}  }})\n}})();\n"
            );
        }
        if self.profile.legacy_js() {
            scripts.server = scripts
                .server
                .replace("ServerEvents.tags('item',", "onEvent('item.tags',")
                .replace("ServerEvents.recipes(", "onEvent('recipes', ");
            for (name, on) in [
                ("jei", self.profile.capabilities.supports_jei),
                ("rei", self.profile.capabilities.supports_rei),
            ] {
                if on && !hidden.is_empty() {
                    scripts.client += &format!("onEvent('{name}.hide.items', event => {{\n");
                    for id in &hidden {
                        scripts.client += &format!("event.hide('{id}')\n")
                    }
                    scripts.client += "})\n"
                }
            }
            return scripts;
        }
        if !hidden.is_empty() {
            let legacy = self.profile.kube == Some(6);
            let action = if legacy { "hide" } else { "remove" };
            let entries: String = hidden
                .iter()
                .map(|id| format!("    event.{action}('{id}')\n"))
                .collect();
            scripts.client = if legacy {
                let removed: Vec<_> = hidden.iter().map(|s| format!("item:{s}")).collect();
                scripts.emi = serde_json::json!({"removed": removed}).to_string();
                let mut body = String::from("(() => {\n");
                for (on, name, events, hide) in [
                    (
                        self.profile.capabilities.supports_jei,
                        "jei",
                        "JEIEvents",
                        "hideItems(",
                    ),
                    (
                        self.profile.capabilities.supports_rei,
                        "roughlyenoughitems",
                        "REIEvents",
                        "hide('minecraft:item', ",
                    ),
                ] {
                    if on {
                        body += &format!(
                            "  if (Platform.isLoaded('{name}') && typeof {events} !== 'undefined') {{\n    {events}.{hide}event => {{\n{entries}    }})\n  }}\n"
                        )
                    }
                }
                body + "})();\n"
            } else {
                format!(
                    "(() => {{\n  RecipeViewerEvents.removeEntries('item', event => {{\n{entries}  }})\n}})();\n"
                )
            };
        }
        scripts
    }
    pub fn save(&self, game: &Path) -> io::Result<()> {
        if self.profile.disabled() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let scripts = self.generate();
        let config = serde_json::to_string_pretty(&self.config)?;
        let mut backups = vec![];
        for (name, data) in [
            (
                if self.profile.ct() {
                    "scripts/modklin/unify.zs"
                } else {
                    SERVER
                },
                scripts.server,
            ),
            (CLIENT, scripts.client),
            (EMI, scripts.emi),
            (CONFIG, config),
        ] {
            if self.profile.ct() && (name == CLIENT || name == EMI) {
                continue;
            }
            let path = game.join(name);
            let result = (|| -> io::Result<()> {
                let old = match fs::read(&path) {
                    Ok(bytes) => Some(bytes),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                    Err(e) => return Err(e),
                };
                if data.is_empty() {
                    if old.is_none() {
                        return Ok(());
                    }
                    fs::remove_file(&path)?
                } else {
                    write_file(&path, data.as_bytes())?
                }
                backups.push((path, old));
                Ok(())
            })();
            if let Err(e) = result {
                for (p, old) in backups {
                    if let Some(bytes) = old {
                        write_file(&p, &bytes)?
                    } else {
                        fs::remove_file(p)?
                    }
                }
                return Err(e);
            }
        }
        Ok(())
    }
}
fn preferred<'a>(ids: &'a [String], priority: &[String]) -> &'a str {
    ids.iter()
        .min_by_key(|s| priority.iter().position(|m| m == namespace(s)))
        .unwrap()
}
#[derive(Default)]
pub struct Scripts {
    pub server: String,
    pub client: String,
    pub emi: String,
}

#[cfg(test)]
pub fn fixture(game: &Path, profile: VersionProfile) -> Scan {
    let dir = game.join(".modklin/dump");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("tags.json"),r##"{
"#c:ingots/steel":["create:steel","thermal:steel","thermal:steel","emi:fake","broken","minecraft:air"],
"forge:ingots/copper":["minecraft:copper_ingot","thermal:copper"],
"c:gears/tin":["demo:a","demo:b"],
"demo:machine":["thermal:steel"]
}"##).unwrap();
    fs::write(dir.join("recipes.json"),r##"[
{"recipe_type":"minecraft:smelting","slots":[{"kind":"tag","role":"input","entries":["#c:ingots/steel","ignore"]},{"kind":"item","role":"input","entries":["thermal:steel"]}]},
{"raw_json":{"type":"demo:press"},"slots":[{"kind":"item","role":"output","entries":["thermal:steel"]}]}
]"##).unwrap();
    Scan::load(game, profile).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modern_scan_and_priority() {
        let tmp = tempfile::tempdir().unwrap();
        for version in ["1.21.1", "26.1.2"] {
            let mut scan = fixture(
                tmp.path(),
                VersionProfile::detect(Some(version), Some("NeoForge")),
            );
            assert_eq!(scan.groups.len(), 1);
            let steel = &scan.items["thermal:steel"];
            assert_eq!((steel.inputs, steel.outputs, steel.custom), (1, 1, true));
            assert!(steel.tags.contains("demo:machine"));
            assert!(!scan.items["create:steel"].custom);
            let g = &mut scan.config.groups[0];
            assert_eq!(g.canonical_item, "create:steel");
            assert_eq!(g.duplicates, ["thermal:steel"]);
            g.enabled = true;
            let js = scan.generate();
            assert!(js.server.starts_with("(() => {") && js.server.ends_with("})();\n"));
            assert!(
                js.server
                    .contains("event.remove('c:ingots/steel', 'thermal:steel')")
            );
            assert!(
                js.server
                    .contains("event.add('c:ingots/steel', 'create:steel')")
            );
            assert!(
                js.server
                    .contains("replaceInput({}, 'thermal:steel', '#c:ingots/steel')")
            );
            assert!(
                js.server
                    .contains("replaceOutput({}, 'thermal:steel', 'create:steel')")
            );
            assert!(
                !js.server.contains("demo:machine") && !js.server.contains("removeAllTagsFrom")
            );
            assert!(
                js.client
                    .contains("RecipeViewerEvents.removeEntries('item',")
                    && !js.client.contains("hideItems")
            );
            assert!(js.emi.is_empty());
            scan.config.mod_priority.swap(1, 3);
            scan.apply();
            assert_eq!(scan.config.groups[0].canonical_item, "thermal:steel");
            assert_eq!(scan.config.groups[0].duplicates, ["create:steel"]);
        }
    }
    #[test]
    fn legacy_round_trip_and_cleanup() {
        for loader in ["Forge", "Fabric"] {
            let tmp = tempfile::tempdir().unwrap();
            let game = tmp.path();
            let profile = VersionProfile::detect(Some("1.20.1"), Some(loader));
            let mut scan = fixture(game, profile);
            assert_eq!(scan.groups.len(), 2);
            scan.config.groups[1].enabled = true;
            scan.save(game).unwrap();
            let mut loaded = Scan::load(game, profile).unwrap();
            assert!(loaded.config == scan.config);
            let js = fs::read_to_string(game.join(CLIENT)).unwrap();
            assert_eq!(
                js.matches("event.hide('thermal:copper')").count(),
                if loader == "Forge" { 2 } else { 1 }
            );
            assert_eq!(js.contains("JEIEvents.hideItems"), loader == "Forge");
            assert!(js.contains("REIEvents.hide('minecraft:item'"));
            assert_eq!(
                parse::<serde_json::Value>(&game.join(EMI), &mut 1024).unwrap(),
                serde_json::json!({"removed":["item:thermal:copper"]})
            );
            loaded.config.groups[1].enabled = false;
            loaded.save(game).unwrap();
            loaded.save(game).unwrap();
            for name in [SERVER, CLIENT, EMI] {
                assert!(!game.join(name).exists())
            }
        }
    }
}
