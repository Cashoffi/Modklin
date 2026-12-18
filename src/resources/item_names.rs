use crate::registry::Kind;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub const MAX_LANGUAGE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Default)]
pub struct Names {
    english: Option<Name>,
    russian: Option<Name>,
}

struct Name {
    display: String,
    search: String,
}

impl Names {
    pub fn insert_bridge(&mut self, language: &str, display: &str) {
        if display.trim().is_empty() {
            return;
        }
        let target = match language {
            "ru_ru" => &mut self.russian,
            "en_us" => &mut self.english,
            _ => return,
        };
        *target = Some(Name {
            display: display.into(),
            search: normalize(display),
        });
    }
    pub fn display(&self, russian: bool) -> Option<&str> {
        let name = if russian {
            self.russian.as_ref().or(self.english.as_ref())
        } else {
            self.english.as_ref().or(self.russian.as_ref())
        };
        name.map(|name| name.display.as_str())
    }

    pub fn score(&self, needle: &str) -> Option<u8> {
        [self.russian.as_ref(), self.english.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|name| score(&name.search, needle))
            .min()
    }
}

pub fn normalize(value: &str) -> String {
    value.trim().to_lowercase().replace('ё', "е")
}

pub fn score(value: &str, needle: &str) -> Option<u8> {
    if value == needle {
        Some(0)
    } else if value.starts_with(needle) {
        Some(1)
    } else if value.contains(needle) {
        Some(2)
    } else {
        None
    }
}

#[derive(Default)]
pub struct Languages {
    english: BTreeMap<String, String>,
    russian: BTreeMap<String, String>,
}

impl Languages {
    pub fn prefixed_names(&self, prefix: &str) -> BTreeMap<String, Names> {
        let mut names = BTreeMap::<String, Names>::new();
        for (lang, dict) in [("en_us", &self.english), ("ru_ru", &self.russian)] {
            for (key, value) in dict {
                if let Some(key) = key.strip_prefix(prefix) {
                    names
                        .entry(key.to_string())
                        .or_default()
                        .insert_bridge(lang, value);
                }
            }
        }
        names
    }
    /// Keep entity translations even when a mob has no matching loot table.
    pub fn into_entity_names(self) -> BTreeMap<String, Names> {
        let mut entities = BTreeMap::<String, Names>::new();
        for (russian, dictionary) in [(false, self.english), (true, self.russian)] {
            for (key, display) in dictionary {
                let Some(suffix) = key.strip_prefix("entity.") else {
                    continue;
                };
                let names = entities.entry(suffix.to_owned()).or_default();
                let name = Name {
                    search: normalize(&display),
                    display,
                };
                if russian {
                    names.russian = Some(name)
                } else {
                    names.english = Some(name)
                }
            }
        }
        entities
    }

    pub fn merge(&mut self, language: &str, reader: impl Read) {
        let Some(Value::Object(entries)) = read_json(reader, MAX_LANGUAGE_BYTES) else {
            return;
        };
        let dictionary = match language {
            "en_us" => &mut self.english,
            "ru_ru" => &mut self.russian,
            _ => return,
        };
        for (key, value) in entries {
            if dictionary.len() >= 100_000 {
                break;
            }
            if key.len() <= 350
                && (key.starts_with("item.")
                    || key.starts_with("block.")
                    || key.starts_with("enchantment.")
                    || key.starts_with("multiblock.")
                    || key.starts_with("occultism.jei.")
                    || key.starts_with("job.occultism.")
                    || key.starts_with("ritual.occultism.sacrifice.")
                    || key.starts_with("entity.")
                    || key.starts_with("tag."))
                && let Value::String(label) = value
                && !label.is_empty()
                && label.len() <= 400
                && !label.chars().any(char::is_control)
            {
                dictionary.insert(key, label);
            }
        }
    }

    pub fn knows_vanilla(&self) -> bool {
        self.english.contains_key("item.minecraft.bow")
    }

    pub fn names(&self, kind: Kind, id: &str, registry: Option<&str>) -> Names {
        let Some((namespace, path)) = id.trim_start_matches('#').split_once(':') else {
            return Names::default();
        };
        let suffix = format!("{namespace}.{}", path.replace('/', "."));
        let keys = match kind {
            Kind::Item => vec![format!("item.{suffix}"), format!("block.{suffix}")],
            Kind::Block => vec![format!("block.{suffix}"), format!("item.{suffix}")],
            Kind::Tag => vec![format!("tag.{}.{suffix}", registry.unwrap_or("item"))],
            Kind::Recipe => return Names::default(),
            Kind::LootTable => {
                if let Some(rest) = path.strip_prefix("entities/") {
                    let full = format!("entity.{namespace}.{}", rest.replace('/', "."));
                    if let Some((base, _)) = rest.split_once('/') {
                        vec![full, format!("entity.{namespace}.{base}")]
                    } else {
                        vec![full]
                    }
                } else if let Some(rest) = path.strip_prefix("blocks/") {
                    let dot = rest.replace('/', ".");
                    vec![
                        format!("block.{namespace}.{dot}"),
                        format!("item.{namespace}.{dot}"),
                    ]
                } else {
                    return Names::default();
                }
            }
        };
        let find = |dictionary: &BTreeMap<String, String>| {
            keys.iter()
                .find_map(|key| dictionary.get(key))
                .map(|name| Name {
                    display: name.clone(),
                    search: normalize(name),
                })
        };
        Names {
            english: find(&self.english),
            russian: find(&self.russian),
        }
    }

    pub fn prism_russian(&mut self, prism: &Path, version: &str) {
        let Some(meta) = read_file(
            &prism
                .join("meta/net.minecraft")
                .join(format!("{version}.json")),
            MAX_LANGUAGE_BYTES,
        ) else {
            return;
        };
        let Some(index) = meta
            .get("assetIndex")
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str)
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 64
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        else {
            return;
        };
        let assets = prism.join("assets");
        let Some(index) = read_file(
            &assets.join("indexes").join(format!("{index}.json")),
            4 * 1024 * 1024,
        ) else {
            return;
        };
        let Some(hash) = index
            .get("objects")
            .and_then(|v| v.get("minecraft/lang/ru_ru.json"))
            .and_then(|v| v.get("hash"))
            .and_then(Value::as_str)
            .filter(|hash| hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            return;
        };
        if let Ok(file) = File::open(assets.join("objects").join(&hash[..2]).join(hash)) {
            self.merge("ru_ru", file);
        }
    }
}

fn read_file(path: &Path, limit: u64) -> Option<Value> {
    read_json(File::open(path).ok()?, limit)
}

fn read_json(reader: impl Read, limit: u64) -> Option<Value> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
}
