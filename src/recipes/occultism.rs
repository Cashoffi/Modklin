use super::*;
use serde_json::Value;

pub(super) const GLYPH: &str = "assets/occultism/textures/block/chalk_glyph/0.png";

pub(super) fn supported(category: &str, slots: &[Slot]) -> bool {
    match category {
        "occultism:ritual" => {
            slots.iter().any(|s| bowl(s)) && slots.iter().any(|s| (s.x, s.y) == (45, 66))
        }
        "occultism:spirit_fire" => slots.len() == 3 && slots[1].x == 74,
        "occultism:crushing"
        | "occultism:crystallize"
        | "occultism:miner"
        | "occultism:spirit_trade" => slots.len() == 2 && slots[0].x == 55 && slots[1].x == 93,
        _ => false,
    }
}

// JEI places decorative bowls underneath two stacks. They are not spare ingredients.
pub(super) fn bowl(s: &Slot) -> bool {
    matches!((s.x, s.y), (45 | 120, 71))
        && s.entries
            .iter()
            .any(|id| id == "occultism:golden_sacrificial_bowl")
}

pub(super) fn positions(slots: &[Slot]) -> Vec<(i32, i32)> {
    slots
        .iter()
        .map(|s| match (s.x, s.y) {
            (x, 71) if bowl(s) => (x, 80),
            // The original top and bottom rows space 16 px icons 15 px apart.
            (15, y) => (9, y),
            (30, y) => (27, y),
            (60, y) => (63, y),
            (75, y) => (81, y),
            (151, y) => (150, y),
            xy => xy,
        })
        .collect()
}

fn label(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    let font = FontId::proportional((rect.height() * 0.72).min(21.));
    let width = ui
        .painter()
        .layout_no_wrap(text.into(), font.clone(), color)
        .size()
        .x;
    let size = font.size * (rect.width() / width.max(1.)).min(1.);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}

fn chalk(name: &str) -> Color32 {
    let rgb = match name {
        "light_blue" => 0x68cfff,
        "blue" => 0x7785ff,
        "cyan" => 0x39caca,
        "green" => 0x60b556,
        "lime" => 0xb8ef4b,
        "gold" => 0xffcb43,
        "orange" => 0xff9339,
        "brown" => 0xb68150,
        "red" => 0xf55555,
        "pink" => 0xff9ec9,
        "magenta" => 0xe563ef,
        "purple" => 0xb489ff,
        "gray" => 0x888888,
        "light_gray" => 0xc5c5c5,
        "black" => 0x100f16,
        _ => 0xffffff,
    };
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn pattern(
    ui: &Ui,
    area: Rect,
    grid: &[Vec<Option<String>>],
    glyph: Option<&Background>,
    textures: &HashMap<String, Option<TextureHandle>>,
    visible: &mut Vec<String>,
) {
    let side = area.width() / grid.len().max(1) as f32;
    for (y, row) in grid.iter().enumerate() {
        for (x, id) in row.iter().enumerate() {
            let Some(id) = id else { continue };
            let rect = Rect::from_min_size(
                area.min + vec2(x as f32, y as f32) * side,
                Vec2::splat(side),
            );
            if let Some(color) = id.strip_prefix("occultism:chalk_glyph_") {
                let tint = chalk(color);
                if let Some(tex) = glyph {
                    ui.painter().image(
                        tex.texture.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        tint,
                    );
                } else {
                    ui.painter().circle_stroke(
                        rect.center(),
                        side * 0.32,
                        Stroke::new(side * 0.12, tint),
                    );
                }
            } else {
                let item = match id.as_str() {
                    "#minecraft:candles" => "minecraft:candle",
                    "#c:lightning_rods" => "minecraft:lightning_rod",
                    "#c:enchanting_tables" => "minecraft:enchanting_table",
                    "#c:glass_panes" => "minecraft:glass_pane",
                    "#c:iron_bars" => "minecraft:iron_bars",
                    v => v,
                };
                if !crate::recipes::valid_id(item) {
                    continue;
                }
                visible.push(item.to_owned());
                if let Some(Some(tex)) = textures.get(item) {
                    ui.painter().image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                } else {
                    ui.painter()
                        .circle_filled(rect.center(), side * 0.28, mc::GOLD);
                }
            }
        }
    }
}

pub(super) fn draw(
    ui: &mut Ui,
    t: &Text,
    c: &recipe_dump::Category,
    raw: &Value,
    origin: Pos2,
    scale: f32,
    bg: Option<&Background>,
    glyph: Option<&Background>,
    registry: Option<&Registry>,
    textures: &HashMap<String, Option<TextureHandle>>,
    visible: &mut Vec<String>,
) {
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(origin + vec2(x, y) * scale, vec2(w, h) * scale)
    };
    let lookup = |key: &str| registry?.ritual_names.get(key)?.display(t.russian);
    let ritual = c.id == "occultism:ritual";
    let panel = rect(
        0.,
        0.,
        if ritual { RITUAL_WIDTH } else { 168. },
        c.height as f32,
    );
    let p = ui.painter();
    p.rect_filled(panel, 5., Color32::from_rgb(50, 46, 63));
    p.rect_stroke(
        panel,
        5.,
        Stroke::new(1.5_f32, Color32::from_rgb(113, 99, 137)),
        StrokeKind::Inside,
    );
    // Keep JEI's arrow and eye but never reuse captions from a different recipe.
    let sprite = |x: f32, y: f32, w: f32, h: f32| {
        let dest = rect(x, y, w, h);
        if let Some(bg) = bg {
            let uv = |a, b| pos2(a / 168., b / c.height as f32);
            p.image(
                bg.texture.id(),
                dest,
                Rect::from_min_max(uv(x, y), uv(x + w, y + h)),
                Color32::WHITE,
            );
        } else if w > 10. {
            draw_jei_arrow(p, dest);
        }
    };
    if ritual {
        let id = raw["pentacle_id"].as_str().unwrap_or_default();
        let key = format!("multiblock.{}", id.replace(':', "."));
        label(
            ui,
            rect(19., 0., 129., 12.),
            lookup(&key).unwrap_or(id),
            mc::GOLD,
        );
        let mut lines = vec![];
        if let Some(k) = raw["entity_to_sacrifice"]["display_name"].as_str()
            && let Some(s) = lookup(k)
        {
            lines.push(format!("{} · {s}", t.occultism[3]));
        }
        if let Some(entity) = raw["entity_to_summon"].as_str() {
            let name = registry
                .and_then(|r| r.entity_names.get(&entity.replace(':', ".")))
                .and_then(|n| n.display(t.russian))
                .unwrap_or(entity);
            lines.push(format!("{} · {name}", t.occultism[4]));
        }
        label(
            ui,
            rect(18., 13., 130., 10.),
            &lines.join("   "),
            Color32::WHITE,
        );
        sprite(103., 75., 13., 9.);
        let area = rect(174., 10., 100., 100.);
        p.rect_filled(area.expand(3. * scale), 4., Color32::from_rgb(35, 32, 47));
        if let Some(grid) =
            registry.and_then(|r| crate::registry::pentacle_grid(r.pentacles.read().ok()?.get(id)?))
        {
            pattern(ui, area, &grid, glyph, textures, visible);
            ui.interact(area, ui.id().with("pentacle"), Sense::hover())
                .on_hover_ui(|ui| {
                    let side = (ui.ctx().content_rect().width() * 0.42).min(380.);
                    let (area, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    pattern(ui, area, &grid, glyph, textures, visible);
                });
        } else {
            label(ui, area, id, mc::GOLD);
        }
    } else {
        let fire = c.id == "occultism:spirit_fire";
        if fire {
            sprite(60., 16., 13., 9.);
            sprite(95., 16., 13., 9.);
        } else {
            sprite(78., 17., 13., 9.);
        }
        let job = raw["trader_id"]
            .as_str()
            .and_then(|id| lookup(&format!("job.{}", id.replace(':', "."))));
        label(
            ui,
            rect(4., 0., 160., 11.),
            job.or_else(|| lookup(&c.id.replace("occultism:", "occultism.jei.")))
                .unwrap_or_else(|| category_title(c, t)),
            mc::GOLD,
        );
        let fields = [&raw["min_tier"], &raw["max_tier"], &raw["result"]["weight"]];
        let values: Vec<_> = fields
            .iter()
            .enumerate()
            .filter_map(|(i, n)| Some(format!("{} · {}", t.occultism[i], n.as_u64()?)))
            .collect();
        if !values.is_empty() {
            label(
                ui,
                rect(2., 31., 164., 11.),
                &values.join("   "),
                Color32::WHITE,
            );
        }
    }
}
pub(super) fn template(r: &recipe_dump::Recipe) -> Option<&Value> {
    let raw = r.raw_json.as_ref()?;
    (r.source == recipe_dump::Source::RecipeManager
        && r.category_id == "occultism:ritual"
        && raw["type"] == "occultism:ritual"
        && raw["ritual_type"].is_string()
        && raw["pentacle_id"].is_string())
    .then_some(raw)
}

pub(super) fn new_ritual(r: &recipe_dump::Recipe, raw: &Value, modern: bool) -> Draft {
    let mut draft = recipe_dump::new_draft(&r.category_id, &r.slots, modern);
    draft.kind = Kind::Custom;
    draft.custom = serde_json::to_string_pretty(raw).unwrap();
    draft
}

fn choice<'a>(raw: &'a Value, key: &str) -> Option<&'a str> {
    if key == "entity_to_sacrifice" {
        raw[key]["tag"].as_str()
    } else {
        raw[key].as_str()
    }
}

fn apply_choice(raw: &mut Value, key: &str, other: &Value) {
    match key {
        "entity_to_sacrifice" => {
            for field in ["tag", "display_name"] {
                raw[key][field] = other[key][field].clone();
            }
        }
        "entity_to_summon" if raw["spirit_job_type"].is_string() => {
            raw[key] = other[key].clone();
            raw["spirit_job_type"] = other["spirit_job_type"].clone();
        }
        _ => raw[key] = other[key].clone(),
    }
}

pub(super) const RITUAL_WIDTH: f32 = 280.;

fn paint_cell(data: &mut Value, x: usize, y: usize, brush: char) {
    if brush != '_'
        && !data["mapping"][brush.to_string()]["display"]
            .as_str()
            .is_some_and(|s| s.starts_with("occultism:chalk_glyph_"))
    {
        return;
    }
    let Some(row) = data["pattern"][0][y].as_str() else {
        return;
    };
    let mut chars: Vec<_> = row.chars().collect();
    if let Some(cell) = chars.get_mut(x)
        && *cell != '0'
        && *cell != brush
    {
        *cell = brush;
        data["pattern"][0][y] = Value::String(chars.into_iter().collect());
    }
}

fn designer(
    ui: &mut Ui,
    t: &Text,
    reg: &Registry,
    game: &std::path::Path,
    raw: &Value,
    edited: &mut Option<Value>,
) {
    let Some(current) = raw["pentacle_id"].as_str() else {
        return;
    };
    let labels = t.pentacle_editor;
    let key = ui.id().with(("pentacle_design", game, current));
    type Canvas = (Value, char, String, String);
    let mut state = ui.ctx().data_mut(|d| d.get_temp::<Canvas>(key));
    if ui.button(labels[0]).clicked()
        && let Some(data) = reg.pentacles.read().unwrap().get(current).cloned()
    {
        let first = data["mapping"]
            .as_object()
            .and_then(|map| {
                map.iter().find_map(|(key, value)| {
                    value["display"]
                        .as_str()?
                        .strip_prefix("occultism:chalk_glyph_")?;
                    key.chars().next()
                })
            })
            .unwrap_or('_');
        state = Some((data, first, String::new(), String::new()));
    }
    let Some((mut data, mut brush, mut name, mut error)) = state else {
        return;
    };
    let mut open = true;
    let mut done = false;
    Window::new(labels[0])
        .id(key.with("window"))
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            let side = (ui.ctx().content_rect().height() - 270.)
                .clamp(170., 450.)
                .min((ui.ctx().content_rect().width() - 60.).max(130.));
            ui.set_width(side);
            ui.label(labels[1]);
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(brush == '_', labels[2]).clicked() {
                    brush = '_';
                }
                if let Some(mapping) = data["mapping"].as_object() {
                    for (symbol, cell) in mapping {
                        if let Some(color) = cell["display"]
                            .as_str()
                            .and_then(|s| s.strip_prefix("occultism:chalk_glyph_"))
                            && let Some(ch) = symbol.chars().next()
                        {
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::splat(27.), Sense::click());
                            ui.painter().rect_filled(rect.shrink(3.), 3., chalk(color));
                            if brush == ch {
                                ui.painter().rect_stroke(
                                    rect,
                                    3.,
                                    Stroke::new(2_f32, mc::GOLD),
                                    StrokeKind::Inside,
                                );
                            }
                            if response.on_hover_text(color).clicked() {
                                brush = ch;
                            }
                        }
                    }
                }
            });
            if let Some(grid) = crate::registry::pentacle_grid(&data) {
                let (area, response) =
                    ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
                let step = side / grid.len() as f32;
                for (y, row) in grid.iter().enumerate() {
                    for (x, id) in row.iter().enumerate() {
                        let rect = Rect::from_min_size(
                            area.min + vec2(x as f32, y as f32) * step,
                            Vec2::splat(step),
                        )
                        .shrink(0.7);
                        ui.painter()
                            .rect_filled(rect, 1., Color32::from_rgb(46, 43, 59));
                        if let Some(id) = id {
                            if let Some(color) = id.strip_prefix("occultism:chalk_glyph_") {
                                ui.painter().circle_filled(
                                    rect.center(),
                                    step * 0.32,
                                    chalk(color),
                                );
                            } else {
                                ui.painter()
                                    .rect_filled(rect.shrink(step * 0.22), 1., mc::GOLD);
                            }
                        }
                    }
                }
                if (response.clicked()
                    || response.secondary_clicked()
                    || response.is_pointer_button_down_on())
                    && let Some(pos) = response
                        .interact_pointer_pos()
                        .filter(|p| area.contains(*p))
                {
                    let delta = (pos - area.min) / step;
                    let erase =
                        response.secondary_clicked() || ui.input(|i| i.pointer.secondary_down());
                    paint_cell(
                        &mut data,
                        delta.x as usize,
                        delta.y as usize,
                        if erase { '_' } else { brush },
                    );
                    ui.ctx().request_repaint();
                }
            }
            ui.horizontal(|ui| {
                ui.label("occultism:modklin_");
                ui.add(
                    TextEdit::singleline(&mut name)
                        .char_limit(48)
                        .desired_width(140.),
                );
            });
            let path = crate::registry::pentacle_path(&name);
            ui.small(path.as_deref().unwrap_or(labels[3]));
            if ui
                .add_enabled(path.is_some(), Button::new(labels[4]))
                .clicked()
            {
                match reg.save_pentacle(game, &name, &data) {
                    Ok(id) => {
                        edited.get_or_insert_with(|| raw.clone())["pentacle_id"] =
                            Value::String(id);
                        done = true;
                    }
                    Err(e) => error = format!("{} {e}", labels[5]),
                }
            }
            if !error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &error);
            }
        });
    ui.ctx().data_mut(|d| {
        if open && !done {
            d.insert_temp(key, (data, brush, name, error))
        } else {
            d.remove::<Canvas>(key)
        }
    });
}

pub(super) fn editor(
    ui: &mut Ui,
    t: &Text,
    c: &recipe_dump::Category,
    registry: Option<&Registry>,
    game: &std::path::Path,
    raw: &Value,
    edited: &mut Option<Value>,
) {
    if raw["type"] != "occultism:ritual" {
        return;
    }
    let labels = t.occultism;
    ui.horizontal_wrapped(|ui| {
        ui.strong(labels[11]);
        ui.monospace(raw["ritual_type"].as_str().unwrap_or_default());
    });
    let candidates: Vec<_> = c.recipes.iter().filter_map(template).collect();
    for (key, label) in [
        ("pentacle_id", 5),
        ("entity_to_summon", 4),
        ("spirit_job_type", 6),
        ("entity_tag_to_summon", 7),
        ("entity_to_sacrifice", 3),
    ] {
        let Some(current) = choice(raw, key) else {
            continue;
        };
        let name = |v: &Value| {
            let id = choice(v, key).unwrap_or_default();
            let path = id.replace(':', ".");
            let localized = registry
                .and_then(|reg| match key {
                    "pentacle_id" => reg.ritual_names.get(&format!("multiblock.{path}")),
                    "entity_to_summon" => reg.entity_names.get(&path),
                    "spirit_job_type" => reg.ritual_names.get(&format!("job.{path}")),
                    "entity_to_sacrifice" => reg.ritual_names.get(v[key]["display_name"].as_str()?),
                    _ => None,
                })
                .and_then(|n| n.display(t.russian));
            localized.unwrap_or(id).to_owned()
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(labels[label]).on_hover_text(key);
            ComboBox::from_id_salt(key)
                .width(340.)
                .selected_text(name(raw))
                .show_ui(ui, |ui| {
                    let mut options = std::collections::BTreeMap::new();
                    for &v in &candidates {
                        let Some(id) = choice(v, key) else { continue };
                        if id.is_empty()
                            || match key {
                                "entity_to_summon" => {
                                    v["ritual_type"] != raw["ritual_type"]
                                        || v["spirit_job_type"].is_string()
                                            != raw["spirit_job_type"].is_string()
                                }
                                "spirit_job_type" => {
                                    v["ritual_type"] != raw["ritual_type"]
                                        || v["entity_to_summon"] != raw["entity_to_summon"]
                                }
                                "entity_tag_to_summon" => v["ritual_type"] != raw["ritual_type"],
                                "entity_to_sacrifice" => !v[key]["display_name"].is_string(),
                                _ => false,
                            }
                        {
                            continue;
                        }
                        options.entry(id).or_insert(v);
                    }
                    if key == "pentacle_id"
                        && let Some(reg) = registry
                    {
                        for id in reg
                            .pentacles
                            .read()
                            .unwrap()
                            .keys()
                            .filter(|id| id.starts_with("occultism:modklin_"))
                        {
                            if !options.contains_key(id.as_str())
                                && ui.selectable_label(current == id, id).clicked()
                            {
                                edited.get_or_insert_with(|| raw.clone())[key] =
                                    Value::String(id.clone());
                            }
                        }
                    }
                    for (id, v) in options {
                        if ui
                            .selectable_label(current == id, name(v))
                            .on_hover_text(id)
                            .clicked()
                            && current != id
                        {
                            apply_choice(edited.get_or_insert_with(|| raw.clone()), key, v);
                        }
                    }
                })
                .response
                .on_hover_text(current);
            if key == "pentacle_id"
                && let Some(reg) = registry
            {
                let available = reg.pentacles.read().unwrap().contains_key(current);
                if available {
                    designer(ui, t, reg, game, raw, edited);
                }
            }
        });
    }
    if raw["entity_to_summon"].is_string() || raw["entity_tag_to_summon"].is_string() {
        ui.small(labels[10]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ritual_template_and_replacement() {
        use crate::mc_version_profile::VersionProfile;
        use crate::recipe_export::RecipeExportBackend::{KubeJsV6, KubeJsV7};
        use serde_json::json;
        let mut c: recipe_dump::Category = serde_json::from_value(
            json!({"id":"occultism:ritual","title":"Test","width":168,"height":120}),
        )
        .unwrap();
        let raw = json!({"type":"occultism:ritual","ritual_type":"occultism:summon_spirit_with_job",
            "pentacle_id":"occultism:summon_marid","entity_to_summon":"occultism:marid","spirit_job_type":"occultism:smelt_tier4",
            "activation_item":{"item":"occultism:book_of_binding_bound_marid"},"ingredients":[{"item":"minecraft:stone"},{"item":"minecraft:stone"}],
            "result":{"id":"occultism:spawn_egg/marid","components":{"minecraft:lore":["test"]}},
            "ritual_dummy":{"id":"occultism:ritual_dummy/summon_marid_smelter"},"duration":240,"custom":{"extra":true}});
        let id = "occultism:ritual/summon_marid_smelter";
        let bowl = "occultism:golden_sacrificial_bowl";
        let slots:Vec<_>=[(45,66,"occultism:book_of_binding_bound_marid"),(45,71,bowl),(45,36,"minecraft:stone"),(75,66,"minecraft:stone"),(120,66,"occultism:spawn_egg/marid"),(120,71,bowl),(0,0,"occultism:ritual_dummy/summon_marid_smelter")].iter().enumerate().map(|(i,(x,y,item))|json!({"x":x,"y":y,"width":18,"height":18,"kind":"item","role":if i==4||i==6{"output"}else{"input"},"entries":[item],"count":1})).collect();
        c.recipes.push(serde_json::from_value(json!({"id":id,"category_id":c.id,"source":"recipe_manager","slots":slots,"raw_json":raw})).unwrap());
        let r = &c.recipes[0];
        let mut draft = new_ritual(r, template(r).unwrap(), true);
        assert!(draft.id.is_empty() && !draft.replaces);
        let mut next = raw.clone();
        let alt =
            json!({"pentacle_id":"occultism:other","spirit_job_type":"occultism:crush_tier4"});
        for key in ["pentacle_id", "spirit_job_type"] {
            apply_choice(&mut next, key, &alt);
        }
        next["duration"] = json!(360);
        let base = crate::recipe_patch::with_draft_parameters(&raw, &next.to_string());
        assert_eq!(*base, next);
        let mut changed = r.slots.clone();
        changed[3].entries = vec!["minecraft:gold_block".into()];
        draft.custom =
            crate::recipe_patch::patch_original(&base, &r.slots, &changed, None, &Tags::new())
                .unwrap();
        next["ingredients"][1]["item"] = json!("minecraft:gold_block");
        assert_eq!(serde_json::from_str::<Value>(&draft.custom).unwrap(), next);
        let mut reopened = r.slots.clone();
        crate::recipe_patch::project_slots(&c.id, &draft, &mut reopened);
        for (a, b) in reopened.iter().zip(&changed) {
            assert_eq!(a.entries, b.entries);
        }
        for (backend, version, loader) in [
            (KubeJsV6, "1.20.1", "forge"),
            (KubeJsV7, "1.21.1", "neoforge"),
            (KubeJsV7, "26.1.2", "neoforge"),
        ] {
            let profile = VersionProfile::detect(Some(version), Some(loader));
            let script = backend.preview(&draft, profile, "demo:new").unwrap();
            assert!(
                script.contains("event.custom")
                    && script.contains("crush_tier4")
                    && !script.contains("event.remove")
            );
            let mut replace = Draft {
                kind: Kind::Custom,
                custom: draft.custom.clone(),
                ..Default::default()
            };
            replace.id = id.into();
            replace.replaces = true;
            let script = backend.preview(&replace, profile, "demo:new").unwrap();
            assert!(script.contains("event.remove") && script.contains(id));
        }
        for lang in [
            crate::locale::Language::Russian,
            crate::locale::Language::English,
        ] {
            let _ = Context::default().run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut edited = None;
                    editor(
                        ui,
                        lang.text(),
                        &c,
                        None,
                        std::path::Path::new("."),
                        &next,
                        &mut edited,
                    );
                    assert!(edited.is_none());
                });
            });
        }
    }

    #[test]
    fn sacrifice_and_job_keep_paired_fields() {
        use serde_json::json;
        let mut v = json!({"entity_to_sacrifice":{"tag":"c:cows","display_name":"old","other":1},"entity_to_summon":"a:b","spirit_job_type":"a:c"});
        let other = json!({"entity_to_sacrifice":{"tag":"c:pigs","display_name":"new"},"entity_to_summon":"a:d","spirit_job_type":"a:e"});
        for key in ["entity_to_sacrifice", "entity_to_summon"] {
            apply_choice(&mut v, key, &other);
        }
        assert_eq!(
            v["entity_to_sacrifice"],
            json!({"tag":"c:pigs","display_name":"new","other":1})
        );
        assert_eq!(v["spirit_job_type"], "a:e");
        assert_eq!(v["entity_to_summon"], "a:d");
    }
    #[test]
    fn pentacle_from_local_jar_in_both_languages() -> std::io::Result<()> {
        use crate::locale::Language;
        use std::io::Write;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::create_dir(root.join("mods"))?;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(root.join("mods/test.jar"))?);
        let options = zip::write::SimpleFileOptions::default();
        for (locale, title) in [("ru_ru", "Тест"), ("en_us", "Test")] {
            zip.start_file(format!("assets/occultism/lang/{locale}.json"), options)?;
            zip.write_all(
                serde_json::json!({"multiblock.occultism.test":title})
                    .to_string()
                    .as_bytes(),
            )?;
        }
        zip.start_file("data/occultism/modonomicon/multiblocks/test.json", options)?;
        zip.write_all(br#"{"type":"modonomicon:dense","mapping":{"A":{"display":"occultism:chalk_glyph_red"},"0":{"block":"occultism:golden_sacrificial_bowl"}},"pattern":[["_A_","_0_","_A_"],["***","***","***"]]}"#)?;
        zip.finish()?;
        let reg = crate::registry::build(root, None, None, &["mods/test.jar".into()]);
        let pattern =
            crate::registry::pentacle_grid(&reg.pentacles.read().unwrap()["occultism:test"])
                .unwrap();
        assert_eq!(pattern[0][1].as_deref(), Some("occultism:chalk_glyph_red"));
        assert!(pattern[0][0].is_none());
        let category = serde_json::from_value(
            serde_json::json!({"id":"occultism:ritual","title":"Test","width":168,"height":120}),
        )
        .unwrap();
        for lang in [Language::Russian, Language::English] {
            let t = lang.text();
            assert_eq!(
                reg.ritual_names["multiblock.occultism.test"].display(t.russian),
                Some(if t.russian { "Тест" } else { "Test" })
            );
            let _ = Context::default().run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut visible = vec![];
                    draw(
                        ui,
                        t,
                        &category,
                        &serde_json::json!({"pentacle_id":"occultism:test"}),
                        pos2(5., 5.),
                        2.,
                        None,
                        None,
                        Some(&reg),
                        &HashMap::new(),
                        &mut visible,
                    );
                    assert!(
                        visible
                            .iter()
                            .any(|id| id == "occultism:golden_sacrificial_bowl")
                    );
                });
            });
        }
        Ok(())
    }

    #[test]
    fn custom_pentacle_keeps_center_and_lower_layers() -> std::io::Result<()> {
        use serde_json::json;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let reg = Registry::default();
        let mut data = json!({"type":"modonomicon:dense","mapping":{"0":{"display":"occultism:golden_sacrificial_bowl"},"A":{"display":"occultism:chalk_glyph_red"}},"pattern":[["___","_0_","___"],["***","***","***"]],"extra":1});
        paint_cell(&mut data, 1, 1, 'A');
        paint_cell(&mut data, 1, 0, 'A');
        paint_cell(&mut data, 1, 2, 'A');
        paint_cell(&mut data, 1, 2, '_');
        assert_eq!(data["pattern"][0], json!(["_A_", "_0_", "___"]));
        assert!(reg.save_pentacle(root, "../bad", &data).is_err());
        let id = reg.save_pentacle(root, "circle", &data)?;
        for lang in [
            crate::locale::Language::Russian,
            crate::locale::Language::English,
        ] {
            let ctx = Context::default();
            let _ = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let key = ui.id().with(("pentacle_design", root, id.as_str()));
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(key, (data.clone(), 'A', "test".to_owned(), String::new()))
                    });
                    let mut edited = None;
                    designer(
                        ui,
                        lang.text(),
                        &reg,
                        root,
                        &json!({"pentacle_id":id}),
                        &mut edited,
                    );
                    assert!(edited.is_none());
                    assert!(ctx.memory(|m| m.area_rect(key.with("window")).is_some()));
                });
            });
        }
        let reopened = crate::registry::build(root, None, None, &[]);
        assert_eq!(reopened.pentacles.read().unwrap()[&id], data);
        assert!(
            Registry::default()
                .save_pentacle(root, "circle", &data)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn ritual_bowls_and_outer_items_stay_in_place() {
        let points = [
            (45, 66),
            (45, 71),
            (45, 36),
            (75, 66),
            (45, 96),
            (15, 66),
            (60, 36),
            (75, 46),
            (30, 96),
            (15, 86),
            (30, 36),
            (75, 86),
            (60, 96),
            (15, 46),
            (120, 66),
            (120, 71),
            (0, 0),
        ];
        let slots:Vec<Slot>=points.iter().map(|&(x,y)|serde_json::from_value(serde_json::json!({"x":x,"y":y,"width":18,"height":18,"kind":"item","role":"input","entries":[if y==71{"occultism:golden_sacrificial_bowl"}else{"demo:stack"}]})).unwrap()).collect();
        let coords = positions(&slots);
        assert!(supported("occultism:ritual", &slots));
        assert_eq!(coords[0], (45, 66));
        assert_eq!(coords[1], (45, 80));
        assert_eq!(coords[15], (120, 80));
        for (i, &(x, y)) in coords.iter().enumerate() {
            assert!(x + 18 <= 174);
            if bowl(&slots[i]) {
                continue;
            }
            for (j, &(a, b)) in coords.iter().enumerate().take(i) {
                assert!(bowl(&slots[j]) || (x - a).abs() >= 18 || (y - b).abs() >= 18);
            }
        }
    }
}
