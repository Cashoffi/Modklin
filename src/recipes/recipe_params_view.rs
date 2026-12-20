use crate::locale::Text;
use crate::recipe_dump::Material;
use crate::recipe_params::{self, ParamKind, ParamNode, ParamTree, ReadOnlyReason};
use crate::ui::mc_theme as mc;
use eframe::egui::{Checkbox, CollapsingHeader, RichText, TextEdit, TextStyle, Ui};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn reason_text(t: &Text, reason: ReadOnlyReason) -> &'static str {
    match reason {
        ReadOnlyReason::StructuralId => t.recipe_params[5],
        ReadOnlyReason::AmbiguousResource => t.recipe_params[6],
        ReadOnlyReason::AmbiguousChance => t.recipe_params[7],
        ReadOnlyReason::AmbiguousRange => t.recipe_params[8],
        ReadOnlyReason::DepthOrSizeLimit => t.recipe_params[9],
        ReadOnlyReason::UnsupportedShape => t.recipe_params[10],
    }
}

fn kind_badge<'a>(t: &'a Text, kind: &ParamKind) -> Option<&'a str> {
    match kind {
        ParamKind::ItemId => Some(t.recipe_params[12]),
        ParamKind::TagId => Some(t.recipe_params[13]),
        ParamKind::FluidId => Some(t.recipe_params[14]),
        ParamKind::ChemicalId => Some(t.recipe_params[15]),
        ParamKind::Components => Some(t.recipe_params[16]),
        ParamKind::Conditions => Some(t.recipe_params[17]),
        _ => None,
    }
}

fn value_to_input(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => val.to_string(),
    }
}

pub fn show(
    ui: &mut Ui,
    t: &Text,
    id_salt: &str,
    source: &Value,
    editable: bool,
    inputs: &mut BTreeMap<String, String>,
    invalid: &mut bool,
    modern: bool,
    edited: &mut Option<Value>,
    paint: &mut PaintIcon<'_>,
) {
    let tree: ParamTree = recipe_params::analyze(source);
    let show_all_id = ui.make_persistent_id((id_salt, "params_show_all"));
    let mut show_all = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(show_all_id).unwrap_or(false));

    if !tree
        .nodes
        .iter()
        .any(|n| !recipe_params::is_slot_managed_top_key(&n.key))
    {
        return;
    }
    let settings = crate::recipe_patch::parameters(source, modern);
    let compact = |n: &ParamNode| {
        form_field(n)
            && !settings
                .iter()
                .any(|f| f.parent.is_empty() && f.key == n.key)
    };
    let has_prominent = tree.nodes.iter().any(compact) || tree.ambiguous_count > 0;
    *invalid = false;
    ui.push_id((id_salt, "recursive_params"), |ui| {
        CollapsingHeader::new(RichText::new(t.recipe_params[0]).strong())
            .id_salt((id_salt, "recursive_params_header"))
            .default_open(has_prominent)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut show_all, t.recipe_params[1]).changed() {
                        ui.ctx().data_mut(|d| d.insert_temp(show_all_id, show_all));
                    }
                    if tree.truncated {
                        ui.colored_label(mc::GOLD, t.recipe_params[2]);
                    }
                });
                let active = edited.as_ref().unwrap_or(source);
                let active_snapshot = active.clone();
                for node in &tree.nodes {
                    if !show_all && !compact(node) {
                        continue;
                    }
                    render_node(
                        ui,
                        t,
                        node,
                        &active_snapshot,
                        editable,
                        inputs,
                        invalid,
                        edited,
                        source,
                        show_all,
                        paint,
                        0,
                    );
                }
                if *invalid {
                    ui.colored_label(ui.visuals().error_fg_color, t.recipe_params[3]);
                }
            });
    });
}

fn form_field(n: &ParamNode) -> bool {
    if recipe_params::is_slot_managed_top_key(&n.key) {
        return false;
    }
    match n.kind {
        ParamKind::Array | ParamKind::Conditions | ParamKind::Components | ParamKind::Null => false,
        ParamKind::Object => {
            !n.children.is_empty()
                && n.children.iter().all(|c| {
                    c.children.is_empty()
                        && !matches!(
                            c.kind,
                            ParamKind::Object | ParamKind::Array | ParamKind::Null
                        )
                })
        }
        _ => true,
    }
}

fn field_label(t: &Text, node: &ParamNode, advanced: bool) -> String {
    if advanced {
        return node.key.clone();
    }
    let keys = [
        "duration",
        "energy",
        "count",
        "chance",
        "enchantment",
        "cost_multiplier",
        "only_night",
        "may_chain",
        "required_type",
        "requirements",
        "max_requirements",
        "level",
        "experience",
        "modifier",
        "input_item",
        "output_item",
        "input_fluid",
        "amount",
    ];
    if let Some(i) = keys.iter().position(|k| *k == node.key) {
        return t.param_labels[i].into();
    }
    if node.key.contains(':') {
        return node.key.clone();
    }
    node.key.replace('_', " ")
}

type PaintIcon<'a> = dyn FnMut(&mut Ui, Material, &str) + 'a;

#[allow(clippy::too_many_arguments)]
fn render_node(
    ui: &mut Ui,
    t: &Text,
    node: &ParamNode,
    current: &Value,
    editable: bool,
    inputs: &mut BTreeMap<String, String>,
    invalid: &mut bool,
    edited: &mut Option<Value>,
    original: &Value,
    advanced: bool,
    paint: &mut PaintIcon<'_>,
    depth: usize,
) {
    let can_edit = editable && !node.read_only;
    if !node.children.is_empty() {
        let mut header = field_label(t, node, advanced);
        if let Some(badge) = kind_badge(t, &node.kind) {
            header.push_str(&format!(" ({badge})"));
        }
        let open_default = depth < 2
            && !matches!(node.kind, ParamKind::Conditions | ParamKind::Components)
            && !recipe_params::is_slot_managed_top_key(&node.key);
        ui.push_id(&node.pointer, |ui| {
            CollapsingHeader::new(RichText::new(header).strong())
                .id_salt(&node.pointer)
                .default_open(open_default)
                .show(ui, |ui| {
                    if let Some(reason) = node.read_only_reason {
                        ui.colored_label(mc::GOLD, reason_text(t, reason));
                    }
                    if matches!(node.kind, ParamKind::Range { .. })
                        && recipe_params::is_range_inverted(current, node)
                    {
                        ui.colored_label(mc::GOLD, t.recipe_params[4]);
                    }
                    for child in &node.children {
                        render_node(
                            ui,
                            t,
                            child,
                            current,
                            can_edit,
                            inputs,
                            invalid,
                            edited,
                            original,
                            advanced,
                            paint,
                            depth + 1,
                        );
                    }
                });
        });
        return;
    }

    let Some(val) = current.pointer(&node.pointer) else {
        return;
    };

    ui.push_id(&node.pointer, |ui| {
        ui.horizontal_wrapped(|ui| {
            if let Some(id) = val.as_str() {
                match node.kind {
                    ParamKind::ItemId => paint(ui, Material::Item, id),
                    ParamKind::FluidId => paint(ui, Material::Fluid, id),
                    ParamKind::ChemicalId => paint(ui, Material::Chemical, id),
                    _ => {}
                }
            }
            let label_resp = ui
                .strong(field_label(t, node, advanced))
                .on_hover_text(node.pointer.as_str());
            if let Some(badge) = kind_badge(t, &node.kind) {
                ui.weak(format!("[{badge}]"));
            }
            if node.read_only {
                let reason = node
                    .read_only_reason
                    .map(|r| reason_text(t, r))
                    .unwrap_or(t.recipe_params[11]);
                ui.weak(format!("({})", t.recipe_params[11]))
                    .on_hover_text(reason);
                ui.monospace(value_to_input(val));
                if let Some(unit) = &node.unit {
                    ui.weak(unit.as_str());
                }
                if node.kind == ParamKind::Chance
                    && let Some(disp) = recipe_params::chance_display(current, node)
                {
                    ui.weak(disp.summary);
                }
                let _ = label_resp;
                return;
            }

            if node.kind == ParamKind::Bool {
                let mut flag = val.as_bool().unwrap_or(false);
                if ui
                    .add_enabled(can_edit, Checkbox::without_text(&mut flag))
                    .changed()
                {
                    let target = edited.get_or_insert_with(|| original.clone());
                    let _ = recipe_params::set_leaf_value(target, node, json!(flag));
                }
                return;
            }

            if can_edit {
                let fallback = value_to_input(val);
                let text = inputs
                    .entry(node.pointer.clone())
                    .or_insert_with(|| fallback.clone());
                let width = match node.kind {
                    ParamKind::ItemId
                    | ParamKind::TagId
                    | ParamKind::FluidId
                    | ParamKind::ChemicalId
                    | ParamKind::String => 180.,
                    _ => 96.,
                };
                let resp = ui.add(
                    TextEdit::singleline(text)
                        .desired_width(width)
                        .font(TextStyle::Monospace),
                );
                if text != &fallback {
                    let target = edited.get_or_insert_with(|| original.clone());
                    if recipe_params::parse_and_set_text(target, node, text).is_err() {
                        *invalid = true;
                    }
                } else if !resp.has_focus() {
                    inputs.remove(&node.pointer);
                }
            } else {
                ui.monospace(value_to_input(val));
            }

            if let Some(unit) = &node.unit {
                ui.weak(unit.as_str());
            }
            if node.kind == ParamKind::Chance
                && let Some(disp) = recipe_params::chance_display(current, node)
            {
                ui.weak(disp.summary);
            }
            if node.kind == ParamKind::Duration
                && let Some(ticks) = val.as_u64()
            {
                let secs = (ticks as f64 / 20.0 * 100.0).round() / 100.0;
                ui.weak(format!("= {secs} {}", t.recipe_parameters[22]));
            }
            let _ = label_resp;
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;

    #[test]
    fn compact_form_paints_resources_and_hides_structural_fields() {
        let raw = json!({"type":"sample:machine","fuel":{"item":"sample:coal"},"coolant":{"fluid":"sample:water"},"effects":["sample:beam"],"empty":[],"grid":{"pattern":["A"],"key":{"A":{"item":"sample:ore"}}}});
        let tree = recipe_params::analyze(&raw);
        assert!(
            tree.nodes
                .iter()
                .filter(|n| form_field(n))
                .all(|n| matches!(n.key.as_str(), "fuel" | "coolant"))
        );
        for lang in [Language::Russian, Language::English] {
            let ctx = eframe::egui::Context::default();
            let mut icons = vec![];
            let _ = ctx.run(Default::default(), |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    show(
                        ui,
                        lang.text(),
                        "sample",
                        &raw,
                        false,
                        &mut BTreeMap::new(),
                        &mut false,
                        true,
                        &mut None,
                        &mut |_, kind, id| icons.push((kind, id.to_owned())),
                    );
                });
            });
            assert!(icons.contains(&(Material::Fluid, "sample:water".to_owned())));
            assert!(icons.contains(&(Material::Item, "sample:coal".to_owned())));
        }
    }

    #[test]
    fn renders_apotheosis_potion_charm_in_ru_and_en() {
        let raw = json!({
            "neoforge:conditions": [{ "type": "neoforge:mod_loaded", "modid": "apothic_enchanting" }],
            "type": "apotheosis:potion_charm_infusion",
            "max_requirements": { "arcana": 37.5, "eterna": 100.0, "quanta": 13.5 },
            "requirements": { "arcana": 32.5, "eterna": 100.0, "quanta": 8.5 }
        });
        for lang in [Language::Russian, Language::English] {
            let t = lang.text();
            let ctx = eframe::egui::Context::default();
            let mut inputs = BTreeMap::new();
            let mut invalid = false;
            let mut edited = None;
            let output = ctx.run(Default::default(), |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    show(
                        ui,
                        t,
                        "apotheosis:infusion/potion_charm",
                        &raw,
                        true,
                        &mut inputs,
                        &mut invalid,
                        true,
                        &mut edited,
                        &mut |_, _, _| {},
                    );
                });
            });
            assert!(!invalid);
            assert!(edited.is_none());
            // Verify editing a nested field applies to a copy of raw_json without losing other fields.
            inputs.insert("/requirements/arcana".into(), "45.5".into());
            inputs.insert("/max_requirements/quanta".into(), "21".into());
            let _ = ctx.run(Default::default(), |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    show(
                        ui,
                        t,
                        "apotheosis:infusion/potion_charm",
                        &raw,
                        true,
                        &mut inputs,
                        &mut invalid,
                        true,
                        &mut edited,
                        &mut |_, _, _| {},
                    );
                });
            });
            assert!(!invalid);
            let patched = edited.expect("edited raw_json should be populated");
            assert_eq!(patched["requirements"]["arcana"], 45.5);
            assert_eq!(patched["requirements"]["eterna"], 100.0);
            assert_eq!(patched["requirements"]["quanta"], 8.5);
            assert_eq!(patched["max_requirements"]["quanta"], 21.0);
            assert_eq!(patched["neoforge:conditions"], raw["neoforge:conditions"]);

            let rendered_text: Vec<String> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    eframe::egui::Shape::Text(text_shape) => {
                        Some(text_shape.galley.job.text.clone())
                    }
                    _ => None,
                })
                .collect();
            let joined = rendered_text.join(" | ");
            for expected in [
                t.recipe_params[0],
                t.param_labels[9],
                t.param_labels[10],
                "arcana",
                "eterna",
                "quanta",
                "32.5",
                "37.5",
                "13.5",
                "8.5",
            ] {
                assert!(
                    joined.contains(expected),
                    "missing {expected:?} in rendered output for {lang:?}: {joined}"
                );
            }
        }
    }
}
