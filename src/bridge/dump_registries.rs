use crate::recipe_dump::parse;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrySource {
    IntegratedServer,
    ClientOnly,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootKind {
    Block,
    Entity,
    Chest,
    Gameplay,
    Archaeology,
    Other,
}
#[derive(Debug, Deserialize)]
pub struct Entity {
    pub id: String,
    pub name: String,
    pub category: String,
}
#[derive(Debug, Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}
#[derive(Debug, Deserialize)]
pub struct Advancement {
    pub id: String,
    pub title: String,
}
#[derive(Debug, Deserialize)]
pub struct Table {
    pub id: String,
    pub kind: LootKind,
}
#[derive(Debug, Deserialize)]
pub struct Registries {
    pub source: RegistrySource,
    pub entities: Vec<Entity>,
    pub entity_tags: BTreeMap<String, Vec<String>>,
    pub biomes: Vec<Named>,
    pub biome_tags: BTreeMap<String, Vec<String>>,
    pub dimensions: Vec<String>,
    pub structures: Vec<String>,
    pub placed_features: Vec<String>,
    pub loot_tables: Vec<Table>,
    pub advancements: Vec<Advancement>,
    pub mob_effects: Vec<Named>,
    pub enchantments: Vec<Named>,
}

pub fn load(game: &Path) -> Result<Option<Registries>, String> {
    let root = game.join(".modklin/dump");
    if root.join("manifest.json").is_file() {
        let s = crate::bridge_v1::load_metadata(&root)?;
        let mut r = Registries {
            source: if s.manifest["side"] == "client" {
                RegistrySource::ClientOnly
            } else {
                RegistrySource::IntegratedServer
            },
            entities: vec![],
            biomes: vec![],
            dimensions: vec![],
            structures: vec![],
            placed_features: vec![],
            loot_tables: vec![],
            advancements: vec![],
            mob_effects: vec![],
            enchantments: vec![],
            entity_tags: s.tags("entity_type").into_iter().collect(),
            biome_tags: s.tags("biome").into_iter().collect(),
        };
        for entry in s.rows("registries") {
            let Some(key) = entry["id"].as_str() else {
                continue;
            };
            let id = key.to_owned();
            let name = s
                .sections
                .get("names")
                .and_then(|n| n[key].as_str())
                .or_else(|| entry["name"].as_str())
                .unwrap_or(key)
                .to_owned();
            match entry["kind"].as_str() {
                Some("entity_type") => r.entities.push(Entity {
                    id,
                    name,
                    category: entry["category"].as_str().unwrap_or_default().into(),
                }),
                Some("biome") => r.biomes.push(Named { id, name }),
                Some("dimension") => r.dimensions.push(id),
                Some("structure") => r.structures.push(id),
                Some("placed_feature") => r.placed_features.push(id),
                _ => {}
            }
        }
        for t in s.rows("loot_tables") {
            if let Some(id) = t["id"].as_str() {
                r.loot_tables.push(Table {
                    id: id.to_owned(),
                    // Bridge v1 can emit just id and raw_json. Use the same
                    // ID convention as the local JAR and datapack index.
                    kind: serde_json::from_value(t["kind"].clone()).unwrap_or_else(|_| {
                        use crate::loot_tables::{Category, classify};
                        match classify(id) {
                            Category::Mobs => LootKind::Entity,
                            Category::Blocks => LootKind::Block,
                            Category::Chests => LootKind::Chest,
                            Category::Other => LootKind::Other,
                        }
                    }),
                })
            }
        }
        return Ok(Some(r));
    }
    let path = game.join(".modklin/dump/registries.json");
    if !path
        .try_exists()
        .map_err(|e| format!("{} — {e}", path.display()))?
    {
        return Ok(None);
    }
    let mut budget = 128 * 1024 * 1024;
    parse(&path, &mut budget).map(Some)
}
#[test]
fn optional_bridge_registries() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    assert!(load(game).unwrap().is_none());
    let dir = game.join(".modklin/dump");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("registries.json");
    std::fs::write(&path, "{}").unwrap();
    assert!(load(game).is_err());
    std::fs::write(path,r#"{"source":"integrated_server","entities":[{"id":"a:b","name":"B","category":"misc"}],"entity_tags":{"a:c":["a:b"]},"biomes":[],"biome_tags":{},"dimensions":[],"structures":[],"placed_features":[],"loot_tables":[{"id":"a:d","kind":"archaeology"}],"advancements":[],"mob_effects":[],"enchantments":[]}"#).unwrap();
    let r = load(game).unwrap().unwrap();
    assert_eq!(r.entity_tags["a:c"][0], r.entities[0].id);
    let path = dir.join("registries.json");
    let mut client: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    client["source"] = serde_json::json!("client_only");
    client["loot_tables"] = serde_json::json!([]);
    std::fs::write(path, client.to_string()).unwrap();
    let partial = load(game).unwrap().unwrap();
    assert!(matches!(partial.source, RegistrySource::ClientOnly));
    assert!(partial.loot_tables.is_empty());
    assert_eq!(partial.entities.len(), 1);
    assert!(matches!(r.loot_tables[0].kind, LootKind::Archaeology));
}

#[test]
fn bridge_v1_tables_without_kind_use_resource_paths() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join(".modklin/dump");
    std::fs::create_dir_all(&root)?;
    let mut manifest = serde_json::json!({"bridge_schema_version":1,"dump_id":"test","mc_version":"1.21.1","loader":{"id":"neoforge","version":"21.1"},"side":"integrated_server","tag_system":"registry_tags","mods":[],"capabilities":{"loot_tables":{"status":"complete"}}});
    for key in [
        "registries",
        "tags",
        "recipes",
        "creative_tabs",
        "names",
        "icons",
    ] {
        manifest["capabilities"][key] = serde_json::json!({"status":"not_requested"});
    }
    std::fs::write(root.join("manifest.json"), manifest.to_string())?;
    std::fs::write(
        root.join("loot_tables.ndjson"),
        r#"{"id":"minecraft:entities/zombie","raw_json":{"type":"minecraft:entity"}}
{"id":"demo:blocks/ore","raw_json":{}}
{"id":"minecraft:chests/test","raw_json":{}}
{"id":"demo:other","raw_json":{}}
{"id":"demo:entities/explicit","kind":"gameplay"}"#,
    )?;
    let data = load(tmp.path()).unwrap().unwrap();
    let kinds: Vec<_> = data.loot_tables.iter().map(|t| &t.kind).collect();
    use LootKind::*;
    assert!(matches!(
        kinds.as_slice(),
        [Entity, Block, Chest, Other, Gameplay]
    ));
    Ok(())
}
