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
