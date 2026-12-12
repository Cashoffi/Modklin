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

fn texture_slot(
    ui: &mut Ui,
    t: &Text,
    slot: &mut Option<String>,
    held: &mut Option<String>,
    textures: &HashMap<String, Option<TextureHandle>>,
    role: &str,
    result: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(52.), Sense::click());
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, true, slot.as_deref().unwrap_or(role))
    });
    let color = ui.visuals();
    let fill = if response.hovered() {
        color.widgets.hovered.weak_bg_fill
    } else {
        color.extreme_bg_color
    };
    let stroke = if result {
        color.selection.stroke
    } else {
        color.widgets.inactive.bg_stroke
    };
    let painter = ui.painter();
    painter.rect(rect, 7, fill, stroke, StrokeKind::Inside);
    if let Some(id) = slot {
        if let Some(Some(texture)) = textures.get(id) {
            painter.image(
                texture.id(),
                Rect::from_center_size(rect.center(), Vec2::splat(36.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            let glyph = if id.starts_with('#') {
                "#".to_owned()
            } else {
                id.split_once(':')
                    .map_or(id.as_str(), |(_, name)| name)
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
                color.weak_text_color(),
            );
        }
    } else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "+",
            FontId::proportional(17.),
            color.weak_text_color(),
        );
    }
    if response.secondary_clicked() {
        *slot = None;
    }
    if response.clicked() {
        if let Some(id) = held {
            if !result || !id.starts_with('#') {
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
    })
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
        let held = &mut self.held;
        let textures = &self.textures;
        Frame::group(ui.style()).inner_margin(12).show(ui, |ui| {
            if matches!(self.draft.kind, Kind::Shaped | Kind::Shapeless) {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        for row in self.draft.ingredients.chunks_mut(3) {
                            ui.horizontal(|ui| {
                                for slot in row {
                                    texture_slot(
                                        ui,
                                        t,
                                        slot,
                                        held,
                                        textures,
                                        t.recipe_ingredient,
                                        false,
                                    );
                                }
                            });
                        }
                    });
                    let (arrow, _) = ui.allocate_exact_size(vec2(24., 164.), Sense::hover());
                    let middle = arrow.center();
                    let stroke = Stroke::new(1.5_f32, ui.visuals().weak_text_color());
                    ui.painter()
                        .line_segment([middle - vec2(8., 0.), middle + vec2(7., 0.)], stroke);
                    ui.painter().add(Shape::line(
                        vec![
                            middle + vec2(2., -5.),
                            middle + vec2(7., 0.),
                            middle + vec2(2., 5.),
                        ],
                        stroke,
                    ));
                    ui.vertical_centered(|ui| {
                        ui.add_space(54.);
                        texture_slot(
                            ui,
                            t,
                            &mut self.draft.output,
                            held,
                            textures,
                            t.recipe_output,
                            true,
                        );
                        ui.label(t.recipe_output);
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    let roles: &[&str] = if self.draft.kind == Kind::Smithing {
                        &[t.recipe_template, t.recipe_base, t.recipe_addition]
                    } else {
                        &[t.recipe_ingredient]
                    };
                    for (slot, role) in self.draft.ingredients.iter_mut().zip(roles) {
                        ui.vertical(|ui| {
                            texture_slot(ui, t, slot, held, textures, role, false);
                            ui.weak(*role);
                        });
                    }
                    ui.vertical(|ui| {
                        texture_slot(
                            ui,
                            t,
                            &mut self.draft.output,
                            held,
                            textures,
                            t.recipe_output,
                            true,
                        );
                        ui.label(t.recipe_output);
                    });
                });
            }
        });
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
                    .hint_text(t.registry_search)
                    .desired_width(ui.available_width()),
            );
            if self.importing.is_some() {
                ui.spinner();
            }
            if self.import_failed {
                ui.colored_label(ui.visuals().error_fg_color, t.recipe_archive_error);
            }
            let needle = self.query.trim().to_ascii_lowercase();
            let matches: Vec<_> = registry
                .entries
                .iter()
                .filter(|entry| {
                    (if self.existing {
                        entry.kind == ResourceKind::Recipe
                    } else {
                        matches!(entry.kind, ResourceKind::Item | ResourceKind::Block)
                            || entry.kind == ResourceKind::Tag
                                && entry.tag_registry.as_deref() == Some("item")
                    }) && entry.id.contains(&needle)
                })
                .collect();
            if matches.is_empty() {
                ui.weak(t.no_matches);
            }
            ScrollArea::vertical()
                .id_salt(("recipe_results", self.existing, &needle))
                .max_height(285.)
                .show_rows(ui, 29., matches.len(), |ui, range| {
                    for index in range {
                        let entry = matches[index];
                        if !self.existing {
                            visible.push(entry.id.clone());
                        }
                        let button = if !self.existing
                            && let Some(Some(texture)) = self.textures.get(&entry.id)
                        {
                            Button::image_and_text(
                                (texture.id(), vec2(23., 23.)),
                                entry.id.as_str(),
                            )
                        } else {
                            Button::new(&entry.id)
                        };
                        let selected = self.held.as_ref() == Some(&entry.id);
                        if ui
                            .add_enabled(
                                self.importing.is_none(),
                                button
                                    .selected(selected)
                                    .truncate()
                                    .min_size(vec2(ui.available_width(), 29.)),
                            )
                            .on_hover_text(format!("{}\n{}", entry.id, entry.source))
                            .clicked()
                        {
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
        ui.set_max_width(1040.);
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
            .show(ui, |ui| {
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
                        self.picker(&mut cols[1], t, registry, assets, busy)
                    })
                } else {
                    configure(self, ui);
                    self.picker(ui, t, registry, assets, busy)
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
