use crate::{
    locale::Text,
    recipe_assets::{Icon, Source},
    recipes::{self, Draft, Error, Kind},
    registry::{Entry, Kind as ResourceKind, Registry},
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Icons = Vec<(String, Option<Icon>)>;

pub enum Action {
    Build,
    Save(String, String),
}

pub struct Availability {
    pub kubejs: bool,
    pub writable: bool,
    pub busy: bool,
}

pub struct RecipeView {
    draft: Draft,
    query: String,
    existing: bool,
    held: Option<String>,
    manual: String,
    filename: String,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
    importing: Option<Receiver<std::io::Result<(String, String)>>>,
    import_failed: bool,
    copied: bool,
}

impl Default for RecipeView {
    fn default() -> Self {
        Self {
            draft: Draft::default(),
            query: String::new(),
            existing: false,
            held: None,
            manual: String::new(),
            filename: "modklin-recipes.js".into(),
            textures: HashMap::new(),
            icons: None,
            importing: None,
            import_failed: false,
            copied: false,
        }
    }
}

fn label(t: &Text, kind: Kind) -> &str {
    match kind {
        Kind::Shaped => t.recipe_shaped,
        Kind::Shapeless => t.recipe_shapeless,
        Kind::Smelting => t.recipe_smelting,
        Kind::Blasting => t.recipe_blasting,
        Kind::Smoking => t.recipe_smoking,
        Kind::Campfire => t.recipe_campfire,
        Kind::Stonecutting => t.recipe_stonecutting,
        Kind::Smithing => t.recipe_smithing,
        Kind::Custom => t.recipe_custom,
    }
}

fn resource<'a>(registry: &'a Registry, id: &str) -> Option<&'a Entry> {
    [ResourceKind::Item, ResourceKind::Block]
        .into_iter()
        .find_map(|kind| {
            let index = registry
                .entries
                .binary_search_by(|entry| (entry.kind, entry.id.as_str()).cmp(&(kind, id)))
                .ok()?;
            registry.entries.get(index)
        })
}

fn bevel(painter: &Painter, rect: Rect, bg: Color32, top: Color32, bottom: Color32, depth: f32) {
    let top_left = rect.left_top();
    let bottom_right = rect.right_bottom();
    painter.rect_filled(rect, 1, bg);
    painter.rect_filled(
        Rect::from_min_size(top_left, vec2(rect.width(), depth)),
        0,
        top,
    );
    painter.rect_filled(
        Rect::from_min_size(top_left, vec2(depth, rect.height())),
        0,
        top,
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(rect.left(), rect.bottom() - depth), bottom_right),
        0,
        bottom,
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(rect.right() - depth, rect.top()), bottom_right),
        0,
        bottom,
    );
}

fn texture_slot(
    ui: &mut Ui,
    t: &Text,
    rect: Rect,
    slot: &mut Option<String>,
    held: &mut Option<String>,
    textures: &HashMap<String, Option<TextureHandle>>,
    role: &str,
) {
    let response = ui.interact(
        rect,
        ui.id()
            .with(("recipe_slot", rect.min.x.to_bits(), rect.min.y.to_bits())),
        Sense::click(),
    );
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, true, slot.as_deref().unwrap_or(role))
    });
    let fill = if response.hovered() || response.has_focus() {
        Color32::from_rgb(143, 141, 156)
    } else {
        Color32::from_rgb(105, 106, 119)
    };
    let painter = ui.painter();
    bevel(
        painter,
        rect,
        fill,
        Color32::from_rgb(66, 65, 77),
        Color32::from_rgb(228, 225, 222),
        2.,
    );
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            0,
            Stroke::new(1.5_f32, crate::design::ACCENT),
            StrokeKind::Inside,
        );
    }
    if let Some(id) = slot.as_deref() {
        if let Some(Some(texture)) = textures.get(id) {
            painter.image(
                texture.id(),
                Rect::from_center_size(rect.center(), Vec2::splat(rect.width() * 0.72)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            let glyph = if id.starts_with('#') {
                "#".to_owned()
            } else {
                id.split_once(':')
                    .map_or(id, |(_, name)| name)
                    .chars()
                    .take(3)
                    .collect::<String>()
                    .to_ascii_uppercase()
            };
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::monospace(13.),
                Color32::WHITE,
            );
        }
    }
    if response.secondary_clicked() {
        *slot = None;
    }
    if response.clicked() {
        if let Some(id) = held {
            if role != t.recipe_output || !id.starts_with('#') {
                *slot = Some(id.clone());
            }
        } else {
            *held = slot.clone();
        }
    }
    response.on_hover_ui(|ui| {
        ui.strong(role);
        if let Some(id) = slot {
            ui.label(id.as_str());
            if !id.starts_with('#') && textures.get(id).is_some_and(Option::is_none) {
                ui.weak(t.recipe_no_icon);
            }
        }
    });
}

fn recipe_result_row(
    ui: &mut Ui,
    t: &Text,
    entry: &Entry,
    icon: Option<&TextureHandle>,
    selected: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
    let name = entry.display_name(t.russian);
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            true,
            selected,
            format!("{name} · {}", entry.id),
        )
    });
    let painter = ui.painter_at(rect);
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 6, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if selected || response.has_focus() {
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0., 5.), vec2(2., 30.)),
            1,
            crate::design::ACCENT,
        );
    }
    let marker = Rect::from_center_size(pos2(rect.left() + 20., rect.center().y), Vec2::splat(27.));
    if let Some(icon) = icon {
        painter.image(
            icon.id(),
            marker,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(marker, 4, ui.visuals().extreme_bg_color);
        if entry.id.starts_with('#') {
            painter.text(
                marker.center(),
                Align2::CENTER_CENTER,
                "#",
                FontId::monospace(14.),
                ui.visuals().weak_text_color(),
            );
        }
    }
    for (value, size, color, y) in [
        (name, 13., ui.visuals().text_color(), rect.top() + 4.),
        (
            entry.id.as_str(),
            11.,
            ui.visuals().weak_text_color(),
            rect.top() + 22.,
        ),
    ] {
        let mut job =
            text::LayoutJob::simple_singleline(value.to_owned(), FontId::proportional(size), color);
        job.wrap.max_width = (rect.width() - 44.).max(0.);
        job.wrap.max_rows = 1;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        painter.galley(pos2(rect.left() + 38., y), galley, color);
    }
    response.on_hover_text(format!("{name}\n{}\n{}", entry.id, entry.source))
}

impl RecipeView {
    fn poll(&mut self, ctx: &Context) {
        if let Some(receiver) = &self.icons {
            match receiver.try_recv() {
                Ok(images) => {
                    self.icons = None;
                    if self.textures.len() + images.len() > 768 {
                        self.textures.clear();
                    }
                    for (id, icon) in images {
                        let texture = icon.map(|icon| {
                            ctx.load_texture(
                                format!("modklin recipe {id}"),
                                ColorImage::from_rgba_unmultiplied(
                                    [icon.width, icon.height],
                                    &icon.rgba,
                                ),
                                TextureOptions::NEAREST,
                            )
                        });
                        self.textures.insert(id, texture);
                    }
                }
                Err(TryRecvError::Disconnected) => self.icons = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.importing {
            match receiver.try_recv() {
                Ok(Ok((id, raw))) => {
                    self.importing = None;
                    self.draft.kind = Kind::Custom;
                    self.draft.id = id;
                    self.draft.replaces = true;
                    self.draft.custom = raw;
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.importing = None;
                    self.import_failed = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn import(&mut self, ctx: &Context, assets: &Source, entry: &Entry) {
        let assets = assets.clone();
        let id = entry.id.clone();
        let source = entry.source.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.importing = Some(receiver);
        self.import_failed = false;
        std::thread::spawn(move || {
            let result = assets.recipe(&source, &id).map(|json| (id, json));
            let _ = sender.send(result);
            ctx.request_repaint();
        });
    }

    fn load_icons(&mut self, ctx: &Context, assets: &Source, visible: Vec<&Entry>) {
        if self.icons.is_some() {
            return;
        }
        let mut seen = HashSet::new();
        let requests: Vec<_> = visible
            .into_iter()
            .filter(|entry| {
                !self.textures.contains_key(&entry.id) && seen.insert(entry.id.as_str())
            })
            .take(32)
            .map(|entry| (entry.id.clone(), entry.source.to_string()))
            .collect();
        if requests.is_empty() {
            return;
        }
        let ctx = ctx.clone();
        let assets = assets.clone();
        let (sender, receiver) = mpsc::channel();
        self.icons = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(assets.icons(requests));
            ctx.request_repaint();
        });
    }

    fn slots(&mut self, ui: &mut Ui, t: &Text) {
        let kind = self.draft.kind;
        let (board, _) =
            ui.allocate_exact_size(vec2(ui.available_width().min(434.), 222.), Sense::hover());
        let painter = ui.painter().clone();
        let base = Color32::from_rgb(200, 197, 196);
        let ink = Color32::from_rgb(52, 49, 61);
        bevel(
            &painter,
            board,
            base,
            Color32::from_rgb(242, 238, 233),
            Color32::from_rgb(116, 109, 119),
            4.,
        );
        painter.rect_stroke(board, 1, Stroke::new(1_f32, ink), StrokeKind::Inside);
        painter.text(
            board.left_top() + vec2(18., 15.),
            Align2::LEFT_TOP,
            label(t, kind),
            FontId::monospace(16.),
            ink,
        );

        let tile = 46.;
        let first = board.left_top() + vec2(22., 52.);
        let y = board.top() + 125.;
        let result = Rect::from_center_size(pos2(board.right() - 54., y), Vec2::splat(61.));
        let end = if matches!(kind, Kind::Shaped | Kind::Shapeless | Kind::Smithing) {
            first.x + 3. * tile + 8.
        } else {
            first.x + tile + 42.
        };
        let center = (result.left() + end) * 0.5;
        let arrow = pos2(center - 16., y);
        let arrow_color = Color32::from_rgb(116, 105, 130);
        painter.rect_filled(
            Rect::from_min_size(arrow + vec2(0., -4.), vec2(23., 8.)),
            0,
            arrow_color,
        );
        painter.add(Shape::convex_polygon(
            vec![
                arrow + vec2(20., -13.),
                arrow + vec2(35., 0.),
                arrow + vec2(20., 13.),
            ],
            arrow_color,
            Stroke::NONE,
        ));

        if matches!(kind, Kind::Shaped | Kind::Shapeless) {
            for (index, slot) in self.draft.ingredients.iter_mut().enumerate() {
                let at = first
                    + vec2(
                        (index % 3) as f32 * (tile + 4.),
                        (index / 3) as f32 * (tile + 4.),
                    );
                texture_slot(
                    ui,
                    t,
                    Rect::from_min_size(at, Vec2::splat(tile)),
                    slot,
                    &mut self.held,
                    &self.textures,
                    t.recipe_ingredient,
                );
            }
        } else if kind == Kind::Smithing {
            for (index, role) in [t.recipe_template, t.recipe_base, t.recipe_addition]
                .into_iter()
                .enumerate()
            {
                let at = pos2(first.x + index as f32 * (tile + 4.), y - tile * 0.5);
                let rect = Rect::from_min_size(at, Vec2::splat(tile));
                texture_slot(
                    ui,
                    t,
                    rect,
                    &mut self.draft.ingredients[index],
                    &mut self.held,
                    &self.textures,
                    role,
                );
                painter.text(
                    rect.center_bottom() + vec2(0., 8.),
                    Align2::CENTER_TOP,
                    role,
                    FontId::proportional(11.),
                    ink,
                );
            }
        } else {
            let rect = Rect::from_center_size(pos2(first.x + 44., y), Vec2::splat(tile));
            texture_slot(
                ui,
                t,
                rect,
                &mut self.draft.ingredients[0],
                &mut self.held,
                &self.textures,
                t.recipe_ingredient,
            );
            if kind.cooking() {
                let origin = rect.center_bottom() + vec2(0., 16.);
                for (offset, height) in [(-8., 8.), (0., 13.), (8., 9.)] {
                    painter.rect_filled(
                        Rect::from_center_size(origin + vec2(offset, 0.), vec2(4., height)),
                        0,
                        Color32::from_rgb(158, 82, 42),
                    );
                }
            }
        }
        texture_slot(
            ui,
            t,
            result,
            &mut self.draft.output,
            &mut self.held,
            &self.textures,
            t.recipe_output,
        );
        painter.text(
            result.center_bottom() + vec2(0., 10.),
            Align2::CENTER_TOP,
            t.recipe_output,
            FontId::proportional(12.),
            ink,
        );
    }

    fn picker(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        assets: &Source,
        busy: bool,
    ) -> (bool, Vec<String>) {
        let mut build = false;
        let mut visible = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.existing, false, t.registry_item);
            ui.selectable_value(&mut self.existing, true, t.recipe_existing);
        });
        if !self.existing {
            ui.weak(t.recipe_place);
            if let Some(id) = &self.held {
                let caption = format!("{} · {id}", t.recipe_held);
                ui.horizontal_wrapped(|ui| {
                    ui.add(Label::new(caption).wrap());
                    if ui
                        .small_button("×")
                        .on_hover_text(t.clear_selection)
                        .clicked()
                    {
                        self.held = None;
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.manual)
                        .hint_text(t.recipe_manual)
                        .desired_width(175.),
                );
                let id = self.manual.trim();
                if ui
                    .add_enabled(
                        recipes::valid_id(id.strip_prefix('#').unwrap_or(id)),
                        Button::new(t.recipe_use_id),
                    )
                    .clicked()
                {
                    self.held = Some(id.into());
                }
            });
        }
        if let Some(registry) = registry {
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text(t.recipe_search_name)
                    .desired_width(ui.available_width()),
            );
            if self.importing.is_some() {
                ui.spinner();
            }
            if self.import_failed {
                ui.colored_label(ui.visuals().error_fg_color, t.recipe_archive_error);
            }
            let needle = crate::item_names::normalize(&self.query);
            let mut ids = HashSet::new();
            let mut matches: Vec<_> = registry
                .entries
                .iter()
                .filter_map(|entry| {
                    let allowed = if self.existing {
                        entry.kind == ResourceKind::Recipe
                    } else {
                        matches!(entry.kind, ResourceKind::Item | ResourceKind::Block)
                            || entry.kind == ResourceKind::Tag
                                && entry.tag_registry.as_deref() == Some("item")
                    };
                    if !allowed {
                        return None;
                    }
                    let score = entry.search_score(&needle)?;
                    ids.insert(entry.id.as_str()).then_some((score, entry))
                })
                .collect();
            if !needle.is_empty() {
                matches.sort_unstable_by(|(a, left), (b, right)| {
                    (a, !left.id.starts_with("minecraft:"), left.id.as_str()).cmp(&(
                        b,
                        !right.id.starts_with("minecraft:"),
                        right.id.as_str(),
                    ))
                });
            }
            if matches.is_empty() {
                ui.weak(t.no_matches);
            }
            ScrollArea::vertical()
                .id_salt(("recipe_results", self.existing, &needle))
                .max_height(344.)
                .show_rows(ui, 40., matches.len(), |ui, range| {
                    for index in range {
                        let entry = matches[index].1;
                        if !self.existing {
                            visible.push(entry.id.clone());
                        }
                        let icon = self.textures.get(&entry.id).and_then(Option::as_ref);
                        let selected = self.held.as_ref() == Some(&entry.id);
                        let clicked = ui
                            .add_enabled_ui(self.importing.is_none(), |ui| {
                                recipe_result_row(ui, t, entry, icon, selected).clicked()
                            })
                            .inner;
                        if clicked {
                            if self.existing {
                                self.import(ui.ctx(), assets, entry);
                            } else {
                                self.held = Some(entry.id.clone());
                            }
                        }
                    }
                });
        } else {
            ui.weak(t.registry_hint);
            build = ui
                .add_enabled(!busy, Button::new(t.registry_build))
                .clicked();
        }
        (build, visible)
    }

    fn fields(&mut self, ui: &mut Ui, t: &Text) {
        ui.horizontal_wrapped(|ui| {
            ui.label(t.recipe_count);
            ui.add(DragValue::new(&mut self.draft.count).range(1..=64));
            if self.draft.kind.cooking() {
                ui.label(t.recipe_experience);
                ui.add(
                    DragValue::new(&mut self.draft.experience)
                        .range(0.0..=1000.)
                        .speed(0.05),
                );
                ui.label(t.recipe_ticks);
                ui.add(DragValue::new(&mut self.draft.ticks).range(1..=1_000_000));
            }
        });
        ui.add(
            TextEdit::singleline(&mut self.draft.id)
                .desired_width(270.)
                .hint_text(t.recipe_id),
        );
        ui.checkbox(&mut self.draft.replaces, t.recipe_replace);
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        assets: &Source,
        availability: Availability,
    ) -> Option<Action> {
        let panel_width = ui.available_width().min(900.);
        let Availability {
            kubejs: has_kubejs,
            writable,
            busy,
        } = availability;
        self.poll(ui.ctx());
        let mut action = None;
        let mut visible = Vec::new();
        ScrollArea::vertical()
            .id_salt("recipe_builder")
            .max_width(panel_width)
            .show(ui, |ui| {
                ui.set_width(panel_width);
                ui.horizontal_wrapped(|ui| {
                    ui.heading(t.recipe_builder);
                    let before = self.draft.kind;
                    ComboBox::from_id_salt("recipe_kind")
                        .selected_text(label(t, before))
                        .show_ui(ui, |ui| {
                            for kind in Kind::ALL {
                                ui.selectable_value(&mut self.draft.kind, kind, label(t, kind));
                            }
                        });
                    if before != self.draft.kind {
                        self.draft.ticks = self.draft.kind.default_ticks();
                    }
                    if ui.button(t.recipe_clear).clicked() {
                        self.draft = Draft::default();
                        self.held = None;
                    }
                });
                ui.separator();
                let mut configure = |this: &mut Self, ui: &mut Ui| {
                    if this.draft.kind == Kind::Custom {
                        ui.label(t.recipe_custom);
                        ScrollArea::both()
                            .id_salt("recipe_json")
                            .max_height(230.)
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::multiline(&mut this.draft.custom)
                                        .code_editor()
                                        .desired_rows(12)
                                        .desired_width(ui.available_width()),
                                );
                            });
                        let ids = template_ids(&this.draft.custom);
                        ui.horizontal_wrapped(|ui| {
                            for id in ids {
                                if let Some(Some(texture)) = this.textures.get(&id) {
                                    ui.add(Image::new((texture.id(), vec2(28., 28.))))
                                        .on_hover_text(&id);
                                }
                                visible.push(id);
                            }
                        });
                    } else {
                        this.slots(ui, t);
                    }
                    this.fields(ui, t);
                };
                let (build, items) = if ui.available_width() >= 675. {
                    ui.columns(2, |cols| {
                        configure(self, &mut cols[0]);
                        Frame::group(cols[1].style())
                            .inner_margin(10)
                            .corner_radius(8)
                            .show(&mut cols[1], |ui| {
                                self.picker(ui, t, registry, assets, busy)
                            })
                            .inner
                    })
                } else {
                    configure(self, ui);
                    Frame::group(ui.style())
                        .inner_margin(10)
                        .corner_radius(8)
                        .show(ui, |ui| self.picker(ui, t, registry, assets, busy))
                        .inner
                };
                if build {
                    action = Some(Action::Build);
                }
                visible.extend(items);
                ui.separator();
                ui.strong(t.recipe_code);
                let script = self.draft.script();
                if let Ok(code) = &script {
                    ScrollArea::both()
                        .id_salt("recipe_script")
                        .max_height(155.)
                        .show(ui, |ui| {
                            let mut view = code.as_str();
                            ui.add(
                                TextEdit::multiline(&mut view)
                                    .code_editor()
                                    .desired_width(ui.available_width()),
                            );
                        });
                } else if let Err(error) = &script {
                    ui.weak(match error {
                        Error::Ingredient => t.recipe_wrong_input,
                        Error::Output => t.recipe_wrong_output,
                        Error::Id => t.recipe_wrong_id,
                        Error::Custom => t.recipe_wrong_custom,
                        Error::Cooking => t.recipe_wrong_cooking,
                    });
                }
                if !has_kubejs {
                    ui.colored_label(ui.visuals().warn_fg_color, t.recipe_no_mod);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(t.recipe_filename);
                    ui.add(
                        TextEdit::singleline(&mut self.filename)
                            .desired_width(210.)
                            .hint_text("modklin-recipes.js"),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(script.is_ok(), Button::new(t.recipe_copy))
                        .clicked()
                        && let Ok(code) = &script
                    {
                        ui.ctx().copy_text(code.clone());
                        self.copied = true;
                    }
                    if self.copied {
                        ui.weak(t.recipe_copied);
                    }
                    let enabled = writable
                        && has_kubejs
                        && !busy
                        && self.importing.is_none()
                        && self.filename.trim().ends_with(".js")
                        && !self.filename.contains(['/', '\\'])
                        && script.is_ok();
                    if ui
                        .add_enabled(enabled, Button::new(t.recipe_save))
                        .clicked()
                        && let Ok(code) = script
                    {
                        action = Some(Action::Save(self.filename.trim().to_owned(), code));
                    }
                });
            });
        if let Some(registry) = registry {
            let selected = self
                .draft
                .ingredients
                .iter()
                .filter_map(Option::as_deref)
                .chain(self.draft.output.as_deref())
                .chain(self.held.as_deref());
            let wants = selected
                .chain(visible.iter().map(String::as_str))
                .filter_map(|id| resource(registry, id))
                .collect();
            self.load_icons(ui.ctx(), assets, wants);
        }
        action
    }
}

fn template_ids(raw: &str) -> Vec<String> {
    // Bound the text before parsing while the user is editing.
    if raw.len() > 128 * 1024 {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    fn visit(value: &serde_json::Value, out: &mut Vec<String>) {
        if out.len() >= 16 {
            return;
        }
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    if key != "type" {
                        visit(value, out);
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for value in items {
                    visit(value, out);
                }
            }
            serde_json::Value::String(id) if recipes::valid_id(id) && !out.contains(id) => {
                out.push(id.clone())
            }
            _ => {}
        }
    }
    let mut ids = Vec::new();
    visit(&value, &mut ids);
    ids
}
