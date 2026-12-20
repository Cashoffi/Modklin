use serde_json::Value;
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Ingredient {
    Item(String, Option<u32>),
    Tag(String),
    OreDict(String),
    Fluid(String),
    Energy,
    Catalyst(Box<Ingredient>),
    Alternatives(Vec<Ingredient>),
    Unknown(String),
}
impl Ingredient {
    pub fn label(&self) -> String {
        match self {
            Self::Item(id, None) | Self::Fluid(id) => id.clone(),
            Self::Item(id, Some(meta)) => format!(
                "{id}:{}",
                if *meta == 32767 {
                    "*".into()
                } else {
                    meta.to_string()
                }
            ),
            Self::Tag(id) => format!("#{id}"),
            Self::OreDict(id) => format!("ore:{id}"),
            Self::Energy => "energy".into(),
            Self::Catalyst(x) => x.label(),
            Self::Alternatives(xs) => xs.iter().map(Self::label).collect::<Vec<_>>().join(" | "),
            Self::Unknown(x) => x.clone(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecipeSlotValue {
    pub grid_pos: Option<(usize, usize)>,
    pub value: Ingredient,
    pub count: u64,
}
#[derive(Debug)]
pub struct RecipeOutput {
    pub value: Ingredient,
    pub count: u64,
    pub chance: f64,
}
#[derive(Debug)]
pub struct RecipeParam {
    pub key: String,
    pub value: Value,
}
#[derive(Debug)]
pub struct UniversalRecipe {
    pub id: String,
    pub recipe_type: String,
    pub inputs: Vec<RecipeSlotValue>,
    pub outputs: Vec<RecipeOutput>,
    pub params: Vec<RecipeParam>,
    pub raw_json: Value,
}
pub const CHANCE_KEYS: [&str; 3] = ["chance", "probability", "secondary_chance"];

pub fn output_chance(value: &Value) -> Option<f64> {
    let chance = CHANCE_KEYS.iter().find_map(|k| value[*k].as_f64());
    let extra = [
        "extra_chance",
        "additional_chance",
        "extraChance",
        "additionalChance",
    ]
    .iter()
    .find_map(|k| value[k].as_f64())
    .filter(|v| (0.0..=1.0).contains(v));
    match (chance, extra) {
        (None | Some(1.0), Some(extra)) => Some(1. + extra),
        _ => chance,
    }
}

pub fn guaranteed_count(count: u64, chance: f64) -> u64 {
    // JEI can already include the guaranteed items in the stack size.
    if chance > 1. && count == 1 {
        chance.floor() as u64
    } else {
        count
    }
}

pub struct OutputDisplay {
    pub count: u64,
    pub badge: Option<String>,
    pub summary: String,
}
impl OutputDisplay {
    pub fn new(count: u64, chance: f64) -> Self {
        let chance = chance.max(0.);
        if chance > 1. {
            let count = guaranteed_count(count, chance);
            let percent = (chance.fract() * 10000.).round() / 100.;
            let badge = (percent > 0.).then(|| format!("+{percent}%"));
            let summary = match &badge {
                Some(extra) => format!("× {count} ({extra})"),
                None => format!("× {count}"),
            };
            Self {
                count,
                badge,
                summary,
            }
        } else {
            let percent = (chance * 10000.).round() / 100.;
            Self {
                count,
                badge: Some(format!("{percent}%")),
                summary: format!("× {count} · {percent}%"),
            }
        }
    }
}

pub fn normalize(s: &str) -> String {
    match s {
        "forge:ore_shaped" => "minecraft:crafting_shaped".into(),
        "forge:ore_shapeless" => "minecraft:crafting_shapeless".into(),
        s if !s.contains(':') => format!("minecraft:{s}"),
        _ => s.into(),
    }
}
fn ingredient(v: &Value, fluid: bool) -> Ingredient {
    if !fluid && let Some(key) = crate::recipes::ingredient_wrapper(v) {
        return ingredient(&v[key], false);
    }
    if let Some(a) = v.as_array() {
        let mut xs: Vec<_> = a.iter().map(|x| ingredient(x, fluid)).collect();
        xs.sort();
        xs.dedup();
        return Ingredient::Alternatives(xs);
    }
    if v["type"] == "neoforge:components" && v["items"].is_string() {
        return ingredient(&v["items"], false);
    }
    if let Some(s) = v["ore"].as_str() {
        return Ingredient::OreDict(s.into());
    }
    if let Some(entries) = v["entries"].as_array() {
        if let [only] = entries.as_slice() {
            return ingredient(only, fluid);
        }
        return ingredient(&v["entries"], fluid);
    }
    if let Some(s) = v["tag"].as_str()
        && !fluid
        && !v["type"].as_str().is_some_and(|s| s.contains("fluid"))
    {
        return Ingredient::Tag(normalize(s));
    }
    for k in [
        "ingredient",
        "stack",
        "itemStack",
        "fluidStack",
        "content",
        "result",
        "item",
        "fluid",
        "value",
        "baseIngredient",
        "block",
    ] {
        if v[k].is_object() || v[k].is_array() {
            return ingredient(&v[k], fluid || k == "fluid");
        }
    }
    let Some(s) = v.as_str().or_else(|| {
        ["fluid", "item", "id", "items", "fluidTag", "tag"]
            .iter()
            .find_map(|k| v[*k].as_str())
    }) else {
        return Ingredient::Unknown(v.to_string());
    };
    if let Some(tag) = s.strip_prefix('#') {
        Ingredient::Tag(normalize(tag))
    } else if fluid
        || v.get("fluid").is_some()
        || v.get("fluidTag").is_some()
        || v["type"].as_str().is_some_and(|s| s.contains("fluid"))
    {
        Ingredient::Fluid(normalize(s))
    } else {
        Ingredient::Item(
            normalize(s),
            if v["meta_wildcard"] == true {
                Some(32767)
            } else {
                v["legacy_meta"]
                    .as_u64()
                    .or_else(|| v["data"].as_u64())
                    .and_then(|x| x.try_into().ok())
            },
        )
    }
}
fn amount(v: &Value) -> Option<u64> {
    ["count", "amount", "quantity"]
        .iter()
        .find_map(|k| v[*k].as_u64())
}
impl UniversalRecipe {
    pub fn parse(id: String, raw_json: Value) -> Self {
        let v = &raw_json;
        let recipe_type = normalize(v["type"].as_str().unwrap_or("unknown"));
        let mut inputs = vec![];
        let mut outputs = vec![];
        let mut params = vec![];
        if let Some(rows) = v["pattern"].as_array() {
            for (y, row) in rows.iter().take(16).enumerate() {
                for (x, c) in row.as_str().unwrap_or("").chars().take(16).enumerate() {
                    if c != ' ' {
                        let spec = &v["key"][c.to_string()];
                        inputs.push(RecipeSlotValue {
                            grid_pos: Some((x, y)),
                            value: ingredient(spec, false),
                            count: amount(spec).unwrap_or(1),
                        })
                    }
                }
            }
        }
        let smith = recipe_type.starts_with("minecraft:smithing");
        for (key, val) in v.as_object().into_iter().flatten() {
            let k = key.to_ascii_lowercase().replace('_', "");
            // Numeric primary/secondary values are slot indices, not stacks.
            let output = !(val.is_number() && matches!(k.as_str(), "primary" | "secondary"))
                && matches!(
                    k.as_str(),
                    "result"
                        | "results"
                        | "output"
                        | "outputs"
                        | "fluidresult"
                        | "fluidoutput"
                        | "fluidoutputs"
                        | "itemoutputs"
                        | "itemoutput"
                        | "byproducts"
                        | "secondary"
                        | "primary"
                        | "output1"
                        | "output2"
                        | "secondaryoutput"
                        | "mainoutput"
                        | "chancedoutputs"
                );
            let catalyst = matches!(k.as_str(), "catalyst" | "tool" | "mold" | "die" | "circuit");
            let energy = k == "energy" && val.is_number();
            if energy {
                params.push(RecipeParam {
                    key: key.clone(),
                    value: val.clone(),
                })
            }
            if !output
                && !catalyst
                && !energy
                && !matches!(
                    k.as_str(),
                    "ingredient"
                        | "ingredients"
                        | "input"
                        | "inputs"
                        | "input1"
                        | "input2"
                        | "fluid"
                        | "fluids"
                        | "fluidinput"
                        | "fluidinputs"
                        | "iteminput"
                        | "iteminputs"
                        | "template"
                        | "base"
                        | "addition"
                        | "reagent"
                        | "material"
                        | "main"
                        | "inputitem"
                        | "inputfluid"
                        | "inputitems"
                        | "inputfluids"
                )
            {
                if !matches!(
                    k.as_str(),
                    "type" | "category" | "group" | "count" | "chance" | "pattern" | "key"
                ) && (val.is_number() || val.is_string() || val.is_boolean())
                {
                    params.push(RecipeParam {
                        key: key.clone(),
                        value: val.clone(),
                    })
                }
                continue;
            }
            let many = output
                || k.ends_with('s')
                || (k == "input" && !recipe_type.starts_with("minecraft:"));
            let width = v["width"].as_u64().filter(|w| {
                k == "ingredients"
                    && match recipe_type.as_str() {
                        "minecraft:crafting_shaped" => (1..=3).contains(w),
                        "create:mechanical_crafting" => (1..=9).contains(w),
                        _ => false,
                    }
            });
            for (index, part) in val
                .as_array()
                .filter(|_| many)
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(val))
                .iter()
                .enumerate()
            {
                if width.is_some() && part.is_null() {
                    continue;
                }
                if output
                    && let Some(drops) = part["drops"].as_array()
                    && part.as_object().is_some_and(|obj| obj.len() == 1)
                {
                    for drop in drops {
                        outputs.push(RecipeOutput {
                            value: ingredient(drop, false),
                            count: amount(drop).unwrap_or(1),
                            chance: output_chance(drop).unwrap_or(1.),
                        });
                    }
                    continue;
                }
                let mut value = ingredient(part, k.contains("fluid"));
                if output {
                    outputs.push(RecipeOutput {
                        value,
                        count: amount(part).or_else(|| v["count"].as_u64()).unwrap_or(1),
                        chance: output_chance(part)
                            .or_else(|| output_chance(v))
                            .unwrap_or(1.),
                    });
                    continue;
                }
                if catalyst {
                    value = Ingredient::Catalyst(Box::new(value))
                }
                if energy {
                    value = Ingredient::Energy
                }
                let grid_pos = if let Some(w) = width {
                    Some((index % w as usize, index / w as usize))
                } else if smith {
                    match k.as_str() {
                        "template" => Some((0, 0)),
                        "base" => Some((1, 0)),
                        "addition" => Some((2, 0)),
                        _ => None,
                    }
                } else {
                    None
                };
                inputs.push(RecipeSlotValue {
                    value,
                    grid_pos,
                    count: amount(part).or_else(|| part.as_u64()).unwrap_or(1),
                })
            }
        }
        if smith {
            inputs.sort_by_key(|s| s.grid_pos)
        }
        Self {
            id,
            recipe_type,
            inputs,
            outputs,
            params,
            raw_json,
        }
    }
    // Exact candidates. Tag membership and wildcard intersections require registry expansion.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn input_signature(&self) -> (String, Vec<RecipeSlotValue>) {
        let mut slots = self.inputs.clone();
        let x0 = slots
            .iter()
            .filter_map(|s| s.grid_pos.map(|p| p.0))
            .min()
            .unwrap_or(0);
        let y0 = slots
            .iter()
            .filter_map(|s| s.grid_pos.map(|p| p.1))
            .min()
            .unwrap_or(0);
        for s in &mut slots {
            if let Some((x, y)) = s.grid_pos {
                s.grid_pos = Some((x - x0, y - y0))
            }
        }
        slots.sort();
        if self.recipe_type == "minecraft:crafting_shaped" {
            let width = slots
                .iter()
                .filter_map(|s| s.grid_pos.map(|p| p.0))
                .max()
                .unwrap_or(0);
            let mut mirror = slots.clone();
            for s in &mut mirror {
                if let Some((x, y)) = s.grid_pos {
                    s.grid_pos = Some((width - x, y))
                }
            }
            mirror.sort();
            slots = slots.min(mirror)
        }
        (self.recipe_type.clone(), slots)
    }
}

impl UniversalRecipe {
    pub fn simple(&self) -> bool {
        fn plain(v: &Value) -> bool {
            match v {
                Value::Array(a) => a.iter().all(plain),
                Value::Object(o) => o.iter().all(|(k, v)| {
                    !matches!(
                        k.as_str(),
                        "components" | "data" | "nbt" | "conditions" | "chance" | "ore"
                    ) && !k.contains(':')
                        && plain(v)
                }),
                _ => true,
            }
        }
        self.raw_json.as_object().is_some_and(|o| {
            o.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "type"
                        | "result"
                        | "pattern"
                        | "key"
                        | "ingredients"
                        | "ingredient"
                        | "template"
                        | "base"
                        | "addition"
                        | "experience"
                        | "cookingtime"
                        | "count"
                        | "category"
                        | "group"
                        | "show_notification"
                )
            })
        }) && plain(&self.raw_json)
            && self.inputs.iter().all(|s| {
                matches!(s.value, Ingredient::Item(_, None) | Ingredient::Tag(_)) && s.count == 1
            })
            && self.outputs.len() == 1
            && (1..=64).contains(&self.outputs[0].count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn parse(v: Value) -> UniversalRecipe {
        UniversalRecipe::parse("test:r".into(), v)
    }
    #[test]
    fn signature_ignores_shape_offsets_mirror_and_alternative_order() {
        let a = parse(
            json!({"type":"forge:ore_shaped","pattern":[" AB"],"key":{"A":{"item":"a","data":32767},"B":{"type":"forge:ore_dict","ore":"ingotIron"}}}),
        );
        let b = parse(
            json!({"type":"crafting_shaped","pattern":["BA"],"key":{"A":{"item":"minecraft:a","data":32767},"B":{"ore":"ingotIron"}}}),
        );
        assert_eq!(a.input_signature(), b.input_signature());
        assert_eq!(a.inputs[0].value.label(), "minecraft:a:*");
        let s = |inputs: Value| {
            parse(json!({"type":"crafting_shapeless","ingredients":inputs})).input_signature()
        };
        assert_eq!(s(json!([["a", "#b"], "c"])), s(json!(["c", ["#b", "a"]])));
        assert_ne!(s(json!(["a", "a"])), s(json!(["a"])));
    }
    #[test]
    fn fluid_catalyst_and_fallback() {
        let raw = json!({"type":"test:unknown","fluid_input":{"fluid":"test:water","amount":500},"catalyst":"test:w","energy":150,"loops":3,"heat_requirement":"heated","outputs":[{"id":"test:p","count":2,"chance":0.3,"components":{"test:key":3}},{"fluid":"test:oil","amount":20}]});
        let r = parse(raw.clone());
        assert_eq!(r.raw_json, raw);
        assert_eq!(r.outputs[0].chance, 0.3);
        assert_eq!(r.outputs[1].count, 20);
        assert_eq!(r.inputs.len(), 3);
        assert_eq!(r.params.len(), 3);
        let l = crate::station_layouts::StationLayout::resolve(&r);
        assert_eq!(l.slots.len(), 5);
        assert!(
            l.decorations
                .iter()
                .any(|d| matches!(d.0, crate::station_layouts::Decoration::Tank))
        );
    }
}
