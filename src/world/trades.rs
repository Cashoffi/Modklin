use crate::{config_files::regular, recipes::valid_id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub const SCRIPT_REL: &str = "kubejs/server_scripts/modklin-villager-trades.js";
pub const WANDERING_TRADER_ID: &str = "wandering_trader";
const MAX_SCRIPT_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltinProfession {
    pub id: &'static str,
    pub en: &'static str,
    pub ru: &'static str,
}

pub const BUILTIN_PROFESSIONS: &[BuiltinProfession] = &[
    BuiltinProfession {
        id: "minecraft:armorer",
        en: "Armorer",
        ru: "Бронник",
    },
    BuiltinProfession {
        id: "minecraft:butcher",
        en: "Butcher",
        ru: "Мясник",
    },
    BuiltinProfession {
        id: "minecraft:cartographer",
        en: "Cartographer",
        ru: "Картограф",
    },
    BuiltinProfession {
        id: "minecraft:cleric",
        en: "Cleric",
        ru: "Священник",
    },
    BuiltinProfession {
        id: "minecraft:farmer",
        en: "Farmer",
        ru: "Фермер",
    },
    BuiltinProfession {
        id: "minecraft:fisherman",
        en: "Fisherman",
        ru: "Рыбак",
    },
    BuiltinProfession {
        id: "minecraft:fletcher",
        en: "Fletcher",
        ru: "Лучник",
    },
    BuiltinProfession {
        id: "minecraft:leatherworker",
        en: "Leatherworker",
        ru: "Кожевник",
    },
    BuiltinProfession {
        id: "minecraft:librarian",
        en: "Librarian",
        ru: "Библиотекарь",
    },
    BuiltinProfession {
        id: "minecraft:mason",
        en: "Mason",
        ru: "Каменщик",
    },
    BuiltinProfession {
        id: "minecraft:shepherd",
        en: "Shepherd",
        ru: "Пастух",
    },
    BuiltinProfession {
        id: "minecraft:toolsmith",
        en: "Toolsmith",
        ru: "Инструментальщик",
    },
    BuiltinProfession {
        id: "minecraft:weaponsmith",
        en: "Weaponsmith",
        ru: "Оружейник",
    },
    BuiltinProfession {
        id: WANDERING_TRADER_ID,
        en: "Wandering Trader",
        ru: "Странствующий торговец",
    },
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TradeCost {
    pub id: String,
    pub min: i64,
    pub max: i64,
}

impl Default for TradeCost {
    fn default() -> Self {
        Self {
            id: "minecraft:emerald".to_owned(),
            min: 1,
            max: 1,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TradeOffer {
    pub cost_a: TradeCost,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_b: Option<TradeCost>,
    pub output_id: String,
    pub output_count: i64,
    pub max_uses: i64,
    pub xp: i64,
    pub price_multiplier: f64,
}

impl Default for TradeOffer {
    fn default() -> Self {
        Self {
            cost_a: TradeCost::default(),
            cost_b: None,
            output_id: String::new(),
            output_count: 1,
            max_uses: 12,
            xp: 2,
            price_multiplier: 0.05,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LevelRule {
    pub level: u8,
    #[serde(default)]
    pub remove_original: bool,
    #[serde(default)]
    pub trades: Vec<TradeOffer>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ProfessionTrades {
    pub profession: String,
    #[serde(default)]
    pub levels: Vec<LevelRule>,
}

pub fn valid_profession(id: &str) -> bool {
    id == WANDERING_TRADER_ID || valid_id(id)
}

pub fn valid_item_ref(id: &str) -> bool {
    let bare = id.strip_prefix('#').unwrap_or(id);
    !bare.is_empty() && valid_id(bare)
}

pub fn profession_display_name(id: &str, russian: bool) -> &str {
    BUILTIN_PROFESSIONS
        .iter()
        .find(|entry| entry.id == id)
        .map_or(id, |entry| if russian { entry.ru } else { entry.en })
}

pub fn load(root: &Path) -> io::Result<Vec<ProfessionTrades>> {
    let Some(path) = existing_safe_path(root, SCRIPT_REL)? else {
        return Ok(Vec::new());
    };
    let file = File::open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_SCRIPT_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut raw = String::new();
    file.take(MAX_SCRIPT_BYTES + 1).read_to_string(&mut raw)?;
    if raw.len() as u64 > MAX_SCRIPT_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    parse_script(&raw)
}

pub fn parse_script(content: &str) -> io::Result<Vec<ProfessionTrades>> {
    let marker = "MODKLIN_TRADES";
    let Some(marker_pos) = content.find(marker) else {
        return Ok(Vec::new());
    };
    let rest = &content[marker_pos + marker.len()..];
    let Some(eq_pos) = rest.find('=') else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let after_eq = rest[eq_pos + 1..].trim_start();
    let mut de = serde_json::Deserializer::from_str(after_eq);
    let stored = Vec::<ProfessionTrades>::deserialize(&mut de)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut by_prof: BTreeMap<String, ProfessionTrades> = BTreeMap::new();
    for prof in stored {
        if valid_profession(&prof.profession) {
            by_prof.insert(prof.profession.clone(), prof);
        }
    }
    Ok(by_prof.into_values().collect())
}

fn clean_entries(entries: &[ProfessionTrades]) -> Vec<ProfessionTrades> {
    let mut cleaned = Vec::new();
    for prof in entries {
        if !valid_profession(&prof.profession) {
            continue;
        }
        let max_level = if prof.profession == WANDERING_TRADER_ID {
            2
        } else {
            5
        };
        let mut levels = Vec::new();
        for lvl in &prof.levels {
            if !(1..=max_level).contains(&lvl.level) {
                continue;
            }
            let trades: Vec<TradeOffer> = lvl
                .trades
                .iter()
                .filter(|t| {
                    valid_item_ref(&t.cost_a.id)
                        && valid_item_ref(&t.output_id)
                        && t.cost_b.as_ref().is_none_or(|b| valid_item_ref(&b.id))
                })
                .cloned()
                .collect();
            if lvl.remove_original || !trades.is_empty() {
                levels.push(LevelRule {
                    level: lvl.level,
                    remove_original: lvl.remove_original,
                    trades,
                });
            }
        }
        if !levels.is_empty() {
            cleaned.push(ProfessionTrades {
                profession: prof.profession.clone(),
                levels,
            });
        }
    }
    cleaned
}

pub fn script_preview(entries: &[ProfessionTrades]) -> String {
    let cleaned = clean_entries(entries);
    let json = serde_json::to_string_pretty(&cleaned).unwrap_or_else(|_| "[]".to_owned());
    format!(
        "// Generated by Modklin — Villager & Wandering Trader trades (MoreJS)\n\
         var MODKLIN_TRADES = {json};\n\n\
         function modklinTradeCost(cost) {{\n  \
           var min = Math.max(1, cost.min | 0);\n  \
           var max = Math.max(min, cost.max | 0);\n  \
           if (typeof TradeItem !== 'undefined' && typeof TradeItem.of === 'function') {{\n    \
             return min === max ? TradeItem.of(cost.id, min) : TradeItem.of(cost.id, min, max);\n  \
           }}\n  \
           return min + 'x ' + cost.id;\n\
         }}\n\n\
         function modklinTradeOut(offer) {{\n  \
           var cnt = Math.max(1, offer.output_count | 0);\n  \
           return typeof Item !== 'undefined' ? Item.of(offer.output_id, cnt) : cnt + 'x ' + offer.output_id;\n\
         }}\n\n\
         function modklinApplyOffer(trade, offer) {{\n  \
           if (!trade) return;\n  \
           if (typeof trade.maxUses === 'function') trade.maxUses(Math.max(1, offer.max_uses | 0));\n  \
           if (typeof trade.villagerExperience === 'function') trade.villagerExperience(Math.max(0, offer.xp | 0));\n  \
           if (typeof trade.priceMultiplier === 'function') trade.priceMultiplier(Math.max(0, offer.price_multiplier || 0));\n\
         }}\n\n\
         if (typeof MoreJSEvents !== 'undefined') {{\n  \
           MoreJSEvents.villagerTrades(function (event) {{\n    \
             MODKLIN_TRADES.forEach(function (prof) {{\n      \
               if (prof.profession === '{WANDERING_TRADER_ID}') return;\n      \
               (prof.levels || []).forEach(function (lvl) {{\n        \
                 if (lvl.remove_original) {{\n          \
                   if (typeof event.removeVanillaTrades === 'function') event.removeVanillaTrades([prof.profession], lvl.level);\n          \
                   if (typeof event.removeModdedTrades === 'function') event.removeModdedTrades([prof.profession], lvl.level);\n        \
                 }}\n        \
                 (lvl.trades || []).forEach(function (offer) {{\n          \
                   var inputs = [modklinTradeCost(offer.cost_a)];\n          \
                   if (offer.cost_b) inputs.push(modklinTradeCost(offer.cost_b));\n          \
                   modklinApplyOffer(event.addTrade(prof.profession, lvl.level, inputs, modklinTradeOut(offer)), offer);\n        \
                 }});\n      \
               }});\n    \
             }});\n  \
           }});\n\n  \
           MoreJSEvents.wandererTrades(function (event) {{\n    \
             MODKLIN_TRADES.forEach(function (prof) {{\n      \
               if (prof.profession !== '{WANDERING_TRADER_ID}') return;\n      \
               (prof.levels || []).forEach(function (lvl) {{\n        \
                 if (lvl.remove_original) {{\n          \
                   if (typeof event.removeVanillaTrades === 'function') event.removeVanillaTrades(lvl.level);\n          \
                   if (typeof event.removeModdedTrades === 'function') event.removeModdedTrades(lvl.level);\n        \
                 }}\n        \
                 (lvl.trades || []).forEach(function (offer) {{\n          \
                   var inputs = [modklinTradeCost(offer.cost_a)];\n          \
                   if (offer.cost_b) inputs.push(modklinTradeCost(offer.cost_b));\n          \
                   modklinApplyOffer(event.addTrade(lvl.level, inputs, modklinTradeOut(offer)), offer);\n        \
                 }});\n      \
               }});\n    \
             }});\n  \
           }});\n\
         }}\n"
    )
}

pub fn save(root: &Path, entries: &[ProfessionTrades]) -> io::Result<Option<String>> {
    let cleaned = clean_entries(entries);
    if cleaned.is_empty() {
        if let Some(existing) = existing_safe_path(root, SCRIPT_REL)? {
            fs::remove_file(existing)?;
        }
        return Ok(None);
    }
    let script = script_preview(&cleaned);
    let target = prepare_safe_path(root, SCRIPT_REL)?;
    let mut file = File::create(target)?;
    file.write_all(script.as_bytes())?;
    Ok(Some(SCRIPT_REL.to_owned()))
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

    #[test]
    fn saves_loads_and_generates_morejs_trades() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();

        let entries = vec![
            ProfessionTrades {
                profession: "minecraft:armorer".into(),
                levels: vec![LevelRule {
                    level: 1,
                    remove_original: true,
                    trades: vec![TradeOffer {
                        cost_a: TradeCost {
                            id: "minecraft:emerald".into(),
                            min: 2,
                            max: 5,
                        },
                        cost_b: Some(TradeCost {
                            id: "minecraft:iron_ingot".into(),
                            min: 4,
                            max: 4,
                        }),
                        output_id: "minecraft:iron_chestplate".into(),
                        output_count: 1,
                        max_uses: 8,
                        xp: 5,
                        price_multiplier: 0.05,
                    }],
                }],
            },
            ProfessionTrades {
                profession: WANDERING_TRADER_ID.into(),
                levels: vec![LevelRule {
                    level: 2,
                    remove_original: false,
                    trades: vec![TradeOffer {
                        output_id: "minecraft:nautilus_shell".into(),
                        ..TradeOffer::default()
                    }],
                }],
            },
        ];

        assert_eq!(save(root, &entries)?.as_deref(), Some(SCRIPT_REL));
        let script = fs::read_to_string(root.join(SCRIPT_REL))?;
        assert!(script.contains("MoreJSEvents.villagerTrades"));
        assert!(script.contains("MoreJSEvents.wandererTrades"));
        assert!(script.contains("removeVanillaTrades"));
        assert!(script.contains("minecraft:armorer"));

        let loaded = load(root)?;
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].profession, "minecraft:armorer");
        assert_eq!(loaded[1].profession, WANDERING_TRADER_ID);

        assert_eq!(save(root, &[])?, None);
        assert!(!root.join(SCRIPT_REL).exists());
        Ok(())
    }
}
