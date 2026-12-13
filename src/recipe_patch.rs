use crate::{
    recipe_dump::{Slot, Tags},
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

// EMI expands singleton tags into their only item.
fn matches_id(s: &Slot, id: &str, tags: &Tags) -> bool {
    s.entries.iter().any(|entry| {
        entry == id
            || (!s.fluid()
                && tags
                    .get(id)
                    .is_some_and(|items| items.len() == 1 && &items[0] == entry))
    })
}

// Bind each occupied cell to its original ingredient, including shared pattern keys.
fn patch_grid(
    raw: &mut Value,
    before: &[Slot],
    after: &[Slot],
    from: Kind,
    to: Kind,
    tags: &Tags,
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
    let compact = inputs.len() != 9;
    if compact && (from != Kind::Shaped || to != from) {
        return None;
    }
    let mut occupied = Vec::new();
    let mut keys = raw["key"].as_object().cloned().unwrap_or_default();
    let mut old = Vec::new();
    if from == Kind::Shaped {
        for (y, row) in raw["pattern"].as_array()?.iter().enumerate() {
            for (x, ch) in row.as_str()?.chars().enumerate() {
                if x >= 3 || y >= 3 {
                    return None;
                }
                if ch == ' ' {
                    continue;
                }
                occupied.push(y * 3 + x);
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
        let i = if compact { *occupied.get(i)? } else { i };
        let (key, mut value) = if a.entries.is_empty() {
            (None, Value::Null)
        } else {
            old.next()?
        };
        // Outside a normalized grid we can only use row order if the IDs agree.
        if compact {
            let tag = value["tag"].as_str().map(|t| format!("#{t}"));
            let id = value
                .as_str()
                .or_else(|| value["item"].as_str())
                .or(tag.as_deref())?;
            if !matches_id(a, id, tags) {
                return None;
            }
        }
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
        if from != to {
            raw.as_object_mut()?.remove("ingredients");
        }
        raw["pattern"] = json!(rows);
        raw["key"] = Value::Object(keys);
    }
    Some(())
}

pub fn requires_raw(raw: &Value) -> bool {
    raw["sequence"].is_array() || raw["type"] == "create:sequenced_assembly"
}

pub fn patch_original(
    raw: &Value,
    original: &[Slot],
    edited: &[Slot],
    mode: Option<Kind>,
    tags: &Tags,
) -> Option<String> {
    use crate::recipes::{
        parse_machine_template, set_machine_slot_chance, set_machine_slot_count,
        set_machine_slot_id,
    };
    let mut json = raw.clone();
    if requires_raw(raw) || original.len() != edited.len() {
        return None;
    }
    let vanilla = craft_mode(&json);
    let grid = (json["pattern"].is_array() && json["key"].is_object())
        .then_some(Kind::Shaped)
        .or(vanilla);
    if let Some(from) = grid {
        patch_grid(
            &mut json,
            original,
            edited,
            from,
            vanilla.and(mode).unwrap_or(from),
            tags,
        )?;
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
            let matches_id = |s: &Slot, id: &str| matches_id(s, id, tags);
            let field = fields
                .get(index)
                .filter(|f| matches_id(before, &f.id))
                .or_else(|| {
                    // Named fields (e.g. smithing) need not follow the viewer's order.
                    let mut matches = fields.iter().filter(|f| matches_id(before, &f.id));
                    match (matches.next(), matches.next()) {
                        (Some(field), None)
                            if pairs
                                .iter()
                                .filter(|(s, _)| matches_id(s, &field.id))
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
            if (!matches_id(before, &field.id) && !fluid_tag) || before.fluid() != after.fluid() {
                return None;
            }
            if before.entries != after.entries {
                let id = after.entries.first()?;
                if (before.fluid() && id.starts_with('#') != (field.id_key == "tag"))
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
