use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Shaped,
    Shapeless,
    Smelting,
    Blasting,
    Smoking,
    Campfire,
    Stonecutting,
    Smithing,
    Custom,
}

impl Kind {
    pub const ALL: [Self; 9] = [
        Self::Shaped,
        Self::Shapeless,
        Self::Smelting,
        Self::Blasting,
        Self::Smoking,
        Self::Campfire,
        Self::Stonecutting,
        Self::Smithing,
        Self::Custom,
    ];
    pub fn cooking(self) -> bool {
        matches!(
            self,
            Self::Smelting | Self::Blasting | Self::Smoking | Self::Campfire
        )
    }
    pub fn default_ticks(self) -> u32 {
        match self {
            Self::Blasting | Self::Smoking => 100,
            Self::Campfire => 600,
            _ => 200,
        }
    }
    fn method(self) -> &'static str {
        match self {
            Self::Shaped => "shaped",
            Self::Shapeless => "shapeless",
            Self::Smelting => "smelting",
            Self::Blasting => "blasting",
            Self::Smoking => "smoking",
            Self::Campfire => "campfireCooking",
            Self::Stonecutting => "stonecutting",
            Self::Smithing => "smithing",
            Self::Custom => "custom",
        }
    }
}

pub struct Draft {
    pub kind: Kind,
    pub ingredients: [Option<String>; 9],
    pub output: Option<String>,
    pub count: u8,
    pub experience: f32,
    pub ticks: u32,
    pub id: String,
    pub replaces: bool,
    pub custom: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            kind: Kind::Shaped,
            ingredients: Default::default(),
            output: None,
            count: 1,
            experience: 0.1,
            ticks: 200,
            id: String::new(),
            replaces: false,
            custom: String::new(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Ingredient,
    Output,
    Id,
    Custom,
    Cooking,
}

pub fn valid_id(value: &str) -> bool {
    let Some((namespace, path)) = value.split_once(':') else {
        return false;
    };
    let component = |value: &str| {
        !value.is_empty()
            && !matches!(value, "." | "..")
            && value.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
            })
    };
    value.len() <= 300 && component(namespace) && path.split('/').all(component)
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineSlot {
    pub is_result: bool,
    pub entry_pointer: String,
    pub id_pointer: String,
    pub parent_pointer: String,
    pub id_key: String,
    pub id: String,
    pub array_pointer: Option<String>,
    pub array_index: Option<usize>,
    pub count_container_pointer: Option<String>,
    pub count_pointer: Option<String>,
    pub count: Option<u64>,
    pub chance_pointer: Option<String>,
    pub chance: Option<f64>,
    pub supports_count: bool,
    pub supports_chance: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineParam {
    pub pointer: String,
    pub key: String,
    pub value: serde_json::Number,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineTemplate {
    pub kind_id: String,
    pub ingredients: Vec<MachineSlot>,
    pub ingredients_array: Option<String>,
    pub results: Vec<MachineSlot>,
    pub results_array: Option<String>,
    pub params: Vec<MachineParam>,
}

fn pointer_segment(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn is_ingredient_key(key: &str) -> bool {
    matches!(
        key,
        "ingredients"
            | "inputs"
            | "input"
            | "ingredient"
            | "template"
            | "base"
            | "addition"
            | "catalyst"
    )
}

fn is_result_key(key: &str) -> bool {
    matches!(key, "results" | "outputs" | "result" | "output")
}

fn extract_machine_slot(
    node: &Value,
    entry_ptr: &str,
    array: Option<(&str, usize)>,
    is_result: bool,
) -> Option<MachineSlot> {
    let array_pointer = array.map(|(ptr, _)| ptr.to_owned());
    let array_index = array.map(|(_, index)| index);
    match node {
        Value::String(id) => Some(MachineSlot {
            is_result,
            entry_pointer: entry_ptr.to_owned(),
            id_pointer: entry_ptr.to_owned(),
            parent_pointer: String::new(),
            id_key: String::new(),
            id: id.clone(),
            array_pointer,
            array_index,
            count_container_pointer: None,
            count_pointer: None,
            count: None,
            chance_pointer: None,
            chance: None,
            supports_count: false,
            supports_chance: false,
        }),
        Value::Array(alternatives) => alternatives.first().and_then(|first| {
            extract_machine_slot(first, &format!("{entry_ptr}/0"), array, is_result)
        }),
        Value::Object(map) => {
            let (parent_pointer, id_key, id_pointer, id) =
                if let Some(Value::String(tag)) = map.get("tag") {
                    let display = if tag.starts_with('#') {
                        tag.clone()
                    } else {
                        format!("#{tag}")
                    };
                    (
                        entry_ptr.to_owned(),
                        "tag".to_owned(),
                        format!("{entry_ptr}/tag"),
                        display,
                    )
                } else if let Some(Value::String(item)) = map.get("item") {
                    (
                        entry_ptr.to_owned(),
                        "item".to_owned(),
                        format!("{entry_ptr}/item"),
                        item.clone(),
                    )
                } else if let Some(Value::String(id)) = map.get("id") {
                    (
                        entry_ptr.to_owned(),
                        "id".to_owned(),
                        format!("{entry_ptr}/id"),
                        id.clone(),
                    )
                } else if let Some(Value::Object(inner)) = map.get("item")
                    && let Some(Value::String(id)) = inner.get("id")
                {
                    (
                        format!("{entry_ptr}/item"),
                        "id".to_owned(),
                        format!("{entry_ptr}/item/id"),
                        id.clone(),
                    )
                } else if let Some(Value::Object(inner)) = map.get("ingredient") {
                    let inner_ptr = format!("{entry_ptr}/ingredient");
                    if let Some(Value::String(tag)) = inner.get("tag") {
                        let display = if tag.starts_with('#') {
                            tag.clone()
                        } else {
                            format!("#{tag}")
                        };
                        (
                            inner_ptr.clone(),
                            "tag".to_owned(),
                            format!("{inner_ptr}/tag"),
                            display,
                        )
                    } else if let Some(Value::String(item)) = inner.get("item") {
                        (
                            inner_ptr.clone(),
                            "item".to_owned(),
                            format!("{inner_ptr}/item"),
                            item.clone(),
                        )
                    } else if let Some(Value::String(id)) = inner.get("id") {
                        (
                            inner_ptr.clone(),
                            "id".to_owned(),
                            format!("{inner_ptr}/id"),
                            id.clone(),
                        )
                    } else {
                        return None;
                    }
                } else {
                    return None;
                };

            let (count_container_pointer, count_pointer, count) =
                if let Some(n) = map.get("count").and_then(Value::as_u64) {
                    (
                        Some(entry_ptr.to_owned()),
                        Some(format!("{entry_ptr}/count")),
                        Some(n),
                    )
                } else if let Some(n) = map.get("amount").and_then(Value::as_u64) {
                    (
                        Some(entry_ptr.to_owned()),
                        Some(format!("{entry_ptr}/amount")),
                        Some(n),
                    )
                } else if let Some(Value::Object(inner)) = map.get("item")
                    && let Some(n) = inner.get("count").and_then(Value::as_u64)
                {
                    (
                        Some(format!("{entry_ptr}/item")),
                        Some(format!("{entry_ptr}/item/count")),
                        Some(n),
                    )
                } else if map.get("item").is_some_and(Value::is_object) {
                    (Some(format!("{entry_ptr}/item")), None, None)
                } else {
                    (Some(entry_ptr.to_owned()), None, None)
                };

            let (chance_pointer, chance) = map
                .get("chance")
                .and_then(Value::as_f64)
                .map_or((None, None), |v| {
                    (Some(format!("{entry_ptr}/chance")), Some(v))
                });

            let supports_count = is_result || count_pointer.is_some();
            let supports_chance = chance_pointer.is_some() || (is_result && array.is_some());

            Some(MachineSlot {
                is_result,
                entry_pointer: entry_ptr.to_owned(),
                id_pointer,
                parent_pointer,
                id_key,
                id,
                array_pointer,
                array_index,
                count_container_pointer,
                count_pointer,
                count,
                chance_pointer,
                chance,
                supports_count,
                supports_chance,
            })
        }
        _ => None,
    }
}

pub fn parse_machine_template(recipe: &Value) -> Option<MachineTemplate> {
    let Value::Object(root) = recipe else {
        return None;
    };
    let kind_id = root.get("type").and_then(Value::as_str)?.to_owned();
    let mut ingredients = Vec::new();
    let mut ingredients_array = None;
    let mut results = Vec::new();
    let mut results_array = None;
    let mut params = Vec::new();

    for (key, value) in root {
        if matches!(
            key.as_str(),
            "type" | "conditions" | "neoforge:conditions" | "fabric:load_conditions" | "components"
        ) {
            continue;
        }
        let ptr = format!("/{}", pointer_segment(key));
        if is_ingredient_key(key) {
            match value {
                Value::Array(items) => {
                    if ingredients_array.is_none() {
                        ingredients_array = Some(ptr.clone());
                    }
                    for (index, item) in items.iter().enumerate().take(32) {
                        if let Some(slot) = extract_machine_slot(
                            item,
                            &format!("{ptr}/{index}"),
                            Some((&ptr, index)),
                            false,
                        ) {
                            ingredients.push(slot);
                        }
                    }
                }
                _ => {
                    if let Some(slot) = extract_machine_slot(value, &ptr, None, false) {
                        ingredients.push(slot);
                    }
                }
            }
        } else if is_result_key(key) {
            match value {
                Value::Array(items) => {
                    if results_array.is_none() {
                        results_array = Some(ptr.clone());
                    }
                    for (index, item) in items.iter().enumerate().take(32) {
                        if let Some(slot) = extract_machine_slot(
                            item,
                            &format!("{ptr}/{index}"),
                            Some((&ptr, index)),
                            true,
                        ) {
                            results.push(slot);
                        }
                    }
                }
                _ => {
                    if let Some(slot) = extract_machine_slot(value, &ptr, None, true) {
                        results.push(slot);
                    }
                }
            }
        } else if let Value::Number(number) = value {
            params.push(MachineParam {
                pointer: ptr,
                key: key.clone(),
                value: number.clone(),
            });
        }
    }

    Some(MachineTemplate {
        kind_id,
        ingredients,
        ingredients_array,
        results,
        results_array,
        params,
    })
}

pub fn set_machine_slot_id(recipe: &mut Value, slot: &MachineSlot, new_id: &str) -> bool {
    let trimmed = new_id.trim();
    let is_tag = trimmed.starts_with('#');
    let bare = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !slot.parent_pointer.is_empty()
        && matches!(slot.id_key.as_str(), "item" | "tag")
        && let Some(Value::Object(parent)) = recipe.pointer_mut(&slot.parent_pointer)
    {
        let next_key = if is_tag { "tag" } else { "item" };
        if next_key != slot.id_key {
            parent.remove(&slot.id_key);
        }
        parent.insert(next_key.into(), Value::String(bare.to_owned()));
        return true;
    }
    if let Some(Value::String(existing)) = recipe.pointer_mut(&slot.id_pointer) {
        *existing = if slot.id_key == "tag" {
            bare.to_owned()
        } else {
            trimmed.to_owned()
        };
        return true;
    }
    false
}

pub fn set_machine_slot_count(recipe: &mut Value, slot: &MachineSlot, count: u64) -> bool {
    if let Some(ptr) = &slot.count_pointer
        && let Some(target) = recipe.pointer_mut(ptr)
    {
        *target = json!(count);
        return true;
    }
    if let Some(container) = &slot.count_container_pointer
        && let Some(Value::Object(map)) = recipe.pointer_mut(container)
    {
        if count > 1 || map.contains_key("count") {
            map.insert("count".into(), json!(count));
            return true;
        }
        return false;
    }
    false
}

pub fn set_machine_slot_chance(recipe: &mut Value, slot: &MachineSlot, chance: f64) -> bool {
    let clamped = chance.clamp(0.0, 1.0);
    let rounded = (clamped * 1000.0).round() / 1000.0;
    if let Some(ptr) = &slot.chance_pointer
        && let Some(target) = recipe.pointer_mut(ptr)
    {
        if let Some(number) = serde_json::Number::from_f64(rounded) {
            *target = Value::Number(number);
            return true;
        }
        return false;
    }
    if rounded < 1.0
        && let Some(Value::Object(map)) = recipe.pointer_mut(&slot.entry_pointer)
        && let Some(number) = serde_json::Number::from_f64(rounded)
    {
        map.insert("chance".into(), Value::Number(number));
        return true;
    }
    false
}

pub fn append_machine_entry(
    recipe: &mut Value,
    array_pointer: &str,
    is_result: bool,
    item_id: Option<&str>,
) -> bool {
    let Some(Value::Array(items)) = recipe.pointer_mut(array_pointer) else {
        return false;
    };
    if items.len() >= 32 {
        return false;
    }
    let id_value = item_id.unwrap_or("").trim();
    let is_tag = !is_result && id_value.starts_with('#');
    let bare = id_value.strip_prefix('#').unwrap_or(id_value);

    let entry = if let Some(template) = items.last().cloned() {
        let mut next = template;
        if let Some(slot) = extract_machine_slot(&next, "", None, is_result) {
            if let Value::Object(map) = &mut next {
                map.remove("chance");
                if map.contains_key("count") {
                    map.insert("count".into(), json!(1));
                }
            }
            set_machine_slot_id(&mut next, &slot, id_value);
            next
        } else if is_result {
            json!({ "id": bare, "count": 1 })
        } else if is_tag {
            json!({ "tag": bare })
        } else {
            json!({ "item": bare })
        }
    } else if is_result {
        json!({ "id": bare, "count": 1 })
    } else if is_tag {
        json!({ "tag": bare })
    } else {
        json!({ "item": bare })
    };
    items.push(entry);
    true
}

pub fn remove_machine_entry(recipe: &mut Value, array_pointer: &str, index: usize) -> bool {
    let Some(Value::Array(items)) = recipe.pointer_mut(array_pointer) else {
        return false;
    };
    if index >= items.len() {
        return false;
    }
    items.remove(index);
    true
}

impl Draft {
    fn inputs(&self) -> &[Option<String>] {
        let n = match self.kind {
            Kind::Shaped | Kind::Shapeless => 9,
            Kind::Smithing => 3,
            _ => 1,
        };
        &self.ingredients[..n]
    }

    pub fn fragment(&self) -> Result<String, Error> {
        let id = self.id.trim();
        if (!id.is_empty() || self.replaces) && !valid_id(id) {
            return Err(Error::Id);
        }
        let args = if self.kind == Kind::Custom {
            let value: Value = serde_json::from_str(&self.custom).map_err(|_| Error::Custom)?;
            if !value
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(valid_id)
            {
                return Err(Error::Custom);
            }
            // JSON.parse preserves literal keys such as "__proto__" in the template.
            format!("JSON.parse({})", json!(value.to_string()))
        } else {
            let output = self
                .output
                .as_deref()
                .filter(|id| valid_id(id))
                .ok_or(Error::Output)?;
            if !(1..=64).contains(&self.count) {
                return Err(Error::Output);
            }
            let output = json!(if self.count == 1 {
                output.to_owned()
            } else {
                format!("{}x {output}", self.count)
            });
            let inputs = self.inputs();
            let ingredients: Vec<_> = inputs.iter().filter_map(Option::as_deref).collect();
            if ingredients.is_empty()
                || ingredients
                    .iter()
                    .any(|id| !valid_id(id.strip_prefix('#').unwrap_or(id)))
            {
                return Err(Error::Ingredient);
            }
            match self.kind {
                Kind::Shaped => {
                    let (pattern, keys) = shaped(inputs);
                    format!("{output}, {}, {keys}", json!(pattern))
                }
                Kind::Shapeless => format!("{output}, {}", json!(ingredients)),
                Kind::Smithing => {
                    if ingredients.len() != 3 {
                        return Err(Error::Ingredient);
                    }
                    format!(
                        "{output}, {}, {}, {}",
                        json!(ingredients[0]),
                        json!(ingredients[1]),
                        json!(ingredients[2])
                    )
                }
                kind if kind.cooking() => {
                    if self.ticks == 0 || !self.experience.is_finite() || self.experience < 0. {
                        return Err(Error::Cooking);
                    }
                    format!(
                        "{output}, {}, {}, {}",
                        json!(ingredients[0]),
                        self.experience,
                        self.ticks
                    )
                }
                _ => format!("{output}, {}", json!(ingredients[0])),
            }
        };
        let mut lines = String::new();
        if self.replaces {
            lines.push_str(&format!("  event.remove({{ id: {} }})\n", json!(id)));
        }
        lines.push_str(&format!("  event.{}({args})", self.kind.method()));
        if !id.is_empty() {
            lines.push_str(&format!(".id({})", json!(id)));
        }
        Ok(lines)
    }

    pub fn script(&self) -> Result<String, Error> {
        let frag = self.fragment()?;
        Ok(format!("ServerEvents.recipes(event => {{\n{frag}\n}})\n"))
    }

    pub fn recipe_json(&self, minecraft: Option<&str>) -> Option<String> {
        self.script().ok()?;
        if self.kind == Kind::Custom {
            let value: Value = serde_json::from_str(&self.custom).ok()?;
            return serde_json::to_string_pretty(&value).ok();
        }
        let version: Vec<u32> = minecraft?
            .split('.')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        let version = match version.as_slice() {
            [major, minor] => (*major, *minor, 0),
            [major, minor, patch] => (*major, *minor, *patch),
            _ => return None,
        };
        if version < (1, 13, 0)
            || self.kind == Kind::Smithing && version < (1, 20, 0)
            || self.kind.cooking() && self.count != 1
        {
            return None;
        }
        let ingredient = |id: &str| {
            if version >= (1, 21, 2) {
                json!(id)
            } else if let Some(tag) = id.strip_prefix('#') {
                json!({"tag": tag})
            } else {
                json!({"item": id})
            }
        };
        let output = self.output.as_deref()?;
        let modern_result = version >= (1, 20, 5);
        let stack = if modern_result {
            json!({"id": output, "count": self.count})
        } else {
            json!({"item": output, "count": self.count})
        };
        let inputs = self.inputs();
        let first = || ingredient(inputs[0].as_deref().unwrap_or_default());
        let recipe = match self.kind {
            Kind::Shaped => {
                let (pattern, keys) = shaped(inputs);
                let keys: serde_json::Map<String, Value> = keys
                    .as_object()?
                    .iter()
                    .filter_map(|(key, value)| Some((key.clone(), ingredient(value.as_str()?))))
                    .collect();
                json!({"type": "minecraft:crafting_shaped", "pattern": pattern, "key": keys, "result": stack})
            }
            Kind::Shapeless => {
                let ingredients: Vec<_> = inputs
                    .iter()
                    .filter_map(Option::as_deref)
                    .map(ingredient)
                    .collect();
                json!({"type": "minecraft:crafting_shapeless", "ingredients": ingredients, "result": stack})
            }
            Kind::Smithing => json!({"type": "minecraft:smithing_transform", "template": first(),
                "base": ingredient(inputs[1].as_deref()?), "addition": ingredient(inputs[2].as_deref()?), "result": stack}),
            Kind::Stonecutting if !modern_result => json!({"type": "minecraft:stonecutting",
                "ingredient": first(), "result": output, "count": self.count}),
            Kind::Stonecutting => {
                json!({"type": "minecraft:stonecutting", "ingredient": first(), "result": stack})
            }
            kind if kind.cooking() => {
                let method = if kind == Kind::Campfire {
                    "campfire_cooking"
                } else {
                    kind.method()
                };
                let result = if modern_result {
                    json!({"id": output})
                } else {
                    json!(output)
                };
                json!({"type": format!("minecraft:{method}"), "ingredient": first(), "result": result,
                    "experience": self.experience, "cookingtime": self.ticks})
            }
            _ => return None,
        };
        serde_json::to_string_pretty(&recipe).ok()
    }
}

pub fn export_filename(id: &str) -> String {
    let stem = id
        .rsplit([':', '/'])
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or("recipe");
    format!("{stem}.json")
}

fn shaped(inputs: &[Option<String>]) -> (Vec<String>, Value) {
    let occupied: Vec<_> = inputs
        .iter()
        .enumerate()
        .filter(|(_, slot)| slot.is_some())
        .map(|(index, _)| index)
        .collect();
    let left = occupied.iter().map(|index| index % 3).min().unwrap();
    let right = occupied.iter().map(|index| index % 3).max().unwrap();
    let top = occupied.iter().map(|index| index / 3).min().unwrap();
    let bottom = occupied.iter().map(|index| index / 3).max().unwrap();
    let mut keys = serde_json::Map::new();
    let mut symbols = std::collections::BTreeMap::new();
    let mut rows = Vec::new();
    for row in top..=bottom {
        let mut pattern = String::new();
        for col in left..=right {
            let Some(id) = &inputs[row * 3 + col] else {
                pattern.push(' ');
                continue;
            };
            let symbol = (b'A' + symbols.len() as u8) as char;
            let symbol = *symbols.entry(id).or_insert(symbol);
            pattern.push(symbol);
            keys.entry(symbol.to_string()).or_insert_with(|| json!(id));
        }
        rows.push(pattern);
    }
    (rows, Value::Object(keys))
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn save(
    game: &std::path::Path,
    filename: &str,
    script: String,
) -> io::Result<(String, crate::config_files::Document)> {
    if filename.contains(['/', '\\']) || !filename.ends_with(".js") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for folder in ["kubejs", "kubejs/server_scripts"] {
        match crate::config_files::create_folder(game, folder) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let path = format!("kubejs/server_scripts/{filename}");
    let doc = crate::config_files::save(game, &path, None, script)?;
    Ok((path, doc))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomRecipeKind {
    Add,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecipePayload {
    pub kind: Kind,
    pub ingredients: [Option<String>; 9],
    pub output: Option<String>,
    pub count: u8,
    pub experience: f32,
    pub ticks: u32,
    pub id: String,
    pub replaces: bool,
    pub custom: String,
    #[serde(default)]
    pub template_origin: Option<String>,
}

impl RecipePayload {
    pub fn from_draft(draft: &Draft, template_origin: Option<String>) -> Self {
        Self {
            kind: draft.kind,
            ingredients: draft.ingredients.clone(),
            output: draft.output.clone(),
            count: draft.count,
            experience: draft.experience,
            ticks: draft.ticks,
            id: draft.id.clone(),
            replaces: draft.replaces,
            custom: draft.custom.clone(),
            template_origin,
        }
    }

    pub fn to_draft(&self) -> Draft {
        Draft {
            kind: self.kind,
            ingredients: self.ingredients.clone(),
            output: self.output.clone(),
            count: self.count,
            experience: self.experience,
            ticks: self.ticks,
            id: self.id.clone(),
            replaces: self.replaces,
            custom: self.custom.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveFilter {
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub input: Option<String>,
    #[serde(default)]
    pub mod_id: Option<String>,
    #[serde(default)]
    pub recipe_type: Option<String>,
    #[serde(default)]
    pub recipe_id: Option<String>,
}

impl RemoveFilter {
    pub fn to_kubejs_fragment(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(v) = self
            .output
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("output: {}", json!(v)));
        }
        if let Some(v) = self
            .input
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("input: {}", json!(v)));
        }
        if let Some(v) = self
            .mod_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("mod: {}", json!(v)));
        }
        if let Some(v) = self
            .recipe_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("type: {}", json!(v)));
        }
        if let Some(v) = self
            .recipe_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("id: {}", json!(v)));
        }
        if parts.is_empty() {
            return None;
        }
        Some(format!("  event.remove({{ {} }})", parts.join(", ")))
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(v) = self
            .output
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("output: {v}"));
        }
        if let Some(v) = self
            .input
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("input: {v}"));
        }
        if let Some(v) = self
            .mod_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("mod: {v}"));
        }
        if let Some(v) = self
            .recipe_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("type: {v}"));
        }
        if let Some(v) = self
            .recipe_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("id: {v}"));
        }
        parts.join(", ")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomRecipeEntry {
    pub id: String,
    pub kind: CustomRecipeKind,
    pub enabled: bool,
    pub station: String,
    #[serde(default)]
    pub result_item: Option<String>,
    pub title: String,
    pub target_file: String,
    #[serde(default)]
    pub payload: Option<RecipePayload>,
    #[serde(default)]
    pub remove_filter: Option<RemoveFilter>,
    pub kubejs_fragment: String,
}

fn custom_recipes_path(game: &Path) -> PathBuf {
    game.join(".modklin/custom_recipes.json")
}

pub fn load_custom_recipes(game: &Path) -> io::Result<Vec<CustomRecipeEntry>> {
    let path = custom_recipes_path(game);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path)?;
    serde_json::from_str(&raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn save_custom_recipes(game: &Path, entries: &[CustomRecipeEntry]) -> io::Result<()> {
    let path = custom_recipes_path(game);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body =
        serde_json::to_string_pretty(entries).map_err(|e| io::Error::other(e.to_string()))?;
    fs::write(path, body)
}

fn valid_script_filename(filename: &str) -> bool {
    !filename.is_empty()
        && !filename.contains(['/', '\\'])
        && !filename.contains("..")
        && filename.ends_with(".js")
}

pub fn sync_scripts(
    game: &Path,
    entries: &[CustomRecipeEntry],
    affected_files: &[String],
) -> io::Result<Option<(String, crate::config_files::Document)>> {
    save_custom_recipes(game, entries)?;

    let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in affected_files {
        let trimmed = f.trim();
        if valid_script_filename(trimmed) {
            by_file.entry(trimmed.to_string()).or_default();
        }
    }
    for entry in entries {
        let file = entry.target_file.trim();
        if !valid_script_filename(file) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid script filename",
            ));
        }
        let list = by_file.entry(file.to_string()).or_default();
        if entry.enabled {
            let frag = if entry.kind == CustomRecipeKind::Remove
                && let Some(filter) = &entry.remove_filter
                && let Some(generated) = filter.to_kubejs_fragment()
            {
                generated
            } else {
                entry.kubejs_fragment.clone()
            };
            list.push(frag);
        }
    }

    for folder in ["kubejs", "kubejs/server_scripts"] {
        match crate::config_files::create_folder(game, folder) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    let mut last_doc = None;
    for (filename, fragments) in by_file {
        let rel = format!("kubejs/server_scripts/{filename}");
        let script = if fragments.is_empty() {
            "// Generated by Modklin\nServerEvents.recipes(event => {})\n".to_string()
        } else {
            format!(
                "// Generated by Modklin\nServerEvents.recipes(event => {{\n{}\n}})\n",
                fragments.join("\n")
            )
        };
        let existing = crate::config_files::read(game, &rel).ok();
        let doc = crate::config_files::save(game, &rel, existing, script)?;
        last_doc = Some((rel, doc));
    }

    Ok(last_doc)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedStandardRecipe {
    pub kind: Kind,
    pub ingredients: [Option<String>; 9],
    pub normalized_pattern: Vec<String>,
    pub sorted_ingredients: Vec<String>,
    pub output: String,
    pub count: u8,
    pub experience: f32,
    pub ticks: u32,
}

fn parse_ingredient_spec(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Array(arr) => arr.first().and_then(parse_ingredient_spec),
        Value::Object(map) => {
            if let Some(tag) = map.get("tag").and_then(Value::as_str) {
                let t = tag.trim();
                if t.is_empty() {
                    None
                } else if t.starts_with('#') {
                    Some(t.to_string())
                } else {
                    Some(format!("#{t}"))
                }
            } else if let Some(item) = map
                .get("item")
                .or_else(|| map.get("id"))
                .and_then(Value::as_str)
            {
                let i = item.trim();
                (!i.is_empty()).then(|| i.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn parse_result_spec(val: &Value) -> Option<(String, u8)> {
    match val {
        Value::String(s) => {
            let id = s.trim();
            (!id.is_empty()).then(|| (id.to_string(), 1))
        }
        Value::Object(map) => {
            let id = map
                .get("id")
                .or_else(|| map.get("item"))
                .and_then(Value::as_str)?
                .trim();
            if id.is_empty() {
                return None;
            }
            let count = map
                .get("count")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 64) as u8;
            Some((id.to_string(), count))
        }
        _ => None,
    }
}

pub fn parse_standard_recipe(raw_json: &str) -> Option<ParsedStandardRecipe> {
    let val: Value = serde_json::from_str(raw_json).ok()?;
    let obj = val.as_object()?;
    let rtype = obj.get("type").and_then(Value::as_str)?;
    let short = rtype.strip_prefix("minecraft:").unwrap_or(rtype);

    let mut ingredients: [Option<String>; 9] = Default::default();
    match short {
        "crafting_shaped" => {
            let pattern = obj.get("pattern")?.as_array()?;
            let key = obj.get("key")?.as_object()?;
            if pattern.len() > 3 {
                return None;
            }
            for (r, row_val) in pattern.iter().enumerate() {
                let row = row_val.as_str()?;
                for (c, ch) in row.chars().take(3).enumerate() {
                    if ch == ' ' {
                        continue;
                    }
                    let key_str = ch.to_string();
                    if let Some(spec) = key.get(&key_str) {
                        ingredients[r * 3 + c] = parse_ingredient_spec(spec);
                    }
                }
            }
            if ingredients.iter().all(Option::is_none) {
                return None;
            }
            let (output, count) = parse_result_spec(obj.get("result")?)?;
            let (normalized_pattern, _) = shaped(&ingredients);
            Some(ParsedStandardRecipe {
                kind: Kind::Shaped,
                ingredients,
                normalized_pattern,
                sorted_ingredients: Vec::new(),
                output,
                count,
                experience: 0.1,
                ticks: 200,
            })
        }
        "crafting_shapeless" => {
            let list = obj.get("ingredients")?.as_array()?;
            if list.is_empty() || list.len() > 9 {
                return None;
            }
            let mut sorted_ingredients = Vec::new();
            for (idx, item) in list.iter().enumerate() {
                let parsed = parse_ingredient_spec(item)?;
                ingredients[idx] = Some(parsed.clone());
                sorted_ingredients.push(parsed);
            }
            sorted_ingredients.sort();
            let (output, count) = parse_result_spec(obj.get("result")?)?;
            Some(ParsedStandardRecipe {
                kind: Kind::Shapeless,
                ingredients,
                normalized_pattern: Vec::new(),
                sorted_ingredients,
                output,
                count,
                experience: 0.1,
                ticks: 200,
            })
        }
        "smelting" | "blasting" | "smoking" | "campfire_cooking" => {
            let kind = match short {
                "blasting" => Kind::Blasting,
                "smoking" => Kind::Smoking,
                "campfire_cooking" => Kind::Campfire,
                _ => Kind::Smelting,
            };
            let ing = parse_ingredient_spec(obj.get("ingredient")?)?;
            ingredients[0] = Some(ing.clone());
            let (output, count) = parse_result_spec(obj.get("result")?)?;
            let experience = obj
                .get("experience")
                .and_then(Value::as_f64)
                .map(|e| e as f32)
                .unwrap_or(0.1);
            let ticks = obj
                .get("cookingtime")
                .and_then(Value::as_u64)
                .map(|t| t as u32)
                .unwrap_or_else(|| kind.default_ticks());
            Some(ParsedStandardRecipe {
                kind,
                ingredients,
                normalized_pattern: Vec::new(),
                sorted_ingredients: vec![ing],
                output,
                count,
                experience,
                ticks,
            })
        }
        "stonecutting" => {
            let ing = parse_ingredient_spec(obj.get("ingredient")?)?;
            ingredients[0] = Some(ing.clone());
            let (output, count) = parse_result_spec(obj.get("result")?)?;
            Some(ParsedStandardRecipe {
                kind: Kind::Stonecutting,
                ingredients,
                normalized_pattern: Vec::new(),
                sorted_ingredients: vec![ing],
                output,
                count,
                experience: 0.0,
                ticks: 200,
            })
        }
        "smithing_transform" | "smithing_trim" => {
            ingredients[0] = obj.get("template").and_then(parse_ingredient_spec);
            ingredients[1] = obj.get("base").and_then(parse_ingredient_spec);
            ingredients[2] = obj.get("addition").and_then(parse_ingredient_spec);
            let (output, count) = obj
                .get("result")
                .and_then(parse_result_spec)
                .or_else(|| ingredients[1].clone().map(|b| (b, 1)))?;
            let sorted_ingredients = ingredients.iter().filter_map(|s| s.clone()).collect();
            Some(ParsedStandardRecipe {
                kind: Kind::Smithing,
                ingredients,
                normalized_pattern: Vec::new(),
                sorted_ingredients,
                output,
                count,
                experience: 0.0,
                ticks: 200,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn machine_template_parses_edits_and_preserves_conditions() {
        let mut recipe = json!({
            "type": "create:milling",
            "ingredients": [{"item": "minecraft:allium"}],
            "results": [
                {"id": "minecraft:magenta_dye", "count": 2},
                {"id": "minecraft:purple_dye", "count": 2, "chance": 0.1}
            ],
            "processing_time": 50,
            "neoforge:conditions": [{"item": "example:condition"}]
        });
        let template = parse_machine_template(&recipe).unwrap();
        assert_eq!(template.kind_id, "create:milling");
        assert_eq!(template.ingredients.len(), 1);
        assert_eq!(template.ingredients[0].id, "minecraft:allium");
        assert_eq!(template.results.len(), 2);
        assert_eq!(template.results[0].count, Some(2));
        assert_eq!(template.results[1].chance, Some(0.1));
        assert_eq!(template.params.len(), 1);
        assert_eq!(template.params[0].key, "processing_time");

        assert!(set_machine_slot_id(
            &mut recipe,
            &template.ingredients[0],
            "#c:flowers"
        ));
        assert_eq!(recipe["ingredients"][0], json!({"tag": "c:flowers"}));

        assert!(set_machine_slot_count(&mut recipe, &template.results[0], 4));
        assert_eq!(recipe["results"][0]["count"], json!(4));

        assert!(set_machine_slot_chance(
            &mut recipe,
            &template.results[0],
            0.25
        ));
        assert_eq!(recipe["results"][0]["chance"], json!(0.25));

        assert!(append_machine_entry(
            &mut recipe,
            template.results_array.as_deref().unwrap(),
            true,
            Some("minecraft:bone_meal")
        ));
        assert_eq!(recipe["results"].as_array().unwrap().len(), 3);
        assert_eq!(
            recipe["results"][2],
            json!({"id": "minecraft:bone_meal", "count": 1})
        );

        assert!(remove_machine_entry(
            &mut recipe,
            template.results_array.as_deref().unwrap(),
            1
        ));
        assert_eq!(recipe["results"].as_array().unwrap().len(), 2);
        assert_eq!(
            recipe["neoforge:conditions"],
            json!([{"item": "example:condition"}])
        );
    }
    #[test]
    fn shaped_retains_internal_gaps_and_replaces_exact_id() {
        let mut recipe = Draft {
            output: Some("minecraft:stick".into()),
            count: 4,
            id: "minecraft:stick".into(),
            replaces: true,
            ..Default::default()
        };
        recipe.ingredients[3] = Some("#minecraft:planks".into());
        recipe.ingredients[5] = Some("#minecraft:planks".into());
        let script = recipe.script().unwrap();
        assert!(script.contains(r#"event.remove({ id: "minecraft:stick" })"#));
        assert!(script.contains(r##"event.shaped("4x minecraft:stick", ["A A"], {"A":"#minecraft:planks"}).id("minecraft:stick")"##));
        recipe.output = Some("#minecraft:sticks".into());
        assert_eq!(recipe.script(), Err(Error::Output));
    }
    #[test]
    fn cooks_with_ticks_and_requires_smithing_inputs() {
        let mut recipe = Draft {
            kind: Kind::Blasting,
            output: Some("minecraft:iron_ingot".into()),
            ticks: 100,
            ..Default::default()
        };
        recipe.ingredients[0] = Some("minecraft:raw_iron".into());
        assert!(
            recipe.script().unwrap().contains(
                r#"event.blasting("minecraft:iron_ingot", "minecraft:raw_iron", 0.1, 100)"#
            )
        );
        recipe.kind = Kind::Smithing;
        assert_eq!(recipe.script(), Err(Error::Ingredient));
    }
    #[test]
    fn saves_new_script_in_prism_game_directory_without_overwrite() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let (path, _) = save(root, "recipe.js", "// original".into())?;
        assert!(save(root, "recipe.js", "// second".into()).is_err());
        assert!(save(root, "../bad.js", "".into()).is_err());
        assert_eq!(std::fs::read_to_string(root.join(path))?, "// original");
        Ok(())
    }
}
#[test]
fn exports_version_specific_ingredient_and_result_formats() {
    let mut draft = Draft {
        output: Some("minecraft:stick".into()),
        count: 4,
        ..Draft::default()
    };
    draft.ingredients[4] = Some("#minecraft:planks".into());
    for (version, ingredient, result_key) in [
        ("1.20.1", json!({"tag": "minecraft:planks"}), "item"),
        ("1.21.1", json!({"tag": "minecraft:planks"}), "id"),
        ("1.21.2", json!("#minecraft:planks"), "id"),
    ] {
        let exported: Value =
            serde_json::from_str(&draft.recipe_json(Some(version)).unwrap()).unwrap();
        assert_eq!(exported["pattern"], json!(["A"]));
        assert_eq!(exported["key"]["A"], ingredient);
        assert_eq!(exported["result"][result_key], "minecraft:stick");
        assert_eq!(exported["result"]["count"], 4);
    }
    assert!(draft.recipe_json(None).is_none());
}

#[test]
fn custom_recipes_round_trip_and_sync_scripts() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();

    let mut draft = Draft {
        output: Some("minecraft:diamond".into()),
        count: 1,
        id: "modklin:easy_diamond".into(),
        ..Default::default()
    };
    draft.ingredients[4] = Some("minecraft:coal".into());

    let add_entry = CustomRecipeEntry {
        id: "modklin:easy_diamond".into(),
        kind: CustomRecipeKind::Add,
        enabled: true,
        station: "shaped".into(),
        result_item: Some("minecraft:diamond".into()),
        title: "minecraft:diamond".into(),
        target_file: "modklin-recipes.js".into(),
        payload: Some(RecipePayload::from_draft(&draft, None)),
        remove_filter: None,
        kubejs_fragment: draft.fragment().unwrap(),
    };
    let remove_entry = CustomRecipeEntry {
        id: "minecraft:stick".into(),
        kind: CustomRecipeKind::Remove,
        enabled: true,
        station: "remove".into(),
        result_item: None,
        title: "minecraft:stick".into(),
        target_file: "modklin-recipes.js".into(),
        payload: None,
        remove_filter: Some(RemoveFilter {
            recipe_id: Some("minecraft:stick".into()),
            ..Default::default()
        }),
        kubejs_fragment: r#"  event.remove({ id: "minecraft:stick" })"#.into(),
    };

    let combo_filter = RemoveFilter {
        output: Some("minecraft:iron_ingot".into()),
        recipe_type: Some("minecraft:smelting".into()),
        ..Default::default()
    };
    assert_eq!(
        combo_filter.to_kubejs_fragment().as_deref(),
        Some(r#"  event.remove({ output: "minecraft:iron_ingot", type: "minecraft:smelting" })"#)
    );

    let mut entries = vec![add_entry, remove_entry];
    sync_scripts(root, &entries, &[])?;
    let js_path = root.join("kubejs/server_scripts/modklin-recipes.js");
    let js_text = fs::read_to_string(&js_path)?;
    assert!(js_text.contains(r#"event.shaped("minecraft:diamond""#));
    assert!(js_text.contains(r#"event.remove({ id: "minecraft:stick" })"#));

    entries[0].enabled = false;
    sync_scripts(root, &entries, &[])?;
    let js_text2 = fs::read_to_string(&js_path)?;
    assert!(!js_text2.contains(r#"event.shaped"#));
    assert!(js_text2.contains(r#"event.remove({ id: "minecraft:stick" })"#));

    let loaded = load_custom_recipes(root)?;
    assert_eq!(loaded, entries);
    Ok(())
}

#[test]
fn parses_standard_minecraft_recipes_into_structured_forms() {
    let shaped_json = json!({
        "type": "minecraft:crafting_shaped",
        "pattern": ["# #", "###"],
        "key": { "#": { "tag": "minecraft:planks" } },
        "result": { "id": "minecraft:cherry_boat", "count": 1 }
    })
    .to_string();
    let parsed = parse_standard_recipe(&shaped_json).unwrap();
    assert_eq!(parsed.kind, Kind::Shaped);
    assert_eq!(parsed.output, "minecraft:cherry_boat");
    assert_eq!(parsed.normalized_pattern, vec!["A A", "AAA"]);
    assert_eq!(parsed.ingredients[0].as_deref(), Some("#minecraft:planks"));

    let shapeless_json = r#"{
        "type": "minecraft:crafting_shapeless",
        "ingredients": [{"item": "minecraft:sugar"}, {"item": "minecraft:egg"}],
        "result": {"id": "minecraft:cake", "count": 1}
    }"#;
    let shapeless = parse_standard_recipe(shapeless_json).unwrap();
    assert_eq!(shapeless.kind, Kind::Shapeless);
    assert_eq!(
        shapeless.sorted_ingredients,
        vec!["minecraft:egg", "minecraft:sugar"]
    );

    let smelting_json = r#"{
        "type": "minecraft:blasting",
        "ingredient": {"item": "minecraft:raw_iron"},
        "result": {"id": "minecraft:iron_ingot"},
        "experience": 0.7,
        "cookingtime": 100
    }"#;
    let blast = parse_standard_recipe(smelting_json).unwrap();
    assert_eq!(blast.kind, Kind::Blasting);
    assert_eq!(blast.ticks, 100);
    assert!((blast.experience - 0.7).abs() < 1e-5);

    let create_json = r#"{"type": "create:mixing", "ingredients": [], "results": []}"#;
    assert!(parse_standard_recipe(create_json).is_none());
}
