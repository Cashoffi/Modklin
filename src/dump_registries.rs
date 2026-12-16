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
        let s = crate::bridge_v1::load(&root)?;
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
                    kind: serde_json::from_value(t["kind"].clone()).unwrap_or(LootKind::Other),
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
