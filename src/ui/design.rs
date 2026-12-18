use crate::Page;
use eframe::egui::*;

use crate::ui::mc_theme as mc;
pub use crate::ui::mc_theme::{ACCENT, BG_CARD, BG_DEEP, BG_PANEL, BORDER_DARK, visuals};
#[cfg(test)]
pub fn apply_theme(context: &Context, light: bool) {
    mc::apply(context, light, false);
}
pub fn surface(ui: &Ui) {
    let r = ui.max_rect().expand(20.);
    mc::slate(ui, r);
    ui.painter().rect(
        r.shrink(8.),
        0,
        ui.visuals().panel_fill,
        Stroke::new(1_f32, BORDER_DARK),
        StrokeKind::Inside,
    );
}

pub fn group(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.add_space(10.);
        ui.label(
            RichText::new(label)
                .size(11.)
                .color(ui.visuals().weak_text_color()),
        );
    });
}

pub fn paint_back(p: &Painter, r: Rect, color: Color32) {
    let stroke = Stroke::new(2_f32, color);
    p.line_segment([r.left_center(), r.right_center()], stroke);
    p.line_segment([r.left_center(), r.center_top()], stroke);
    p.line_segment([r.left_center(), r.center_bottom()], stroke);
}
pub fn navigation(ui: &mut Ui, page: &mut Page, target: Page, label: &str) {
    let active = *page == target;
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), mc::ROW_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    let v = ui.visuals();
    mc::button_face(
        ui.painter(),
        r,
        &response,
        if active {
            v.selection.bg_fill
        } else {
            mc::GRAY
        },
        active,
    );
    let color = Color32::WHITE;
    let icon_color = if active { mc::GOLD } else { color };
    icon(
        ui.painter(),
        target,
        r.left_center() + vec2(12., -8.),
        Stroke::new(1.4_f32, icon_color),
    );
    ui.painter().text(
        r.left_center() + vec2(38., 0.),
        Align2::LEFT_CENTER,
        label,
        TextStyle::Button.resolve(ui.style()),
        color,
    );
    if response.clicked() {
        *page = target;
    }
}

pub fn navigation_locked(ui: &mut Ui, target: Page, label: &str, subtitle: &str) {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), mc::ROW_HEIGHT), Sense::hover());
    let muted = Color32::from_gray(174);
    let sub_color = Color32::from_gray(149);
    ui.painter().rect(
        r,
        0,
        BG_PANEL,
        Stroke::new(1_f32, BORDER_DARK),
        StrokeKind::Inside,
    );
    mc::bevel(ui.painter(), r.shrink(1.), BG_CARD, BORDER_DARK);
    icon(
        ui.painter(),
        target,
        r.left_center() + vec2(12., -8.),
        Stroke::new(1.2_f32, muted),
    );
    let lock_rect = Rect::from_min_size(pos2(r.right() - 20., r.center().y - 6.), vec2(12., 12.));
    let left = r.left() + 38.;
    let width = (lock_rect.left() - 6. - left).max(1.);
    let mut clipped = false;
    for (line, dy, size, color) in [(label, -7., 12.5, muted), (subtitle, 7., 10.5, sub_color)] {
        let mut job =
            text::LayoutJob::simple_singleline(line.into(), FontId::proportional(size), color);
        job.wrap.max_width = width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = ui.painter().layout_job(job);
        clipped |= galley.elided;
        let pos = pos2(left, r.center().y + dy - galley.size().y / 2.);
        ui.painter().galley(pos, galley, color);
    }
    if clipped {
        response.on_hover_text(format!("{label}\n{subtitle}"));
    }
    paint_lock(ui.painter(), lock_rect, sub_color);
}

#[test]
fn locked_navigation_reserves_space_for_lock() {
    use crate::locale::Language;
    for language in [Language::Russian, Language::English] {
        let ctx = Context::default();
        apply_theme(&ctx, false);
        let t = language.text();
        let mut right = 0.;
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.set_width(172.);
                right = ui.max_rect().right();
                crate::project_navigation(ui, &mut Page::Projects, t, None);
            });
        });
        let mut lines = 0;
        for shape in out.shapes {
            if let Shape::Text(line) = shape.shape {
                lines += 1;
                assert!(!line.galley.elided, "{}", line.galley.text());
                assert!(line.pos.x + line.galley.size().x <= right - 25.);
            }
        }
        assert_eq!(lines, 8);
    }
}

fn icon(p: &Painter, page: Page, origin: Pos2, s: Stroke) {
    let pt = |x, y| origin + vec2(x, y);
    let line = |a, b| {
        p.line_segment([a, b], s);
    };
    match page {
        Page::Projects => {
            for x in [1., 9.] {
                for y in [1., 9.] {
                    p.rect_stroke(
                        Rect::from_min_size(pt(x, y), Vec2::splat(6.)),
                        1,
                        s,
                        StrokeKind::Inside,
                    );
                }
            }
        }
        Page::Files => {
            p.add(Shape::closed_line(
                vec![
                    pt(2., 2.),
                    pt(6., 2.),
                    pt(8., 4.),
                    pt(15., 4.),
                    pt(15., 14.),
                    pt(2., 14.),
                ],
                s,
            ));
            line(pt(2., 7.), pt(15., 7.));
        }
        Page::Git => {
            line(pt(4., 5.), pt(4., 12.));
            line(pt(4., 10.), pt(12., 6.));
            line(pt(12., 6.), pt(12., 5.));
            for (x, y) in [(4., 3.), (12., 3.), (4., 14.)] {
                p.circle_stroke(pt(x, y), 2., s);
            }
        }
        Page::Diagnostics => {
            p.circle_stroke(pt(8., 8.), 6.6, s);
            line(pt(8., 4.), pt(8., 9.));
            p.circle_filled(pt(8., 11.5), 0.9, s.color);
        }
        Page::Configs => {
            line(pt(5., 4.), pt(1., 8.));
            line(pt(1., 8.), pt(5., 12.));
            line(pt(11., 4.), pt(15., 8.));
            line(pt(15., 8.), pt(11., 12.));
        }
        Page::Tools => {
            p.rect_stroke(
                Rect::from_min_max(pt(2., 5.), pt(14., 14.)),
                2,
                s,
                StrokeKind::Inside,
            );
            line(pt(6., 5.), pt(6., 2.));
            line(pt(6., 2.), pt(10., 2.));
            line(pt(10., 2.), pt(10., 5.));
            line(pt(2., 9.), pt(14., 9.));
        }
        Page::Settings => {
            for (x, y) in [(5., 4.), (11., 12.)] {
                line(pt(1., y), pt(x - 2., y));
                line(pt(x + 2., y), pt(15., y));
                p.circle_stroke(pt(x, y), 2., s);
            }
        }
    }
}

fn status_text(
    git: &str,
    login: Option<&str>,
    scale: f32,
    mc: Option<&str>,
    loader: Option<&str>,
    t: &crate::Text,
) -> (String, String) {
    let mut left = format!("Git: {git}");
    if let Some(user) = login {
        left.push_str(&format!(" • @{user}"));
    }
    let mut right = format!(
        "Modklin v{} • {} {:.0}%",
        env!("CARGO_PKG_VERSION"),
        t.shell_zoom,
        scale * 100.
    );
    if let Some(v) = mc {
        right.push_str(&format!(" • Minecraft {v}"));
    }
    if let Some(l) = loader {
        right.push_str(&format!(" • {l}"));
    }
    (left, right)
}
pub fn status_bar(
    context: &Context,
    project: Option<&crate::Project>,
    text: &crate::Text,
    git: &str,
    login: Option<&str>,
    scale: f32,
) {
    let (left, right) = status_text(
        git,
        login,
        scale,
        project.and_then(|p| p.minecraft.as_deref()),
        project.and_then(|p| p.loader.as_deref()),
        text,
    );
    TopBottomPanel::bottom("project_status")
        .exact_height(26.)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(context.style().visuals.extreme_bg_color)
                .inner_margin(Margin::symmetric(10, 4)),
        )
        .show(context, |ui| {
            ui.horizontal(|ui| {
                let w = ui.available_width();
                ui.allocate_ui(vec2(w * 0.43, 18.), |ui| {
                    ui.add(Label::new(RichText::new(&left).size(12.)).truncate())
                        .on_hover_text(&left);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(&right).size(12.)).truncate())
                        .on_hover_text(&right);
                });
            });
        });
}
#[test]
fn status_lines() {
    let t = crate::Language::English.text();
    let (left, right) = status_text(
        "main • 3 changed",
        Some("alex"),
        1.25,
        Some("1.21.1"),
        Some("NeoForge"),
        t,
    );
    assert_eq!(left, "Git: main • 3 changed • @alex");
    assert!(right.ends_with("Zoom 125% • Minecraft 1.21.1 • NeoForge"));
    let t = crate::Language::Russian.text();
    let (left, right) = status_text(t.git_none, None, 1., None, None, t);
    assert_eq!(left, "Git: Нет репозитория");
    assert!(right.ends_with("Масштаб 100%"));
}

fn square_in(rect: Rect) -> (Pos2, f32) {
    let side = rect.width().min(rect.height());
    let c = rect.center();
    (pos2(c.x - side * 0.5, c.y - side * 0.5), side)
}

pub fn paint_heap_slider(ui: &Ui, response: &Response, fraction: f32, color: Color32) {
    let p = ui.painter();
    let rect = response.rect;
    let center = pos2(lerp(rect.x_range(), fraction), rect.center().y);
    let track = if ui.visuals().dark_mode {
        Color32::from_rgb(63, 70, 86)
    } else {
        Color32::from_gray(211)
    };
    p.line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(6.0_f32, track),
    );
    p.line_segment([rect.left_center(), center], Stroke::new(6.0_f32, color));
    let active = response.hovered() || response.dragged() || response.has_focus();
    p.circle(
        center,
        if active { 9. } else { 7.5 },
        color,
        Stroke::new(2.0_f32, Color32::WHITE),
    );
}

pub fn paint_check(p: &Painter, rect: Rect, color: Color32) {
    let point = |x: f32, y: f32| rect.min + vec2(rect.width() * x, rect.height() * y);
    p.add(eframe::egui::Shape::line(
        vec![point(0.1, 0.52), point(0.39, 0.8), point(0.92, 0.2)],
        Stroke::new(1.9_f32, color),
    ));
}

pub fn paint_lock(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 12.;
    let stroke = Stroke::new(1.2_f32, color);
    p.rect_stroke(
        Rect::from_min_size(o + vec2(2. * u, 5. * u), vec2(8. * u, 6. * u)),
        1.5,
        stroke,
        StrokeKind::Inside,
    );
    p.line_segment(
        [o + vec2(4. * u, 5. * u), o + vec2(4. * u, 2.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(4. * u, 2.5 * u), o + vec2(8. * u, 2.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(8. * u, 2.5 * u), o + vec2(8. * u, 5. * u)],
        stroke,
    );
}

pub fn paint_search(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.4_f32, color);
    p.circle_stroke(o + vec2(6.8 * u, 6.8 * u), 4.3 * u, stroke);
    p.line_segment(
        [o + vec2(10.0 * u, 10.0 * u), o + vec2(13.8 * u, 13.8 * u)],
        stroke,
    );
}

pub fn paint_clear(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 14.;
    let stroke = Stroke::new(1.4_f32, color);
    p.line_segment(
        [o + vec2(3.5 * u, 3.5 * u), o + vec2(10.5 * u, 10.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(10.5 * u, 3.5 * u), o + vec2(3.5 * u, 10.5 * u)],
        stroke,
    );
}

pub fn paint_chevron(p: &Painter, rect: Rect, right: bool, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 14.;
    let stroke = Stroke::new(1.5_f32, color);
    if right {
        p.line_segment([o + vec2(5. * u, 3. * u), o + vec2(9. * u, 7. * u)], stroke);
        p.line_segment(
            [o + vec2(9. * u, 7. * u), o + vec2(5. * u, 11. * u)],
            stroke,
        );
    } else {
        p.line_segment([o + vec2(9. * u, 3. * u), o + vec2(5. * u, 7. * u)], stroke);
        p.line_segment(
            [o + vec2(5. * u, 7. * u), o + vec2(9. * u, 11. * u)],
            stroke,
        );
    }
}

pub fn paint_chevron_down(p: &Painter, rect: Rect, down: bool, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 14.;
    let stroke = Stroke::new(1.4_f32, color);
    if down {
        p.line_segment([o + vec2(3. * u, 5. * u), o + vec2(7. * u, 9. * u)], stroke);
        p.line_segment(
            [o + vec2(7. * u, 9. * u), o + vec2(11. * u, 5. * u)],
            stroke,
        );
    } else {
        paint_chevron(p, rect, true, color);
    }
}

pub fn paint_copy(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.3_f32, color);
    p.rect_stroke(
        Rect::from_min_max(o + vec2(5.5 * u, 2.5 * u), o + vec2(13.5 * u, 11.5 * u)),
        1.5,
        stroke,
        StrokeKind::Inside,
    );
    p.line_segment(
        [o + vec2(5.5 * u, 5.5 * u), o + vec2(2.5 * u, 5.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(2.5 * u, 5.5 * u), o + vec2(2.5 * u, 13.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(2.5 * u, 13.5 * u), o + vec2(10.5 * u, 13.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(10.5 * u, 13.5 * u), o + vec2(10.5 * u, 11.5 * u)],
        stroke,
    );
}

pub fn paint_folder(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.4_f32, color);
    p.add(Shape::closed_line(
        vec![
            o + vec2(2. * u, 3. * u),
            o + vec2(6.5 * u, 3. * u),
            o + vec2(8. * u, 5. * u),
            o + vec2(14. * u, 5. * u),
            o + vec2(14. * u, 13. * u),
            o + vec2(2. * u, 13. * u),
        ],
        stroke,
    ));
    p.line_segment(
        [o + vec2(2. * u, 7.5 * u), o + vec2(14. * u, 7.5 * u)],
        stroke,
    );
}

pub fn paint_trash(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.3_f32, color);
    p.line_segment(
        [o + vec2(3. * u, 4.5 * u), o + vec2(13. * u, 4.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(6. * u, 4.5 * u), o + vec2(6. * u, 2.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(6. * u, 2.5 * u), o + vec2(10. * u, 2.5 * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(10. * u, 2.5 * u), o + vec2(10. * u, 4.5 * u)],
        stroke,
    );
    p.rect_stroke(
        Rect::from_min_max(o + vec2(4. * u, 4.5 * u), o + vec2(12. * u, 13.5 * u)),
        1.5,
        stroke,
        StrokeKind::Inside,
    );
    p.line_segment(
        [o + vec2(6.5 * u, 7. * u), o + vec2(6.5 * u, 11. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(9.5 * u, 7. * u), o + vec2(9.5 * u, 11. * u)],
        stroke,
    );
}

pub fn paint_archive(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.4_f32, color);
    p.add(Shape::closed_line(
        vec![
            o + vec2(8. * u, 2. * u),
            o + vec2(13.5 * u, 5. * u),
            o + vec2(13.5 * u, 11. * u),
            o + vec2(8. * u, 14. * u),
            o + vec2(2.5 * u, 11. * u),
            o + vec2(2.5 * u, 5. * u),
        ],
        stroke,
    ));
    p.line_segment(
        [o + vec2(2.5 * u, 5. * u), o + vec2(8. * u, 8. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(13.5 * u, 5. * u), o + vec2(8. * u, 8. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(8. * u, 8. * u), o + vec2(8. * u, 14. * u)],
        stroke,
    );
}

pub fn paint_upload(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.4_f32, color);
    p.line_segment(
        [o + vec2(8. * u, 11. * u), o + vec2(8. * u, 3. * u)],
        stroke,
    );
    p.line_segment([o + vec2(5. * u, 6. * u), o + vec2(8. * u, 3. * u)], stroke);
    p.line_segment(
        [o + vec2(11. * u, 6. * u), o + vec2(8. * u, 3. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(3. * u, 10.5 * u), o + vec2(3. * u, 13. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(3. * u, 13. * u), o + vec2(13. * u, 13. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(13. * u, 13. * u), o + vec2(13. * u, 10.5 * u)],
        stroke,
    );
}

pub fn paint_bolt(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.3_f32, color);
    p.add(Shape::closed_line(
        vec![
            o + vec2(9. * u, 2. * u),
            o + vec2(4. * u, 9. * u),
            o + vec2(8. * u, 9. * u),
            o + vec2(7. * u, 14. * u),
            o + vec2(12. * u, 7. * u),
            o + vec2(8. * u, 7. * u),
        ],
        stroke,
    ));
}

pub fn paint_star(p: &Painter, rect: Rect, filled: bool, color: Color32) {
    let (o, s) = square_in(rect);
    let c = o + Vec2::splat(s * 0.5);
    let r_out = s * 0.42;
    let r_in = s * 0.18;
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.;
        let r = if i % 2 == 0 { r_out } else { r_in };
        pts.push(pos2(c.x + r * angle.cos(), c.y + r * angle.sin()));
    }
    if filled {
        p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    } else {
        p.add(Shape::closed_line(pts, Stroke::new(1.3_f32, color)));
    }
}

pub fn paint_pencil(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.3_f32, color);
    p.add(Shape::closed_line(
        vec![
            o + vec2(3. * u, 13. * u),
            o + vec2(3. * u, 10. * u),
            o + vec2(10.5 * u, 2.5 * u),
            o + vec2(13.5 * u, 5.5 * u),
            o + vec2(6. * u, 13. * u),
        ],
        stroke,
    ));
}

pub fn paint_bucket(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.3_f32, color);
    p.add(Shape::closed_line(
        vec![
            o + vec2(3. * u, 8. * u),
            o + vec2(8. * u, 3. * u),
            o + vec2(12. * u, 7. * u),
            o + vec2(7. * u, 12. * u),
        ],
        stroke,
    ));
    p.circle_filled(o + vec2(12.5 * u, 12. * u), 1.4 * u, color);
}

pub fn paint_book(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.4_f32, color);
    p.add(Shape::closed_line(
        vec![
            o + vec2(2. * u, 3.5 * u),
            o + vec2(8. * u, 5. * u),
            o + vec2(8. * u, 13.5 * u),
            o + vec2(2. * u, 12. * u),
        ],
        stroke,
    ));
    p.add(Shape::closed_line(
        vec![
            o + vec2(14. * u, 3.5 * u),
            o + vec2(8. * u, 5. * u),
            o + vec2(8. * u, 13.5 * u),
            o + vec2(14. * u, 12. * u),
        ],
        stroke,
    ));
}

pub fn paint_diamond(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.4;
    p.add(Shape::convex_polygon(
        vec![
            pos2(c.x, c.y - r),
            pos2(c.x + r, c.y),
            pos2(c.x, c.y + r),
            pos2(c.x - r, c.y),
        ],
        color,
        Stroke::NONE,
    ));
}

pub fn icon_box(
    ui: &mut Ui,
    size: Vec2,
    enabled: bool,
    active: bool,
    paint_fn: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if ui.is_rect_visible(rect) {
        let dark = ui.visuals().dark_mode;
        let fill = if active {
            if dark {
                BG_CARD
            } else {
                ui.visuals().selection.bg_fill.gamma_multiply(0.18)
            }
        } else if enabled && resp.hovered() {
            ui.visuals().widgets.hovered.bg_fill
        } else if dark {
            BG_PANEL
        } else {
            ui.visuals().faint_bg_color
        };
        let stroke = if active {
            Stroke::new(1.0_f32, ACCENT)
        } else if enabled && resp.hovered() {
            ui.visuals().widgets.hovered.bg_stroke
        } else {
            Stroke::new(
                1.0_f32,
                if dark {
                    BORDER_DARK
                } else {
                    Color32::from_gray(205)
                },
            )
        };
        ui.painter()
            .rect(rect, 5., fill, stroke, StrokeKind::Inside);
        let color = if !enabled {
            ui.visuals().weak_text_color().gamma_multiply(0.45)
        } else if active {
            ACCENT
        } else if resp.hovered() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().text_color()
        };
        paint_fn(ui.painter(), rect.shrink(4.), color);
    }
    resp
}

pub fn small_icon_button(
    ui: &mut Ui,
    enabled: bool,
    paint_fn: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::splat(20.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if ui.is_rect_visible(rect) {
        if enabled && resp.hovered() {
            ui.painter()
                .rect_filled(rect, 4., ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let color = if !enabled {
            ui.visuals().weak_text_color().gamma_multiply(0.45)
        } else if resp.hovered() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        paint_fn(ui.painter(), rect.shrink(3.), color);
    }
    resp
}

pub fn paint_grid(p: &Painter, r: Rect, c: Color32) {
    for i in 0..=3 {
        let d = r.width() * i as f32 / 3.;
        p.vline(r.left() + d, r.y_range(), Stroke::new(1_f32, c));
        p.hline(r.x_range(), r.top() + d, Stroke::new(1_f32, c));
    }
}
pub fn paint_gear(p: &Painter, r: Rect, c: Color32) {
    let o = r.center();
    let d = r.width() / 2.;
    p.circle_stroke(o, d * 0.62, Stroke::new(3_f32, c));
    for i in 0..8 {
        let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4) * d;
        p.line_segment([o + v * 0.6, o + v], Stroke::new(3_f32, c));
    }
}
pub fn paint_save(p: &Painter, r: Rect, c: Color32) {
    p.rect_stroke(r, 0, Stroke::new(2_f32, c), StrokeKind::Inside);
    p.rect_filled(r.shrink(4.).with_max_y(r.center().y - 1.), 0, c);
    p.rect_filled(r.shrink(4.).with_min_y(r.center().y + 1.), 0, c);
}
pub fn paint_pin(p: &Painter, r: Rect, c: Color32) {
    let o = r.center();
    for (a, b, w) in [
        ((-6., 6.), (4., -4.), 2.),
        ((-5., -3.), (3., 5.), 3_f32),
        ((1., -7.), (7., -1.), 4.),
    ] {
        p.line_segment([o + vec2(a.0, a.1), o + vec2(b.0, b.1)], Stroke::new(w, c));
    }
}

// Each cell is a filled vector square. Snap the grid once to physical pixels
// so adjoining faces share edges even at fractional UI scales.
fn tool_pixels(tool: crate::config_editor::Tool) -> &'static [&'static [u8; 14]] {
    use crate::config_editor::{Tool::*, ToolScreen::*};
    match tool {
        Recipes => &[
            b".oooooooooooo.",
            b".oYYYYYYYYYYg.",
            b".oYrrGrrGrrGg.",
            b".oYrrGrrGrrGg.",
            b".oYGGGGGGGGGg.",
            b".oYrrGrrGrrGg.",
            b".oYrrGrrGrrGg.",
            b".oYGGGGGGGGGg.",
            b".oYrrGrrGrrGg.",
            b".oYrrGrrGrrGg.",
            b".oYGGGGGGGGGg.",
            b".rrrrrrrrrrrr.",
            b".ooorGYYGrooo.",
            b".rrrroooorrrr.",
        ],
        Unifier => &[
            b".....WWWWWW...",
            b"....WSSSSSWs..",
            b"...WSSSSSWss..",
            b"..WWWWWWWsss..",
            b"..sSSSSSsss...",
            b"..ssssssss....",
            b"......YYYYYY..",
            b".....YGGGGGYg.",
            b"....YGGGGGYgg.",
            b"...YYYYYYYggg.",
            b"...gGGGGGggg..",
            b"...gggggggg...",
        ],
        Startup => &[
            b"......CC......",
            b"....CCWWCC....",
            b"..CCWWCCCCCC..",
            b".CWWCCCCCCBBC.",
            b".CCCCCCCBBCbb.",
            b".CBBCCCBCbbbb.",
            b".CBBBBCbbbbbb.",
            b".CBCBBCbbbBbb.",
            b".CBBBBBbbBBbb.",
            b".CBBBBBbbbbbb.",
            b"..CBBBBbbbbb..",
            b"....CBBbbb....",
            b"......Bb......",
        ],
        Viewer => &[
            b"...SSSSS......",
            b"..SWWWWWS.....",
            b".SWCCCCCBs....",
            b".SCWBBBBCs....",
            b".SCWBBbBCs....",
            b".SCBBbbBCs....",
            b".SCBbbbBCs....",
            b"..sCCCCCsb....",
            b"...sssssWSb...",
            b"........sWSo..",
            b".........roGo.",
            b"..........roGo",
            b"...........roo",
            b"............r.",
        ],
        Tags => &[
            b"........ooo...",
            b".......o...o..",
            b"..YYYYYYGG..o.",
            b".YYYYYGGGGG.o.",
            b".YYGGGGG..GGo.",
            b".YGGGGGG..GGg.",
            b".YGGGGGGGGGGg.",
            b".YGGGGGGGGGg..",
            b"..YGGGGGGGg...",
            b"...YGGGGGg....",
            b"....YGGGg.....",
            b".....YGg......",
            b"......g.......",
        ],
        Worldgen => &[
            b"...CCCCC......",
            b".....CBBCC....",
            b"......bbBCG...",
            b".......bGYoC..",
            b".......GYrbBC.",
            b"......GYr..bC.",
            b".....GYr...bC.",
            b"....GYr.....C.",
            b"...GYr......C.",
            b"..GYr.........",
            b".oYr..........",
            b".or...........",
            b".r............",
        ],
        Quests => &[
            b"..gggggggggg..",
            b".gYYYYYYYYYYg.",
            b".gGWWWWWWgGGg.",
            b".gGWWWWWWggg..",
            b"..GWrorrWG....",
            b"..GWWWWWWG....",
            b"..GWrrooWG....",
            b"..GWWWWWRRR...",
            b"..GWrroRRYRR..",
            b"..GWWWWWRRR...",
            b".gGGGGGGGRR...",
            b".gYYYYYYYgR...",
            b"..ggggggg.....",
        ],
        Stages => &[
            b"....SSSSSS....",
            b"...SW....Ss...",
            b"..SW......Ss..",
            b"..SS......Ss..",
            b"..SS......Ss..",
            b".YYYYYYYYYYYg.",
            b".YGGGGGGGGGGg.",
            b".YGGGGrrGGGGg.",
            b".YGGGrrrrGGGg.",
            b".YGGGGrrGGGGg.",
            b".YGGGGrrGGGGg.",
            b".YGGGGGGGGGGg.",
            b".gggggggggggg.",
        ],
        Dialog(Patchouli) => &[
            b"...MMMMMMMMM..",
            b"..MEEEEEEEEe..",
            b".MEEEEEEEEee..",
            b".MEEMMMMeEee..",
            b".MEEMYYMeEee..",
            b".MEEMYYMeEee..",
            b".MEEMMMMeEee..",
            b".MEEEEEEEEee..",
            b".MEEEEEEEEee..",
            b".eeeeeeeeeee..",
            b".eYYYYWWWWWe..",
            b".eSSSSSSSSSe..",
            b".eeeeeeeRRee..",
            b"........RR....",
        ],
        Dialog(Advancements) => &[
            b"...YYYYYYYY...",
            b".YYYGGGGGGGgg.",
            b".Y.YGGYYGGg.g.",
            b".Y.YGGYYGGg.g.",
            b".Y.YGGYGGGg.g.",
            b"..YgGGGGGGgg..",
            b"...ggGGGGgg...",
            b".....gGGg.....",
            b"......Gg......",
            b".....YGGg.....",
            b"....gggggg....",
            b"...oXXXXXXr...",
            b"...oXYYYYXr...",
            b"...rrrrrrrr...",
        ],
        Dialog(WorldRules) => &[
            b".....SSSS.....",
            b"..SS.SWWs.SS..",
            b".SWSSSWWSSSWs.",
            b".SSSSSSSSSSSs.",
            b"..SSSssssSSs..",
            b".SSSs....sSSs.",
            b".SWSs....sSWs.",
            b".SWSs....sSWs.",
            b".SSSs....sSSs.",
            b"..SSSssssSSs..",
            b".SSSSSSSSSSSs.",
            b".sSSSSSSSSSSs.",
            b"..ss.sSSs.ss..",
            b".....ssss.....",
        ],
        Dialog(StarterKit) => &[
            b".....oooo.....",
            b"....o....r....",
            b"...YYYYYYYY...",
            b"..YGGGGGGGGg..",
            b".oGooooooooGo.",
            b".oGoRRRRRRoGo.",
            b".oGoRrrrrRoGo.",
            b".ooorrrrrrooo.",
            b".oooYYYYYYooo.",
            b".ooYrGGGGrgoo.",
            b".ooYrGYYGrgoo.",
            b".ooYrGGGGrgoo.",
            b".rooggggggoor.",
            b"..rrrrrrrrrr..",
        ],
        Dialog(Trades) => &[
            b".....MMMM.....",
            b"...MMWWWWMM...",
            b"..MWMEEEEEMe..",
            b".MWMEEEEEEEMe.",
            b".MWMEMMMMEEMe.",
            b".MWMEMEEMEEMe.",
            b".MWMEEMEEEEMe.",
            b".MEMEEEEEEEMe.",
            b".MEEMEEEEEeMe.",
            b".eEEEMMMMeeEe.",
            b"..eEEEEeeeEe..",
            b"...eeEEEEee...",
            b".....eeee.....",
        ],
        Loot => &[
            b"..YYYYYYYYYY..",
            b".YGGGGGGGGGGg.",
            b".Yoooooooooog.",
            b".YoGGGGGGGGog.",
            b".YoGGGGGGGGog.",
            b".rrrrSSSSrrrr.",
            b".rrrrSWWSrrrr.",
            b".YoooSWWSooog.",
            b".YoGGssssGGog.",
            b".YoGGGGGGGGog.",
            b".YoGGGGGGGGog.",
            b".Yoooooooooog.",
            b".rrrrrrrrrrrr.",
        ],
    }
}

pub fn paint_tool(p: &Painter, slot: Rect, tool: crate::config_editor::Tool) {
    let rows = tool_pixels(tool);
    paint_cells(p, slot, rows, (2. * p.pixels_per_point()).round().max(1.));
}
fn paint_cells<const N: usize>(p: &Painter, slot: Rect, rows: &[&[u8; N]], step: f32) {
    let scale = p.pixels_per_point();
    let size = vec2(N as f32, rows.len() as f32) * step;
    let origin = (slot.center().to_vec2() * scale - size * 0.5).round();
    let mut mesh = Mesh::default();
    for (y, row) in rows.iter().enumerate() {
        for (x, &cell) in row.iter().enumerate() {
            let color = match cell {
                b'P' => Color32::from_rgb(193, 124, 255),
                b'p' => Color32::from_rgb(105, 54, 164),
                b'.' => continue,
                b'W' => Color32::from_rgb(0xff, 0xfc, 0xe6),
                b'S' => Color32::from_rgb(0xc2, 0xd5, 0xe5),
                b's' => Color32::from_rgb(0x6c, 0x84, 0x9d),
                b'C' => Color32::from_rgb(0x87, 0xf4, 0xfa),
                b'B' => Color32::from_rgb(0x37, 0xbd, 0xde),
                b'b' => Color32::from_rgb(0x22, 0x68, 0x93),
                b'M' => Color32::from_rgb(0xad, 0xff, 0xb1),
                b'E' => Color32::from_rgb(0x39, 0xd8, 0x86),
                b'e' => Color32::from_rgb(0x13, 0x80, 0x61),
                b'Y' => Color32::from_rgb(0xff, 0xf3, 0x99),
                b'G' => Color32::from_rgb(0xff, 0xbf, 0x42),
                b'g' => Color32::from_rgb(0xba, 0x68, 0x25),
                b'o' => Color32::from_rgb(0xc1, 0x82, 0x48),
                b'r' => Color32::from_rgb(0x74, 0x3f, 0x2b),
                b'R' => Color32::from_rgb(0xec, 0x51, 0x45),
                b'X' => Color32::from_rgb(0x88, 0x55, 0x39),
                _ => unreachable!("unknown icon color"),
            };
            let min = origin + vec2(x as f32, y as f32) * step;
            mesh.add_colored_rect(
                Rect::from_min_max(
                    (min / scale).to_pos2(),
                    ((min + Vec2::splat(step)) / scale).to_pos2(),
                ),
                color,
            );
        }
    }
    p.add(Shape::mesh(mesh));
}

#[test]
fn catalog_icons_are_distinct_and_centered() {
    use crate::config_editor::{Tool::*, ToolScreen::*};
    let mut seen = std::collections::HashSet::new();
    for tool in [
        Recipes,
        Unifier,
        Startup,
        Viewer,
        Tags,
        Worldgen,
        Quests,
        Stages,
        Dialog(Patchouli),
        Dialog(Advancements),
        Dialog(WorldRules),
        Dialog(StarterKit),
        Dialog(Trades),
        Loot,
    ] {
        let rows = tool_pixels(tool);
        assert!(seen.insert(rows));
        assert!((12..=14).contains(&rows.len()));
        let mut bounds = Rect::NOTHING;
        for (y, row) in rows.iter().enumerate() {
            for (x, &cell) in row.iter().enumerate() {
                if cell != b'.' {
                    bounds.extend_with(pos2(x as f32, y as f32));
                }
            }
        }
        assert!((bounds.center().x - 6.5).abs() <= 1.);
        assert!((bounds.center().y - (rows.len() - 1) as f32 * 0.5).abs() <= 1.);
    }
}

/// Sprites are centered on a 16 by 16 physical pixel grid.
pub fn paint_sprite(p: &Painter, slot: Rect, name: &str) {
    let rows: &[&[u8; 16]] = match name {
        "item" => &[
            b"......WWWW......",
            b".....WCCCCW.....",
            b"....WCCCCCCW....",
            b"...WCCBBBBBBW...",
            b"..WCCBBBBBBbbb..",
            b"..WBBBBBBbbbbW..",
            b"..WbbbWWWbbbWW..",
            b"...WWWWCCWWWb...",
            b"....WCCBBbbb....",
            b".....WBBbbb.....",
            b"......Wbbb......",
            b".......WW.......",
        ],
        "checkmark" => &[
            b"............MM..",
            b"...........MME..",
            b"..........MMEe..",
            b".........MMEe...",
            b"........MMEe....",
            b"..MM...MMEe.....",
            b"..EMM.MMEe......",
            b"...EMMMEe.......",
            b"....EMEe........",
            b".....ee.........",
        ],
        "kill" => &[
            b"............WW..",
            b"...........WCW..",
            b"..........WCBS..",
            b".........WCBS...",
            b"........WCBS....",
            b"...G...WCBS.....",
            b"...YG.WCBS......",
            b"....YGCBs.......",
            b".....YGs........",
            b"....o.YG........",
            b"...o...G........",
            b"..G.............",
        ],
        "dimension" => &[
            b"..ssssssssssss..",
            b"..sSSsssssssSs..",
            b"..ssPppPPppPss..",
            b"..sspPpppPPpss..",
            b"..ssppPPppPpss..",
            b"..ssPpppPppPss..",
            b"..ssppPppPPpss..",
            b"..sspPPppppPss..",
            b"..ssPpppPPppss..",
            b"..ssppPPppPpss..",
            b"..sSSsssssssSs..",
            b"..ssssssssssss..",
        ],
        "biome" => &[
            b"......SSSS......",
            b"....SSssssSS....",
            b"...Ss.....RsS...",
            b"...S.....RR.S...",
            b"..Ss....RR..sS..",
            b"..Ss...WR...sS..",
            b"..Ss..BW....sS..",
            b"..Ss.BB.....sS..",
            b"...SBB......S...",
            b"...SB......sS...",
            b"....SSssssSS....",
            b"......SSSS......",
        ],
        "structure" => &[
            b"..RRRRRsRRRRRs..",
            b"..RooRXsRoooXs..",
            b"..XXXXXsXXXXXs..",
            b"..ssssssssssss..",
            b"..RRsRRRRRRsRR..",
            b"..oXsRooooXsRo..",
            b"..XXsXXXXXXsXX..",
            b"..ssssssssssss..",
            b"..RRRRRsRRRRRs..",
            b"..RooRXsRoooXs..",
            b"..XXXXXsXXXXXs..",
        ],
        "advancement" => &[
            b"....rrrrrrrrr...",
            b"...rRRRRRRRRX...",
            b"..rYRRRWWRRRX...",
            b"..rYRRWWWWRRX...",
            b"..rYRRRWWRRRX...",
            b"..rYRRRRRRRRX...",
            b"..rYRRRRRRRRX...",
            b"..rYRRRRRRRRX...",
            b"..rrrrrrrrrrX...",
            b"..rWWWWWWWWWs...",
            b"..rSSSRRSSSSs...",
            b"...rrrRRrrrrr...",
        ],
        "xp" => &[
            b"......oooo......",
            b"......XggX......",
            b"......W..S......",
            b"......W..S......",
            b".....W....S.....",
            b"....W......S....",
            b"...W..MMMM..S...",
            b"...W.MMMEEMMS...",
            b"...WMMEEYYEES...",
            b"...SEEEEYEEeS...",
            b"....Seeeeees....",
            b".....SSSSSs.....",
        ],
        "fluid" => &[
            b"....SSSSSSSS....",
            b"...SCCCCCCCCs...",
            b"..WSBBBBBBBBsW..",
            b"..SWbbbbbbbbsS..",
            b"..SWSSSSSSSSsS..",
            b"...WSSSSSssss...",
            b"...SWSSSSssss...",
            b"...SWSSSSssss...",
            b"....WSSSssss....",
            b"....WSSSssss....",
            b"....SSssssss....",
            b".....ssssss.....",
        ],
        "location" => &[
            b"......RRRR......",
            b".....RYYRRRX....",
            b"....RYYRRRRRX...",
            b"....RRR...RRX...",
            b"....RRR...RRX...",
            b"....RRR...RRX...",
            b"....XRRRRRRRX...",
            b".....XRRRRRX....",
            b"......XRRRX.....",
            b".......XRX......",
            b".......XX.......",
            b"........X.......",
        ],
        "observation" => &[
            b"......SSSS......",
            b"....SSWWWWSS....",
            b"...SWWBBBBWWS...",
            b"..SWWBCbbBBWWW..",
            b"..WWWBBbbBBWWW..",
            b"..SWWBBBBBBWWs..",
            b"...sWWBBBBWWs...",
            b"....ssWWWWss....",
            b"......ssss......",
        ],
        "interaction" => &[
            b".....YY.........",
            b".....YG.........",
            b".....YG.........",
            b".....YGYY.......",
            b".....YGYYGYY....",
            b".....YGYYGYYGY..",
            b"..YY.YGYYGYYGG..",
            b"..YGGYYYYYYYYG..",
            b"...YGYYYYYYYGg..",
            b"....GYYYYYYGGg..",
            b".....GGGGGGGg...",
            b"......gggggg....",
        ],
        "stat" => &[
            b"...........MM...",
            b"...........ME...",
            b"...........ME...",
            b".......YY..ME...",
            b".......YG..ME...",
            b".......YG..ME...",
            b"...CC..YG..ME...",
            b"...CB..YG..ME...",
            b"...CB..YG..ME...",
            b"...Cb..Yg..Me...",
            b"..SSSSSSSSSSSS..",
            b"..ssssssssssss..",
        ],
        "gamestage" => &[
            b"....YY..........",
            b"...GYYG.........",
            b"....oRRRRR......",
            b"....oRRRRRRRRR..",
            b"....oRRRRRRRRX..",
            b"....oRRRRRRRX...",
            b"....oRRRRRRRRX..",
            b"....o....XXXXX..",
            b"....o...........",
            b"....o...........",
            b"....o...........",
            b"...ggg..........",
        ],
        "forge_energy" => &[
            b"........YYYY....",
            b".......YYYYG....",
            b"......YYYYG.....",
            b".....YYYG.......",
            b"....YYYG........",
            b"...YYYYYYYYYY...",
            b"...GGGGGYYYG....",
            b".......YYYG.....",
            b"......YYYG......",
            b".....YYYG.......",
            b"....YYG.........",
            b"....G...........",
        ],
        "custom" => &[
            b"......PPPP......",
            b"....PPWWWWPP....",
            b"...PPW....WPP...",
            b"...pp.....WPP...",
            b".........WPP....",
            b"........WPP.....",
            b".......WP.......",
            b".......pp.......",
            b".......PP.......",
            b".......PP.......",
        ],
        "ore" => &[
            b".......SS.......",
            b".......SS.......",
            b"....SSSssSSS....",
            b"..SSssCCBBssSS..",
            b"..S.CCssssBB.s..",
            b"..Ss..SSSS..ss..",
            b"..S.SS..s.ss.s..",
            b"..SBB...s..B.s..",
            b"..SCB...s.CB.s..",
            b"..S..CC.s....s..",
            b"..SS.BB.s...ss..",
            b"....SS..s.ss....",
            b"......SSss......",
        ],
        "farmer" => &[
            b".......YY.......",
            b".......YG.Y.....",
            b"....YY.YG.GG....",
            b".....GGYG.G.....",
            b".....YGGGG......",
            b"....YYGGG.......",
            b"....GGGG........",
            b"...YYGG.........",
            b"...GGG..........",
            b"...G............",
            b"..G.............",
        ],
        "armorer" => &[
            b"....SS....SS....",
            b"...SWWs..sWWS...",
            b"..SWSSSSSSSSSs..",
            b"..SSSSSSSSSSss..",
            b"..SsSSSSSSSsss..",
            b"....SSSSSSss....",
            b"....SSSSSSss....",
            b"....SSSSSSss....",
            b"....SSSSSSss....",
            b"....ssssssss....",
        ],
        "toolsmith" => &[
            b"....SSSSSSSS....",
            b"...WWSSSSSSSs...",
            b"..SS...o....ss..",
            b".......o........",
            b".......o........",
            b".......o........",
            b".......o........",
            b".......o........",
            b".......o........",
            b".......r........",
            b".......r........",
        ],
        "fletcher" => &[
            b"...........WW...",
            b"..........WWW...",
            b".........SSWW...",
            b"........o.......",
            b".......o........",
            b"......o.........",
            b"....Co..........",
            b"...Coo..........",
            b"..CooB..........",
            b"....B...........",
        ],
        _ => return,
    };
    paint_cells(
        p,
        slot,
        rows,
        (slot.width().min(slot.height()) * p.pixels_per_point() / 16.)
            .floor()
            .max(1.),
    );
}
