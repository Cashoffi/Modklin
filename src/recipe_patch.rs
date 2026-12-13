use crate::{
    recipe_dump::Slot,
    recipes::{Draft, Kind},
};
use serde_json::{Value, json};

pub enum RecipePatch<'a> {
    Remove {
        id: &'a str,
    },
    Replace {
        original_id: &'a str,
        recipe: &'a Draft,
    },
    Add {
        id: Option<&'a str>,
        recipe: &'a Draft,
    },
}
pub type RecipePatchset<'a> = Vec<RecipePatch<'a>>;
impl<'a> RecipePatch<'a> {
    pub fn from_draft(draft: &'a Draft) -> Self {
        let id = draft.id.trim();
        if draft.replaces {
            RecipePatch::Replace {
                original_id: id,
                recipe: draft,
            }
        } else {
            RecipePatch::Add {
                id: (!id.is_empty()).then_some(id),
                recipe: draft,
            }
        }
    }
}
pub fn craft_mode(raw: &Value) -> Option<Kind> {
    match raw["type"].as_str()? {
        "minecraft:crafting_shaped" | "crafting_shaped" => Some(Kind::Shaped),
        "minecraft:crafting_shapeless" | "crafting_shapeless" => Some(Kind::Shapeless),
        _ => None,
    }
}

// Bind each occupied cell to its original ingredient, including shared pattern keys.
fn patch_grid(
    raw: &mut Value,
    before: &[Slot],
    after: &[Slot],
    from: Kind,
    to: Kind,
) -> Option<()> {
    let inputs = before
        .iter()
        .zip(after)
        .filter(|(s, _)| s.role == "input")
        .collect::<Vec<_>>();
    if from == to
        && inputs
            .iter()
            .all(|(a, b)| a.entries == b.entries && a.count == b.count)
    {
        return Some(());
    }
    if inputs.len() != 9 {
        return None;
    }
    let mut keys = raw["key"].as_object().cloned().unwrap_or_default();
    let mut old = Vec::new();
    if from == Kind::Shaped {
        for row in raw["pattern"].as_array()? {
            for ch in row.as_str()?.chars().filter(|c| *c != ' ') {
                let k = ch.to_string();
                old.push((Some(k.clone()), keys.get(&k)?.clone()));
            }
        }
    } else {
        old.extend(
            raw["ingredients"]
                .as_array()?
                .iter()
                .cloned()
                .map(|v| (None, v)),
        );
    }
    let strings = old.iter().any(|(_, v)| v.is_string());
    // Shapeless recipes can be displayed in a different order by the viewer.
    if from == Kind::Shapeless {
        let mut ordered = Vec::new();
        for (slot, _) in &inputs {
            if slot.entries.is_empty() {
                continue;
            }
            let pos = old.iter().position(|(_, v)| {
                let id = v.as_str().or_else(|| v["item"].as_str());
                slot.entries.iter().any(|entry| {
                    Some(entry.as_str()) == id
                        || (entry.starts_with('#') && entry.strip_prefix('#') == v["tag"].as_str())
                })
            })?;
            ordered.push(old.remove(pos));
        }
        if !old.is_empty() {
            return None;
        }
        old = ordered;
    }
    let mut old = old.into_iter();
    let mut pattern = [' '; 9];
    let mut ingredients = Vec::new();
    for (i, (a, b)) in inputs.into_iter().enumerate() {
        let (key, mut value) = if a.entries.is_empty() {
            (None, Value::Null)
        } else {
            old.next()?
        };
        let Some(id) = b.entries.first() else {
            continue;
        };
        if a.entries != b.entries {
            if value.is_null() {
                value = if strings { json!(id) } else { json!({}) };
            }
            if value.is_string() {
                value = json!(id)
            } else {
                let obj = value.as_object_mut()?;
                if !a.entries.is_empty() && !obj.contains_key("item") && !obj.contains_key("tag") {
                    return None;
                }
                obj.remove("item");
                obj.remove("tag");
                if let Some(tag) = id.strip_prefix('#') {
                    obj.insert("tag".into(), json!(tag));
                } else {
                    obj.insert("item".into(), json!(id));
                }
            }
        }
        if a.count != b.count {
            value
                .as_object_mut()?
                .insert("count".into(), json!(b.count));
        }
        if to == Kind::Shapeless {
            ingredients.push(value);
            continue;
        }
        let symbol = key
            .filter(|k| keys[k] == value)
            .or_else(|| {
                keys.iter()
                    .find(|(_, v)| **v == value)
                    .map(|(k, _)| k.clone())
            })
            .or_else(|| {
                ('A'..='Z')
                    .map(|c| c.to_string())
                    .find(|k| !keys.contains_key(k))
            })?;
        pattern[i] = symbol.chars().next()?;
        keys.insert(symbol, value);
    }
    if old.next().is_some() {
        return None;
    }
    if from != to {
        raw["type"] = json!(if to == Kind::Shaped {
            "minecraft:crafting_shaped"
        } else {
            "minecraft:crafting_shapeless"
        });
    }
    if to == Kind::Shapeless {
        if ingredients.is_empty() {
            return None;
        }
        raw.as_object_mut()?.remove("pattern");
        raw.as_object_mut()?.remove("key");
        raw["ingredients"] = json!(ingredients);
    } else {
        let used = || (0..9).filter(|&i| pattern[i] != ' ');
        let left = used().map(|i| i % 3).min()?;
        let right = used().map(|i| i % 3).max()?;
        let rows = (used().next()? / 3..=used().next_back()? / 3)
            .map(|y| {
                pattern[y * 3 + left..=y * 3 + right]
                    .iter()
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        keys.retain(|k, _| pattern.iter().any(|c| c.to_string() == *k));
        raw.as_object_mut()?.remove("ingredients");
        raw["pattern"] = json!(rows);
        raw["key"] = Value::Object(keys);
    }
    Some(())
}

pub fn patch_original(
    raw: &Value,
    original: &[Slot],
    edited: &[Slot],
    mode: Option<Kind>,
) -> Option<String> {
    use crate::recipes::{
        parse_machine_template, set_machine_slot_chance, set_machine_slot_count,
        set_machine_slot_id,
    };
    let mut json = raw.clone();
    if original.len() != edited.len() {
        return None;
    }
    let grid = craft_mode(&json);
    if let Some(from) = grid {
        patch_grid(&mut json, original, edited, from, mode.unwrap_or(from))?;
    }
    let template = parse_machine_template(&json)?;

    for output in [false, true] {
        if !output && grid.is_some() {
            continue;
        }
        let fields = if output {
            &template.results
        } else {
            &template.ingredients
        };
        let pairs: Vec<_> = original
            .iter()
            .zip(edited)
            .filter(|(s, _)| s.role == if output { "output" } else { "input" })
            .collect();
        for (index, &(before, after)) in pairs.iter().enumerate() {
            if before.entries == after.entries
                && before.count == after.count
                && before.chance == after.chance
            {
                continue;
            }
            // Viewer-only auxiliary slots and reordered arrays must never shift an edit.
            let field = fields
                .get(index)
                .filter(|f| before.entries.contains(&f.id))
                .or_else(|| {
                    // Named fields (e.g. smithing) need not follow the viewer's order.
                    let mut matches = fields.iter().filter(|f| before.entries.contains(&f.id));
                    match (matches.next(), matches.next()) {
                        (Some(field), None)
                            if pairs
                                .iter()
                                .filter(|(s, _)| s.entries.contains(&field.id))
                                .count()
                                == 1 =>
                        {
                            Some(field)
                        }
                        _ => fields.get(index),
                    }
                })?;
            let fluid_tag = before.fluid()
                && field.id_key == "tag"
                && field.count == Some(before.count)
                && pairs.iter().filter(|(s, _)| s.fluid()).count() == 1
                && fields
                    .iter()
                    .filter(|f| f.count == Some(before.count) && f.id_key == "tag")
                    .count()
                    == 1;
            if !before.entries.contains(&field.id) && !fluid_tag {
                return None;
            }
            if before.entries != after.entries {
                let id = after.entries.first()?;
                if (before.fluid()
                    && (!after.fluid() || id.starts_with('#') != (field.id_key == "tag")))
                    || (field.id_key == "id" && id.starts_with('#'))
                    || !set_machine_slot_id(&mut json, field, id)
                {
                    return None;
                }
            }
            if before.count != after.count
                && (!field.supports_count || !set_machine_slot_count(&mut json, field, after.count))
            {
                return None;
            }
            if before.chance != after.chance
                && (!field.supports_chance
                    || !set_machine_slot_chance(&mut json, field, after.chance))
            {
                return None;
            }
        }
    }
    serde_json::to_string_pretty(&json).ok()
}
