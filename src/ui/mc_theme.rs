use eframe::egui::*;

pub const BUTTON_HEIGHT: f32 = 32.;
pub const ACTION_HEIGHT: f32 = 36.;
pub const ROW_HEIGHT: f32 = 34.;
pub const BUTTON_PADDING: Vec2 = vec2(12., 7.);
pub const ACCENT: Color32 = Color32::from_rgb(82, 165, 53);
pub const GOLD: Color32 = Color32::from_rgb(217, 180, 58);
pub const BG_DEEP: Color32 = Color32::from_rgb(18, 20, 23);
pub const BG_PANEL: Color32 = Color32::from_rgb(42, 44, 50);
pub const BG_CARD: Color32 = Color32::from_rgb(52, 55, 61);
pub const BORDER_DARK: Color32 = Color32::from_rgb(20, 21, 24);
const LOW: Color32 = Color32::from_rgb(10, 11, 13);
const HIGH: Color32 = Color32::from_rgb(45, 49, 57);
pub const EDGE: Color32 = Color32::from_rgb(93, 98, 106);
pub const GRAY: Color32 = Color32::from_rgb(60, 63, 69);
const GREEN: Color32 = Color32::from_rgb(60, 133, 39);
const RED: Color32 = Color32::from_rgb(184, 59, 59);

pub fn visuals(light: bool) -> Visuals {
    let mut v = if light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.popup_shadow = Shadow::NONE;
    v.window_shadow = Shadow::NONE;
    if !light {
        v.panel_fill = BG_PANEL;
        v.window_fill = BG_PANEL;
        v.window_stroke = Stroke::new(1_f32, BORDER_DARK);
        v.extreme_bg_color = BG_DEEP;
        v.faint_bg_color = BG_CARD;
        v.weak_text_color = Some(Color32::from_gray(183));
    }
    v.selection.bg_fill = GREEN;
    v.selection.stroke.color = Color32::WHITE;
    for (w, fill) in [
        (&mut v.widgets.noninteractive, BG_PANEL),
        (&mut v.widgets.inactive, GRAY),
        (&mut v.widgets.hovered, EDGE),
        (&mut v.widgets.active, HIGH),
        (&mut v.widgets.open, GREEN),
    ] {
        w.corner_radius = CornerRadius::ZERO;
        w.expansion = 0.;
        if !light {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1_f32, BORDER_DARK);
            w.fg_stroke.color = Color32::WHITE;
        }
    }
    v
}

fn pixel() -> FontFamily {
    FontFamily::Name("Tiny5".into())
}
fn fonts(all: bool) -> FontDefinitions {
    let mut f = FontDefinitions::default();
    for (name, data) in [
        ("Tiny5", include_bytes!("../../assets/Tiny5.ttf").as_slice()),
        ("Onest", include_bytes!("../../assets/Onest.ttf").as_slice()),
    ] {
        f.font_data
            .insert(name.into(), FontData::from_static(data).into());
    }
    let mut names = f.families[&FontFamily::Proportional].clone();
    names.insert(0, "Onest".into());
    names.insert(0, "Tiny5".into());
    f.families.insert(pixel(), names.clone());
    if !all {
        names.remove(0);
    }
    f.families.insert(FontFamily::Proportional, names);
    f
}

pub fn apply(ctx: &Context, light: bool, all: bool) {
    ctx.set_fonts(fonts(all));
    ctx.set_visuals(visuals(light));
    ctx.style_mut(|s| {
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Heading, FontId::new(22., pixel()));
        s.spacing.item_spacing = vec2(8., 5.);
        s.spacing.button_padding = BUTTON_PADDING;
    });
}

pub fn slate(ui: &Ui, r: Rect) {
    if !ui.visuals().dark_mode {
        ui.painter().rect_filled(r, 0, Color32::WHITE);
        return;
    }
    let texture = ui
        .ctx()
        .data_mut(|d| d.get_temp::<TextureHandle>(Id::new("deepslate")));
    let texture = texture.unwrap_or_else(|| {
        let mut tile = ColorImage::filled([64, 64], BG_DEEP);
        let mut seed = 73u32;
        for y in 0..64 {
            let mut band = 0;
            for x in 0..64 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if x % 4 == 0 {
                    band = ((seed >> 24) % 6) as u8;
                }
                let n = 20 + band + ((seed >> 16) % 4) as u8;
                tile[(x, y)] = Color32::from_rgb(n, n + 2, n + 6);
            }
        }
        let t = ui
            .ctx()
            .load_texture("deepslate", tile, TextureOptions::NEAREST_REPEAT);
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("deepslate"), t.clone()));
        t
    });
    ui.painter().image(
        texture.id(),
        r,
        Rect::from_min_size(Pos2::ZERO, r.size() / 192.),
        Color32::WHITE,
    );
}

pub fn mc_panel_frame(ui: &Ui) -> Frame {
    Frame::group(ui.style()).fill(ui.visuals().panel_fill)
}

fn edges(r: Rect, a: Color32, b: Color32) -> [Shape; 4] {
    let x = vec2(2., r.height());
    let y = vec2(r.width(), 2.);
    [
        (r.min, x, a),
        (r.min, y, a),
        (r.right_top() - vec2(2., 0.), x, b),
        (r.left_bottom() - vec2(0., 2.), y, b),
    ]
    .map(|(pos, size, c)| Shape::rect_filled(Rect::from_min_size(pos, size), 0, c))
}
pub fn bevel(p: &Painter, r: Rect, a: Color32, b: Color32) {
    p.extend(edges(r, a, b));
}
pub fn mc_slot(p: &Painter, r: Rect, hover: bool, selected: bool) {
    p.rect_filled(r, 0, if hover { HIGH } else { BG_DEEP });
    bevel(p, r, LOW, HIGH);
    if selected || hover {
        p.rect_stroke(
            r,
            0,
            Stroke::new(2_f32, if selected { GOLD } else { ACCENT }),
            StrokeKind::Inside,
        );
    }
}

pub fn button_face(p: &Painter, r: Rect, response: &Response, color: Color32, selected: bool) {
    let pressed = response.is_pointer_button_down_on();
    let fill = if !response.enabled() {
        HIGH
    } else if pressed {
        if color == GREEN {
            Color32::from_rgb(46, 106, 30)
        } else {
            color.gamma_multiply(0.78)
        }
    } else if response.hovered() {
        if color == GREEN {
            Color32::from_rgb(77, 158, 52)
        } else {
            color.lerp_to_gamma(Color32::WHITE, 0.12)
        }
    } else {
        color
    };
    p.rect(
        r,
        0,
        fill,
        Stroke::new(
            1_f32,
            if selected || response.has_focus() {
                GOLD
            } else {
                LOW
            },
        ),
        StrokeKind::Inside,
    );
    let light = fill.lerp_to_gamma(Color32::WHITE, 0.24);
    let dark = fill.gamma_multiply(0.52);
    let (a, b) = if pressed {
        (dark, light)
    } else {
        (light, dark)
    };
    bevel(p, r.shrink(1.), a, b);
}
pub struct McButton<'a> {
    label: &'a str,
    color: Color32,
    min: Vec2,
    selected: bool,
    back: bool,
    fit: bool,
}
pub fn mc_button(label: &str) -> McButton<'_> {
    McButton {
        label,
        color: GRAY,
        min: Vec2::ZERO,
        selected: false,
        back: false,
        fit: false,
    }
}
impl McButton<'_> {
    pub fn action(self) -> Self {
        self.min_size(vec2(0., ACTION_HEIGHT))
    }
    pub fn fit(mut self, width: f32) -> Self {
        self.fit = true;
        self.min = vec2(width, ACTION_HEIGHT);
        self
    }
    pub fn emerald(mut self) -> Self {
        self.color = GREEN;
        self
    }
    pub fn red(mut self) -> Self {
        self.color = RED;
        self
    }
    pub fn selected(mut self, value: bool) -> Self {
        self.selected = value;
        if value {
            self.color = GREEN;
        }
        self
    }
    pub fn min_size(mut self, min: Vec2) -> Self {
        self.min = min;
        self
    }
}
impl Widget for McButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let padding = if self.fit {
            vec2(5., 2.)
        } else {
            BUTTON_PADDING
        };
        let icon = if self.back { 20. } else { 0. };
        let width = if self.fit {
            (self.min.x - 2. * padding.x).max(1.)
        } else if ui.wrap_mode() == TextWrapMode::Wrap {
            (ui.available_width() - 2. * padding.x - icon).max(1.)
        } else {
            f32::INFINITY
        };
        let mut job = epaint::text::LayoutJob::simple(
            self.label.into(),
            TextStyle::Button.resolve(ui.style()),
            Color32::WHITE,
            width,
        );
        if self.fit {
            // Preserve a second line for long actions in narrow recipe columns.
            if ui
                .painter()
                .layout_no_wrap(
                    self.label.into(),
                    TextStyle::Button.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x
                > width
            {
                job.sections[0].format.font_id.size = 12.;
                job.wrap.max_rows = 2;
            } else {
                job.wrap.max_rows = 1;
            }
            job.wrap.break_anywhere = false;
        }
        let text = ui.painter().layout_job(job);
        let size = if self.fit {
            self.min
        } else {
            (text.size() + padding * 2. + vec2(icon, 0.))
                .max(self.min)
                .max(vec2(0., BUTTON_HEIGHT))
        };
        let (r, response) = ui.allocate_at_least(size, Sense::click());
        let response = if text.elided {
            response.on_hover_text(self.label)
        } else {
            response
        };
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        if ui.is_rect_visible(r) {
            let p = ui.painter();
            button_face(p, r, &response, self.color, self.selected);
            if self.back {
                crate::design::paint_back(
                    p,
                    Rect::from_center_size(r.left_center() + vec2(19., 0.), Vec2::splat(14.)),
                    Color32::WHITE,
                );
            }
            let pos = r.center() + vec2(icon / 2., 0.) - text.size() / 2.
                + Vec2::splat(if response.is_pointer_button_down_on() {
                    1.
                } else {
                    0.
                });
            p.galley_with_override_text_color(pos + Vec2::splat(1.), text.clone(), LOW);
            p.galley(pos, text, Color32::WHITE);
        }
        response
    }
}
pub fn choice<T: PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    target: T,
    label: impl AsRef<str>,
) -> Response {
    let mut response = ui.add(mc_button(label.as_ref()).selected(*value == target));
    if response.clicked() && *value != target {
        *value = target;
        response.mark_changed();
    }
    response
}

pub fn dialog_frame() -> Frame {
    Frame::new()
        .fill(BG_PANEL)
        .stroke(Stroke::new(2_f32, BORDER_DARK))
        .inner_margin(16)
}
pub fn dialog(id: Id) -> Modal {
    Modal::new(id).frame(dialog_frame())
}

// Route the breadcrumb through the tool's own back handler, including dirty checks.
pub fn request_back(ctx: &Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(Id::new("tools_back"), pass));
}
pub fn back(ui: &mut Ui, t: &crate::Text, enabled: bool) -> bool {
    let mut button = mc_button(t.tool_back);
    button.back = true;
    back_response(ui.add_enabled(enabled, button))
}
pub fn back_response(response: Response) -> bool {
    let pass = response.ctx.cumulative_pass_nr();
    let requested = response
        .ctx
        .data_mut(|d| d.remove_temp::<u64>(Id::new("tools_back")))
        == Some(pass);
    response.clicked() || (response.enabled() && requested)
}

// egui paints built-in popups and text edits itself. Decorate their backgrounds
// in place so the original clipping, text order and hit boxes stay intact.
fn mc_tooltip(r: Rect) -> Shape {
    Shape::Vec(vec![
        Shape::rect_filled(r, 0, Color32::from_rgb(16, 0, 16)),
        Shape::rect_stroke(
            r,
            0,
            Stroke::new(1_f32, Color32::from_rgb(22, 2, 43)),
            StrokeKind::Inside,
        ),
        Shape::rect_stroke(
            r.shrink(1.),
            0,
            Stroke::new(1_f32, Color32::from_rgb(46, 5, 99)),
            StrokeKind::Inside,
        ),
    ])
}
fn decorate(shape: &mut Shape, tooltip: bool) {
    match shape {
        Shape::Vec(shapes) => {
            for child in shapes {
                decorate(child, tooltip)
            }
        }
        Shape::Rect(rect)
            if rect.rect.width() >= 10. && rect.rect.height() >= 10. && rect.brush.is_none() =>
        {
            rect.corner_radius = CornerRadius::ZERO;
            if tooltip && rect.fill == BG_PANEL {
                *shape = mc_tooltip(rect.rect);
            } else if rect.fill == BG_DEEP && rect.stroke.width > 0. {
                let r = rect.rect;
                let mut shapes = vec![std::mem::replace(shape, Shape::Noop)];
                shapes.extend(edges(r, LOW, HIGH));
                *shape = Shape::Vec(shapes);
            }
        }
        _ => {}
    }
}
pub fn install(ctx: &Context) {
    ctx.on_end_pass(
        "mc_frames",
        std::sync::Arc::new(|ctx| {
            let layers = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
            ctx.graphics_mut(|g| {
                for id in layers {
                    if let Some(list) = g.get_mut(id) {
                        for i in 0..list.next_idx().0 {
                            list.mutate_shape(layers::ShapeIdx(i), |s| {
                                decorate(&mut s.shape, id.order == Order::Tooltip)
                            });
                        }
                    }
                }
            });
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn button_dimensions() {
        let ctx = Context::default();
        apply(&ctx, false, false);
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                assert_eq!(ui.spacing().button_padding, vec2(12., 7.));
                let normal = ui.add(mc_button("Кнопка")).rect;
                assert!((30.0..=34.0).contains(&normal.height()));
                assert_eq!(ui.add(mc_button("Verify").action()).rect.height(), 36.);
                assert_eq!(
                    ui.add(mc_button("Удалить рецепт из игры").fit(100.))
                        .rect
                        .size(),
                    vec2(100., 36.)
                );
                assert_eq!(ROW_HEIGHT, 34.);
            });
        });
    }
    #[test]
    fn palette() {
        let v = visuals(false);
        assert_eq!(v.panel_fill, Color32::from_rgb(42, 44, 50));
        assert_eq!(v.text_edit_bg_color(), Color32::from_rgb(18, 20, 23));
        assert_eq!(v.widgets.inactive.bg_fill, Color32::from_rgb(60, 63, 69));
        for v in [v, visuals(true)] {
            assert_eq!(v.window_corner_radius, CornerRadius::ZERO);
            assert_eq!(v.menu_corner_radius, CornerRadius::ZERO);
            for w in [
                v.widgets.noninteractive,
                v.widgets.inactive,
                v.widgets.hovered,
                v.widgets.active,
                v.widgets.open,
            ] {
                assert_eq!(w.corner_radius, CornerRadius::ZERO);
            }
        }
    }
    #[test]
    fn embedded_latin_and_cyrillic() {
        for name in ["Tiny5", "Onest"] {
            let mut f = fonts(false);
            f.families
                .insert(FontFamily::Proportional, vec![name.into()]);
            let ctx = Context::default();
            ctx.set_fonts(f);
            let _ = ctx.run(Default::default(), |ctx| {
                let alphabet = concat!(
                    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
                    "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ",
                    "абвгдеёжзийклмнопрстуфхцчшщъыьэюя"
                );
                let id = FontId::proportional(16.);
                assert!(ctx.fonts_mut(|f| f.has_glyphs(&id, alphabet)), "{name}");
            });
        }
    }
    #[test]
    fn default_headings_only() {
        let settings = crate::settings::Settings::default();
        assert!(!settings.pixel_everywhere);
        let f = fonts(settings.pixel_everywhere);
        assert_eq!(f.families[&FontFamily::Proportional][0], "Onest");
        assert_eq!(f.families[&pixel()][0], "Tiny5");
    }
    #[test]
    fn switch_modes() {
        let ctx = Context::default();
        for all in [false, true, false] {
            apply(&ctx, false, all);
            let _ = ctx.run(Default::default(), |ctx| {
                let style = ctx.style();
                assert_eq!(
                    TextStyle::Button.resolve(&style).family,
                    FontFamily::Proportional
                );
                assert_eq!(TextStyle::Heading.resolve(&style).family, pixel());
                ctx.fonts_mut(|f| {
                    let width = |f: &mut epaint::text::FontsView<'_>, family| {
                        f.glyph_width(&FontId::new(32., family), 'Ж')
                    };
                    let p = width(f, pixel());
                    assert_eq!(width(f, FontFamily::Proportional) == p, all);
                });
            });
        }
    }
}
