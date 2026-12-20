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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceDomain {
    Item,
    Fluid,
    Chemical,
    Unknown,
}

impl ResourceDomain {
    pub fn from_material(m: crate::recipe_dump::Material) -> Self {
        match m {
            crate::recipe_dump::Material::Item => Self::Item,
            crate::recipe_dump::Material::Fluid => Self::Fluid,
            crate::recipe_dump::Material::Chemical => Self::Chemical,
            crate::recipe_dump::Material::Energy => Self::Unknown,
        }
    }

    pub fn from_slot(s: &Slot) -> Self {
        match s.kind.as_str() {
            "item" | "tag" => Self::Item,
            "fluid" | "fluid_tag" => Self::Fluid,
            "chemical" | "chemical_tag" => Self::Chemical,
            _ => Self::Unknown,
        }
    }

    pub fn to_material(self) -> Option<crate::recipe_dump::Material> {
        match self {
            Self::Item => Some(crate::recipe_dump::Material::Item),
            Self::Fluid => Some(crate::recipe_dump::Material::Fluid),
            Self::Chemical => Some(crate::recipe_dump::Material::Chemical),
            Self::Unknown => None,
        }
    }

    pub fn label(self, t: &crate::locale::Text) -> &'static str {
        match self {
            Self::Item => t.resource_tabs[0],
            Self::Fluid => t.resource_tabs[1],
            Self::Chemical => t.resource_tabs[2],
            Self::Unknown => "?",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotRole {
    EditableInput,
    EditableOutput,
    Catalyst,
    RenderOnly,
    ReadOnly,
}

impl SlotRole {
    pub fn is_editable(self) -> bool {
        matches!(self, Self::EditableInput | Self::EditableOutput)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrushValue {
    pub id: String,
    pub domain: ResourceDomain,
    pub is_tag: bool,
}

impl BrushValue {
    pub fn new(id: String, domain: ResourceDomain) -> Self {
        let is_tag = id.starts_with('#');
        Self { id, domain, is_tag }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotTarget {
    pub domain: ResourceDomain,
    pub role: SlotRole,
    pub json_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrushBlockReason {
    RoleNotEditable(SlotRole),
    UnknownDomain,
    MissingJsonPath,
    DomainMismatch {
        expected: ResourceDomain,
        actual: ResourceDomain,
        is_tag: bool,
    },
    TagInOutput,
}

impl BrushBlockReason {
    pub fn message(&self, t: &crate::locale::Text) -> String {
        let g = t.recipe_brush_guard;
        match self {
            Self::RoleNotEditable(SlotRole::Catalyst) => g[4].to_owned(),
            Self::RoleNotEditable(SlotRole::RenderOnly) => g[5].to_owned(),
            Self::RoleNotEditable(_) => g[6].to_owned(),
            Self::UnknownDomain => g[0].to_owned(),
            Self::MissingJsonPath => g[1].to_owned(),
            Self::DomainMismatch {
                expected,
                actual,
                is_tag,
            } => {
                let tpl = if *is_tag { g[3] } else { g[2] };
                tpl.replace("{expected}", expected.label(t))
                    .replace("{actual}", actual.label(t))
            }
            Self::TagInOutput => g[7].to_owned(),
        }
    }
}

impl SlotTarget {
    pub fn editability(&self) -> Result<(), BrushBlockReason> {
        if !self.role.is_editable() {
            return Err(BrushBlockReason::RoleNotEditable(self.role));
        }
        if self.domain == ResourceDomain::Unknown {
            return Err(BrushBlockReason::UnknownDomain);
        }
        if self.json_path.is_none() {
            return Err(BrushBlockReason::MissingJsonPath);
        }
        Ok(())
    }

    pub fn can_apply(&self, brush: &BrushValue) -> Result<(), BrushBlockReason> {
        self.editability()?;
        if brush.domain != self.domain || brush.domain == ResourceDomain::Unknown {
            return Err(BrushBlockReason::DomainMismatch {
                expected: self.domain,
                actual: brush.domain,
                is_tag: brush.is_tag,
            });
        }
        if self.role == SlotRole::EditableOutput && brush.is_tag {
            return Err(BrushBlockReason::TagInOutput);
        }
        Ok(())
    }
}

fn match_slot_json_ptr(
    before: &Slot,
    pairs: &[&Slot],
    index: usize,
    fields: &[crate::recipes::MachineSlot],
    tags: &Tags,
) -> Option<String> {
    let matches_slot = |s: &Slot, id: &str| matches_id(s, id, tags);
    let field = fields
        .get(index)
        .filter(|f| matches_slot(before, &f.id))
        .or_else(|| {
            let mut ms = fields.iter().filter(|f| matches_slot(before, &f.id));
            match (ms.next(), ms.next()) {
                (Some(field), None)
                    if pairs.iter().filter(|s| matches_slot(s, &field.id)).count() == 1 =>
                {
                    Some(field)
                }
                _ => fields.get(index),
            }
        })?;
    if field.id.starts_with('#')
        && !before.entries.contains(&field.id)
        && fields
            .iter()
            .any(|other| other.id != field.id && matches_slot(before, &other.id))
    {
        return None;
    }
    let material_tag = (before.fluid()
        || before.material() == crate::recipe_dump::Material::Chemical)
        && field.id_key == "tag"
        && field.count == Some(before.count)
        && pairs
            .iter()
            .filter(|s| s.material() == before.material())
            .count()
            == 1
        && fields
            .iter()
            .filter(|f| f.count == Some(before.count) && f.id_key == "tag")
            .count()
            == 1;
    if !matches_slot(before, &field.id) && !material_tag {
        return None;
    }
    Some(field.id_pointer.clone())
}

pub fn resolve_slot_targets(
    raw: Option<&Value>,
    original: &[Slot],
    slots: &[Slot],
    tags: &Tags,
    creating: bool,
    has_grid: bool,
    bindings: &[Option<AssemblySlot>],
    ritual: bool,
    implicit: Option<usize>,
) -> Vec<SlotTarget> {
    let requires_raw_json = raw.is_some_and(requires_raw);
    let template = raw.and_then(crate::recipes::parse_machine_template);
    let craft_grid = raw.is_some_and(|j| {
        (j["pattern"].is_array() && j["key"].is_object())
            || craft_mode(j).is_some()
            || (j["pattern"].is_object() && custom_shaped(j))
    });
    let mut ordinals = [0usize; 2];

    let input_pairs: Vec<&Slot> = original
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| (Some(idx) != implicit).then_some(s))
        .filter(|s| !ritual || !ritual_auxiliary(s))
        .filter(|s| s.role == "input")
        .collect();
    let output_pairs: Vec<&Slot> = original
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| (Some(idx) != implicit).then_some(s))
        .filter(|s| !ritual || !ritual_auxiliary(s))
        .filter(|s| s.role == "output")
        .collect();

    slots
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let domain = ResourceDomain::from_slot(s);
            let is_output = s.output();
            let side = usize::from(is_output);
            let ordinal = ordinals[side];
            if s.role == "input" || is_output {
                ordinals[side] += 1;
            }
            if has_grid {
                let role = if is_output {
                    SlotRole::EditableOutput
                } else {
                    SlotRole::EditableInput
                };
                let json_path = Some(if is_output {
                    "/result".to_owned()
                } else {
                    format!("/pattern/{ordinal}")
                });
                return SlotTarget {
                    domain: ResourceDomain::Item,
                    role,
                    json_path,
                };
            }
            if let Some(Some(binding)) = bindings.get(i) {
                let role = if is_output {
                    SlotRole::EditableOutput
                } else {
                    SlotRole::EditableInput
                };
                let json_path = Some(match binding {
                    AssemblySlot::Start => "/ingredient".to_owned(),
                    AssemblySlot::Step(step, idx) => format!("/sequence/{step}/ingredients/{idx}"),
                    AssemblySlot::Output(idx) => format!("/results/{idx}"),
                });
                return SlotTarget {
                    domain,
                    role,
                    json_path,
                };
            }
            let role = match s.role.as_str() {
                "catalyst" => SlotRole::Catalyst,
                "render_only" => SlotRole::RenderOnly,
                "input" => SlotRole::EditableInput,
                "output" => SlotRole::EditableOutput,
                _ => SlotRole::ReadOnly,
            };
            if !role.is_editable() {
                return SlotTarget {
                    domain,
                    role,
                    json_path: None,
                };
            }
            if !creating && (Some(i) == implicit || (implicit.is_some() && is_output)) {
                return SlotTarget {
                    domain,
                    role: SlotRole::RenderOnly,
                    json_path: None,
                };
            }
            if ritual && ritual_auxiliary(s) {
                return SlotTarget {
                    domain,
                    role: SlotRole::RenderOnly,
                    json_path: None,
                };
            }
            if requires_raw_json {
                return SlotTarget {
                    domain,
                    role: SlotRole::ReadOnly,
                    json_path: None,
                };
            }
            let Some(raw) = raw else {
                // Creating a new recipe without a raw template: draft builder owns paths.
                let json_path = if domain != ResourceDomain::Unknown {
                    Some(if is_output {
                        format!("/results/{ordinal}")
                    } else {
                        format!("/ingredients/{ordinal}")
                    })
                } else {
                    None
                };
                return SlotTarget {
                    domain,
                    role,
                    json_path,
                };
            };
            let json_path = if !is_output && craft_grid {
                (domain == ResourceDomain::Item).then(|| format!("/grid/{ordinal}"))
            } else if let Some(tpl) = template.as_ref() {
                let before = original.get(i).unwrap_or(s);
                let (pairs, fields) = if is_output {
                    (output_pairs.as_slice(), tpl.results.as_slice())
                } else {
                    (input_pairs.as_slice(), tpl.ingredients.as_slice())
                };
                match_slot_json_ptr(before, pairs, ordinal, fields, tags)
            } else {
                let _ = raw;
                None
            };
            SlotTarget {
                domain,
                role,
                json_path,
            }
        })
        .collect()
}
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
fn table_ingredient(v: &Value) -> bool {
    if v.get("base").is_some() || v.get("ingredient").is_some() {
        return crate::recipes::ingredient_wrapper(v).is_some();
    }
    v.is_string() || (v["item"].is_string() ^ v["tag"].is_string())
}

fn table_result(result: &Value) -> bool {
    if result.get("tag").is_some() {
        return result["tag"].as_str().is_some_and(crate::recipes::valid_id)
            && ["id", "item", "fluid", "chemical", "entries", "items"]
                .iter()
                .all(|k| result.get(*k).is_none())
            && result
                .get("count")
                .is_none_or(|n| n.as_u64().is_some_and(|v| v > 0));
    }
    result.is_string() || result["id"].is_string() || result["item"].is_string()
}

// A custom grid keeps its serializer. Never offer vanilla mode conversion for it.
pub fn custom_shaped(raw: &Value) -> bool {
    let grid = if raw["pattern"].is_object() && raw.get("key").is_none() {
        &raw["pattern"]
    } else {
        raw
    };
    let (Some(rows), Some(keys)) = (grid["pattern"].as_array(), grid["key"].as_object()) else {
        return false;
    };
    if !table_result(&raw["result"])
        || !(1..=3).contains(&rows.len())
        || keys.is_empty()
        || raw.get("ingredients").is_some()
        || requires_raw(raw)
    {
        return false;
    }
    let width = rows[0].as_str().map_or(0, |row| row.chars().count());
    let mut used = std::collections::BTreeSet::new();
    (1..=3).contains(&width)
        && rows.iter().all(|row| {
            row.as_str().is_some_and(|line| {
                line.chars().count() == width
                    && line.chars().all(|ch| {
                        if ch == ' ' {
                            return true;
                        }
                        used.insert(ch);
                        keys.get(&ch.to_string()).is_some_and(table_ingredient)
                    })
            })
        })
        && used.len() == keys.len()
}

pub fn custom_shapeless(raw: &Value) -> bool {
    let Some(ingredients) = raw["ingredients"].as_array() else {
        return false;
    };
    if !table_result(&raw["result"])
        || ingredients.is_empty()
        || ingredients.len() > 9
        || raw.get("pattern").is_some()
        || raw.get("key").is_some()
        || requires_raw(raw)
    {
        return false;
    }
    ingredients.iter().all(table_ingredient)
}

pub fn craft_mode(raw: &Value) -> Option<Kind> {
    match raw["type"].as_str()? {
        "minecraft:crafting_shaped" | "crafting_shaped" => Some(Kind::Shaped),
        "minecraft:crafting_shapeless" | "crafting_shapeless" => Some(Kind::Shapeless),
        _ => None,
    }
}

// A viewer can expand a tag into all its members, in any order.
fn matches_id(s: &Slot, id: &str, tags: &Tags) -> bool {
    if !id.starts_with('#') || s.material() != crate::recipe_dump::Material::Item {
        return s.entries.iter().any(|entry| entry == id);
    }
    if s.entries.len() == 1 && s.entries[0] == id {
        return true;
    }
    let Some(items) = crate::recipe_dump::members(tags, id) else {
        return false;
    };
    if items.is_empty() || items.len() != s.entries.len() {
        return false;
    }
    if items == &s.entries {
        return true;
    }
    let mut remaining: std::collections::HashSet<_> = items.iter().collect();
    remaining.len() == items.len() && s.entries.iter().all(|entry| remaining.remove(entry))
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
            let mut candidates = old.iter().enumerate().filter(|(_, (_, v))| {
                if let Some(tag) = v["tag"].as_str() {
                    return matches_id(slot, &format!("#{tag}"), tags);
                }
                v.as_str()
                    .or_else(|| v["item"].as_str())
                    .or_else(|| v["items"].as_str())
                    .is_some_and(|id| slot.entries == [id])
            });
            let (pos, (_, first)) = candidates.next()?;
            // Equal repeated ingredients are interchangeable, distinct
            // predicates with the same displayed members are not.
            if candidates.any(|(_, (_, v))| v != first) {
                return None;
            }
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
        let wrapper = crate::recipes::ingredient_wrapper(&value);
        if compact || wrapper.is_some() {
            let value = wrapper.map_or(&value, |key| &value[key]);
            let tag = value["tag"].as_str().map(|t| format!("#{t}"));
            let id = value
                .as_str()
                .or_else(|| value["item"].as_str())
                .or_else(|| value["items"].as_str())
                .or(tag.as_deref())?;
            if !matches_id(a, id, tags) {
                return None;
            }
        }
        // Removing the predicate or changing its cardinality could lose
        // transfer semantics. Only substitute the resource.
        if wrapper.is_some() && (b.entries.is_empty() || a.count != b.count) {
            return None;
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
            } else if value["type"] == "neoforge:components" && value["items"].is_string() {
                value["items"] = json!(id);
            } else {
                let leaf = if let Some(key) = wrapper {
                    &mut value[key]
                } else {
                    &mut value
                };
                let obj = leaf.as_object_mut()?;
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

#[derive(Clone)]
pub enum StepEdit<'a> {
    Up(usize),
    Down(usize),
    Duplicate(usize),
    Remove(usize),
    Result(usize, &'a str),
    Percent(usize, f64),
    AddResult(Option<&'a str>),
    RemoveResult(usize),
    Amount(usize, usize, u64),
    Replace(Option<(usize, usize, Option<usize>)>, &'a str),
}

pub fn simple_input(node: &Value) -> Option<String> {
    let map = node.as_object()?;
    if map.len() != 1 {
        return None;
    }
    let id = node["item"].as_str().or_else(|| node["tag"].as_str())?;
    crate::recipes::valid_id(id).then(|| {
        if map.contains_key("tag") {
            format!("#{id}")
        } else {
            id.into()
        }
    })
}

// Reordering is safe only when every operation consumes and returns the same workpiece.
pub fn workpiece(raw: &Value) -> Option<&str> {
    let id = |v: &Value| {
        v["id"]
            .as_str()
            .or_else(|| v["item"].as_str())
            .map(str::to_owned)
    };
    let part = &raw["transitional_item"];
    let key = part["id"].as_str().or_else(|| part["item"].as_str())?;
    let steps = raw["sequence"].as_array()?;
    (!steps.is_empty()
        && steps.len() <= 64
        && steps.iter().all(|step| {
            step["type"].is_string()
                && simple_input(&step["ingredients"][0]).as_deref() == Some(key)
                && step["results"]
                    .as_array()
                    .is_some_and(|r| r.len() == 1 && id(&r[0]).as_deref() == Some(key))
        }))
    .then_some(key)
}

pub fn fluid_amount(node: &Value) -> Option<(&str, u64)> {
    let amount = node["amount"].as_u64()?;
    let fluid = node["fluid"].as_str()?;
    (matches!(
        node["type"].as_str(),
        Some("neoforge:single" | "forge:single")
    ) && (1..=i32::MAX as u64).contains(&amount))
    .then_some((fluid, amount))
}

#[derive(Clone, Copy)]
pub enum AssemblySlot {
    Start,
    Step(usize, usize),
    Output(usize),
}

impl AssemblySlot {
    pub fn edit(self, id: &str) -> StepEdit<'_> {
        match self {
            Self::Start => StepEdit::Replace(None, id),
            Self::Step(i, j) => StepEdit::Replace(Some((i, j, None)), id),
            Self::Output(i) => StepEdit::Result(i, id),
        }
    }

    fn item(self, raw: &Value) -> Option<String> {
        let node = match self {
            Self::Start => &raw["ingredient"],
            Self::Step(i, j) => &raw["sequence"][i]["ingredients"][j],
            Self::Output(i) => {
                let node = &raw["results"][i];
                return node[result_key(node)?].as_str().map(str::to_owned);
            }
        };
        if node["item"] == "" {
            Some(String::new())
        } else {
            simple_input(node)
        }
    }
}

// Bind against the unchanged viewer snapshot so replacing an item cannot change its target.
pub fn assembly_slots(
    template: &Value,
    current: &Value,
    slots: &mut [Slot],
    tags: &Tags,
    creating: bool,
) -> Vec<Option<AssemblySlot>> {
    use AssemblySlot::*;
    let mut bindings = vec![None; slots.len()];
    if workpiece(current).is_none() {
        return bindings;
    }
    let weights = AssemblyWeights::read(current);
    let mut targets = vec![Start];
    for (i, step) in template["sequence"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for j in 1..step["ingredients"].as_array().map_or(0, Vec::len) {
            targets.push(Step(i, j));
        }
    }
    targets.extend((0..template["results"].as_array().map_or(0, Vec::len)).map(Output));
    let mut ambiguous = vec![false; slots.len()];
    for target in targets {
        let Some(id) = target.item(template) else {
            continue;
        };
        let mut found = slots.iter().enumerate().filter(|(_, slot)| {
            slot.material() == crate::recipe_dump::Material::Item
                && (if matches!(target, Output(_)) {
                    slot.output()
                } else {
                    slot.role == "input"
                })
                && (slot.matches(&id, tags)
                    || crate::recipe_dump::members(tags, &id)
                        .is_some_and(|members| slot.entries.iter().any(|e| members.contains(e))))
        });
        if let Some((i, _)) = found.next()
            && found.next().is_none()
        {
            if bindings[i].is_some() {
                ambiguous[i] = true;
            }
            bindings[i] = Some(target);
        }
    }
    for (i, slot) in slots.iter_mut().enumerate() {
        if ambiguous[i] {
            bindings[i] = None;
        }
        let Some(target) = bindings[i] else { continue };
        let Some(id) = target.item(current) else {
            bindings[i] = None;
            slot.entries.clear();
            continue;
        };
        slot.kind = slot.replacement_kind(&id).into();
        slot.entries = if id.is_empty() { vec![] } else { vec![id] };
        if let Output(index) = target
            && let Some(weights) = &weights
        {
            slot.chance = weights.share(index);
        }
        if creating && slot.output() {
            if weights.is_none() {
                slot.chance = 1.;
            }
            slot.count = 1;
        }
    }
    bindings
}

pub fn result_key(node: &Value) -> Option<&'static str> {
    match (node["id"].is_string(), node["item"].is_string()) {
        (true, false) => Some("id"),
        (false, true) => Some("item"),
        _ => None,
    }
}

// A new assembly borrows the operation structure, never the template's weighted rewards.
pub fn new_assembly(template: &Value) -> Option<Value> {
    workpiece(template)?;
    let key = result_key(&template["results"][0])?;
    let mut raw = template.clone();
    raw["results"] = json!([{(key):""}]);
    if simple_input(&raw["ingredient"]).is_some() {
        raw["ingredient"] = json!({"item":""});
    }
    for step in raw["sequence"].as_array_mut()? {
        for node in step["ingredients"].as_array_mut()?.iter_mut().skip(1) {
            if simple_input(node).is_some() {
                *node = json!({"item":""});
            }
        }
    }
    Some(raw)
}

pub fn missing_assembly_field(raw: &Value) -> Option<crate::recipes::Error> {
    workpiece(raw)?;
    if raw["results"].as_array().is_some_and(|items| {
        items.is_empty()
            || items
                .iter()
                .any(|v| result_key(v).is_some_and(|k| v[k] == ""))
    }) {
        return Some(crate::recipes::Error::Output);
    }
    if raw["ingredient"]["item"] == ""
        || raw["sequence"].as_array()?.iter().any(|step| {
            step["ingredients"]
                .as_array()
                .is_some_and(|inputs| inputs.iter().any(|node| node["item"] == ""))
        })
    {
        return Some(crate::recipes::Error::Ingredient);
    }
    None
}

// Only this serializer treats result chances as weights in one exclusive draw.
pub struct AssemblyWeights {
    values: Vec<f64>,
    total: f64,
}

impl AssemblyWeights {
    pub fn read(raw: &Value) -> Option<Self> {
        if raw["type"] != "create:sequenced_assembly" {
            return None;
        }
        let results = raw["results"].as_array()?;
        let mut values = Vec::with_capacity(results.len());
        for node in results {
            result_key(node)?;
            let w = match node.get("chance") {
                Some(n) => n.as_f64()?,
                None => 1.,
            };
            if w < 0. {
                return None;
            }
            values.push(w);
        }
        let total: f64 = values.iter().sum();
        (total.is_finite() && total > 0.).then_some(Self { values, total })
    }

    pub fn share(&self, i: usize) -> f64 {
        self.values[i] / self.total
    }

    // Keep the primary weight and split the existing secondary pool by relative weight.
    fn change_secondary(mut self, raw: &mut Value, action: StepEdit<'_>) -> Option<()> {
        let results = raw["results"].as_array_mut()?;
        let pool: f64 = self.values[1..].iter().sum();
        match action {
            StepEdit::AddResult(id) => {
                let key = result_key(&results[0])?;
                let weight = if pool > 0. {
                    pool / (results.len() - 1) as f64
                } else {
                    1.
                };
                results.push(json!({(key):id.unwrap_or_default()}));
                self.values.push(weight);
                if pool == 0. {
                    return self.set_percent(raw, self.values.len() - 1, 10.);
                }
            }
            StepEdit::RemoveResult(i) if i > 0 && i < results.len() => {
                results.remove(i);
                self.values.remove(i);
                if results.len() == 1 {
                    results[0]["chance"] = json!(self.total);
                    return Some(());
                }
            }
            _ => return None,
        }
        let remaining: f64 = self.values[1..].iter().sum();
        for (node, w) in results[1..].iter_mut().zip(&self.values[1..]) {
            let share = if remaining > 0. {
                *w / remaining
            } else {
                1. / (self.values.len() - 1) as f64
            };
            node["chance"] = json!(pool * share);
        }
        Some(())
    }

    fn set_percent(&self, raw: &mut Value, index: usize, percent: f64) -> Option<()> {
        if self.values.len() < 2 || index >= self.values.len() || !(0.0..=100.0).contains(&percent)
        {
            return None;
        }
        let others: f64 = self
            .values
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, w)| *w)
            .sum();
        let chosen = self.total * (percent / 100.);
        for (i, node) in raw["results"].as_array_mut()?.iter_mut().enumerate() {
            let weight = if i == index {
                chosen
            } else if others > 0. {
                (self.total - chosen) * (self.values[i] / others)
            } else {
                (self.total - chosen) / (self.values.len() - 1) as f64
            };
            if weight != self.values[i] {
                node["chance"] = json!(weight);
            }
        }
        Some(())
    }
}

pub fn edit_step(raw: &mut Value, action: StepEdit<'_>) -> Option<()> {
    let part = workpiece(raw)?.to_owned();
    if matches!(action, StepEdit::AddResult(_) | StepEdit::RemoveResult(_)) {
        if let StepEdit::AddResult(Some(id)) = action
            && (!crate::recipes::valid_id(id) || id == part)
        {
            return None;
        }
        return AssemblyWeights::read(raw)?.change_secondary(raw, action);
    }
    if let StepEdit::Percent(i, p) = action {
        return AssemblyWeights::read(raw)?.set_percent(raw, i, p);
    }
    if let StepEdit::Result(i, value) = action {
        if !crate::recipes::valid_id(value) || value == part {
            return None;
        }
        let result = raw.get_mut("results")?.get_mut(i)?;
        let key = result_key(result)?;
        result[key] = json!(value);
        return Some(());
    }
    if let StepEdit::Amount(i, j, amount) = action {
        if j == 0 || !(1..=i32::MAX as u64).contains(&amount) {
            return None;
        }
        let node = raw
            .get_mut("sequence")?
            .get_mut(i)?
            .get_mut("ingredients")?
            .get_mut(j)?;
        fluid_amount(node)?;
        node["amount"] = json!(amount);
        return Some(());
    }
    if let StepEdit::Replace(path, value) = action {
        let id = value.strip_prefix('#').unwrap_or(value);
        if !crate::recipes::valid_id(id) || id == part {
            return None;
        }
        let node = match path {
            None => raw.get_mut("ingredient")?,
            Some((_, 0, _)) => return None,
            Some((i, j, choice)) => {
                let input = raw
                    .get_mut("sequence")?
                    .get_mut(i)?
                    .get_mut("ingredients")?
                    .get_mut(j)?;
                if let Some(k) = choice {
                    input.get_mut(k)?
                } else {
                    input
                }
            }
        };
        if node["item"] != "" && simple_input(node)? == part {
            return None;
        }
        *node = if value.starts_with('#') {
            json!({"tag":id})
        } else {
            json!({"item":id})
        };
        return Some(());
    }
    let steps = raw["sequence"].as_array_mut()?;
    let n = steps.len();
    match action {
        StepEdit::Up(i) if i > 0 && i < n => steps.swap(i, i - 1),
        StepEdit::Down(i) if i < n - 1 => steps.swap(i, i + 1),
        StepEdit::Duplicate(i) if i < n && n < 64 => steps.insert(i + 1, steps[i].clone()),
        StepEdit::Remove(i) if i < n && n > 1 => {
            steps.remove(i);
        }
        _ => return None,
    }
    Some(())
}

#[test]
fn assembly_secondary_results_keep_the_primary_share() {
    use StepEdit::*;
    let mut raw = json!({"type":"create:sequenced_assembly","transitional_item":{"item":"demo:part"},
        "sequence":[{"type":"create:deploying","ingredients":[{"item":"demo:part"}],"results":[{"item":"demo:part"}]}],
        "results":[{"item":"demo:main","components":{"demo:data":2}}]});
    let share = |raw: &Value, i| AssemblyWeights::read(raw).unwrap().share(i);
    assert!(edit_step(&mut raw, RemoveResult(0)).is_none());
    assert!(edit_step(&mut raw, AddResult(Some("#demo:tag"))).is_none());
    edit_step(&mut raw, AddResult(None)).unwrap();
    assert!(missing_assembly_field(&raw).is_some());
    edit_step(&mut raw, Result(1, "demo:extra")).unwrap();
    assert_eq!(share(&raw, 1), 0.1);
    edit_step(&mut raw, Percent(0, 80.)).unwrap();
    edit_step(&mut raw, AddResult(Some("demo:other"))).unwrap();
    assert_eq!(raw["results"][2]["item"], "demo:other");
    assert_eq!(share(&raw, 0), 0.8);
    assert!((share(&raw, 2) - 0.1).abs() < 1e-9);
    edit_step(&mut raw, RemoveResult(1)).unwrap();
    assert_eq!(raw["results"][1]["item"], "demo:other");
    assert_eq!(share(&raw, 0), 0.8);
    edit_step(&mut raw, Percent(1, 100.)).unwrap();
    edit_step(&mut raw, RemoveResult(1)).unwrap();
    assert_eq!(share(&raw, 0), 1.);
    assert_eq!(raw["results"][0]["components"]["demo:data"], 2);
}

#[test]
fn assembly_percentages_preserve_the_other_weight_ratios() {
    let mut raw = json!({"type":"create:sequenced_assembly","loops":5,"transitional_item":{"id":"demo:part"},
        "sequence":[{"type":"create:deploying","ingredients":[{"item":"demo:part"}],"results":[{"id":"demo:part"}]}],
        "results":[{"id":"demo:out","chance":120,"components":{"demo:key":42}},{"id":"demo:a","chance":8},{"id":"demo:b","chance":8},
        {"id":"demo:c","chance":5},{"id":"demo:d","chance":3},{"id":"demo:e","chance":2},{"id":"demo:f","chance":2},{"id":"demo:g"},{"id":"demo:h"}]});
    let original = raw.clone();
    let w = AssemblyWeights::read(&raw).unwrap();
    assert_eq!(w.total, 150.);
    assert_eq!(w.share(0), 0.8);
    assert_eq!(w.share(8), 1. / 150.);
    for (index, percent) in [(0, 90.), (8, 3.5), (1, 0.), (0, 100.), (0, 80.)] {
        edit_step(&mut raw, StepEdit::Percent(index, percent)).unwrap();
        let w = AssemblyWeights::read(&raw).unwrap();
        assert!((w.share(index) * 100. - percent).abs() < 1e-9);
        assert!((w.total - 150.).abs() < 1e-9);
        if percent == 90. {
            assert_eq!(raw["results"][0]["chance"], 135.);
            assert_eq!(raw["results"][1]["chance"], 4.);
            assert_eq!(raw["results"][8]["chance"], 0.5);
        }
    }
    assert_eq!(raw["sequence"], original["sequence"]);
    assert_eq!(
        raw["results"][0]["components"],
        original["results"][0]["components"]
    );
    raw["type"] = json!("demo:independent");
    assert!(edit_step(&mut raw, StepEdit::Percent(0, 20.)).is_none());
}

#[test]
fn edit_sequence_without_losing_recipe_data() {
    use StepEdit::*;
    let mut raw = json!({"type":"demo:assembly","loops":5,"ingredient":{"tag":"demo:plates"},
        "transitional_item":{"id":"demo:part"},"results":[{"id":"demo:out","chance":120}],
        "sequence":[{"type":"demo:press","ingredients":[{"item":"demo:part"},{"item":"demo:a"}],
        "results":[{"id":"demo:part"}],"extra":{"flag":true}}]});
    let original = raw.clone();
    assert!(edit_step(&mut raw, Remove(0)).is_none());
    assert!(edit_step(&mut raw, Replace(Some((0, 0, None)), "demo:x")).is_none());
    assert_eq!(raw, original);
    edit_step(&mut raw, Duplicate(0)).unwrap();
    edit_step(&mut raw, Replace(None, "demo:plate")).unwrap();
    edit_step(&mut raw, Replace(Some((1, 1, None)), "#demo:gears")).unwrap();
    edit_step(&mut raw, Up(1)).unwrap();
    assert_eq!(raw["sequence"][0]["ingredients"][1]["tag"], "demo:gears");
    assert_eq!(raw["sequence"][1], original["sequence"][0]);
    edit_step(&mut raw, Down(0)).unwrap();
    edit_step(&mut raw, Remove(0)).unwrap();
    assert_eq!(
        raw["sequence"][0]["extra"],
        original["sequence"][0]["extra"]
    );
    assert_eq!(raw["results"], original["results"]);
    assert_eq!(raw["ingredient"]["item"], "demo:plate");
    raw["sequence"][0]["ingredients"] = json!([{"item":"demo:part"},[{"tag":"demo:a"},{"tag":"demo:b"}],{"fluid":"demo:lava","type":"neoforge:single","amount":500}]);
    edit_step(&mut raw, Replace(Some((0, 1, Some(1))), "demo:c")).unwrap();
    assert_eq!(
        raw["sequence"][0]["ingredients"][1],
        json!([{"tag":"demo:a"},{"item":"demo:c"}])
    );
    assert!(edit_step(&mut raw, Amount(0, 2, 0)).is_none());
    edit_step(&mut raw, Amount(0, 2, 250)).unwrap();
    assert_eq!(
        fluid_amount(&raw["sequence"][0]["ingredients"][2]),
        Some(("demo:lava", 250))
    );
    raw["sequence"][0]["results"][0]["id"] = json!("demo:other");
    assert!(edit_step(&mut raw, Duplicate(0)).is_none());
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
    if requires_raw(raw) || is_large_shaped_grid(raw["type"].as_str().unwrap_or_default()) {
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

/// Bind only to explicit recipe properties, never to incidental item components.
#[derive(Debug)]
pub struct EnergyField {
    pub path: String,
    pub unit: String,
    pub output: Option<bool>,
    pub per_tick: bool,
}

const ENERGY_UNITS: [&str; 5] = [
    "unit",
    "energy_unit",
    "energyUnit",
    "energy_type",
    "energyType",
];

fn energy_unit(value: &Value) -> Option<&str> {
    ENERGY_UNITS
        .into_iter()
        .find_map(|k| value[k].as_str().filter(|s| !s.trim().is_empty()))
}
pub fn slot_energy_unit(slot: &Slot) -> Option<&str> {
    ENERGY_UNITS
        .into_iter()
        .find_map(|k| slot.extra.get(k)?.as_str().filter(|s| !s.trim().is_empty()))
}
pub fn slot_per_tick(slot: &Slot) -> bool {
    ["per_tick", "perTick"]
        .iter()
        .any(|k| slot.extra.get(*k).and_then(Value::as_bool) == Some(true))
}

// Keep the exact separator and unit when a codec stores e.g. "120 RF/t".
fn energy_string(s: &str) -> Option<(&str, &str)> {
    if s.parse::<f64>().is_ok_and(f64::is_finite) {
        return Some((s, ""));
    }
    let i = s.find(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())?;
    let (n, suffix) = s.split_at(i);
    if !n.parse::<f64>().is_ok_and(f64::is_finite)
        || !matches!(
            suffix.trim().to_ascii_lowercase().as_str(),
            "fe" | "rf" | "eu" | "j" | "mj" | "fe/t" | "rf/t" | "eu/t" | "j/t" | "mj/t" | "mana"
        )
    {
        return None;
    }
    Some((n, suffix))
}

pub(crate) fn energy_shape(key: &str) -> Option<(&'static str, Option<bool>, bool)> {
    let key = key.replace('_', "").to_ascii_lowercase();
    let tick = key.ends_with("pertick")
        || matches!(
            key.as_str(),
            "eut" | "fet" | "rft" | "eu/t" | "fe/t" | "rf/t"
        );
    let base = key.strip_suffix("pertick").unwrap_or(&key);
    let (unit, out) = match base {
        "energy" | "totalenergy" => ("", None),
        "energyrequired" | "energycost" | "energyusage" | "energyinput" | "inputenergy"
        | "energyconsumption" | "energyin" => ("", Some(false)),
        "energyoutput" | "outputenergy" | "energyproduced" | "energygeneration"
        | "energygenerated" | "energyout" => ("", Some(true)),
        "fe" | "fet" | "fe/t" | "fecost" => ("FE", None),
        "rf" | "rft" | "rf/t" | "rfcost" => ("RF", None),
        "eu" | "eut" | "eu/t" | "eucost" => ("EU", None),
        "joules" => ("J", None),
        "power" | "powercost" | "powerusage" | "powerrate" | "energyperoperation"
        | "energyneeded" | "energyamount" => ("", None),
        "powerinput" => ("", Some(false)),
        "poweroutput" => ("", Some(true)),
        "mana" | "manacost" => ("mana", None),
        "vis" => ("vis", None),
        "aura" => ("aura", None),
        "ember" => ("ember", None),
        "essence" => ("essence", None),
        "blood" | "syphon" => ("LP", None),
        "stress" | "su" => ("SU", None),
        _ => return None,
    };
    Some((unit, out, tick))
}

pub fn energy_fields(raw: &Value, slots: &[Slot]) -> Vec<EnergyField> {
    let mut fields = Vec::new();
    let Some(map) = raw.as_object() else {
        return fields;
    };
    let mut add = |path: String, unit: &str, role: Option<bool>, per_tick: bool| {
        let Some(v) = raw.pointer(&path) else { return };
        let suffix = v.as_str().and_then(energy_string);
        if !v.is_number() && suffix.is_none() {
            return;
        }
        let unit = suffix
            .map(|(_, s)| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(unit);
        let mut candidates = slots.iter().filter(|s| {
            s.material() == crate::recipe_dump::Material::Energy
                && role.is_none_or(|out| out == s.output())
        });
        let slot = candidates.next().filter(|_| candidates.next().is_none());
        let unit = if !unit.is_empty() {
            unit
        } else {
            energy_unit(raw)
                .or_else(|| slot.and_then(slot_energy_unit))
                .unwrap_or(if slot.is_some() { "FE" } else { "" })
        };
        fields.push(EnergyField {
            path,
            unit: unit.into(),
            output: role.or_else(|| slot.map(Slot::output)),
            per_tick: per_tick || unit.ends_with("/t") || slot.is_some_and(slot_per_tick),
        });
    };
    for (key, value) in map {
        if raw["type"] == "mekanism:reaction" && key == "energy_required" {
            add("/energy_required".into(), "J", Some(false), true);
        } else if key == "eu" && raw.get("duration").is_some() {
            add("/eu".into(), "EU", Some(false), true);
        } else if let Some((unit, role, tick)) = energy_shape(key) {
            let path = format!("/{}", key.replace('~', "~0").replace('/', "~1"));
            if value.is_object() {
                let unit = energy_unit(value).unwrap_or(unit);
                let tick = tick || value["per_tick"] == true || value["perTick"] == true;
                for (sub, dir, rate) in [
                    ("amount", role, tick),
                    ("value", role, tick),
                    ("input", Some(false), tick),
                    ("output", Some(true), tick),
                    ("per_tick", role, true),
                    ("perTick", role, true),
                ] {
                    add(format!("{path}/{sub}"), unit, dir, rate);
                }
            } else {
                add(path, unit, role, tick);
            }
        }
    }
    for (key, output) in [("tickInputs", false), ("tickOutputs", true)] {
        if let Some(rows) = raw[key]["eu"].as_array() {
            for i in 0..rows.len() {
                add(format!("/{key}/eu/{i}/content"), "EU", Some(output), true);
            }
        }
    }
    fields
}

impl EnergyField {
    pub fn text(&self, raw: &Value) -> String {
        let Some(v) = raw.pointer(&self.path) else {
            return String::new();
        };
        v.as_str()
            .and_then(energy_string)
            .map(|(amount, _)| amount.to_owned())
            .unwrap_or_else(|| v.to_string())
    }
    pub fn set(&self, raw: &mut Value, text: &str) -> bool {
        let Some(v) = raw.pointer_mut(&self.path) else {
            return false;
        };
        let text = text.trim().replace(',', ".");
        let signed =
            matches!(self.unit.to_ascii_lowercase().as_str(), "eu" | "eu/t") && self.per_tick;
        if text.is_empty() || (!signed && text.starts_with('-')) {
            return false;
        }
        let (old, suffix) = v.as_str().and_then(energy_string).unwrap_or_default();
        let decimal = v.is_f64() || old.contains(['.', 'E', 'e']);
        let new = if decimal {
            let Ok(n) = text.parse::<f64>() else {
                return false;
            };
            if !n.is_finite() {
                return false;
            }
            json!(n)
        } else if signed {
            let Ok(n) = text.parse::<i64>() else {
                return false;
            };
            json!(n)
        } else {
            let Ok(n) = text.parse::<u64>() else {
                return false;
            };
            json!(n)
        };
        *v = if v.is_string() {
            // Typing the first digit of a decimal must not lock later keystrokes to integers.
            let fraction = if decimal && !text.contains(['.', 'e', 'E']) {
                ".0"
            } else {
                ""
            };
            Value::String(format!("{text}{fraction}{suffix}"))
        } else {
            new
        };
        true
    }
}

// Paths always address the original JSON. Do not descend into components, conditions or arbitrary NBT.
pub struct Parameter {
    pub parent: String,
    pub key: String,
    pub value: Value,
}

impl Parameter {
    pub fn choices(&self, raw: &Value) -> &'static [&'static str] {
        let ty = raw
            .pointer(&self.parent)
            .and_then(|v| v["type"].as_str())
            .unwrap_or_default();
        match (ty, self.key.as_str()) {
            ("draconicevolution:fusion_crafting", "techLevel" | "tech_level") => {
                &["draconium", "wyvern", "draconic", "chaotic"]
            }
            ("create:mixing" | "create:compacting", "heat_requirement" | "heatRequirement") => {
                &["none", "heated", "superheated"]
            }
            _ => &[],
        }
    }

    pub fn set(&self, raw: &mut Value, value: Value) -> bool {
        let choices = self.choices(raw);
        if !choices.is_empty() && !value.as_str().is_some_and(|s| choices.contains(&s)) {
            return false;
        }
        let Some(parent) = raw.pointer_mut(&self.parent).and_then(Value::as_object_mut) else {
            return false;
        };
        if value == self.value {
            return false;
        }
        let name = self.key.replace('_', "").to_ascii_lowercase();
        let compatible = (self.value.is_boolean() && value.is_boolean())
            || (self.value.is_u64()
                && value.as_u64().is_some_and(|v| {
                    (v > 0 || !(name == "loops" || is_time_param(&name))) && v <= i32::MAX as u64
                }))
            || (self.value.is_string() && value.is_string());
        if !compatible {
            return false;
        }
        parent.insert(self.key.clone(), value);
        true
    }
}

// Some viewers show a sample upgrade target before the actual pedestal ingredients.
pub(crate) fn is_time_param(name: &str) -> bool {
    matches!(
        name,
        "duration"
            | "processingtime"
            | "ticks"
            | "cookingtime"
            | "cooktime"
            | "processtime"
            | "crafttime"
            | "craftingtime"
            | "smelttime"
            | "burntime"
            | "brewtime"
            | "recipetime"
            | "operatingtime"
            | "worktime"
            | "totaltime"
            | "cycletime"
            | "maxprogress"
            | "time"
    )
}

pub fn implicit_target(raw: &Value, slots: &[Slot]) -> Option<usize> {
    let items = raw["pedestalItems"].as_array()?;
    if raw.get("input").is_some()
        || raw.get("reagent").is_some()
        || raw.get("result").is_some()
        || raw.get("output").is_some()
    {
        return None;
    }
    let mut inputs = slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.role == "input" && s.material() == crate::recipe_dump::Material::Item);
    let (first, _) = inputs.next()?;
    (inputs.count() == items.len() && slots.iter().any(Slot::output)).then_some(first)
}

pub fn parameters(raw: &Value, modern: bool) -> Vec<Parameter> {
    let mut fields = Vec::new();
    let mut visit = |obj: &Value, parent: String| {
        let Some(map) = obj.as_object() else { return };
        let ty = obj["type"].as_str().unwrap_or_default();
        let mut push = |key: &str, value: Value| {
            fields.push(Parameter {
                parent: parent.clone(),
                key: key.into(),
                value,
            });
        };
        for (key, value) in map {
            let name = key.replace('_', "").to_ascii_lowercase();
            if (value.is_u64()
                && (name == "sourcecost"
                    || (ty == "occultism:ritual"
                        && matches!(name.as_str(), "summonnumber" | "spiritmaxage"))
                    || (name == "source" && obj["pedestalItems"].is_array())
                    || (name == "level" && obj["enchantment"].is_string())
                    || (name == "exp" && obj["inputs"].is_array())))
                || (value.is_boolean() && energy_shape(key).is_none())
                || (value.is_u64()
                    && (is_time_param(&name)
                        || matches!(
                            name.as_str(),
                            "loops" | "tier" | "techlevel" | "temperature" | "pressure"
                        )))
                || (value.is_u64() && ty == "avaritia:compressor" && name == "cost")
                || (value.is_string()
                    && matches!(
                        name.as_str(),
                        "tier" | "techlevel" | "heatrequirement" | "requiredheat" | "mode"
                    ))
            {
                push(key, value.clone());
            }
        }
        if matches!(ty, "create:mixing" | "create:compacting")
            && !map.contains_key("heat_requirement")
            && !map.contains_key("heatRequirement")
        {
            push(
                if modern {
                    "heat_requirement"
                } else {
                    "heatRequirement"
                },
                json!("none"),
            );
        }
        if ty == "create:sequenced_assembly" && !map.contains_key("loops") {
            push("loops", json!(1));
        }
        if !map.contains_key("cookingtime")
            && !map.contains_key("cooking_time")
            && let Some(default_ticks) = match ty {
                "minecraft:smelting" => Some(200),
                "minecraft:blasting" | "minecraft:smoking" => Some(100),
                "minecraft:campfire_cooking" => Some(600),
                _ => None,
            }
        {
            push("cookingtime", json!(default_ticks));
        }
    };
    visit(raw, String::new());
    for (i, step) in raw["sequence"]
        .as_array()
        .into_iter()
        .flatten()
        .take(64)
        .enumerate()
    {
        visit(step, format!("/sequence/{i}"));
    }
    for (i, ingredient) in raw["ingredients"]
        .as_array()
        .into_iter()
        .flatten()
        .take(64)
        .enumerate()
    {
        if ingredient["consume"].is_boolean() {
            fields.push(Parameter {
                parent: format!("/ingredients/{i}"),
                key: "consume".into(),
                value: ingredient["consume"].clone(),
            });
        }
    }
    fields
}

pub fn with_draft_parameters<'a>(raw: &'a Value, draft: &str) -> std::borrow::Cow<'a, Value> {
    let mut base = std::borrow::Cow::Borrowed(raw);
    let fields = energy_fields(raw, &[]);
    if let Ok(current) = serde_json::from_str::<Value>(draft)
        && current["type"] == raw["type"]
    {
        crate::enchantments::carry(base.to_mut(), &current);
        if raw["type"] == "occultism:ritual" && raw["ritual_type"] == current["ritual_type"] {
            for key in [
                "pentacle_id",
                "entity_to_summon",
                "entity_tag_to_summon",
                "spirit_job_type",
                "entity_to_sacrifice",
            ] {
                if (raw[key].is_string() && current[key].is_string())
                    || (key == "entity_to_sacrifice"
                        && raw[key].is_object()
                        && current[key].is_object())
                {
                    base.to_mut()[key] = current[key].clone();
                }
            }
        }
        for field in parameters(raw, current.get("heat_requirement").is_some()) {
            if let Some(value) = current
                .pointer(&field.parent)
                .and_then(|v| v.get(&field.key))
                && value != &field.value
            {
                field.set(base.to_mut(), value.clone());
            }
        }
        for field in fields {
            if let (Some(dst), Some(src)) = (
                base.to_mut().pointer_mut(&field.path),
                current.pointer(&field.path),
            ) && ((dst.is_number() && src.is_number()) || (dst.is_string() && src.is_string()))
            {
                *dst = src.clone();
            }
        }
        crate::recipe_params::carry_edits(base.to_mut(), raw, &current);
    }
    base
}

#[test]
fn energy_suffixes_preserve_codec() {
    let mut raw = json!({"energy":"120 RF/t","energy_output":"2.75MJ","energy_cost":"unknown","extra":{"energy":99}});
    let fields = energy_fields(&raw, &[]);
    assert_eq!(fields.len(), 2);
    for f in fields {
        if f.output == Some(true) {
            assert!(f.set(&mut raw, "3"));
            assert_eq!(raw["energy_output"], "3.0MJ");
            assert!(f.set(&mut raw, "3.25"));
        } else {
            assert_eq!(f.text(&raw), "120");
            assert!(f.per_tick);
            assert!(f.set(&mut raw, "240"));
        }
    }
    assert_eq!(
        raw,
        json!({"energy":"240 RF/t","energy_output":"3.25MJ","energy_cost":"unknown","extra":{"energy":99}})
    );
}

#[test]
fn energy_formats_and_units() {
    let mut recipe = json!({"energy_required":1000,"energyPerTick":15,"rf_per_tick":450,"EUt":-16,
        "energy":{"input":"12.50","output":7,"unit":"MJ","other":9},"tickOutputs":{"eu":[{"content":64}]},
        "result":{"components":{"a:energy":1}}});
    let fields = energy_fields(&recipe, &[]);
    assert_eq!(fields.len(), 7);
    let get = |key: &str| fields.iter().find(|f| f.path == key).unwrap();
    assert!(get("/energyPerTick").per_tick);
    assert_eq!(get("/rf_per_tick").unit, "RF");
    assert_eq!(get("/tickOutputs/eu/0/content").output, Some(true));
    assert_eq!(get("/energy/output").unit, "MJ");
    assert!(get("/energy/input").set(&mut recipe, "25,75"));
    assert!(get("/EUt").set(&mut recipe, "-128"));
    let cost = get("/energy_required");
    for invalid in ["", "-2", "5.5", "NaN", "18446744073709551616"] {
        assert!(!cost.set(&mut recipe, invalid));
    }
    assert_eq!(recipe["energy_required"], 1000);
    assert_eq!(recipe["energy"]["input"], "25.75");
    assert_eq!(recipe["EUt"], -128);
    assert_eq!(recipe["result"]["components"]["a:energy"], 1);
}

// JEI displays extra drops, a lookup item, bowls and an optional tool outside the ring.
pub fn ritual_auxiliary(s: &Slot) -> bool {
    matches!((s.x, s.y), (45 | 120, 71) | (120, 46) | (151, 3 | 12))
        || (s.output()
            && s.x == 0
            && s.y == 0
            && s.entries
                .iter()
                .any(|id| id.starts_with("occultism:ritual_dummy")))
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
    let ritual = raw["type"] == "occultism:ritual";
    if ritual
        && (original.len() != edited.len()
            || original.iter().zip(edited).any(|(a, b)| {
                (ritual_auxiliary(a)
                    && (a.entries != b.entries || a.count != b.count || a.chance != b.chance))
                    || (!a.entries.is_empty() && b.entries.is_empty())
            }))
    {
        return None;
    }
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
    let nested = json["pattern"].is_object() && custom_shaped(&json);
    let grid = (nested || (json["pattern"].is_array() && json["key"].is_object()))
        .then_some(Kind::Shaped)
        .or(vanilla);
    if let Some(from) = grid {
        patch_grid(
            if nested {
                &mut json["pattern"]
            } else {
                &mut json
            },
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
        let implicit = implicit_target(raw, original);
        if let Some(i) = implicit
            && (original[i].entries != edited[i].entries || original[i].count != edited[i].count)
        {
            return None;
        }
        let pairs: Vec<_> = original
            .iter()
            .zip(edited)
            .enumerate()
            .filter_map(|(i, pair)| (Some(i) != implicit).then_some(pair))
            .filter(|(s, _)| !ritual || !ritual_auxiliary(s))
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
            // Different tags can have identical members. Their expanded slots do not
            // identify which field should change, even if the viewer order looks right.
            if field.id.starts_with('#')
                && !before.entries.contains(&field.id)
                && fields
                    .iter()
                    .any(|other| other.id != field.id && matches_id(before, &other.id))
            {
                return None;
            }
            let material_tag = (before.fluid()
                || before.material() == crate::recipe_dump::Material::Chemical)
                && field.id_key == "tag"
                && field.count == Some(before.count)
                && pairs
                    .iter()
                    .filter(|(s, _)| s.material() == before.material())
                    .count()
                    == 1
                && fields
                    .iter()
                    .filter(|f| f.count == Some(before.count) && f.id_key == "tag")
                    .count()
                    == 1;
            if (!matches_id(before, &field.id) && !material_tag)
                || before.material() != after.material()
            {
                return None;
            }
            if before.entries != after.entries {
                let id = after.entries.first()?;
                if ((before.fluid() || before.material() == crate::recipe_dump::Material::Chemical)
                    && id.starts_with('#') != (field.id_key == "tag"))
                    || (output
                        && field.id_pointer == "/result/tag"
                        && (after.entries.len() != 1
                            || !id.strip_prefix('#').is_some_and(crate::recipes::valid_id)))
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
    let implicit = implicit_target(&raw, slots);
    let nine = slots.iter().filter(|s| s.role == "input").count() == 9;
    for (role, fields) in [
        ("input", template.ingredients),
        ("output", template.results),
    ] {
        let mut occupied = pattern
            .iter()
            .flat_map(|(_, cells)| cells.iter())
            .filter(|s| !s.output() && !s.entries.is_empty());
        for (i, s) in slots
            .iter_mut()
            .enumerate()
            .filter_map(|(i, s)| (Some(i) != implicit).then_some(s))
            .filter(|s| raw["type"] != "occultism:ritual" || !ritual_auxiliary(s))
            .filter(|s| s.role == role && s.material() != crate::recipe_dump::Material::Energy)
            .enumerate()
        {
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
pub fn is_large_shaped_grid(ty: &str) -> bool {
    matches!(ty, MECHANICAL | "avaritia:extreme_shaped")
}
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
                        .or_else(|| ingredient["items"].as_str())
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
        let current_ty = raw["type"].as_str().unwrap_or_default();
        if !is_large_shaped_grid(current_ty) {
            raw["type"] = json!(MECHANICAL);
        }
        if raw["type"] == MECHANICAL {
            raw["accept_mirrored"] = json!(self.mirrored);
        }
        raw["key"] = key;
        raw["pattern"] = json!(pattern);
        if !raw["result"].is_object() {
            raw["result"] = json!({});
        }
        let had_count = raw["result"].get("count").is_some();
        raw["result"].as_object_mut()?.remove("item");
        raw["result"]["id"] = json!(result);
        if out.count != 1 || had_count || raw["type"] == MECHANICAL {
            raw["result"]["count"] = json!(out.count);
        }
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

#[test]
fn avaritia_extreme_grid_and_compressor_cost() {
    let raw = json!({
        "type": "avaritia:extreme_shaped",
        "pattern": [
            "NNNNNNNNN",
            "NCXXCXXCN",
            "NXCCXCCXN",
            "NCXXCXXCN",
            "NNNNNNNNN",
            "         ",
            "         ",
            "         ",
            "         "
        ],
        "key": {
            "N": {"item": "avaritia:neutronium_ingot"},
            "C": {"item": "avaritia:crystal_matrix_ingot"},
            "X": {"item": "avaritia:infinity_catalyst"}
        },
        "result": {"id": "avaritia:infinity_ingot"}
    });
    let (grid, mut slots) = Grid::parse(&raw).unwrap();
    assert_eq!((grid.width, grid.height), (9, 9));
    slots.last_mut().unwrap().entries = vec!["minecraft:diamond".into()];
    let patched: Value = serde_json::from_str(&grid.patch(Some(&raw), &slots).unwrap()).unwrap();
    assert_eq!(patched["type"], "avaritia:extreme_shaped");
    assert!(patched.get("accept_mirrored").is_none());
    assert!(patched["result"].get("count").is_none());
    assert_eq!(patched["result"]["id"], "minecraft:diamond");
    assert_eq!(patched["pattern"].as_array().unwrap().len(), 5);

    let comp = json!({
        "type": "avaritia:compressor",
        "cost": 200,
        "ingredients": [{"tag": "c:storage_blocks/gold"}],
        "result": {"id": "avaritia:gold_singularity"}
    });
    let params = parameters(&comp, true);
    assert!(params.iter().any(|p| p.key == "cost" && p.value == 200));
}

#[test]
fn detects_universal_time_parameters_and_vanilla_furnace_defaults() {
    let smelting = json!({
        "type": "minecraft:smelting",
        "ingredient": {"item": "minecraft:sand"},
        "result": {"id": "minecraft:glass"}
    });
    let mut patched = smelting.clone();
    let params = parameters(&smelting, true);
    let cook = params.iter().find(|p| p.key == "cookingtime").unwrap();
    assert_eq!(cook.value, 200);
    assert!(!cook.set(&mut patched, json!(0)));
    assert!(cook.set(&mut patched, json!(40)));
    assert_eq!(patched["cookingtime"], 40);

    for (ty, expected) in [
        ("minecraft:blasting", 100),
        ("minecraft:smoking", 100),
        ("minecraft:campfire_cooking", 600),
    ] {
        let raw = json!({"type": ty});
        let p = parameters(&raw, true);
        assert!(
            p.iter()
                .any(|x| x.key == "cookingtime" && x.value == expected)
        );
    }

    for (key, value) in [
        ("time", 200),
        ("cookingtime", 120),
        ("cook_time", 80),
        ("process_time", 60),
        ("craft_time", 100),
        ("processingTime", 250),
        ("duration", 40),
        ("smelt_time", 160),
        ("burn_time", 200),
        ("brew_time", 400),
        ("recipe_time", 80),
        ("crafting_time", 100),
        ("operating_time", 60),
        ("work_time", 50),
        ("total_time", 120),
        ("cycle_time", 30),
        ("max_progress", 200),
    ] {
        let raw = json!({"type": "demo:machine", key: value});
        let p = parameters(&raw, true);
        assert!(
            p.iter().any(|x| x.key == key && x.value == value),
            "missing time parameter {key}"
        );
    }

    for (key, unit) in [
        ("energy_per_tick", "FE"),
        ("energy_per_operation", "FE"),
        ("power_cost", "FE"),
        ("mana", "mana"),
        ("vis", "vis"),
        ("aura", "aura"),
        ("ember", "ember"),
        ("essence", "essence"),
        ("syphon", "LP"),
        ("stress", "SU"),
    ] {
        let raw = json!({"type": "demo:machine", key: 500});
        let fields = energy_fields(&raw, &[]);
        assert!(
            fields.iter().any(|f| f.path == format!("/{key}")),
            "missing energy/magic field {key} ({unit})"
        );
    }
}

#[test]
fn parses_and_patches_mekanism_121_chemical_recipes() {
    use crate::recipes::parse_machine_template;

    let oxidizing = json!({
        "type": "mekanism:oxidizing",
        "input": {"count": 1, "tag": "c:dusts/diamond"},
        "output": {"amount": 10, "id": "mekanism:diamond"}
    });
    let tpl = parse_machine_template(&oxidizing).unwrap();
    assert_eq!(tpl.ingredients.len(), 1);
    assert_eq!(tpl.ingredients[0].id, "#c:dusts/diamond");
    assert_eq!(tpl.results.len(), 1);
    assert_eq!(tpl.results[0].id, "mekanism:diamond");
    assert_eq!(tpl.results[0].count, Some(10));

    let before: Vec<Slot> = serde_json::from_value(json!([
        {"kind":"item","role":"input","x":0,"y":0,"width":18,"height":18,"entries":["#c:dusts/diamond"],"count":1},
        {"kind":"chemical","role":"output","x":80,"y":0,"width":18,"height":58,"entries":["mekanism:diamond"],"count":10}
    ]))
    .unwrap();
    let mut after = before.clone();
    after[1].entries = vec!["mekanism:emerald".into()];
    after[1].count = 25;
    let patched: Value = serde_json::from_str(
        &patch_original(&oxidizing, &before, &after, None, &Tags::new()).unwrap(),
    )
    .unwrap();
    assert_eq!(patched["output"]["id"], "mekanism:emerald");
    assert_eq!(patched["output"]["amount"], 25);

    let infusing = json!({
        "type": "mekanism:chemical_infusing",
        "left_input": {"amount": 1, "chemical": "mekanism:hydrofluoric_acid"},
        "right_input": {"amount": 1, "chemical": "mekanism:uranium_oxide"},
        "output": {"amount": 2, "id": "mekanism:uranium_hexafluoride"}
    });
    let tpl = parse_machine_template(&infusing).unwrap();
    assert_eq!(tpl.ingredients.len(), 2);
    assert_eq!(tpl.ingredients[0].id, "mekanism:hydrofluoric_acid");
    assert_eq!(tpl.ingredients[0].id_key, "chemical");
    assert_eq!(tpl.ingredients[1].id, "mekanism:uranium_oxide");
    assert_eq!(tpl.results[0].id, "mekanism:uranium_hexafluoride");

    let reaction = json!({
        "type": "mekanism:reaction",
        "chemical_input": {"amount": 10, "chemical": "mekanism:oxygen"},
        "duration": 60,
        "energy_required": 1000,
        "fluid_input": {"amount": 50, "tag": "c:ethene"},
        "item_input": {"count": 1, "item": "mekanism:substrate"},
        "item_output": {"count": 1, "id": "mekanism:hdpe_pellet"}
    });
    let tpl = parse_machine_template(&reaction).unwrap();
    assert_eq!(tpl.ingredients.len(), 3);
    assert_eq!(tpl.results.len(), 1);
    assert_eq!(tpl.results[0].id, "mekanism:hdpe_pellet");
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputCandidate {
    pub field_path: String,
    /// Labels for a single logical position. More than one entry means explicit OR alternatives.
    pub options: Vec<String>,
}

const SKIP_CANDIDATE_KEYS: &[&str] = &[
    "type",
    "category",
    "group",
    "show_notification",
    "id",
    "neoforge:conditions",
    "forge:conditions",
    "conditions",
    "result",
    "results",
    "output",
    "outputs",
    "item_output",
    "fluid_output",
    "chemical_output",
    "left_chemical_output",
    "right_chemical_output",
    "secondary",
    "secondaries",
    "byproduct",
    "byproducts",
    "extra",
    "extras",
    "chanced_output",
    "energy",
    "energy_required",
    "energy_cost",
    "energy_input",
    "energy_output",
    "duration",
    "time",
    "processing_time",
    "processingTime",
    "cookingtime",
    "cookingTime",
    "experience",
    "xp",
    "heat",
    "heat_requirement",
    "heatRequirement",
    "source",
    "sourceCost",
    "exp",
    "cost",
    "color",
];

fn format_resource_node(v: &Value) -> Option<String> {
    let map = v.as_object()?;
    let (id, is_tag) = if let Some(s) = map.get("item").and_then(Value::as_str) {
        (s.to_owned(), false)
    } else if let Some(s) = map.get("fluid").and_then(Value::as_str) {
        (s.to_owned(), false)
    } else if let Some(s) = map.get("chemical").and_then(Value::as_str) {
        (s.to_owned(), false)
    } else if let Some(s) = map.get("tag").and_then(Value::as_str) {
        (format!("#{}", s.trim_start_matches('#')), true)
    } else if let Some(s) = map.get("fluidTag").and_then(Value::as_str) {
        (format!("#{}", s.trim_start_matches('#')), true)
    } else if let Some(s) = map.get("chemicalTag").and_then(Value::as_str) {
        (format!("#{}", s.trim_start_matches('#')), true)
    } else if let Some(s) = map.get("id").and_then(Value::as_str)
        && (map.contains_key("count")
            || map.contains_key("amount")
            || map.contains_key("components"))
    {
        (s.to_owned(), false)
    } else {
        return None;
    };
    let _ = is_tag;
    let qty = map
        .get("amount")
        .or_else(|| map.get("count"))
        .and_then(|n| {
            n.as_i64()
                .map(|v| v.to_string())
                .or_else(|| n.as_u64().map(|v| v.to_string()))
        });
    Some(match qty {
        Some(q) => format!("{id} × {q}"),
        None => id,
    })
}

fn is_compound_or(v: &Value) -> Option<&Vec<Value>> {
    let map = v.as_object()?;
    let ty = map.get("type").and_then(Value::as_str)?;
    if ty == "neoforge:compound" || ty == "forge:compound" || ty.ends_with(":compound") {
        return map.get("children").and_then(Value::as_array);
    }
    None
}

fn collect_or_labels(items: &[Value], depth: usize) -> Vec<String> {
    if depth == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in items {
        if let Some(children) = is_compound_or(item) {
            out.extend(collect_or_labels(children, depth - 1));
        } else if let Some(label) = format_resource_node(item) {
            out.push(label);
        } else if let Some(inner) = item.get("ingredient").and_then(format_resource_node) {
            out.push(inner);
        } else if let Some(s) = item.as_str()
            && s.contains(':')
        {
            out.push(s.to_owned());
        }
    }
    out
}

fn collect_candidates(v: &Value, path: &str, depth: usize, out: &mut Vec<InputCandidate>) {
    const MAX_CANDIDATES: usize = 64;
    if depth == 0 || out.len() >= MAX_CANDIDATES {
        return;
    }
    if let Some(children) = is_compound_or(v) {
        let options = collect_or_labels(children, depth);
        if !options.is_empty() {
            out.push(InputCandidate {
                field_path: path.to_owned(),
                options,
            });
        }
        return;
    }
    if let Some(label) = format_resource_node(v) {
        out.push(InputCandidate {
            field_path: path.to_owned(),
            options: vec![label],
        });
        return;
    }
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                if SKIP_CANDIDATE_KEYS.contains(&k.as_str()) {
                    continue;
                }
                if k == "neoforge:conditions" || k == "forge:conditions" {
                    continue;
                }
                let child_path = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}/{k}")
                };
                if out.len() >= MAX_CANDIDATES {
                    break;
                }
                // Check explicit wrapped ingredient/fluid/chemical objects while preserving outer amount
                if matches!(k.as_str(), "ingredient" | "fluid" | "chemical" | "item")
                    && let Some(label) = format_resource_node(val)
                {
                    let qty = map
                        .get("amount")
                        .or_else(|| map.get("count"))
                        .and_then(|n| {
                            n.as_i64()
                                .map(|x| x.to_string())
                                .or_else(|| n.as_u64().map(|x| x.to_string()))
                        });
                    let full = match qty {
                        Some(q) if !label.contains(" × ") => format!("{label} × {q}"),
                        _ => label,
                    };
                    out.push(InputCandidate {
                        field_path: path.to_owned(),
                        options: vec![full],
                    });
                    return;
                }
                collect_candidates(val, &child_path, depth - 1, out);
            }
        }
        Value::Array(arr) => {
            // Do NOT collapse a list of separate slot positions (e.g. two items in `modifiers`
            // or `ingredients`). Only collapse an array nested directly inside an outer array
            // (representing OR alternatives for a single slot position).
            for (i, item) in arr.iter().enumerate() {
                if out.len() >= MAX_CANDIDATES {
                    break;
                }
                let child_path = format!("{path}/{i}");
                if let Value::Array(or_items) = item {
                    let options = collect_or_labels(or_items, depth - 1);
                    if !options.is_empty() {
                        out.push(InputCandidate {
                            field_path: child_path,
                            options,
                        });
                    }
                } else {
                    collect_candidates(item, &child_path, depth - 1, out);
                }
            }
        }
        _ => {}
    }
}

/// Extract unconfirmed read-only input candidates from `raw_json` when the dump
/// has no visual JEI input slots. Never hardcodes mod names or declares slots editable.
pub fn possible_inputs(raw: &Value) -> Vec<InputCandidate> {
    let mut out = Vec::new();
    collect_candidates(raw, "", 6, &mut out);
    out
}

#[test]
fn brush_guard_blocks_incompatible_domains_and_tags() {
    let fluid_target = SlotTarget {
        domain: ResourceDomain::Fluid,
        role: SlotRole::EditableInput,
        json_path: Some("/fluid_input/fluid".into()),
    };
    let item_target = SlotTarget {
        domain: ResourceDomain::Item,
        role: SlotRole::EditableInput,
        json_path: Some("/item_input/item".into()),
    };
    let chem_target = SlotTarget {
        domain: ResourceDomain::Chemical,
        role: SlotRole::EditableInput,
        json_path: Some("/chemical_input/chemical".into()),
    };

    let item_brush = BrushValue::new("minecraft:iron_ingot".into(), ResourceDomain::Item);
    let fluid_brush = BrushValue::new("minecraft:water".into(), ResourceDomain::Fluid);
    let chem_brush = BrushValue::new("mekanism:oxygen".into(), ResourceDomain::Chemical);
    let item_tag = BrushValue::new("#c:ingots/iron".into(), ResourceDomain::Item);
    let fluid_tag = BrushValue::new("#c:water".into(), ResourceDomain::Fluid);
    let chem_tag = BrushValue::new("#c:gases".into(), ResourceDomain::Chemical);

    // Matching domains succeed
    assert_eq!(item_target.can_apply(&item_brush), Ok(()));
    assert_eq!(item_target.can_apply(&item_tag), Ok(()));
    assert_eq!(fluid_target.can_apply(&fluid_brush), Ok(()));
    assert_eq!(fluid_target.can_apply(&fluid_tag), Ok(()));
    assert_eq!(chem_target.can_apply(&chem_brush), Ok(()));
    assert_eq!(chem_target.can_apply(&chem_tag), Ok(()));

    // Item in fluid / fluid in item
    assert!(matches!(
        fluid_target.can_apply(&item_brush),
        Err(BrushBlockReason::DomainMismatch {
            expected: ResourceDomain::Fluid,
            actual: ResourceDomain::Item,
            is_tag: false,
        })
    ));
    assert!(matches!(
        item_target.can_apply(&fluid_brush),
        Err(BrushBlockReason::DomainMismatch {
            expected: ResourceDomain::Item,
            actual: ResourceDomain::Fluid,
            is_tag: false,
        })
    ));

    // Cross-domain tags are rejected
    assert!(matches!(
        fluid_target.can_apply(&item_tag),
        Err(BrushBlockReason::DomainMismatch {
            expected: ResourceDomain::Fluid,
            actual: ResourceDomain::Item,
            is_tag: true,
        })
    ));
    assert!(matches!(
        chem_target.can_apply(&fluid_tag),
        Err(BrushBlockReason::DomainMismatch {
            expected: ResourceDomain::Chemical,
            actual: ResourceDomain::Fluid,
            is_tag: true,
        })
    ));
    assert!(matches!(
        item_target.can_apply(&chem_tag),
        Err(BrushBlockReason::DomainMismatch {
            expected: ResourceDomain::Item,
            actual: ResourceDomain::Chemical,
            is_tag: true,
        })
    ));

    // Tags cannot be written into output slots
    let item_out = SlotTarget {
        domain: ResourceDomain::Item,
        role: SlotRole::EditableOutput,
        json_path: Some("/result/id".into()),
    };
    assert_eq!(
        item_out.can_apply(&item_tag),
        Err(BrushBlockReason::TagInOutput)
    );
}

#[test]
fn brush_guard_blocks_unknown_domain_missing_path_and_readonly_roles() {
    let item_brush = BrushValue::new("minecraft:diamond".into(), ResourceDomain::Item);
    let fluid_brush = BrushValue::new("minecraft:water".into(), ResourceDomain::Fluid);

    let unknown = SlotTarget {
        domain: ResourceDomain::Unknown,
        role: SlotRole::EditableInput,
        json_path: Some("/input".into()),
    };
    assert_eq!(
        unknown.can_apply(&item_brush),
        Err(BrushBlockReason::UnknownDomain)
    );

    let no_path = SlotTarget {
        domain: ResourceDomain::Fluid,
        role: SlotRole::EditableInput,
        json_path: None,
    };
    assert_eq!(
        no_path.can_apply(&fluid_brush),
        Err(BrushBlockReason::MissingJsonPath)
    );

    let catalyst = SlotTarget {
        domain: ResourceDomain::Item,
        role: SlotRole::Catalyst,
        json_path: Some("/catalyst".into()),
    };
    assert_eq!(
        catalyst.can_apply(&item_brush),
        Err(BrushBlockReason::RoleNotEditable(SlotRole::Catalyst))
    );

    let render_only = SlotTarget {
        domain: ResourceDomain::Item,
        role: SlotRole::RenderOnly,
        json_path: Some("/preview".into()),
    };
    assert_eq!(
        render_only.can_apply(&item_brush),
        Err(BrushBlockReason::RoleNotEditable(SlotRole::RenderOnly))
    );

    // Verify RU/EN messages are populated and localized
    for reason in [
        BrushBlockReason::UnknownDomain,
        BrushBlockReason::MissingJsonPath,
        BrushBlockReason::RoleNotEditable(SlotRole::Catalyst),
        BrushBlockReason::RoleNotEditable(SlotRole::RenderOnly),
        BrushBlockReason::RoleNotEditable(SlotRole::ReadOnly),
        BrushBlockReason::TagInOutput,
        BrushBlockReason::DomainMismatch {
            expected: ResourceDomain::Fluid,
            actual: ResourceDomain::Item,
            is_tag: false,
        },
        BrushBlockReason::DomainMismatch {
            expected: ResourceDomain::Chemical,
            actual: ResourceDomain::Item,
            is_tag: true,
        },
    ] {
        let ru = reason.message(crate::locale::Language::Russian.text());
        let en = reason.message(crate::locale::Language::English.text());
        assert!(!ru.is_empty());
        assert!(!en.is_empty());
        assert_ne!(ru, en);
    }
}

#[test]
fn slot_click_auto_switches_palette_tab_even_without_json_path() {
    use crate::recipe_dump::Material;

    let raw = json!({
        "type": "mekanism:reaction",
        "chemical_input": {"amount": 10, "chemical": "mekanism:oxygen"},
        "fluid_input": {"amount": 50, "fluid": "minecraft:water"},
        "item_input": {"count": 1, "item": "mekanism:substrate"},
        "item_output": {"count": 1, "id": "mekanism:hdpe_pellet"}
    });
    let slots: Vec<Slot> = serde_json::from_value(json!([
        {"kind":"chemical","role":"input","x":0,"y":0,"width":18,"height":18,"entries":["mekanism:oxygen"],"count":10},
        {"kind":"fluid","role":"input","x":20,"y":0,"width":18,"height":18,"entries":["minecraft:water"],"count":50},
        {"kind":"item","role":"input","x":40,"y":0,"width":18,"height":18,"entries":["mekanism:substrate"],"count":1},
        {"kind":"fluid","role":"input","x":60,"y":0,"width":18,"height":18,"entries":["demo:unmatched_fluid"],"count":100},
        {"kind":"energy","role":"input","x":80,"y":0,"width":18,"height":18,"entries":[],"count":1000},
        {"kind":"item","role":"catalyst","x":100,"y":0,"width":18,"height":18,"entries":["minecraft:stick"],"count":1}
    ]))
    .unwrap();

    let targets = resolve_slot_targets(
        Some(&raw),
        &slots,
        &slots,
        &Tags::new(),
        false,
        false,
        &[],
        false,
        None,
    );
    assert_eq!(targets.len(), 6);

    assert_eq!(targets[0].domain, ResourceDomain::Chemical);
    assert_eq!(targets[0].domain.to_material(), Some(Material::Chemical));
    assert!(targets[0].json_path.is_some());

    assert_eq!(targets[1].domain, ResourceDomain::Fluid);
    assert_eq!(targets[1].domain.to_material(), Some(Material::Fluid));
    assert!(targets[1].json_path.is_some());

    assert_eq!(targets[2].domain, ResourceDomain::Item);
    assert_eq!(targets[2].domain.to_material(), Some(Material::Item));
    assert!(targets[2].json_path.is_some());

    // Visual domain is known from JEI, JSON path is NOT confirmed -> still auto-switches tab,
    // but brush write is blocked!
    assert_eq!(targets[3].domain, ResourceDomain::Fluid);
    assert_eq!(targets[3].domain.to_material(), Some(Material::Fluid));
    assert_eq!(targets[3].json_path, None);
    assert_eq!(
        targets[3].can_apply(&BrushValue::new(
            "minecraft:water".into(),
            ResourceDomain::Fluid
        )),
        Err(BrushBlockReason::MissingJsonPath)
    );

    // Energy has Unknown domain -> does not switch tab, blocked
    assert_eq!(targets[4].domain, ResourceDomain::Unknown);
    assert_eq!(targets[4].domain.to_material(), None);

    // Catalyst still switches to Item tab, but brush write is blocked by role
    assert_eq!(targets[5].domain, ResourceDomain::Item);
    assert_eq!(targets[5].domain.to_material(), Some(Material::Item));
    assert_eq!(targets[5].role, SlotRole::Catalyst);
    assert_eq!(
        targets[5].can_apply(&BrushValue::new(
            "minecraft:iron_ingot".into(),
            ResourceDomain::Item
        )),
        Err(BrushBlockReason::RoleNotEditable(SlotRole::Catalyst))
    );
}

#[test]
fn possible_inputs_skips_conditions_and_keeps_distinct_list_positions() {
    let raw = json!({
        "type": "actuallyadditions:empowering",
        "neoforge:conditions": [
            {"type": "neoforge:mod_loaded", "modid": "actuallyadditions"}
        ],
        "base": {"item": "actuallyadditions:void_crystal_block"},
        "modifiers": [
            {"item": "minecraft:ink_sac"},
            {"item": "minecraft:coal"}
        ],
        "alt_input": {
            "type": "neoforge:compound",
            "children": [
                {"item": "minecraft:iron_ingot"},
                {"tag": "c:ingots/copper"}
            ]
        },
        "energy": 50000,
        "result": {"id": "actuallyadditions:empowered_void_crystal_block", "count": 1}
    });

    let cands = possible_inputs(&raw);
    assert!(
        !cands.iter().any(|c| c.field_path.contains("conditions")
            || c.field_path.contains("result")
            || c.field_path.contains("energy")),
        "unexpected metadata/condition/output in candidates: {cands:?}"
    );
    assert!(cands.iter().any(
        |c| c.field_path == "base" && c.options == vec!["actuallyadditions:void_crystal_block"]
    ));
    // Two distinct list positions in `modifiers` MUST remain two separate candidates.
    assert!(
        cands
            .iter()
            .any(|c| c.field_path == "modifiers/0" && c.options == vec!["minecraft:ink_sac"])
    );
    assert!(
        cands
            .iter()
            .any(|c| c.field_path == "modifiers/1" && c.options == vec!["minecraft:coal"])
    );
    // Explicit neoforge:compound OR node collapses into ONE candidate with 2 options.
    assert!(cands.iter().any(|c| {
        c.field_path == "alt_input" && c.options == vec!["minecraft:iron_ingot", "#c:ingots/copper"]
    }));
}

#[test]
fn chemical_i64_amount_roundtrip_without_f64_loss() {
    const EXACT_AMOUNT: i64 = 9_007_199_254_740_993; // 2^53 + 1, loses precision in f64
    let raw = json!({
        "type": "mekanism:oxidizing",
        "input": {"item": "mekanism:diamond_dust"},
        "output": {"chemical": "mekanism:diamond", "amount": EXACT_AMOUNT}
    });
    let slots: Vec<Slot> = serde_json::from_value(json!([
        {"kind":"item","role":"input","x":0,"y":0,"width":18,"height":18,"entries":["mekanism:diamond_dust"],"count":1},
        {"kind":"chemical","role":"output","x":80,"y":0,"width":18,"height":58,"entries":["mekanism:diamond"],"count":EXACT_AMOUNT}
    ]))
    .unwrap();

    // No-op export round-trip
    let exported = patch_original(&raw, &slots, &slots, None, &Tags::new()).unwrap();
    let reimported: Value = serde_json::from_str(&exported).unwrap();
    assert_eq!(reimported["output"]["amount"].as_i64(), Some(EXACT_AMOUNT));

    // Also verify possible_inputs formats exact i64 without f64 rounding
    let cands = possible_inputs(&json!({
        "type": "demo:chem_in",
        "chemical_input": {"chemical": "mekanism:oxygen", "amount": EXACT_AMOUNT}
    }));
    assert_eq!(
        cands[0].options,
        vec![format!("mekanism:oxygen × {EXACT_AMOUNT}")]
    );
}

#[test]
fn noop_export_preserves_components_removal_flat_nested_and_custom_type() {
    let raw = json!({
        "type": "demo:modern_machine",
        "flat_input": {"item": "minecraft:iron_sword", "count": 2},
        "nested_input": {
            "type": "neoforge:sized",
            "ingredient": {"tag": "c:ingots/iron"},
            "count": 3
        },
        "fluid_input": {
            "fluid": "minecraft:water",
            "amount": 500
        },
        "result": {
            "id": "minecraft:diamond_sword",
            "count": 1,
            "components": {
                "minecraft:custom_name": "{\"text\":\"Modklin\"}",
                "!minecraft:damage": {}
            }
        }
    });
    let slots: Vec<Slot> = serde_json::from_value(json!([
        {"kind":"item","role":"input","x":0,"y":0,"width":18,"height":18,"entries":["minecraft:iron_sword"],"count":2},
        {"kind":"item","role":"output","x":80,"y":0,"width":18,"height":18,"entries":["minecraft:diamond_sword"],"count":1}
    ]))
    .unwrap();

    let exported = patch_original(&raw, &slots, &slots, None, &Tags::new()).unwrap();
    let parsed: Value = serde_json::from_str(&exported).unwrap();
    assert_eq!(parsed, raw);
    assert_eq!(parsed["nested_input"]["type"], "neoforge:sized");
    assert_eq!(parsed["nested_input"]["ingredient"]["tag"], "c:ingots/iron");
    assert_eq!(parsed["flat_input"]["count"], 2);
    assert_eq!(
        parsed["result"]["components"]["!minecraft:damage"],
        json!({})
    );
}

#[test]
fn energy_field_without_direction_is_neutral() {
    let raw = json!({
        "type": "ironfurnaces:generator_blasting",
        "energy": 750000
    });
    let fields = energy_fields(&raw, &[]);
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].output, None);
    assert_eq!(
        crate::locale::Language::Russian.text().energy_roles[2],
        "Энергия"
    );
    assert_eq!(
        crate::locale::Language::English.text().energy_roles[2],
        "Energy"
    );
}
