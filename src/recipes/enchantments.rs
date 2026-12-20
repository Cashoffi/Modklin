use crate::{
    locale::Text,
    recipe_dump::{Dump, Slot},
    registry::Registry,
};
use eframe::egui::{ComboBox, DragValue, TextEdit, Ui};
use serde_json::{Value, json};

const BOOK: &str = "minecraft:stored_enchantments";
const EQUIPMENT: &str = "minecraft:enchantments";

fn stack_id(stack: &Value) -> Option<&str> {
    if stack["type"] == "neoforge:components" {
        stack["items"].as_str()
    } else {
        stack["id"].as_str().or_else(|| stack["item"].as_str())
    }
}

fn crafting_inputs(raw: &Value) -> Vec<String> {
    let paths: Vec<_> = match crate::recipe_patch::craft_mode(raw) {
        Some(crate::recipes::Kind::Shaped) => raw["key"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, _)| format!("/key/{}", k.replace('~', "~0").replace('/', "~1")))
            .collect(),
        Some(crate::recipes::Kind::Shapeless) => {
            (0..raw["ingredients"].as_array().map_or(0, Vec::len))
                .map(|i| format!("/ingredients/{i}"))
                .collect()
        }
        _ => vec![],
    };
    paths
        .into_iter()
        .filter(|path| {
            raw.pointer(path).is_some_and(|s| {
                (s["type"] == "neoforge:components"
                    && s["items"].is_string()
                    && s["components"].is_object()
                    || s.as_object()
                        .is_some_and(|o| o.len() == 1 && s["item"].is_string()))
                    && stack_id(s).is_some_and(|id| !id.starts_with('#'))
            })
        })
        .collect()
}

fn set_input(stack: &mut Value, id: &str, level: Option<u64>) {
    if let Some(item) = stack["item"].as_str() {
        *stack = json!({"type":"neoforge:components","items":item,"components":{}});
    }
    set(stack, id, level);
    let key = component(stack);
    if level.is_none()
        && (stack["components"][key] == json!({"levels":{}})
            || stack["components"][key] == json!({}))
    {
        stack["components"].as_object_mut().unwrap().remove(key);
        if stack["components"] == json!({}) && stack.as_object().is_some_and(|o| o.len() == 3) {
            *stack = json!({"item":stack["items"]});
        }
    }
}

fn component(stack: &Value) -> &'static str {
    if stack_id(stack) == Some("minecraft:enchanted_book") {
        BOOK
    } else {
        EQUIPMENT
    }
}

pub fn levels(components: &Value) -> Vec<(String, u64)> {
    [BOOK, EQUIPMENT]
        .into_iter()
        .flat_map(|key| {
            let data = &components[key];
            data.get("levels")
                .unwrap_or(data)
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(id, n)| Some((id.clone(), n.as_u64()?)))
        })
        .collect()
}

fn set(stack: &mut Value, id: &str, level: Option<u64>) {
    let key = component(stack);
    let data = &mut stack["components"][key];
    if data.is_null() {
        *data = json!({"levels":{}});
    }
    let map = if data.get("levels").is_some() {
        &mut data["levels"]
    } else {
        data
    };
    if let Some(map) = map.as_object_mut() {
        if let Some(n) = level {
            map.insert(id.into(), json!(n));
        } else {
            map.remove(id);
        }
    }
}

// Existing component maps are evidence for the stack format. For a new map
// only use known ItemStack result codecs, never a vanilla Ingredient.
pub fn paths(raw: &Value) -> Vec<String> {
    let Some(template) = crate::recipes::parse_machine_template(raw) else {
        return vec![];
    };
    template
        .ingredients
        .iter()
        .chain(&template.results)
        .filter_map(|f| {
            let stack = raw.pointer(&f.parent_pointer)?;
            if f.id_key != "id" || !stack["id"].is_string() || f.id.starts_with('#') {
                return None;
            }
            let known = f.parent_pointer == "/result"
                && matches!(
                    raw["type"].as_str(),
                    Some(
                        "minecraft:crafting_shaped"
                            | "minecraft:crafting_shapeless"
                            | "minecraft:stonecutting"
                            | "minecraft:smithing_transform"
                            | "minecraft:smelting"
                            | "minecraft:blasting"
                            | "minecraft:smoking"
                            | "minecraft:campfire_cooking"
                            | "create:mechanical_crafting"
                    )
                );
            if !(stack["components"].is_object() || (known && stack.get("components").is_none())) {
                return None;
            }
            let key = component(stack);
            let data = &stack["components"][key];
            if stack["components"].get(format!("!{key}")).is_some()
                || (!data.is_null() && !data.get("levels").unwrap_or(data).is_object())
            {
                return None;
            }
            Some(f.parent_pointer.clone())
        })
        .collect()
}

pub fn carry(base: &mut Value, current: &Value) {
    if base["type"] != current["type"] {
        return;
    }
    if base["enchantment"].is_string() && current["enchantment"].is_string() {
        base["enchantment"] = current["enchantment"].clone();
    }
    for path in crafting_inputs(base) {
        if let Some(src) = current.pointer(&path)
            && let Some(dst) = base.pointer_mut(&path)
            && stack_id(src) == stack_id(dst)
            && (src["type"] == "neoforge:components" || dst["type"] == "neoforge:components")
            && (src["type"] == "neoforge:components" || src["item"].is_string())
        {
            *dst = src.clone();
        }
    }
    for path in paths(base) {
        if let Some(src) = current.pointer(&path)
            && let Some(dst) = base.pointer_mut(&path)
        {
            for key in [BOOK, EQUIPMENT] {
                if let Some(value) = src["components"].get(key) {
                    dst["components"][key] = value.clone();
                }
            }
        }
    }
}

fn name(id: &str, d: &Dump, reg: Option<&Registry>, ru: bool) -> String {
    let key = id.replace([':', '/'], ".");
    reg.and_then(|r| r.enchantment_names.get(&key))
        .and_then(|n| n.display(ru))
        .or_else(|| d.enchantments.get(id)?.get("name")?.as_str())
        .unwrap_or(id)
        .to_owned()
}

fn numeral(level: u64) -> String {
    [
        "", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X",
    ]
    .get(level as usize)
    .map_or_else(|| level.to_string(), |s| s.to_string())
}

pub fn ars(raw: &Value, output: bool) -> Option<(String, u64)> {
    if raw["type"] != "ars_nouveau:enchantment" {
        return None;
    }
    Some((
        raw["enchantment"].as_str()?.into(),
        raw["level"].as_u64()?.checked_sub(u64::from(!output))?,
    ))
}

// A stack ID identifies the container. Amounts belong to its components.
// Keep the original integers: not every energy component is measured in FE.
fn storage_lines(t: &Text, components: &Value) -> Vec<String> {
    let mut lines = vec![];
    for (key, value) in components.as_object().into_iter().flatten().take(64) {
        let path = key.rsplit(':').next().unwrap_or(key);
        if path == "container_tier"
            && let Some(n) = value.as_u64()
        {
            lines.push(format!("{} · {n}", t.recipe_parameters[0]));
        }
        for n in value["energy_containers"]
            .as_array()
            .into_iter()
            .flatten()
            .take(8)
            .filter_map(Value::as_u64)
        {
            lines.push(format!("{} · {n}", t.energy_editor[0]));
        }
        for (field, kind) in [("fluid_tanks", 1), ("chemical_tanks", 2)] {
            let single = std::slice::from_ref(value);
            let tanks = if let Some(a) = value[field].as_array() {
                a.as_slice()
            } else if kind == 1 && (path.contains("fluid") || path.ends_with("tank")) {
                single
            } else {
                continue;
            };
            for tank in tanks.iter().take(8) {
                if let (Some(id), Some(n)) = (tank["id"].as_str(), tank["amount"].as_u64())
                    && id.len() <= 160
                {
                    lines.push(format!("{} · {id} · {n} mB", t.resource_tabs[kind]));
                }
            }
        }
        if lines.len() >= 8 {
            break;
        }
    }
    lines.truncate(8);
    lines
}

fn details(ui: &mut Ui, t: &Text, c: &Value) {
    for line in storage_lines(t, c) {
        ui.label(line);
    }
    let text = |line: &Value| -> Option<String> {
        if let Some(s) = line.as_str() {
            if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                return parsed
                    .as_str()
                    .or_else(|| parsed["text"].as_str())
                    .map(str::to_owned);
            }
            return Some(s.to_owned());
        }
        line["text"].as_str().map(str::to_owned)
    };
    if let Some(name) = text(&c["minecraft:custom_name"]) {
        ui.strong(name);
    }
    if let Some(potion) = c["minecraft:potion_contents"]
        .as_str()
        .or_else(|| c["minecraft:potion_contents"]["potion"].as_str())
    {
        ui.label(format!("{} · {}", t.enchantments[4], potion));
    }
    if let Some(damage) = c["minecraft:damage"].as_u64() {
        ui.label(format!("{} · {}", t.enchantments[5], damage));
    }
    for line in c["minecraft:lore"]
        .as_array()
        .into_iter()
        .flatten()
        .take(6)
        .filter_map(text)
    {
        ui.weak(line);
    }
}

pub fn tooltip(
    ui: &mut Ui,
    t: &Text,
    d: &Dump,
    reg: Option<&Registry>,
    slot: &Slot,
    icon: &str,
    raw: Option<&Value>,
    example: bool,
    index: usize,
) {
    let mut list = Vec::new();
    if example && let Some((id, n)) = raw.and_then(|v| ars(v, slot.output())) {
        if n > 0 {
            list.push((id, n));
        }
    } else {
        let stack = raw.and_then(|v| {
            if !slot.output() && crate::recipe_patch::craft_mode(v).is_some() {
                let paths = crafting_inputs(v);
                let mut candidates = paths
                    .iter()
                    .filter_map(|path| v.pointer(path))
                    .filter(|s| stack_id(s) == Some(icon));
                if let Some(first) = candidates.next()
                    && candidates.next().is_none()
                {
                    return first.get("components");
                }
            }
            let template = crate::recipes::parse_machine_template(v)?;
            let fields = if slot.output() {
                template.results
            } else {
                template.ingredients
            };
            let mut candidates = fields.iter().filter(|f| f.id == icon);
            let first = candidates.next()?;
            let field = if candidates.next().is_none() {
                first
            } else {
                fields.get(index).filter(|f| f.id == icon)?
            };
            v.pointer(&field.parent_pointer)?.get("components")
        });
        if let Some(c) = stack {
            details(ui, t, c);
            list = levels(c);
        } else if let Some(vars) = slot.extra.get("variants").and_then(Value::as_array) {
            let candidates: Vec<_> = vars.iter().filter(|v| v["id"] == icon).collect();
            if !candidates.is_empty() {
                let tick = ui.input(|i| i.time as usize);
                let i = (tick / slot.entries.len().max(1)) % candidates.len();
                let v = candidates[i];
                details(ui, t, &v["components"]);
                list = levels(&v["components"]);
                if candidates.len() > 1 {
                    ui.weak(format!(
                        "{} {}/{}",
                        t.enchantments[6],
                        i + 1,
                        candidates.len()
                    ));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(1));
                }
            }
        }
    }
    for (id, n) in list {
        ui.label(format!("{} {}", name(&id, d, reg, t.russian), numeral(n)));
    }
}

fn picker(
    ui: &mut Ui,
    t: &Text,
    d: &Dump,
    reg: Option<&Registry>,
    current: Option<&str>,
    existing: &[(String, u64)],
) -> Option<String> {
    let labels = t.enchantments;
    let key = ui.id().with("enchantment-search");
    let mut query = ui
        .data_mut(|m| m.get_temp::<String>(key))
        .unwrap_or_default();
    let mut selected = None;
    ComboBox::from_id_salt("enchantment")
        .width(210.)
        .selected_text(
            current
                .map(|id| name(id, d, reg, t.russian))
                .unwrap_or_else(|| labels[0].into()),
        )
        .show_ui(ui, |ui| {
            ui.add(
                TextEdit::singleline(&mut query)
                    .hint_text(labels[1])
                    .desired_width(200.),
            );
            let q = query.trim().to_lowercase();
            for id in d.enchantments.keys() {
                if existing.iter().any(|(k, _)| k == id) {
                    continue;
                }
                let label = name(id, d, reg, t.russian);
                if let Some(ns) = q.strip_prefix('@') {
                    if !id.split(':').next().unwrap_or("").contains(ns) {
                        continue;
                    }
                } else if !id.contains(&q) && !label.to_lowercase().contains(&q) {
                    continue;
                }
                if ui
                    .selectable_label(current == Some(id), label)
                    .on_hover_text(id)
                    .clicked()
                {
                    selected = Some(id.clone());
                    query.clear();
                }
            }
        });
    ui.data_mut(|m| m.insert_temp(key, query));
    selected
}

pub fn editor(
    ui: &mut Ui,
    t: &Text,
    d: &Dump,
    reg: Option<&Registry>,
    raw: &Value,
    neo_inputs: bool,
    edited: &mut Option<Value>,
) {
    if let Some(id) = raw["enchantment"].as_str()
        && raw["level"].is_number()
    {
        ui.horizontal_wrapped(|ui| {
            ui.strong(t.enchantments[0]);
            if let Some(next) = picker(ui, t, d, reg, Some(id), &[]) {
                let v = edited.get_or_insert_with(|| raw.clone());
                if let Some(max) = d.enchantments[&next]["max_level"].as_u64()
                    && v["level"].as_u64().is_some_and(|n| n > max)
                {
                    v["level"] = json!(max);
                }
                v["enchantment"] = json!(next);
            }
        });
    }
    let mut render = |ui: &mut Ui, path: String, input: bool| {
        let Some(stack) = raw.pointer(&path) else {
            return;
        };
        let key = component(stack);
        let existing = levels(&json!({(key):stack["components"][key]}));
        let mut change = None;
        ui.push_id(&path, |ui| {
            ui.horizontal_wrapped(|ui| {
                let item = stack_id(stack).unwrap_or_default();
                let label = reg
                    .and_then(|r| {
                        r.entries
                            .iter()
                            .find(|e| e.id == item && e.kind == crate::registry::Kind::Item)
                    })
                    .map(|e| e.display_name(t.russian))
                    .unwrap_or(item);
                ui.label(label).on_hover_text(&path);
                if let Some(id) = picker(ui, t, d, reg, None, &existing) {
                    change = Some((id, Some(1)));
                }
            });
            for (id, n) in &existing {
                ui.horizontal_wrapped(|ui| {
                    ui.label(name(id, d, reg, t.russian)).on_hover_text(id);
                    let mut level = *n;
                    let max = d
                        .enchantments
                        .get(id)
                        .and_then(|v| v["max_level"].as_u64())
                        .unwrap_or(255)
                        .max(*n)
                        .max(1);
                    if ui
                        .add(DragValue::new(&mut level).range(1..=max))
                        .on_hover_text(t.enchantments[3])
                        .changed()
                    {
                        change = Some((id.clone(), Some(level)));
                    }
                    if ui.small_button(t.enchantments[2]).clicked() {
                        change = Some((id.clone(), None));
                    }
                });
            }
        });
        if let Some((id, n)) = change
            && let Some(stack) = edited.get_or_insert_with(|| raw.clone()).pointer_mut(&path)
        {
            if input {
                set_input(stack, &id, n);
            } else {
                set(stack, &id, n);
            }
        }
    };
    for path in paths(raw) {
        render(ui, path, false);
    }
    if neo_inputs {
        let inputs = crafting_inputs(raw);
        if !inputs.is_empty() {
            ui.collapsing(
                format!("{} · {}", t.recipe_ingredient, t.enchantments[0]),
                |ui| {
                    for path in inputs {
                        render(ui, path, true);
                    }
                },
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        locale::Language,
        mc_version_profile::VersionProfile,
        recipe_export::RecipeExportBackend,
        recipes::{Draft, Kind, RecipePayload},
    };
    #[test]
    fn stack_roundtrip() {
        let base = json!({"type":"demo:machine","ingredients":[{"item":"demo:a"}],"results":[{"id":"minecraft:enchanted_book","count":1,"chance":0.25,"components":{"demo:unknown":[1,2],"minecraft:stored_enchantments":{"levels":{"demo:ward":3},"show_in_tooltip":false}}}]});
        assert_eq!(paths(&base), ["/results/0"]);
        let mut changed = base.clone();
        let book = &mut changed["results"][0];
        set(book, "demo:ward", Some(4));
        set(book, "minecraft:protection", Some(2));
        set(book, "demo:other", Some(1));
        set(book, "demo:other", None);
        let raw =
            crate::recipe_patch::with_draft_parameters(&base, &changed.to_string()).into_owned();
        assert_eq!(raw, changed);
        let mut slots:Vec<Slot>=serde_json::from_value(json!([
{"role":"input","kind":"item","entries":["demo:a"],"x":0,"y":0,"width":18,"height":18},
{"role":"output","kind":"item","entries":["minecraft:enchanted_book"],"x":20,"y":0,"width":18,"height":18,"chance":0.25}
])).unwrap();
        let before = slots.clone();
        slots[0].entries = vec!["demo:b".into()];
        slots[1].count = 2;
        slots[1].chance = 1.1;
        let custom =
            crate::recipe_patch::patch_original(&raw, &before, &slots, None, &Default::default())
                .unwrap();
        let draft = Draft {
            kind: Kind::Custom,
            id: "demo:exact/path".into(),
            replaces: true,
            custom,
            ..Default::default()
        };
        let payload = serde_json::to_string(&RecipePayload::from_draft(&draft, None)).unwrap();
        let loaded = serde_json::from_str::<RecipePayload>(&payload)
            .unwrap()
            .to_draft();
        let v: Value = serde_json::from_str(&loaded.custom).unwrap();
        assert_eq!(
            v["results"][0]["components"],
            changed["results"][0]["components"]
        );
        assert_eq!(v["results"][0]["chance"], 1.1);
        assert_eq!(v["results"][0]["count"], 2);
        assert_eq!(v["ingredients"][0]["item"], "demo:b");
        let profile = VersionProfile::detect(Some("1.21.1"), Some("neoforge"));
        for backend in [
            RecipeExportBackend::KubeJsV7,
            RecipeExportBackend::CraftTweaker,
        ] {
            let script = backend
                .preview(&loaded, profile, "demo:exact/path")
                .unwrap();
            for word in [
                "demo:exact/path",
                "demo:ward",
                "minecraft:protection",
                "demo:unknown",
                "stored_enchantments",
            ] {
                assert!(script.contains(word), "{script}");
            }
        }
    }
    #[test]
    fn different_stacks_keep_unknown_data_when_replacing_result() {
        let raw = json!({"type":"minecraft:crafting_shapeless","ingredients":[{"item":"demo:a"}],"result":{"id":"demo:sword","components":{"demo:unknown":42,"minecraft:enchantments":{"levels":{"demo:ward":3}}}}});
        let before:Vec<Slot>=serde_json::from_value(json!([{"role":"output","kind":"item","entries":["demo:sword"],"x":20,"y":0,"width":18,"height":18}])).unwrap();
        let mut after = before.clone();
        after[0].entries = vec!["demo:axe".into()];
        let json =
            crate::recipe_patch::patch_original(&raw, &before, &after, None, &Default::default())
                .unwrap();
        let result = serde_json::from_str::<Value>(&json).unwrap();
        assert_eq!(result["result"]["id"], "demo:axe");
        assert_eq!(result["result"]["components"], raw["result"]["components"]);
    }
    #[test]
    fn neo_ingredient_round_trip() {
        let mut raw = json!({"type":"minecraft:crafting_shaped","pattern":["A"],"key":{"A":{"item":"minecraft:enchanted_book"}},"result":{"id":"demo:x"}});
        let base = raw.clone();
        assert_eq!(crafting_inputs(&raw), ["/key/A"]);
        set_input(&mut raw["key"]["A"], "demo:ward", Some(3));
        assert_eq!(
            raw["key"]["A"]["components"][BOOK]["levels"]["demo:ward"],
            3
        );
        assert_eq!(
            *crate::recipe_patch::with_draft_parameters(&base, &raw.to_string()),
            raw
        );
        set_input(&mut raw["key"]["A"], "demo:ward", None);
        assert_eq!(base, raw);
    }
    #[test]
    fn equipment_and_serializer_limits() {
        let mut raw = json!({"type":"minecraft:crafting_shapeless","ingredients":[{"item":"demo:iron"}],"result":{"id":"demo:sword"}});
        assert_eq!(paths(&raw), ["/result"]);
        raw["type"] = json!("demo:unknown");
        assert!(paths(&raw).is_empty());
        set(&mut raw["result"], "demo:ward", Some(3));
        assert_eq!(
            raw["result"]["components"][EQUIPMENT]["levels"]["demo:ward"],
            3
        );
        assert!(raw["result"]["components"][BOOK].is_null());
    }
    #[test]
    fn legacy_ars_and_variants_ru_en() {
        let raw = json!({"type":"ars_nouveau:enchantment","enchantment":"minecraft:blast_protection","level":4,"sourceCost":8000,"pedestalItems":[{"item":"demo:a"}]});
        let variants = json!([{"id":"minecraft:enchanted_book","components":{(BOOK):{"levels":{"demo:ward":3}}}},{"id":"minecraft:enchanted_book","components":{(BOOK):{"levels":{"demo:ward":4}}}}]);
        let rows = json!([{"id":"ars_nouveau:blast_protection_4","recipe_type":raw["type"],"source":"recipe_manager","raw_json":raw,"slots":[
{"role":"input","kind":"item","entries":["minecraft:enchanted_book"]},
{"role":"input","kind":"item","entries":["demo:a"]},
{"role":"output","kind":"item","entries":["minecraft:enchanted_book"]}],"outputs":[{"id":"minecraft:enchanted_book","variants":variants}]}]);
        let d = crate::bridge_v1::Snapshot {
            manifest: json!({"mods":[]}),
            sections: [
                ("recipes", rows),
                ("categories", json!([])),
                (
                    "registries",
                    json!([{"kind":"enchantment","id":"demo:ward","name":"Ward","max_level":5}]),
                ),
            ]
            .into(),
        }
        .dump(std::path::Path::new("."))
        .unwrap();
        let r = &d.categories[0].recipes[0];
        assert_eq!(r.slots[2].extra["variants"], variants);
        assert_eq!(ars(&raw, false).unwrap().1, 3);
        assert_eq!(ars(&raw, true).unwrap().1, 4);
        assert_eq!(numeral(4), "IV");
        assert_eq!(d.enchantments.len(), 2);
        let mut changed = raw.clone();
        changed["enchantment"] = json!("demo:ward");
        changed["level"] = json!(1);
        assert_eq!(ars(&changed, false).unwrap().1, 0);
        assert_eq!(
            *crate::recipe_patch::with_draft_parameters(&raw, &changed.to_string()),
            changed
        );
        for language in [Language::Russian, Language::English] {
            let mut edit = None;
            let t = language.text();
            let _ = eframe::egui::Context::default().run(Default::default(), |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    editor(ui, t, &d, None, &raw, true, &mut edit);
                    tooltip(
                        ui,
                        t,
                        &d,
                        None,
                        &r.slots[0],
                        "minecraft:enchanted_book",
                        Some(&raw),
                        true,
                        0,
                    );
                    tooltip(
                        ui,
                        t,
                        &d,
                        None,
                        &r.slots[2],
                        "minecraft:enchanted_book",
                        None,
                        false,
                        0,
                    );
                });
            });
            assert!(edit.is_none());
        }
    }
}

#[test]
fn storage_components_ru_en() {
    let c = json!({"demo:energy":{"energy_containers":[0,9223372036854775807u64]},"demo:gas":{"chemical_tanks":[{"id":"demo:air","amount":64000}]},"demo:fluid_content":{"id":"demo:liquid","amount":1500},"demo:container_tier":2});
    for lang in [
        crate::locale::Language::Russian,
        crate::locale::Language::English,
    ] {
        let lines = storage_lines(lang.text(), &c).join(" ");
        for text in [
            "9223372036854775807",
            "demo:air",
            "64000 mB",
            "demo:liquid",
            "1500 mB",
            lang.text().recipe_parameters[0],
        ] {
            assert!(lines.contains(text));
        }
    }
}
