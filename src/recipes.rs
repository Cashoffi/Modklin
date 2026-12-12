use serde_json::{Value, json};
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Id,
    Tag,
    Number,
}

pub fn template_fields(recipe: &Value) -> Vec<(String, FieldKind)> {
    fn scan(node: &Value, pointer: &str, key: &str, out: &mut Vec<(String, FieldKind)>) {
        if out.len() >= 64 {
            return;
        }
        match node {
            Value::Object(object) => {
                for (key, value) in object {
                    // Mod conditions and recipe serializers remain intact.
                    if !matches!(
                        key.as_str(),
                        "type"
                            | "conditions"
                            | "neoforge:conditions"
                            | "fabric:load_conditions"
                            | "components"
                    ) {
                        let escaped = key.replace('~', "~0").replace('/', "~1");
                        scan(value, &format!("{pointer}/{escaped}"), key, out);
                    }
                }
            }
            Value::Array(values) => {
                for (index, value) in values.iter().enumerate() {
                    scan(value, &format!("{pointer}/{index}"), key, out);
                    if out.len() >= 64 {
                        break;
                    }
                }
            }
            Value::String(_) if key == "tag" => out.push((pointer.into(), FieldKind::Tag)),
            Value::String(_)
                if matches!(
                    key,
                    "item"
                        | "id"
                        | "ingredient"
                        | "ingredients"
                        | "input"
                        | "inputs"
                        | "result"
                        | "results"
                        | "output"
                        | "outputs"
                        | "template"
                        | "base"
                        | "addition"
                ) =>
            {
                out.push((pointer.into(), FieldKind::Id))
            }
            Value::Number(_)
                if matches!(
                    key,
                    "count"
                        | "amount"
                        | "chance"
                        | "duration"
                        | "processing_time"
                        | "processingTime"
                        | "experience"
                        | "cookingtime"
                        | "ticks"
                        | "time"
                ) =>
            {
                out.push((pointer.into(), FieldKind::Number))
            }
            _ => {}
        }
    }
    let mut fields = Vec::new();
    scan(recipe, "", "", &mut fields);
    fields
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

    pub fn script(&self) -> Result<String, Error> {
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
        let mut lines = String::from("ServerEvents.recipes(event => {\n");
        if self.replaces {
            lines.push_str(&format!("  event.remove({{ id: {} }})\n", json!(id)));
        }
        lines.push_str(&format!("  event.{}({args})", self.kind.method()));
        if !id.is_empty() {
            lines.push_str(&format!(".id({})", json!(id)));
        }
        lines.push_str("\n})\n");
        Ok(lines)
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn machine_template_fields_preserve_type_and_conditions() {
        let recipe = json!({"type":"create:mixing","ingredients":[{"item":"minecraft:wheat"}],
           "results":[{"id":"create:dough","count":2,"chance":0.5}],"processing_time":100,
           "neoforge:conditions":[{"item":"example:condition"}]});
        let fields = template_fields(&recipe);
        assert!(fields.contains(&("/ingredients/0/item".into(), FieldKind::Id)));
        assert!(fields.contains(&("/results/0/id".into(), FieldKind::Id)));
        assert!(fields.contains(&("/results/0/count".into(), FieldKind::Number)));
        assert!(fields.contains(&("/processing_time".into(), FieldKind::Number)));
        assert!(
            !fields
                .iter()
                .any(|(path, _)| path.contains("conditions") || path == "/type")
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
