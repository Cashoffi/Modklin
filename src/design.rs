use crate::Page;
use eframe::egui::*;

pub const ACCENT: Color32 = Color32::from_rgb(124, 93, 250);
pub const BG_DEEP: Color32 = Color32::from_rgb(17, 19, 23);
pub const BG_PANEL: Color32 = Color32::from_rgb(23, 26, 33);
pub const BG_CARD: Color32 = Color32::from_rgb(27, 30, 38);
pub const BORDER_DARK: Color32 = Color32::from_rgb(44, 51, 62);

pub fn visuals(light: bool) -> Visuals {
    let mut v = if light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    if light {
        v.panel_fill = Color32::WHITE;
        v.extreme_bg_color = Color32::from_gray(245);
        v.faint_bg_color = Color32::from_gray(236);
    } else {
        v.panel_fill = BG_PANEL;
        v.extreme_bg_color = BG_DEEP;
        v.faint_bg_color = BG_CARD;
        v.weak_text_color = Some(Color32::from_rgb(142, 148, 160));
        v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(229, 231, 235);
        v.widgets.inactive.fg_stroke.color = Color32::from_rgb(229, 231, 235);
        v.widgets.inactive.bg_fill = BG_CARD;
        v.widgets.inactive.weak_bg_fill = BG_CARD;
        v.widgets.hovered.bg_fill = Color32::from_rgb(34, 38, 48);
        v.widgets.active.bg_fill = Color32::from_rgb(41, 46, 58);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_DARK);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_DARK);
    }
    v.selection.bg_fill = ACCENT;
    v.selection.stroke.color = Color32::WHITE;
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = 6.into();
        w.expansion = 0.;
    }
    v
}

pub fn apply_theme(context: &Context, light: bool) {
    context.set_visuals(visuals(light));
    context.style_mut(|style| {
        for key in [TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(key, FontId::proportional(14.));
        }
        style.spacing.item_spacing = vec2(8., 5.);
        style.spacing.button_padding = vec2(10., 5.);
    });
}

pub fn surface(ui: &Ui) {
    let r = ui.max_rect().expand(20.);
    let radius = CornerRadius {
        nw: 10,
        ..Default::default()
    };
    let edge = if ui.visuals().dark_mode {
        Color32::from_white_alpha(20)
    } else {
        Color32::from_black_alpha(20)
    };
    ui.painter().rect_filled(r, radius, ui.visuals().panel_fill);
    // Clip the bottom and right strokes beyond the viewport.
    ui.painter().rect_stroke(
        Rect::from_min_max(r.min, r.max + vec2(2., 2.)),
        radius,
        Stroke::new(1.0_f32, edge),
        StrokeKind::Inside,
    );
}

pub fn group(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.add_space(10.);
        ui.label(
            RichText::new(label)
                .size(11.)
                .color(Color32::from_rgb(92, 92, 96)),
        );
    });
}

pub fn navigation(ui: &mut Ui, page: &mut Page, target: Page, label: &str) {
    let active = *page == target;
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    let v = ui.visuals();
    if active {
        ui.painter().rect_filled(r, 7, v.faint_bg_color);
        let bar = Rect::from_min_size(r.min + vec2(0., 6.), vec2(3., r.height() - 12.));
        ui.painter().rect_filled(bar, 2, ACCENT);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(r, 7, v.faint_bg_color);
    }
    let color = if active {
        v.strong_text_color()
    } else {
        v.text_color()
    };
    let icon_color = if active { ACCENT } else { v.weak_text_color() };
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
        FontId::proportional(14.),
        color,
    );
    if response.clicked() {
        *page = target;
    }
}

pub fn navigation_locked(ui: &mut Ui, target: Page, label: &str, subtitle: &str) {
    let (r, _response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    let muted = Color32::from_rgb(100, 106, 118);
    let sub_color = Color32::from_rgb(78, 84, 96);
    icon(
        ui.painter(),
        target,
        r.left_center() + vec2(12., -12.),
        Stroke::new(1.2_f32, muted),
    );
    ui.painter().text(
        pos2(r.left() + 38., r.top() + 13.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        muted,
    );
    ui.painter().text(
        pos2(r.left() + 38., r.top() + 29.),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(10.5),
        sub_color,
    );
    let lock_rect = Rect::from_min_size(pos2(r.right() - 20., r.center().y - 6.), vec2(12., 12.));
    paint_lock(ui.painter(), lock_rect, sub_color);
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
        Page::Gameplay => {
            p.add(Shape::closed_line(
                vec![pt(8., 1.5), pt(14.5, 5.), pt(8., 8.5), pt(1.5, 5.)],
                s,
            ));
            line(pt(1.5, 8.5), pt(8., 12.));
            line(pt(8., 12.), pt(14.5, 8.5));
            line(pt(1.5, 11.5), pt(8., 15.));
            line(pt(8., 15.), pt(14.5, 11.5));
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

fn status_text(project: &crate::Project, text: &crate::Text) -> String {
    let count = project
        .files
        .iter()
        .filter(|file| file.enabled == Some(true))
        .count();
    let mut parts = Vec::new();
    if let Some(version) = &project.minecraft {
        parts.push(format!("Minecraft {version}"));
    }
    if let Some(loader) = &project.loader {
        parts.push(loader.clone());
    }
    parts.push(format!("{}: {count}", text.enabled_files));
    parts.join(" · ")
}

pub fn status_bar(context: &Context, project: Option<&crate::Project>, text: &crate::Text) {
    TopBottomPanel::bottom("project_status")
        .exact_height(26.)
        .show_separator_line(false)
        .frame(Frame::new().fill(context.style().visuals.extreme_bg_color))
        .show(context, |ui| {
            let r = ui.max_rect();
            let edge = if ui.visuals().dark_mode {
                Color32::from_white_alpha(15)
            } else {
                Color32::from_black_alpha(15)
            };
            ui.painter()
                .hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0_f32, edge));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.);
                let line = if let Some(project) = project {
                    status_text(project, text)
                } else {
                    format!(
                        "Modklin v{} · {}",
                        env!("CARGO_PKG_VERSION"),
                        text.status_waiting
                    )
                };
                ui.add(Label::new(RichText::new(line).size(11.).weak()).truncate());
            });
        });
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

pub fn paint_undo(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.4_f32, color);
    p.line_segment(
        [o + vec2(3.5 * u, 6. * u), o + vec2(6.5 * u, 3. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(3.5 * u, 6. * u), o + vec2(6.5 * u, 9. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(3.5 * u, 6. * u), o + vec2(10.5 * u, 6. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(10.5 * u, 6. * u), o + vec2(12.5 * u, 8. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(12.5 * u, 8. * u), o + vec2(12.5 * u, 11. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(12.5 * u, 11. * u), o + vec2(10.5 * u, 13. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(10.5 * u, 13. * u), o + vec2(6. * u, 13. * u)],
        stroke,
    );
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

pub fn paint_eraser(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.3_f32, color);
    p.add(Shape::closed_line(
        vec![
            o + vec2(2.5 * u, 10.5 * u),
            o + vec2(8.5 * u, 4. * u),
            o + vec2(13.5 * u, 8.5 * u),
            o + vec2(9. * u, 13. * u),
            o + vec2(4.5 * u, 13. * u),
        ],
        stroke,
    ));
    p.line_segment(
        [o + vec2(5.5 * u, 7.5 * u), o + vec2(10.5 * u, 11.5 * u)],
        stroke,
    );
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

pub fn paint_pipette(p: &Painter, rect: Rect, color: Color32) {
    let (o, s) = square_in(rect);
    let u = s / 16.;
    let stroke = Stroke::new(1.3_f32, color);
    p.line_segment(
        [o + vec2(3. * u, 13. * u), o + vec2(10. * u, 6. * u)],
        stroke,
    );
    p.line_segment(
        [o + vec2(8.5 * u, 4.5 * u), o + vec2(11.5 * u, 7.5 * u)],
        stroke,
    );
    p.circle_stroke(o + vec2(12. * u, 4. * u), 1.8 * u, stroke);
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
