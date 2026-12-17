use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
const PROJECT: &str = ".modklin/loot_rules.json";

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LootPatchset {
    pub rules: Vec<LootRule>,
}
impl LootPatchset {
    pub fn load(game: &Path) -> io::Result<Self> {
        match fs::File::open(game.join(PROJECT)) {
            Ok(file) => Ok(serde_json::from_reader(io::BufReader::new(file))?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    pub fn save(&self, game: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        serde_json::from_slice::<Self>(&bytes)?;
        write_file(&game.join(PROJECT), &bytes)
    }
}
pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use io::Write;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct LootRule {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub mode: LootMode,
    pub target: LootTarget,
    pub conditions: Vec<LootConditionRule>,
    /// Leading actions owned by native rows. Manual actions always follow them.
    #[serde(default)]
    pub native_count: usize,
    pub actions: Vec<LootActionRule>,
}
impl LootRule {
    pub fn native_range(&self, id: &str) -> std::ops::Range<usize> {
        use LootActionRule::*;
        let end = self.native_count.min(self.actions.len());
        let actions = &self.actions[..end];
        for (i, a) in actions.iter().enumerate() {
            match a {
                RemoveLoot {
                    filter: ItemFilterSpec::Id(x),
                } if x == id => {
                    let pair = matches!(actions.get(i+1),Some(AddEntry(LootEntrySpec::Item{id:x,..})) if x==id);
                    return i..i + 1 + usize::from(pair);
                }
                ReplaceLoot {
                    filter: ItemFilterSpec::Id(x),
                    ..
                } if x == id => return i..i + 1,
                _ => (),
            }
        }
        end..end
    }

    pub fn set_native(&mut self, range: std::ops::Range<usize>, actions: Vec<LootActionRule>) {
        self.native_count = self.native_count.min(self.actions.len()) - range.len() + actions.len();
        self.actions.splice(range, actions);
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootMode {
    Modifier,
    DirectTable,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootTarget {
    Entity {
        ids: Vec<String>,
        tag: Option<String>,
    },
    Block {
        ids: Vec<String>,
        tag: Option<String>,
        regex: Option<String>,
    },
    Table {
        ids: Vec<String>,
        regex: Option<String>,
        mod_id: Option<String>,
        loot_types: Vec<LootType>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootType {
    Block,
    BlockUse,
    Chest,
    Fishing,
    Entity,
    Equipment,
    Archaeology,
    Gift,
    Vault,
    PiglinBarter,
    AdvancementReward,
    AdvancementEntity,
    AdvancementLocation,
    Command,
    Selector,
    Shearing,
    Generic,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct LootConditionRule {
    pub negate: bool,
    pub condition: LootCondition,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootCondition {
    RandomChance {
        probability: f64,
    },
    RandomChanceWithLooting {
        base: f64,
        per_level: f64,
        max_level: u8,
    },
    KilledByPlayer,
    Biome {
        ids_or_tags: Vec<String>,
    },
    Dimension {
        ids: Vec<String>,
    },
    Structure {
        ids_or_tags: Vec<String>,
        exact: bool,
    },
    MainHand {
        filter: ItemFilterSpec,
    },
    Tool {
        filter: ItemFilterSpec,
    },
    Weather {
        raining: Option<bool>,
        thundering: Option<bool>,
    },
    Time {
        period: Option<i64>,
        min: i64,
        max: i64,
    },
    DamageSourceTag {
        tag_id: String,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemFilterSpec {
    Any,
    None,
    Id(String),
    Tag(String),
    Mod(String),
    Not(Box<ItemFilterSpec>),
    HasEnchantment {
        id: String,
        min: Option<u32>,
        max: Option<u32>,
    },
    HasComponent(String),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct NumberRange {
    pub min: i32,
    pub max: i32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct WeightedLootEntry {
    pub entry: LootEntrySpec,
    pub weight: i32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootEntrySpec {
    Item {
        id: String,
        count: NumberRange,
        chance: Option<f64>,
        looting_bonus: Option<NumberRange>,
        ore_fortune: bool,
    },
    Tag {
        tag_id: String,
        expanded: bool,
    },
    TableReference {
        table_id: String,
    },
    Empty,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootActionRule {
    AddEntry(LootEntrySpec),
    AddWeightedPool {
        rolls: NumberRange,
        bonus_rolls: Option<NumberRange>,
        entries: Vec<WeightedLootEntry>,
    },
    RemoveLoot {
        filter: ItemFilterSpec,
    },
    ReplaceLoot {
        filter: ItemFilterSpec,
        replacement: LootEntrySpec,
        preserve_count: bool,
    },
    DropExperience {
        amount: NumberRange,
    },
    ClearTable,
    RemoveTag {
        tag_id: String,
    },
    RemoveReference {
        table_id: String,
    },
}
