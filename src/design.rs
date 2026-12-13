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

pub fn logo_emblem(painter: &Painter, center: Pos2, size: f32) {
    let r = size * 0.5;
    let hex: Vec<Pos2> = (0..6)
        .map(|i| {
            let angle = std::f32::consts::FRAC_PI_6 + (i as f32) * std::f32::consts::FRAC_PI_3;
            pos2(center.x + r * angle.cos(), center.y + r * angle.sin())
        })
        .collect();
    painter.add(Shape::convex_polygon(
        hex,
        Color32::from_rgb(76, 58, 165),
        Stroke::new(1.4_f32, ACCENT),
    ));
    let inner = r * 0.45;
    painter.line_segment(
        [center, pos2(center.x, center.y + inner * 1.4)],
        Stroke::new(1.4_f32, Color32::WHITE),
    );
    painter.line_segment(
        [center, pos2(center.x - inner * 1.2, center.y - inner * 0.7)],
        Stroke::new(1.4_f32, Color32::WHITE),
    );
    painter.line_segment(
        [center, pos2(center.x + inner * 1.2, center.y - inner * 0.7)],
        Stroke::new(1.4_f32, Color32::WHITE),
    );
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
    // Tiny lock icon on the right
    let lock_origin = pos2(r.right() - 18., r.center().y - 5.);
    let lock_stroke = Stroke::new(1.1_f32, sub_color);
    ui.painter().rect_stroke(
        Rect::from_min_size(lock_origin + vec2(0., 4.), vec2(8., 6.)),
        1,
        lock_stroke,
        StrokeKind::Inside,
    );
    ui.painter().line_segment(
        [lock_origin + vec2(2., 4.), lock_origin + vec2(2., 1.)],
        lock_stroke,
    );
    ui.painter().line_segment(
        [lock_origin + vec2(2., 1.), lock_origin + vec2(6., 1.)],
        lock_stroke,
    );
    ui.painter().line_segment(
        [lock_origin + vec2(6., 1.), lock_origin + vec2(6., 4.)],
        lock_stroke,
    );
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
