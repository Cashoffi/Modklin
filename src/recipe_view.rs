use crate::{
    locale::Text,
    project::ProjectFile,
    recipe_assets::{Icon, Machines, RecipeRef, Source},
    recipes::{self, Draft, Error, Kind, MachineSlot, MachineTemplate},
    registry::{Entry, Kind as ResourceKind, Registry},
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Icons = (String, Option<Icon>);
type ImportedRecipe = std::io::Result<(String, String, bool)>;

pub enum Action {
    Build,
    Save(String, String),
    Close,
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
    item_page: usize,
    item_filter: usize,
    held: Option<String>,
    manual: String,
    filename: String,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
    importing: Option<Receiver<ImportedRecipe>>,
    import_failed: bool,
    copied: bool,
    machines: Option<Machines>,
    machine_scan: Option<Receiver<Machines>>,
    machine_query: String,
    choose_machine: bool,
    template_origin: Option<String>,
    show_json: bool,
    reset_scroll: bool,
}

impl Default for RecipeView {
    fn default() -> Self {
        Self {
            draft: Draft::default(),
            query: String::new(),
            existing: false,
            item_page: 0,
            item_filter: 0,
            held: None,
            manual: String::new(),
            filename: "modklin-recipes.js".into(),
            textures: HashMap::new(),
            icons: None,
            importing: None,
            import_failed: false,
            copied: false,
            machines: None,
            machine_scan: None,
            machine_query: String::new(),
            choose_machine: true,
            template_origin: None,
            show_json: false,
            reset_scroll: false,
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
        Kind::Custom => t.recipe_machine,
    }
}

fn category_item<'a>(kind: Kind) -> &'a str {
    match kind {
        Kind::Shaped | Kind::Shapeless => "minecraft:crafting_table",
        Kind::Smelting => "minecraft:furnace",
        Kind::Blasting => "minecraft:blast_furnace",
        Kind::Smoking => "minecraft:smoker",
        Kind::Campfire => "minecraft:campfire",
        Kind::Stonecutting => "minecraft:stonecutter",
        Kind::Smithing => "minecraft:smithing_table",
        Kind::Custom => "create:cogwheel",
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
        Color32::from_gray(40)
    } else {
        Color32::from_gray(24)
    };
    let painter = ui.painter();
    bevel(
        painter,
        rect,
        fill,
        Color32::from_gray(14),
        Color32::from_gray(48),
        2.,
    );
    if response.has_focus() || response.hovered() {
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

pub(crate) fn source_label<'a>(files: &'a [ProjectFile], source: &'a str) -> &'a str {
    if source.starts_with("kubejs/") {
        return "KubeJS";
    }
    if let Some(file) = files.iter().find(|file| file.key() == source) {
        return file.name();
    }
    if !source.starts_with("mods/") {
        return "Minecraft";
    }
    source.rsplit('/').next().unwrap_or(source)
}

pub(crate) fn recipe_result_row(
    ui: &mut Ui,
    t: &Text,
    entry: &Entry,
    files: &[ProjectFile],
    icon: Option<&TextureHandle>,
    selected: bool,
) -> Response {
    item_pick_row(ui, t, entry, files, icon, selected, 27., 40.)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn item_pick_row(
    ui: &mut Ui,
    t: &Text,
    entry: &Entry,
    files: &[ProjectFile],
    icon: Option<&TextureHandle>,
    selected: bool,
    icon_size: f32,
    row_height: f32,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click());
    let name = entry.display_name(t.russian);
    let mod_name = source_label(files, &entry.source);
    let subtitle = format!("{}, {mod_name}", entry.id);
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
            Rect::from_min_size(rect.left_top() + vec2(0., 5.), vec2(2., row_height - 10.)),
            1,
            crate::design::ACCENT,
        );
    }
    let left_pad = icon_size + 14.;
    let marker = Rect::from_center_size(
        pos2(rect.left() + 6. + icon_size * 0.5, rect.center().y),
        Vec2::splat(icon_size),
    );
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
        (name, 13.5, ui.visuals().text_color(), rect.top() + 5.),
        (
            subtitle.as_str(),
            11.,
            ui.visuals().weak_text_color(),
            rect.top() + row_height * 0.54,
        ),
    ] {
        let mut job =
            text::LayoutJob::simple_singleline(value.to_owned(), FontId::proportional(size), color);
        job.wrap.max_width = (rect.width() - left_pad - 6.).max(0.);
        job.wrap.max_rows = 1;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        painter.galley(pos2(rect.left() + left_pad, y), galley, color);
    }
    response.on_hover_text(format!("{name}\n{}\n{}", entry.id, entry.source))
}

fn machine_row(
    ui: &mut Ui,
    kind: &str,
    subtitle: &str,
    example_id: &str,
    source: &str,
    enabled: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 44.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, kind));
    let painter = ui.painter_at(rect);
    if enabled && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, 6, ui.visuals().widgets.hovered.weak_bg_fill);
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0., 6.), vec2(2., 32.)),
            1,
            crate::design::ACCENT,
        );
    }
    for (value, size, color, y) in [
        (kind, 13., ui.visuals().strong_text_color(), rect.top() + 5.),
        (
            subtitle,
            11.,
            ui.visuals().weak_text_color(),
            rect.top() + 23.,
        ),
    ] {
        let mut job =
            text::LayoutJob::simple_singleline(value.to_owned(), FontId::proportional(size), color);
        job.wrap.max_width = (rect.width() - 16.).max(0.);
        job.wrap.max_rows = 1;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        painter.galley(pos2(rect.left() + 8., y), galley, color);
    }
    response.on_hover_text(format!("{kind}\n{example_id}\n{source}"))
}

impl RecipeView {
    pub fn reset_catalog(&mut self) {
        self.icons = None;
        self.textures.clear();
        self.machines = None;
        self.machine_scan = None;
    }

    fn poll(&mut self, ctx: &Context) {
        if let Some(receiver) = &self.machine_scan {
            match receiver.try_recv() {
                Ok(machines) => {
                    self.machine_scan = None;
                    self.machines = Some(machines);
                }
                Err(TryRecvError::Disconnected) => {
                    self.machine_scan = None;
                    self.machines = Some(Machines::default());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        while let Some(receiver) = &self.icons {
            match receiver.try_recv() {
                Ok((id, icon)) => {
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
                Err(TryRecvError::Disconnected) => self.icons = None,
                Err(TryRecvError::Empty) => break,
            }
        }
        if let Some(receiver) = &self.importing {
            match receiver.try_recv() {
                Ok(Ok((id, raw, replace))) => {
                    self.importing = None;
                    self.draft.kind = Kind::Custom;
                    self.template_origin = Some(id.clone());
                    self.choose_machine = false;
                    self.show_json = false;
                    self.reset_scroll = true;
                    self.draft.id = if replace { id } else { String::new() };
                    self.draft.replaces = replace;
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
        self.import_recipe(
            ctx,
            assets,
            RecipeRef {
                id: entry.id.clone(),
                source: entry.source.clone(),
            },
            true,
        );
    }

    fn import_recipe(&mut self, ctx: &Context, assets: &Source, recipe: RecipeRef, replace: bool) {
        let assets = assets.clone();
        let RecipeRef { id, source } = recipe;
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.importing = Some(receiver);
        self.import_failed = false;
        std::thread::spawn(move || {
            let result = assets.recipe(&source, &id).map(|json| (id, json, replace));
            let _ = sender.send(result);
            ctx.request_repaint();
        });
    }

    fn load_icons(&mut self, ctx: &Context, assets: &Source, visible: Vec<&Entry>) {
        if self.icons.is_some() {
            return;
        }
        let mut seen = HashSet::new();
        let wanted: HashSet<_> = visible.iter().map(|entry| entry.id.as_str()).collect();
        let requests: Vec<_> = visible
            .into_iter()
            .filter(|entry| {
                !self.textures.contains_key(&entry.id) && seen.insert(entry.id.as_str())
            })
            .take(160)
            .map(|entry| (entry.id.clone(), entry.source.to_string()))
            .collect();
        if requests.is_empty() {
            return;
        }
        if self.textures.len() + requests.len() > 1024 {
            self.textures.retain(|id, _| wanted.contains(id.as_str()));
        }
        let ctx = ctx.clone();
        let assets = assets.clone();
        let (sender, receiver) = mpsc::channel();
        self.icons = Some(receiver);
        std::thread::spawn(move || {
            assets.stream_icons(requests, |result| {
                if sender.send(result).is_err() {
                    return false;
                }
                ctx.request_repaint();
                true
            });
            ctx.request_repaint();
        });
    }

    fn slots(&mut self, ui: &mut Ui, t: &Text) {
        let kind = self.draft.kind;
        let (board, _) = ui.allocate_exact_size(vec2(ui.available_width(), 302.), Sense::hover());
        let painter = ui.painter().clone();
        let ink = Color32::from_gray(236);
        painter.rect_filled(board, 10, Color32::from_gray(34));
        painter.rect_stroke(
            board,
            10,
            Stroke::new(1_f32, Color32::from_white_alpha(20)),
            StrokeKind::Inside,
        );
        painter.text(
            board.left_top() + vec2(18., 15.),
            Align2::LEFT_TOP,
            label(t, kind),
            FontId::monospace(16.),
            ink,
        );

        let tile = ((board.width() - 172.) / 3. - 6.).clamp(34., 64.);
        let first = board.left_top() + vec2(24., 58.);
        let y = board.top() + 158.;
        let result = Rect::from_center_size(pos2(board.right() - 60., y), Vec2::splat(72.));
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
                        (index % 3) as f32 * (tile + 6.),
                        (index / 3) as f32 * (tile + 6.),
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
                let at = pos2(first.x + index as f32 * (tile + 6.), y - tile * 0.5);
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

    fn in_hand_bar(&mut self, ui: &mut Ui, t: &Text, registry: Option<&Registry>) {
        let stroke = if ui.visuals().dark_mode {
            Color32::from_white_alpha(20)
        } else {
            Color32::from_black_alpha(20)
        };
        Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(Stroke::new(1.0_f32, stroke))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t.recipe_in_hand)
                            .size(11.)
                            .color(ui.visuals().weak_text_color()),
                    );
                    if let Some(id) = self.held.clone() {
                        let lookup = id.strip_prefix('#').unwrap_or(&id);
                        if let Some(Some(texture)) = self.textures.get(lookup) {
                            ui.add(Image::new((texture.id(), vec2(20., 20.))));
                        }
                        let title = registry
                            .and_then(|reg| resource(reg, lookup))
                            .map_or(id.as_str(), |entry| entry.display_name(t.russian));
                        ui.add(Label::new(RichText::new(title).strong()).truncate())
                            .on_hover_text(&id);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text(t.clear_selection)
                                .clicked()
                            {
                                self.held = None;
                            }
                        });
                    } else {
                        ui.weak(t.recipe_empty);
                    }
                });
            })
            .response
            .on_hover_text(t.recipe_place);
    }

    fn picker(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        busy: bool,
    ) -> (bool, Vec<String>) {
        let mut build = false;
        let mut visible = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.existing, false, t.registry_item);
            ui.selectable_value(&mut self.existing, true, t.recipe_existing);
        });
        if let Some(registry) = registry {
            let search = ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text(t.recipe_search_name)
                    .desired_width(ui.available_width()),
            );
            if search.changed() {
                self.item_page = 0;
                self.icons = None;
            }
            if !self.existing {
                ui.horizontal_wrapped(|ui| {
                    for (index, label) in [
                        t.recipe_filter_all,
                        t.recipe_filter_blocks,
                        t.registry_item,
                        t.recipe_filter_mods,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if ui
                            .selectable_value(&mut self.item_filter, index, label)
                            .changed()
                        {
                            self.item_page = 0;
                            self.icons = None;
                        }
                    }
                });
            }
            if !self.existing {
                self.in_hand_bar(ui, t, Some(registry));
                ui.horizontal(|ui| {
                    let button_width = 92.;
                    ui.add(
                        TextEdit::singleline(&mut self.manual)
                            .hint_text(t.recipe_manual)
                            .desired_width((ui.available_width() - button_width - 8.).max(90.)),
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
            if self.importing.is_some() {
                ui.spinner();
            }
            if self.import_failed {
                ui.colored_label(ui.visuals().error_fg_color, t.recipe_archive_error);
            }
            let needle = crate::item_names::normalize(&self.query);
            let mod_query = (!self.existing).then(|| needle.strip_prefix('@')).flatten();
            let mod_names: HashMap<_, _> = if mod_query.is_some() {
                files
                    .iter()
                    .map(|file| (file.key(), crate::item_names::normalize(file.name())))
                    .collect()
            } else {
                HashMap::new()
            };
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
                    let filtered = self.existing
                        || match self.item_filter {
                            1 => entry.kind == ResourceKind::Block,
                            2 => entry.kind == ResourceKind::Item,
                            3 => !entry.id.starts_with("minecraft:"),
                            _ => true,
                        };
                    if !allowed || !filtered {
                        return None;
                    }
                    let score = if let Some(query) = mod_query {
                        let namespace = entry.id.trim_start_matches('#').split_once(':')?.0;
                        let query = query.trim();
                        crate::item_names::score(namespace, query)
                            .into_iter()
                            .chain(
                                mod_names
                                    .get(entry.source.as_ref())
                                    .and_then(|name| crate::item_names::score(name, query)),
                            )
                            .min()?
                    } else {
                        entry.search_score(&needle)?
                    };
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
            let columns = ((ui.available_width() + 4.) / 44.).floor().max(1.) as usize;
            let page_size = columns * 7;
            let pages = matches.len().div_ceil(page_size).max(1);
            self.item_page = self.item_page.min(pages - 1);
            Grid::new("jei_item_grid")
                .spacing(vec2(4., 4.))
                .show(ui, |ui| {
                    for (index, (_, entry)) in matches
                        .iter()
                        .skip(self.item_page * page_size)
                        .take(page_size)
                        .enumerate()
                    {
                        if !self.existing {
                            visible.push(entry.id.clone());
                        }
                        let icon = self.textures.get(&entry.id).and_then(Option::as_ref);
                        let selected = self.held.as_ref() == Some(&entry.id);
                        let clicked = ui
                            .add_enabled_ui(self.importing.is_none(), |ui| {
                                if self.existing {
                                    let response =
                                        recipe_result_row(ui, t, entry, files, icon, selected);
                                    ui.end_row();
                                    response.clicked()
                                } else {
                                    let (rect, response) =
                                        ui.allocate_exact_size(vec2(40., 40.), Sense::click());
                                    ui.painter().rect_filled(rect, 4, Color32::from_gray(24));
                                    ui.painter().rect_stroke(
                                        rect,
                                        4,
                                        Stroke::new(
                                            1_f32,
                                            if selected || response.hovered() {
                                                crate::design::ACCENT
                                            } else {
                                                Color32::from_gray(40)
                                            },
                                        ),
                                        StrokeKind::Inside,
                                    );
                                    if let Some(texture) = icon {
                                        ui.painter().image(
                                            texture.id(),
                                            rect.shrink(4.),
                                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        ui.painter().text(
                                            rect.center(),
                                            Align2::CENTER_CENTER,
                                            entry
                                                .id
                                                .split(':')
                                                .next_back()
                                                .unwrap_or("?")
                                                .chars()
                                                .take(2)
                                                .collect::<String>(),
                                            FontId::monospace(11.),
                                            Color32::GRAY,
                                        );
                                    }
                                    let clicked = response.clicked();
                                    response.on_hover_ui(|ui| {
                                        ui.strong(entry.display_name(t.russian));
                                        ui.label(&entry.id);
                                        ui.colored_label(
                                            crate::design::ACCENT,
                                            source_label(files, &entry.source),
                                        );
                                    });
                                    clicked
                                }
                            })
                            .inner;
                        if clicked {
                            if self.existing {
                                self.import(ui.ctx(), assets, entry);
                            } else {
                                self.held = Some(entry.id.clone());
                            }
                        }
                        if !self.existing && (index + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.item_page > 0, Button::new("‹"))
                    .clicked()
                {
                    self.item_page -= 1;
                    self.icons = None;
                    visible.clear();
                }
                ui.label(format!("{} / {}", self.item_page + 1, pages));
                if ui
                    .add_enabled(self.item_page + 1 < pages, Button::new("›"))
                    .clicked()
                {
                    self.item_page += 1;
                    self.icons = None;
                    visible.clear();
                }
            });
        } else {
            if !self.existing {
                self.in_hand_bar(ui, t, None);
            }
            ui.weak(t.registry_hint);
            build = ui
                .add_enabled(!busy, Button::new(t.registry_build))
                .clicked();
        }
        (build, visible)
    }

    fn fields(&mut self, ui: &mut Ui, t: &Text) {
        if self.draft.kind != Kind::Custom {
            ui.horizontal_wrapped(|ui| {
                ui.label(t.recipe_count);
                if ui.small_button("−").clicked() {
                    self.draft.count = self.draft.count.saturating_sub(1).max(1);
                }
                ui.add(DragValue::new(&mut self.draft.count).range(1..=64));
                if ui.small_button("+").clicked() {
                    self.draft.count = self.draft.count.saturating_add(1).min(64);
                }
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
        }
        ui.label(
            RichText::new(t.recipe_id_optional)
                .size(12.)
                .color(ui.visuals().weak_text_color()),
        );
        ui.add(
            TextEdit::singleline(&mut self.draft.id)
                .desired_width(ui.available_width().min(320.))
                .hint_text("kubejs:custom_recipe"),
        );
        ui.checkbox(&mut self.draft.replaces, t.recipe_replace);
    }

    fn machines(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        busy: bool,
    ) -> bool {
        let mut build = false;
        Frame::group(ui.style())
            .inner_margin(10)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(Label::new(RichText::new(t.recipe_machine_hint).weak()).wrap());
                let Some(registry) = registry else {
                    if busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.weak(t.recipe_machine_loading);
                        });
                    } else {
                        build = ui.button(t.registry_build).clicked();
                    }
                    return;
                };
                if self.machines.is_none() && self.machine_scan.is_none() {
                    let recipes: Vec<_> = registry
                        .entries
                        .iter()
                        .filter(|entry| entry.kind == ResourceKind::Recipe)
                        .map(|entry| RecipeRef {
                            id: entry.id.clone(),
                            source: entry.source.clone(),
                        })
                        .collect();
                    let assets = assets.clone();
                    let ctx = ui.ctx().clone();
                    let (sender, receiver) = mpsc::channel();
                    self.machine_scan = Some(receiver);
                    std::thread::spawn(move || {
                        let _ = sender.send(assets.machines(recipes));
                        ctx.request_repaint();
                    });
                }
                let Some(machines) = &self.machines else {
                    if self.machine_scan.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.weak(t.recipe_machine_loading);
                        });
                    }
                    return;
                };
                if machines.limited {
                    ui.weak(t.config_limited);
                }
                ui.add(
                    TextEdit::singleline(&mut self.machine_query)
                        .hint_text(t.recipe_machine_filter)
                        .desired_width(ui.available_width()),
                );
                let query = self.machine_query.trim().to_ascii_lowercase();
                let rows: Vec<_> = machines
                    .entries
                    .iter()
                    .filter(|machine| {
                        let mod_name = source_label(files, &machine.example.source);
                        machine.kind.contains(&query)
                            || mod_name.to_ascii_lowercase().contains(&query)
                            || machine.example.source.to_ascii_lowercase().contains(&query)
                    })
                    .collect();
                if rows.is_empty() {
                    ui.weak(t.no_matches);
                }
                let mut selected = None;
                ScrollArea::vertical()
                    .id_salt(("machine_kinds", &query))
                    .max_height(300.)
                    .show_rows(ui, 44., rows.len(), |ui, range| {
                        for index in range {
                            let machine = rows[index];
                            let mod_name = source_label(files, &machine.example.source);
                            let subtitle = format!(
                                "{mod_name}, {}: {}",
                                t.recipe_machine_count, machine.count
                            );
                            if machine_row(
                                ui,
                                &machine.kind,
                                &subtitle,
                                &machine.example.id,
                                &machine.example.source,
                                self.importing.is_none(),
                            )
                            .clicked()
                            {
                                selected = Some(machine.example.clone());
                            }
                        }
                    });
                if let Some(example) = selected {
                    self.import_recipe(ui.ctx(), assets, example, false);
                }
            });
        build
    }

    fn machine_slot_card(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        recipe: &mut serde_json::Value,
        slot: &MachineSlot,
        visible: &mut Vec<String>,
    ) -> bool {
        let mut changed = false;
        let lookup = slot.id.strip_prefix('#').unwrap_or(&slot.id);
        if !lookup.is_empty() && !slot.id.starts_with('#') {
            visible.push(lookup.to_owned());
        }
        let stroke = if ui.visuals().dark_mode {
            Color32::from_white_alpha(20)
        } else {
            Color32::from_black_alpha(20)
        };
        Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(Stroke::new(1.0_f32, stroke))
            .corner_radius(6)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let remove_width = if slot.array_pointer.is_some() {
                        26.
                    } else {
                        0.
                    };
                    let item_width = (ui.available_width() - remove_width - 4.).max(80.);
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(item_width, 36.), Sense::click());
                    if response.hovered() || response.has_focus() {
                        ui.painter().rect_filled(
                            rect,
                            4,
                            ui.visuals().widgets.hovered.weak_bg_fill,
                        );
                    }
                    let marker = Rect::from_center_size(
                        pos2(rect.left() + 16., rect.center().y),
                        Vec2::splat(26.),
                    );
                    if !slot.id.is_empty()
                        && let Some(Some(texture)) = self.textures.get(lookup)
                    {
                        ui.painter().image(
                            texture.id(),
                            marker,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter()
                            .rect_filled(marker, 4, ui.visuals().faint_bg_color);
                        if slot.id.starts_with('#') {
                            ui.painter().text(
                                marker.center(),
                                Align2::CENTER_CENTER,
                                "#",
                                FontId::monospace(14.),
                                ui.visuals().weak_text_color(),
                            );
                        }
                    }
                    let title = if slot.id.is_empty() {
                        t.recipe_choose_item
                    } else {
                        registry
                            .and_then(|reg| resource(reg, lookup))
                            .map_or(slot.id.as_str(), |entry| entry.display_name(t.russian))
                    };
                    let subtitle = if slot.id.is_empty() {
                        ""
                    } else {
                        slot.id.as_str()
                    };
                    let text_width = (rect.width() - 38.).max(0.);
                    for (value, size, color, y) in [
                        (title, 13., ui.visuals().text_color(), rect.top() + 1.),
                        (
                            subtitle,
                            11.,
                            ui.visuals().weak_text_color(),
                            rect.top() + 19.,
                        ),
                    ] {
                        if value.is_empty() {
                            continue;
                        }
                        let mut job = text::LayoutJob::simple_singleline(
                            value.to_owned(),
                            FontId::proportional(size),
                            color,
                        );
                        job.wrap.max_width = text_width;
                        job.wrap.max_rows = 1;
                        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                        ui.painter_at(rect)
                            .galley(pos2(rect.left() + 36., y), galley, color);
                    }
                    if response.clicked() {
                        if let Some(held) = self.held.as_deref() {
                            if !slot.is_result || !held.starts_with('#') {
                                changed |= recipes::set_machine_slot_id(recipe, slot, held);
                            }
                        } else if !slot.id.is_empty() {
                            self.held = Some(slot.id.clone());
                        }
                    }
                    let hover = if slot.id.is_empty() {
                        t.recipe_place.to_owned()
                    } else {
                        format!("{title}\n{}", slot.id)
                    };
                    response.on_hover_text(hover);

                    if let (Some(arr), Some(index)) = (&slot.array_pointer, slot.array_index) {
                        let remove = ui
                            .add(Button::new("×").min_size(vec2(24., 24.)))
                            .on_hover_text(t.recipe_remove);
                        if remove.clicked() {
                            changed |= recipes::remove_machine_entry(recipe, arr, index);
                        }
                    }
                });
                if slot.is_result && (slot.supports_count || slot.supports_chance) {
                    ui.horizontal_wrapped(|ui| {
                        if slot.supports_count {
                            let mut count = slot.count.unwrap_or(1).clamp(1, 999);
                            ui.label(
                                RichText::new(t.recipe_count)
                                    .size(12.)
                                    .color(ui.visuals().weak_text_color()),
                            );
                            if ui.add(DragValue::new(&mut count).range(1..=999)).changed() {
                                changed |= recipes::set_machine_slot_count(recipe, slot, count);
                            }
                        }
                        if slot.supports_chance {
                            let mut chance = slot.chance.unwrap_or(1.0).clamp(0.0, 1.0);
                            ui.label(
                                RichText::new(t.recipe_chance)
                                    .size(12.)
                                    .color(ui.visuals().weak_text_color()),
                            );
                            if ui
                                .add(
                                    DragValue::new(&mut chance)
                                        .range(0.0..=1.0)
                                        .speed(0.01)
                                        .fixed_decimals(2),
                                )
                                .changed()
                            {
                                changed |= recipes::set_machine_slot_chance(recipe, slot, chance);
                            }
                        }
                    });
                }
            });
        changed
    }

    fn machine_body(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        template: &MachineTemplate,
        recipe: &mut serde_json::Value,
        visible: &mut Vec<String>,
    ) -> bool {
        // Entry point for future per-machine JEI-style visual layouts.
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt("machine_fields")
            .max_height(290.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !template.ingredients.is_empty() || template.ingredients_array.is_some() {
                    ui.label(
                        RichText::new(t.recipe_ingredients)
                            .size(11.)
                            .color(ui.visuals().weak_text_color()),
                    );
                    for slot in &template.ingredients {
                        changed |= self.machine_slot_card(ui, t, registry, recipe, slot, visible);
                    }
                    if let Some(arr) = &template.ingredients_array
                        && ui
                            .add_sized(vec2(ui.available_width(), 28.), Button::new(t.recipe_add))
                            .clicked()
                    {
                        changed |=
                            recipes::append_machine_entry(recipe, arr, false, self.held.as_deref());
                    }
                }

                if !template.params.is_empty() {
                    ui.add_space(4.);
                    for param in &template.params {
                        let Some(serde_json::Value::Number(number)) =
                            recipe.pointer_mut(&param.pointer)
                        else {
                            continue;
                        };
                        ui.push_id(&param.pointer, |ui| {
                            let label = param_label(t, &param.key);
                            ui.label(
                                RichText::new(label)
                                    .size(12.)
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .on_hover_text(&param.key);
                            if let Some(mut amount) = number.as_i64() {
                                if ui.add(DragValue::new(&mut amount)).changed() {
                                    *number = amount.into();
                                    changed = true;
                                }
                            } else if let Some(mut amount) = number.as_u64() {
                                if ui.add(DragValue::new(&mut amount)).changed() {
                                    *number = amount.into();
                                    changed = true;
                                }
                            } else if let Some(mut amount) = number.as_f64()
                                && ui.add(DragValue::new(&mut amount).speed(0.05)).changed()
                                && let Some(next) = serde_json::Number::from_f64(amount)
                            {
                                *number = next;
                                changed = true;
                            }
                        });
                    }
                }

                if !template.results.is_empty() || template.results_array.is_some() {
                    ui.add_space(4.);
                    ui.label(
                        RichText::new(t.recipe_results)
                            .size(11.)
                            .color(ui.visuals().weak_text_color()),
                    );
                    for slot in &template.results {
                        changed |= self.machine_slot_card(ui, t, registry, recipe, slot, visible);
                    }
                    if let Some(arr) = &template.results_array
                        && ui
                            .add_sized(vec2(ui.available_width(), 28.), Button::new(t.recipe_add))
                            .clicked()
                    {
                        changed |= recipes::append_machine_entry(
                            recipe,
                            arr,
                            true,
                            self.held.as_deref().filter(|id| !id.starts_with('#')),
                        );
                    }
                }
            });
        changed
    }

    fn machine_template(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        busy: bool,
    ) -> (bool, Vec<String>) {
        if self.choose_machine {
            let build = self.machines(ui, t, registry, files, assets, busy);
            return (build, Vec::new());
        }
        let parsed = if self.draft.custom.len() <= 128 * 1024 {
            serde_json::from_str::<serde_json::Value>(&self.draft.custom).ok()
        } else {
            None
        };
        let mut visible = Vec::new();
        let template = parsed.as_ref().and_then(recipes::parse_machine_template);
        let machine_title = template
            .as_ref()
            .map_or_else(|| t.recipe_machine.to_owned(), |tpl| tpl.kind_id.clone());
        Frame::group(ui.style())
            .inner_margin(10)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let heading = ui.add(
                        Label::new(RichText::new(machine_title).monospace().strong()).truncate(),
                    );
                    if let Some(origin) = &self.template_origin {
                        heading.on_hover_text(format!("{} · {origin}", t.recipe_template_from));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.toggle_value(&mut self.show_json, t.recipe_json);
                    });
                });
                if self.show_json || template.is_none() {
                    ScrollArea::both()
                        .id_salt("recipe_json")
                        .max_height(240.)
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut self.draft.custom)
                                    .code_editor()
                                    .desired_rows(11)
                                    .desired_width(ui.available_width()),
                            );
                        });
                    return;
                }
                let mut recipe = parsed.unwrap();
                let template = template.unwrap();
                let changed =
                    self.machine_body(ui, t, registry, &template, &mut recipe, &mut visible);
                if changed && let Ok(json) = serde_json::to_string_pretty(&recipe) {
                    self.draft.custom = json;
                }
            });
        (false, visible)
    }

    pub fn show_header(&mut self, ui: &mut Ui, t: &Text) -> Option<Action> {
        let mut action = None;
        let kind_selector = |this: &mut Self, ui: &mut Ui| {
            let before = this.draft.kind;
            ui.scope(|ui| {
                ui.horizontal_wrapped(|ui| {
                    for kind in Kind::ALL {
                        if let Some(Some(texture)) = this.textures.get(category_item(kind)) {
                            ui.add(Image::new(texture).fit_to_exact_size(vec2(16., 16.)));
                        }
                        let active = this.draft.kind == kind;
                        let color = if active {
                            crate::design::ACCENT
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        if ui
                            .add(
                                Button::new(RichText::new(label(t, kind)).color(color))
                                    .corner_radius(6)
                                    .fill(Color32::from_gray(if active { 40 } else { 28 }))
                                    .stroke(Stroke::new(
                                        1_f32,
                                        if active {
                                            crate::design::ACCENT.gamma_multiply(0.3)
                                        } else {
                                            Color32::TRANSPARENT
                                        },
                                    )),
                            )
                            .clicked()
                        {
                            this.draft.kind = kind;
                        }
                    }
                });
            });
            if before != this.draft.kind {
                this.draft.ticks = this.draft.kind.default_ticks();
                this.reset_scroll = true;
            }
            if this.draft.kind == Kind::Custom
                && (!this.choose_machine || !this.draft.custom.is_empty())
                && ui.button(t.recipe_machine_choose).clicked()
            {
                this.choose_machine = !this.choose_machine;
                this.show_json = false;
                this.reset_scroll = true;
            }
        };
        if ui.available_width() >= 520. {
            ui.horizontal(|ui| {
                ui.strong(
                    RichText::new(format!("{} › {}", t.recipe_tools, t.recipe_builder)).size(16.),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t.config_close).clicked() {
                        action = Some(Action::Close);
                    }
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.strong(
                    RichText::new(format!("{} › {}", t.recipe_tools, t.recipe_builder)).size(16.),
                );
                if ui.button(t.config_close).clicked() {
                    action = Some(Action::Close);
                }
            });
        }
        kind_selector(self, ui);
        action
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        availability: Availability,
    ) -> Option<Action> {
        let panel_width = ui.available_width();
        let Availability {
            kubejs: has_kubejs,
            writable,
            busy,
        } = availability;
        self.poll(ui.ctx());
        let mut action = None;
        let mut visible = Vec::new();
        let mut area = ScrollArea::vertical()
            .id_salt("recipe_builder")
            .max_width(panel_width)
            .max_height(ui.available_height());
        if std::mem::take(&mut self.reset_scroll) {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show(ui, |ui| {
            ui.set_width(panel_width);
            if self.draft.kind == Kind::Custom && self.draft.custom.trim().is_empty() {
                ui.weak(t.recipe_pick_machine_or_existing);
            }
            let mut build = false;
            let mut configure = |this: &mut Self, ui: &mut Ui| {
                if this.draft.kind == Kind::Custom {
                    let (want_build, items) =
                        this.machine_template(ui, t, registry, files, assets, busy);
                    build |= want_build;
                    visible.extend(items);
                } else {
                    this.slots(ui, t);
                }
                ui.add_space(4.);
                this.fields(ui, t);
            };
            let (picker_build, items) = if ui.available_width() >= 900. {
                ui.columns(2, |cols| {
                    configure(self, &mut cols[0]);
                    Frame::group(cols[1].style())
                        .inner_margin(10)
                        .corner_radius(8)
                        .show(&mut cols[1], |ui| {
                            self.picker(ui, t, registry, files, assets, busy)
                        })
                        .inner
                })
            } else {
                configure(self, ui);
                Frame::group(ui.style())
                    .inner_margin(10)
                    .corner_radius(8)
                    .show(ui, |ui| self.picker(ui, t, registry, files, assets, busy))
                    .inner
            };
            if build || picker_build {
                action = Some(Action::Build);
            }
            visible.extend(items);
            ui.separator();
            ui.label(
                RichText::new(t.recipe_code)
                    .size(12.)
                    .color(ui.visuals().weak_text_color()),
            );
            let script = self.draft.script();
            if let Ok(code) = &script {
                ScrollArea::both()
                    .id_salt("recipe_script")
                    .max_height(130.)
                    .show(ui, |ui| {
                        Frame::new()
                            .fill(Color32::from_gray(20))
                            .inner_margin(12)
                            .show(ui, |ui| {
                                let job = crate::config_text::script_layout(
                                    code,
                                    true,
                                    Color32::from_gray(236),
                                );
                                ui.add(
                                    Label::new(job)
                                        .selectable(true)
                                        .wrap_mode(TextWrapMode::Extend),
                                );
                            });
                    });
            } else if self.draft.kind == Kind::Custom && self.draft.custom.trim().is_empty() {
                Frame::group(ui.style())
                    .inner_margin(Margin::symmetric(10, 8))
                    .corner_radius(6)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.weak(t.recipe_pick_machine_or_existing);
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
            ui.add_space(4.);
            ui.label(
                RichText::new(t.recipe_save_where)
                    .size(11.)
                    .color(ui.visuals().weak_text_color()),
            );
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.filename)
                        .desired_width(220.)
                        .hint_text("modklin-recipes.js"),
                );
                let target = self.filename.trim();
                if !target.is_empty() {
                    ui.weak(format!("{}{target}", t.recipe_save_path_hint));
                }
            });
            if !has_kubejs {
                ui.colored_label(ui.visuals().warn_fg_color, t.recipe_no_mod);
            }
            ui.add_space(4.);
            let enabled = writable
                && has_kubejs
                && !busy
                && self.importing.is_none()
                && self.filename.trim().ends_with(".js")
                && !self.filename.contains(['/', '\\'])
                && script.is_ok();
            let save_button = |ui: &mut Ui| {
                let button = if enabled {
                    Button::new(RichText::new(t.recipe_save).color(Color32::from_gray(20)))
                        .fill(crate::design::ACCENT)
                } else {
                    Button::new(t.recipe_save)
                };
                if ui.add_enabled(enabled, button).clicked()
                    && let Ok(code) = &script
                {
                    Some(Action::Save(self.filename.trim().to_owned(), code.clone()))
                } else {
                    None
                }
            };
            if ui.available_width() >= 500. {
                ui.horizontal(|ui| {
                    if ui.button(t.recipe_clear).clicked() {
                        self.draft = Draft::default();
                        self.held = None;
                        self.choose_machine = true;
                        self.template_origin = None;
                        self.show_json = false;
                    }
                    if self.copied {
                        ui.weak(t.recipe_copied);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(save) = save_button(ui) {
                            action = Some(save);
                        }
                        if ui
                            .add_enabled(script.is_ok(), Button::new(t.recipe_copy))
                            .clicked()
                            && let Ok(code) = &script
                        {
                            ui.ctx().copy_text(code.clone());
                            self.copied = true;
                        }
                        if ui.button(t.config_close).clicked() {
                            action = Some(Action::Close);
                        }
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t.recipe_clear).clicked() {
                        self.draft = Draft::default();
                        self.held = None;
                        self.choose_machine = true;
                        self.template_origin = None;
                        self.show_json = false;
                    }
                    if ui.button(t.config_close).clicked() {
                        action = Some(Action::Close);
                    }
                    if ui
                        .add_enabled(script.is_ok(), Button::new(t.recipe_copy))
                        .clicked()
                        && let Ok(code) = &script
                    {
                        ui.ctx().copy_text(code.clone());
                        self.copied = true;
                    }
                    if let Some(save) = save_button(ui) {
                        action = Some(save);
                    }
                    if self.copied {
                        ui.weak(t.recipe_copied);
                    }
                });
            }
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
                .chain(Kind::ALL.into_iter().map(category_item))
                .chain(visible.iter().map(String::as_str))
                .filter_map(|id| resource(registry, id))
                .collect();
            self.load_icons(ui.ctx(), assets, wants);
        }
        action
    }
}

fn param_label<'a>(t: &'a Text, key: &'a str) -> &'a str {
    match key {
        "processing_time" | "processingTime" | "ticks" | "cookingtime" | "duration" | "time" => {
            t.recipe_ticks
        }
        "experience" => t.recipe_experience,
        _ => key,
    }
}
