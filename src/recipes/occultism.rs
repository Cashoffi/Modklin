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
    let panel = rect(0., 0., 168., c.height as f32);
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
        sprite(5., 105., 10., 10.);
        if let Some(grid) = registry.and_then(|r| r.pentacles.get(id)) {
            pattern(ui, rect(11., 32., 86., 86.), grid, glyph, textures, visible);
            ui.interact(
                rect(5., 105., 10., 10.),
                ui.id().with("pentacle"),
                Sense::hover(),
            )
            .on_hover_ui(|ui| {
                let side = (ui.ctx().content_rect().width() * 0.42).min(380.);
                let (area, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                pattern(ui, area, grid, glyph, textures, visible);
            });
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
#[cfg(test)]
mod tests {
    use super::*;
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
        let pattern = &reg.pentacles["occultism:test"];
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
            if bowl(&slots[i]) {
                continue;
            }
            for (j, &(a, b)) in coords.iter().enumerate().take(i) {
                assert!(bowl(&slots[j]) || (x - a).abs() >= 18 || (y - b).abs() >= 18);
            }
        }
    }
}
