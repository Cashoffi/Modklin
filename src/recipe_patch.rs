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

fn can_set_chance(raw: &Value, field: &crate::recipes::MachineSlot, before: &Slot) -> bool {
    let Some(entry) = raw.pointer(&field.entry_pointer).filter(|v| v.is_object()) else {
        return false;
    };
    // Separate bonus keys have different semantics. Don't add a conflicting chance.
    if [
        "extra_chance",
        "additional_chance",
        "extraChance",
        "additionalChance",
    ]
    .iter()
    .any(|key| entry.get(*key).is_some())
    {
        return false;
    }
    field.supports_chance
        || (field.chance_pointer.is_none()
            && (before.chance != 1.
                || raw["type"]
                    .as_str()
                    .is_some_and(|ty| ty.starts_with("thermal:"))))
}

// A structural edit needs a one-to-one mapping, including repeated drops
// such as the guaranteed and probabilistic crushed copper in Create.
pub fn output_array<'a>(raw: &'a Value, original: &[Slot]) -> Option<(&'static str, &'a Value)> {
    if requires_raw(raw) || raw["type"] == MECHANICAL {
        return None;
    }
    let mut keys = ["results", "outputs", "result", "output"]
        .into_iter()
        .filter(|k| raw.get(*k).is_some());
    let key = keys.next()?;
    let rows = raw[key].as_array()?;
    let outputs: Vec<_> = original.iter().filter(|s| s.output()).collect();
    if keys.next().is_some() || rows.is_empty() || rows.len() > 32 || rows.len() != outputs.len() {
        return None;
    }
    for (i, (row, slot)) in rows.iter().zip(&outputs).enumerate() {
        if slot.material() != crate::recipe_dump::Material::Item || slot.entries.len() != 1 {
            return None;
        }
        let id = &slot.entries[0];
        let value = row
            .as_str()
            .or(row["id"].as_str())
            .or(row["item"].as_str())
            .or(row["item"]["id"].as_str())?;
        if value != id || row.get("fluid").is_some() || row.get("chemical").is_some() {
            return None;
        }
        if outputs.iter().filter(|s| s.entries == slot.entries).count() > 1 {
            let count = row["count"]
                .as_u64()
                .or(row["item"]["count"].as_u64())
                .unwrap_or(1);
            let chance = crate::recipe_ir::output_chance(row).unwrap_or(1.);
            // Equal-looking drops with different hidden metadata cannot be identified safely.
            if outputs[..i].iter().enumerate().any(|(j, other)| {
                other.entries == slot.entries
                    && other.count == slot.count
                    && (other.chance - slot.chance).abs() < 1e-6
                    && rows[j] != *row
            }) {
                return None;
            }
            if count != slot.count || (chance - slot.chance).abs() > 1e-6 {
                return None;
            }
        }
    }
    Some((key, &rows[0]))
}

pub fn append_output(slots: &mut Vec<Slot>, id: &str) -> Option<usize> {
    let mut slot = slots.iter().rev().find(|s| s.output())?.clone();
    slot.extra.clear();
    slot.kind = "item".into();
    slot.entries = vec![id.to_owned()];
    slot.count = 1;
    slot.chance = 1.;
    slot.x = slot.x.saturating_add_unsigned(slot.width.max(18));
    if slot.x > 180 {
        slot.x = 4;
        slot.y = slots
            .iter()
            .map(|s| s.y.saturating_add_unsigned(s.height))
            .max()?
            .saturating_add(2);
    }
    slot.width = 18;
    slot.height = 18;
    slots.push(slot);
    Some(slots.len() - 1)
}

fn new_output(sample: &Value, slot: &Slot) -> Option<Value> {
    let id = slot.entries.first()?;
    if !crate::recipes::valid_id(id)
        || slot.entries.len() != 1
        || !slot.output()
        || slot.material() != crate::recipe_dump::Material::Item
    {
        return None;
    }
    let mut row = if sample.is_string() {
        return (slot.count == 1 && slot.chance == 1.).then(|| json!(id));
    } else if sample["item"].is_object() {
        json!({"item":{"id":id}})
    } else if sample["item"].is_string() {
        json!({"item":id})
    } else {
        json!({"id":id})
    };
    if slot.count != 1 || sample.get("count").is_some() || sample["item"].get("count").is_some() {
        if sample["item"].is_object() && sample.get("count").is_none() {
            row["item"]["count"] = json!(slot.count)
        } else {
            row["count"] = json!(slot.count)
        }
    }
    if slot.chance != 1. {
        let key = crate::recipe_ir::CHANCE_KEYS
            .into_iter()
            .find(|k| sample.get(*k).is_some())
            .unwrap_or("chance");
        row[key] = json!(slot.chance);
    }
    Some(row)
}

pub fn editable_chance(raw: &Value, original: &[Slot], index: usize, tags: &Tags) -> bool {
    if let Some((_, sample)) = output_array(raw, original) {
        if index >= original.len() {
            return sample.is_object();
        }
        if original[index].output() {
            let n = original[..index].iter().filter(|s| s.output()).count();
            return crate::recipes::parse_machine_template(raw)
                .and_then(|t| {
                    t.results
                        .get(n)
                        .map(|field| can_set_chance(raw, field, &original[index]))
                })
                .unwrap_or(false);
        }
    }
    let Some(slot) = original.get(index).filter(|s| s.output()) else {
        return false;
    };
    if requires_raw(raw) {
        return false;
    }
    let Some(template) = crate::recipes::parse_machine_template(raw) else {
        return false;
    };
    let mut fields = template
        .results
        .iter()
        .filter(|field| matches_id(slot, &field.id, tags));
    let Some(field) = fields.next() else {
        return false;
    };
    fields.next().is_none()
        && original
            .iter()
            .filter(|s| s.output() && matches_id(s, &field.id, tags))
            .count()
            == 1
        && can_set_chance(raw, field, slot)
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
    let added = edited.get(original.len()..)?;
    let removed: Vec<_> = original
        .iter()
        .zip(edited)
        .filter(|(s, _)| s.output())
        .enumerate()
        .filter_map(|(i, (old, new))| {
            (!old.entries.is_empty() && new.entries.is_empty()).then_some(i)
        })
        .collect();
    let structural = !added.is_empty() || !removed.is_empty();
    if requires_raw(raw) {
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
            if output && removed.contains(&index) {
                continue;
            }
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
            // Thermal can encode the entire stack in chance without a count key.
            let count_in_chance = output
                && field.count_pointer.is_none()
                && after.chance > 1.
                && after.chance.floor() as u64 == after.count;
            let count_changed = if output && before.chance > 1. && after.chance <= 1. {
                field.count.unwrap_or(1) != after.count
            } else {
                before.count != after.count
            };
            if count_changed
                && !count_in_chance
                && (!field.supports_count || !set_machine_slot_count(&mut json, field, after.count))
            {
                return None;
            }
            if before.chance != after.chance
                && (!can_set_chance(raw, field, before)
                    || !set_machine_slot_chance(&mut json, field, after.chance))
            {
                return None;
            }
        }
    }
    if structural {
        let (key, sample) = output_array(raw, original)?;
        let rows = json[key].as_array_mut()?;
        for i in removed.into_iter().rev() {
            rows.remove(i);
        }
        for slot in added.iter().filter(|s| !s.entries.is_empty()) {
            rows.push(new_output(sample, slot)?);
        }
        if rows.is_empty() || rows.len() > 32 {
            return None;
        }
    }
    serde_json::to_string_pretty(&json).ok()
}

/// Retain the dump's slot geometry and catalysts for fixed stations.
pub fn project_slots(category: &str, draft: &Draft, slots: &mut Vec<Slot>) -> Option<Grid> {
    let assign = |s: &mut Slot, id: Option<&String>, count, chance| {
        s.entries = id.cloned().into_iter().collect();
        if let Some(id) = id {
            s.kind = s.replacement_kind(id).into();
        }
        s.count = count;
        s.chance = chance;
    };
    if draft.kind != Kind::Custom {
        let mut inputs = draft.ingredients.iter();
        for s in slots {
            match s.role.as_str() {
                "input" => assign(s, inputs.next().and_then(Option::as_ref), 1, 1.),
                "output" => assign(s, draft.output.as_ref(), draft.count.into(), 1.),
                _ => {}
            }
        }
        return None;
    }
    let raw: Value = serde_json::from_str(&draft.custom).ok()?;
    let template = crate::recipes::parse_machine_template(&raw)?;
    let pattern = Grid::parse(&raw);
    if let Some((grid, cells)) = &pattern
        && (category == MECHANICAL
            || raw["type"] == MECHANICAL
            || grid.width > 3
            || grid.height > 3)
    {
        slots.clone_from(cells);
        return Some(*grid);
    }
    // A saved replacement can have a different number of drops than the dump.
    if !requires_raw(&raw)
        && let Some(ptr) = &template.results_array
        && let Some(rows) = raw.pointer(ptr).and_then(Value::as_array)
        && !rows.is_empty()
        && rows.len() == template.results.len()
        && template.results.iter().all(|f| {
            f.array_pointer.as_ref() == Some(ptr) && matches!(f.id_key.as_str(), "item" | "id" | "")
        })
        && slots
            .iter()
            .filter(|s| s.output())
            .all(|s| s.material() == crate::recipe_dump::Material::Item)
    {
        let mut n = 0;
        slots.retain(|s| {
            if !s.output() {
                return true;
            }
            n += 1;
            n <= rows.len()
        });
        for field in template.results.iter().skip(n) {
            append_output(slots, &field.id)?;
        }
    }
    let nine = slots.iter().filter(|s| s.role == "input").count() == 9;
    for (role, fields) in [
        ("input", template.ingredients),
        ("output", template.results),
    ] {
        let mut occupied = pattern
            .iter()
            .flat_map(|(_, cells)| cells.iter())
            .filter(|s| !s.output() && !s.entries.is_empty());
        for (i, s) in slots.iter_mut().filter(|s| s.role == role).enumerate() {
            if role == "input"
                && let Some((grid, cells)) = &pattern
            {
                let cell = if nine {
                    (i % 3 < grid.width && i / 3 < grid.height)
                        .then(|| &cells[i / 3 * grid.width + i % 3])
                } else {
                    occupied.next()
                };
                assign(s, cell.and_then(|c| c.entries.first()), 1, 1.);
            } else if let Some(field) = fields.get(i) {
                assign(
                    s,
                    Some(&field.id),
                    field.count.unwrap_or(1),
                    field.chance.unwrap_or(1.),
                );
            } else if role == "input" && craft_mode(&raw) == Some(Kind::Shapeless) {
                assign(s, None, 1, 1.);
            }
        }
    }
    None
}

#[test]
fn fixed_station_projection_keeps_positions_and_catalysts() {
    for (category, raw) in [
        (
            "minecraft:smelting",
            json!({"ingredient":{"item":"demo:a"},"result":{"id":"demo:b","count":3}}),
        ),
        (
            "create:deploying",
            json!({"ingredients":[{"item":"demo:a"},{"tag":"demo:tools"}],"results":[{"item":"demo:b","count":3}]}),
        ),
    ] {
        let (_, mut slots) = Grid::empty(3, 1);
        slots[2].role = "catalyst".into();
        slots[2].entries.push("demo:machine".into());
        let mut raw = raw;
        raw["type"] = json!(category);
        let draft = Draft {
            kind: Kind::Custom,
            custom: raw.to_string(),
            ..Default::default()
        };
        let before = slots.clone();
        assert!(project_slots(category, &draft, &mut slots).is_none());
        assert!(
            slots
                .iter()
                .zip(before)
                .all(|(a, b)| (a.x, a.y) == (b.x, b.y))
        );
        assert_eq!(slots[0].entries, ["demo:a"]);
        if category == "create:deploying" {
            assert_eq!(slots[1].entries, ["#demo:tools"]);
        }
        assert_eq!(slots[2].entries, ["demo:machine"]);
        assert_eq!(slots[3].entries, ["demo:b"]);
        assert_eq!(slots[3].count, 3);
    }
}

pub const MECHANICAL: &str = "create:mechanical_crafting";
#[derive(Clone, Copy)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub mirrored: bool,
}
impl Grid {
    pub fn empty(width: usize, height: usize) -> (Self, Vec<Slot>) {
        let grid = Self {
            width,
            height,
            mirrored: false,
        };
        let mut slots = Vec::new();
        for i in 0..=width * height {
            let out = i == width * height;
            slots.push(Slot {
                x: if out {
                    (width * 18 + 26) as i32
                } else {
                    (i % width * 18) as i32
                },
                y: if out {
                    ((height - 1) * 9) as i32
                } else {
                    (i / width * 18) as i32
                },
                width: 18,
                height: 18,
                role: if out { "output" } else { "input" }.into(),
                kind: "item".into(),
                entries: vec![],
                count: 1,
                chance: 1.,
                extra: Default::default(),
            });
        }
        (grid, slots)
    }
    pub fn resize(&mut self, slots: &mut Vec<Slot>, w: usize, h: usize) {
        let (_, mut next) = Self::empty(w, h);
        for y in 0..h.min(self.height) {
            for x in 0..w.min(self.width) {
                next[y * w + x] = slots[y * self.width + x].clone();
            }
        }
        let out = next.last_mut().unwrap();
        let old = slots.last().unwrap();
        out.entries = old.entries.clone();
        out.count = old.count;
        *slots = next;
        self.width = w;
        self.height = h;
    }
    pub fn parse(raw: &Value) -> Option<(Self, Vec<Slot>)> {
        let rows = raw["pattern"].as_array()?;
        let w = rows
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.chars().count())
            .max()?;
        if !(1..=9).contains(&w) || !(1..=9).contains(&rows.len()) {
            return None;
        }
        let (mut grid, mut slots) = Self::empty(w, rows.len());
        grid.mirrored = raw["accept_mirrored"].as_bool().unwrap_or(false);
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.as_str()?.chars().enumerate() {
                if ch == ' ' {
                    continue;
                }
                let ingredient = &raw["key"][ch.to_string()];
                let slot = &mut slots[y * w + x];
                let id = if let Some(tag) = ingredient["tag"].as_str() {
                    format!("#{tag}")
                } else {
                    ingredient["item"]
                        .as_str()
                        .or_else(|| ingredient.as_str())?
                        .to_owned()
                };
                slot.kind = slot.replacement_kind(&id).into();
                slot.entries.push(id);
            }
        }
        let out = slots.last_mut()?;
        let result = &raw["result"];
        out.entries.push(
            result["id"]
                .as_str()
                .or_else(|| result["item"].as_str())
                .or_else(|| result.as_str())?
                .to_owned(),
        );
        out.count = result["count"].as_u64().unwrap_or(1);
        Some((grid, slots))
    }
    pub fn patch(&self, original: Option<&Value>, slots: &[Slot]) -> Option<String> {
        use crate::recipes::valid_id;
        let (out, inputs) = slots.split_last()?;
        let result = out.entries.first()?;
        if !valid_id(result) || out.count == 0 || inputs.len() != self.width * self.height {
            return None;
        }
        let mut left = self.width;
        let mut right = 0;
        let mut rows = vec![vec![' '; self.width]; self.height];
        let mut key = json!({});
        let mut symbols = std::collections::HashMap::new();
        let mut alphabet = ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .chain(('!'..='~').filter(|c| !c.is_ascii_alphanumeric()));
        for (i, s) in inputs.iter().enumerate() {
            let Some(id) = s.entries.first() else {
                continue;
            };
            if !valid_id(id.strip_prefix('#').unwrap_or(id)) {
                return None;
            }
            let x = i % self.width;
            left = left.min(x);
            right = right.max(x);
            let ch = *symbols
                .entry(id)
                .or_insert_with(|| alphabet.next().unwrap());
            rows[i / self.width][x] = ch;
            key[ch.to_string()] = if let Some(tag) = id.strip_prefix('#') {
                json!({"tag":tag})
            } else {
                json!({"item":id})
            };
        }
        if symbols.is_empty() {
            return None;
        }
        let occupied = |row: &Vec<char>| row.iter().any(|&c| c != ' ');
        let pattern: Vec<String> = rows
            [rows.iter().position(occupied)?..=rows.iter().rposition(occupied)?]
            .iter()
            .map(|row| row[left..=right].iter().collect())
            .collect();
        let mut raw = original.cloned().unwrap_or(json!({}));
        raw["type"] = json!(MECHANICAL);
        raw["accept_mirrored"] = json!(self.mirrored);
        raw["key"] = key;
        raw["pattern"] = json!(pattern);
        if !raw["result"].is_object() {
            raw["result"] = json!({});
        }
        raw["result"].as_object_mut()?.remove("item");
        raw["result"]["id"] = json!(result);
        raw["result"]["count"] = json!(out.count);
        serde_json::to_string_pretty(&raw).ok()
    }
}

#[test]
fn mechanical_grid_export() {
    let raw = json!({"type":MECHANICAL,"pattern":["  #"," #I","# I"],"key":{"#":{"tag":"c:ingots/steel"},"I":{"item":"minecraft:string"}},"result":{"id":"alloyed:steel_fishing_rod","components":{"demo:x":1}},"accept_mirrored":true,"neoforge:conditions":[{"modid":"create"}],"fabric:load_conditions":[]});
    let (mut grid, mut slots) = Grid::parse(&raw).unwrap();
    assert_eq!((grid.width, grid.height, slots.len()), (3, 3, 10));
    assert!(grid.mirrored && slots[0].entries.is_empty());
    grid.resize(&mut slots, 5, 5);
    assert_eq!(slots[10].entries, ["#c:ingots/steel"]);
    slots[18].entries.push("demo:new".into());
    slots[25].count = 3;
    grid.mirrored = false;
    let custom = grid.patch(Some(&raw), &slots).unwrap();
    let v: Value = serde_json::from_str(&custom).unwrap();
    assert_eq!(v["pattern"], json!(["  A ", " AB ", "A B ", "   C"]));
    assert_eq!(v["key"]["A"], raw["key"]["#"]);
    assert_eq!(v["result"]["count"], 3);
    assert_eq!(v["result"]["components"], raw["result"]["components"]);
    assert_eq!(v["accept_mirrored"], false);
    for k in ["neoforge:conditions", "fabric:load_conditions"] {
        assert_eq!(v[k], raw[k]);
    }
    let draft = Draft {
        kind: Kind::Custom,
        custom,
        id: "alloyed:mechanical_crafting/steel_fishing_rod".into(),
        replaces: true,
        ..Draft::default()
    };
    let js = crate::recipe_export::core_fragment(&draft).unwrap();
    assert!(
        js.contains("event.remove({ id:")
            && js.contains("event.custom(")
            && js.contains("neoforge:conditions")
    );
    grid.resize(&mut slots, 1, 1);
    assert!(grid.patch(None, &slots).is_none());
}
