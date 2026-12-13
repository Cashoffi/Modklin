use crate::{
    item_picker::{ContextAction, ItemPickerWidget, source_label},
    locale::Text,
    project::ProjectFile,
    recipe_assets::{Icon, Machines, RecipeRef, Source},
    recipes::{
        self, CustomRecipeEntry, CustomRecipeKind, Draft, Error, Kind, MachineSlot,
        MachineTemplate, RecipePayload, RemoveFilter,
    },
    registry::{Entry, Kind as ResourceKind, Registry},
};
use crate::{
    mc_version_profile::VersionProfile,
    recipe_export::RecipeExportBackend as Backend,
    recipe_ir::UniversalRecipe,
    station_layouts::{Decoration, Role, StationLayout},
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[path = "recipe_browser.rs"]
mod browser;
type Icons = (String, Option<Icon>);
type ImportedRecipe = std::io::Result<(String, String, bool)>;

pub enum Action {
    Build,
    Sync(Vec<CustomRecipeEntry>, Vec<String>),
    Export(std::path::PathBuf, String),
    Close,
}

pub struct Availability {
    pub kubejs: bool,
    pub writable: bool,
    pub busy: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RemoveMode {
    #[default]
    Output,
    Input,
    Mod,
    Type,
    Id,
}

#[derive(Default)]
struct RemoveBuilder {
    open: bool,
    mode: RemoveMode,
    value: String,
    station_type: String,
}

pub struct RecipeView {
    browser: browser::Browser,
    profile: VersionProfile,
    automatic: Backend,
    manual_backend: Option<Backend>,
    ct: bool,
    output_query: Option<String>,
    pending_output: bool,

    draft: Draft,
    recipe_query: String,
    recipe_page: usize,
    recipe_match: Option<RecipeRef>,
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
    show_my_recipes: bool,
    my_recipes: Vec<CustomRecipeEntry>,
    my_recipes_query: String,
    editing_entry_id: Option<String>,
    loaded_game: Option<PathBuf>,
    pending_context: Option<ContextAction>,
    remove_builder: RemoveBuilder,
}

impl Default for RecipeView {
    fn default() -> Self {
        Self {
            browser: Default::default(),
            profile: Default::default(),
            automatic: Default::default(),
            manual_backend: None,
            ct: false,
            output_query: None,
            pending_output: false,
            draft: Draft::default(),
            recipe_query: String::new(),
            recipe_page: 0,
            recipe_match: None,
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
            show_my_recipes: false,
            my_recipes: Vec::new(),
            my_recipes_query: String::new(),
            editing_entry_id: None,
            loaded_game: None,
            pending_context: None,
            remove_builder: RemoveBuilder::default(),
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
        Kind::Shaped => "minecraft:crafting_table",
        Kind::Shapeless => "minecraft:book",
        Kind::Smelting => "minecraft:furnace",
        Kind::Blasting => "minecraft:blast_furnace",
        Kind::Smoking => "minecraft:smoker",
        Kind::Campfire => "minecraft:campfire",
        Kind::Stonecutting => "minecraft:stonecutter",
        Kind::Smithing => "minecraft:smithing_table",
        Kind::Custom => "create:cogwheel",
    }
}

const EMI_SURFACE: Color32 = Color32::from_gray(0xC6);
const EMI_INK: Color32 = Color32::from_gray(0x3F);
const EMI_SHADOW: Color32 = Color32::from_gray(0x55);
const EMI_SLOT: Color32 = Color32::from_gray(0x8B);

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

fn draw_jei_bevel(painter: &Painter, rect: Rect, top_left: Color32, bottom_right: Color32) {
    let pixel = 2.;
    for (min, size, color) in [
        (rect.min, vec2(pixel, rect.height()), top_left),
        (rect.min, vec2(rect.width(), pixel), top_left),
        (
            rect.right_top() - vec2(pixel, 0.),
            vec2(pixel, rect.height()),
            bottom_right,
        ),
        (
            rect.left_bottom() - vec2(0., pixel),
            vec2(rect.width(), pixel),
            bottom_right,
        ),
    ] {
        painter.rect_filled(Rect::from_min_size(min, size), CornerRadius::ZERO, color);
    }
}

fn draw_jei_panel(ui: &Ui, rect: Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, EMI_SURFACE);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(2_f32, Color32::BLACK),
        StrokeKind::Inside,
    );
    draw_jei_bevel(painter, rect.shrink(2.), Color32::WHITE, EMI_SHADOW);
}

fn join_station_tab(painter: &Painter, tab: Rect, panel: Rect) {
    painter.rect_filled(
        Rect::from_min_max(
            pos2(tab.left() + 2., tab.bottom() - 4.),
            pos2(tab.right() - 2., panel.top() + 4.),
        ),
        CornerRadius::ZERO,
        EMI_SURFACE,
    );
}

fn draw_jei_slot(ui: &Ui, rect: Rect, is_hovered: bool, is_output: bool) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, EMI_SLOT);
    draw_jei_bevel(painter, rect, Color32::from_gray(0x37), Color32::WHITE);
    if is_hovered {
        painter.rect_filled(
            rect.shrink(2.),
            CornerRadius::ZERO,
            Color32::from_white_alpha(31),
        );
    }
    if is_output {
        painter.rect_stroke(
            rect.expand(3.),
            CornerRadius::ZERO,
            Stroke::new(1_f32, EMI_SHADOW),
            StrokeKind::Inside,
        );
    }
}

fn draw_jei_arrow(painter: &Painter, rect: Rect) {
    let ink = EMI_SLOT;
    let pixel = rect.size() / vec2(12., 9.);
    for (row, (start, width)) in [
        (7., 1.),
        (7., 2.),
        (7., 3.),
        (0., 11.),
        (0., 12.),
        (0., 11.),
        (7., 3.),
        (7., 2.),
        (7., 1.),
    ]
    .into_iter()
    .enumerate()
    {
        painter.rect_filled(
            Rect::from_min_size(
                rect.min + vec2(start * pixel.x, row as f32 * pixel.y),
                vec2(width * pixel.x, pixel.y),
            ),
            CornerRadius::ZERO,
            ink,
        );
    }
}

fn draw_jei_flame(painter: &Painter, rect: Rect) {
    let pixel = rect.size() / 7.;
    for (y, row) in [
        "...x...", "..xx.x.", "..xxxx.", ".xxxxxx", "xxxoxxx", "xxoooxx", ".xxxxx.",
    ]
    .iter()
    .enumerate()
    {
        for (x, part) in row.bytes().enumerate() {
            let color = match part {
                b'x' => Color32::from_rgb(0x5A, 0x5A, 0x62),
                b'o' => Color32::from_rgb(0xD9, 0x8A, 0x3C),
                _ => continue,
            };
            painter.rect_filled(
                Rect::from_min_size(rect.min + vec2(x as f32, y as f32) * pixel, pixel),
                CornerRadius::ZERO,
                color,
            );
        }
    }
}

fn draw_shapeless_icon(painter: &Painter, pos: Pos2) {
    let ink = Stroke::new(2_f32, Color32::from_gray(155));
    for (start, end) in [(0., 14.), (14., 0.)] {
        painter.add(Shape::line(
            vec![
                pos + vec2(0., start),
                pos + vec2(5., start),
                pos + vec2(15., end),
                pos + vec2(21., end),
            ],
            ink,
        ));
        for delta in [-4., 4.] {
            painter.line_segment([pos + vec2(17., end + delta), pos + vec2(21., end)], ink);
        }
    }
}

fn texture_slot(
    ui: &mut Ui,
    t: &Text,
    rect: Rect,
    slot: &mut Option<String>,
    held: &mut Option<String>,
    textures: &HashMap<String, Option<TextureHandle>>,
    role: &str,
    tags: &crate::recipe_dump::Tags,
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
    draw_jei_slot(ui, rect, response.hovered(), role == t.recipe_output);
    let painter = ui.painter();
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1_f32, crate::design::ACCENT),
            StrokeKind::Inside,
        );
    }
    if let Some(id) = slot.as_deref() {
        let shown = browser::cycle(ui.ctx(), id, tags);
        if let Some(Some(texture)) = textures.get(shown) {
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
    if slot.as_deref().is_some_and(|id| id.starts_with('#')) {
        painter.text(
            rect.left_top(),
            Align2::LEFT_TOP,
            "#",
            FontId::monospace(14.),
            Color32::WHITE,
        );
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
            if let Some(items) = tags.get(id) {
                ui.label(items.join(", "));
            }
            if !id.starts_with('#') && textures.get(id).is_some_and(Option::is_none) {
                ui.weak(t.recipe_no_icon);
            }
        }
    });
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
    pub fn load_dump(&mut self, game: PathBuf) {
        self.browser.start(game);
    }
    pub fn configure(&mut self, profile: VersionProfile, kube: bool, ct: bool) {
        self.profile = profile;
        self.ct = ct;
        self.automatic = Backend::detect(profile, kube, ct)
    }
    pub fn export(&self) -> (Backend, VersionProfile) {
        (self.manual_backend.unwrap_or(self.automatic), self.profile)
    }

    pub fn reset_catalog(&mut self) {
        self.icons = None;
        self.textures.clear();
        self.machines = None;
        self.machine_scan = None;
        self.importing = None;
        self.output_query = None;
        self.pending_output = false;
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
                    self.apply_imported_recipe(id, raw, replace);
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.importing = None;
                    self.import_failed = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn apply_imported_recipe(&mut self, id: String, raw: String, replace: bool) {
        self.show_json = false;
        self.reset_scroll = true;
        self.editing_entry_id = None;
        let ir = serde_json::from_str(&raw)
            .ok()
            .map(|value| UniversalRecipe::parse(id.clone(), value));
        if let Some(ir) = &ir
            && let Some(parsed) = recipes::standard(ir)
        {
            self.draft = Draft {
                kind: parsed.kind,
                ingredients: parsed.ingredients,
                output: Some(parsed.output),
                count: parsed.count,
                experience: parsed.experience,
                ticks: parsed.ticks,
                id: if replace { id } else { String::new() },
                replaces: replace,
                custom: String::new(),
            };
            self.template_origin = None;
            self.choose_machine = false;
        } else {
            self.draft = Draft {
                kind: Kind::Custom,
                output: ir
                    .as_ref()
                    .and_then(|r| r.outputs.first())
                    .map(|o| o.value.label()),
                ..Default::default()
            };
            self.template_origin = Some(id.clone());
            self.choose_machine = false;
            self.draft.id = if replace { id } else { String::new() };
            self.draft.replaces = replace;
            self.draft.custom = raw;
        }
    }

    fn import_recipe(&mut self, ctx: &Context, assets: &Source, recipe: RecipeRef, replace: bool) {
        let assets = assets.clone();
        let RecipeRef { id, source } = recipe;
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.importing = Some(receiver);
        self.import_failed = false;
        let profile = self.profile;
        std::thread::spawn(move || {
            let result = assets
                .profile_recipe(profile, &source, &id)
                .map(|json| (id, json, replace));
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

    fn slots(&mut self, ui: &mut Ui, t: &Text, active_tab: Rect) {
        let empty = crate::recipe_dump::Tags::new();
        let tags = self
            .browser
            .data
            .as_ref()
            .map(|d| &d.tags)
            .or_else(|| self.machines.as_ref().map(|m| &m.tags))
            .unwrap_or(&empty);
        let kind = self.draft.kind;
        let width = ui.available_width();
        let tile = ((width - 170.) / 4.2).floor().clamp(28., 64.);
        let output_size = (tile * 1.2).round();
        let gap = if kind == Kind::Smithing { 6. } else { 0. };
        let grid_size = 3. * tile + 2. * gap;
        let multi = matches!(kind, Kind::Shaped | Kind::Shapeless | Kind::Smithing);
        let input_width = if multi { grid_size } else { tile };
        let separation = 82.;
        let layout_width = input_width + separation + output_size + 28.;
        let content_height = match kind {
            Kind::Shaped | Kind::Shapeless => grid_size,
            kind if kind.cooking() => 2. * tile + 28.,
            _ => output_size + 14.,
        };
        let card_height = content_height + 50.;
        let station = if kind == Kind::Shapeless {
            Kind::Shaped
        } else {
            kind
        };
        let catalyst = self
            .textures
            .get(category_item(station))
            .and_then(Option::as_ref);
        let bottom = if catalyst.is_some() { 48. } else { 14. };
        let (board, _) =
            ui.allocate_exact_size(vec2(width, 40. + card_height + bottom), Sense::hover());
        let painter = ui.painter().clone();
        draw_jei_panel(ui, board);
        join_station_tab(&painter, active_tab, board);
        let card = Rect::from_center_size(
            pos2(board.center().x, board.top() + 40. + card_height * 0.5),
            vec2((layout_width + 36.).min(width - 16.), card_height),
        );
        draw_jei_panel(ui, card);
        if let Some(texture) = catalyst {
            let rect = Rect::from_min_size(board.left_bottom() + vec2(8., -40.), Vec2::splat(32.));
            draw_jei_panel(ui, rect);
            painter.image(
                texture.id(),
                rect.shrink(5.),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
            ui.interact(rect, ui.id().with("recipe_station_icon"), Sense::hover())
                .on_hover_text(label(t, kind));
        }
        if kind == Kind::Shapeless {
            draw_shapeless_icon(&painter, board.right_top() + vec2(-39., 17.));
        }
        painter.text(
            board.left_top() + vec2(18., 15.),
            Align2::LEFT_TOP,
            label(t, kind),
            FontId::monospace(16.),
            EMI_INK,
        );

        let y = card.top() + 15. + content_height * 0.5;
        let first = pos2(card.center().x - layout_width * 0.5, y - grid_size * 0.5);
        let result = Rect::from_min_size(
            pos2(first.x + input_width + separation, y - output_size * 0.5),
            Vec2::splat(output_size),
        );
        draw_jei_arrow(
            &painter,
            Rect::from_min_size(pos2(first.x + input_width + 17., y - 18.), vec2(48., 36.)),
        );

        if matches!(kind, Kind::Shaped | Kind::Shapeless) {
            for (index, slot) in self.draft.ingredients.iter_mut().enumerate() {
                let at = first
                    + vec2(
                        (index % 3) as f32 * (tile + gap),
                        (index / 3) as f32 * (tile + gap),
                    );
                texture_slot(
                    ui,
                    t,
                    Rect::from_min_size(at, Vec2::splat(tile)),
                    slot,
                    &mut self.held,
                    &self.textures,
                    t.recipe_ingredient,
                    tags,
                );
            }
        } else if kind == Kind::Smithing {
            for (index, role) in [t.recipe_template, t.recipe_base, t.recipe_addition]
                .into_iter()
                .enumerate()
            {
                let at = pos2(first.x + index as f32 * (tile + gap), y - tile * 0.5);
                let rect = Rect::from_min_size(at, Vec2::splat(tile));
                texture_slot(
                    ui,
                    t,
                    rect,
                    &mut self.draft.ingredients[index],
                    &mut self.held,
                    &self.textures,
                    role,
                    tags,
                );
                painter.text(
                    rect.center_bottom() + vec2(0., 8.),
                    Align2::CENTER_TOP,
                    role,
                    FontId::proportional(11.),
                    EMI_INK,
                );
            }
        } else {
            let input_y = if kind.cooking() {
                y - (tile + 28.) * 0.5
            } else {
                y
            };
            let rect =
                Rect::from_center_size(pos2(first.x + tile * 0.5, input_y), Vec2::splat(tile));
            texture_slot(
                ui,
                t,
                rect,
                &mut self.draft.ingredients[0],
                &mut self.held,
                &self.textures,
                t.recipe_ingredient,
                tags,
            );
            if kind.cooking() {
                let center = pos2(rect.center().x, y);
                draw_jei_flame(&painter, Rect::from_center_size(center, Vec2::splat(21.)));
                let fuel = Rect::from_center_size(
                    center + vec2(0., (tile + 28.) * 0.5),
                    Vec2::splat(tile),
                );
                draw_jei_slot(ui, fuel, false, false);
                ui.interact(fuel, ui.id().with("recipe_fuel"), Sense::hover())
                    .on_hover_text(t.recipe_fuel);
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
            tags,
        );
        let badge = Rect::from_min_size(result.right_bottom() - vec2(36., 24.), vec2(32., 20.));
        painter.rect_filled(badge, 4, Color32::from_black_alpha(200));
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            format!("×{}", self.draft.count),
            FontId::monospace(14.),
            Color32::WHITE,
        );
        let plus =
            Rect::from_center_size(result.right_bottom() + vec2(16., -12.), Vec2::splat(22.));
        draw_jei_panel(ui, plus);
        painter.text(
            plus.center(),
            Align2::CENTER_CENTER,
            "+",
            FontId::monospace(14.),
            EMI_INK,
        );
        let add = ui.interact(plus, ui.id().with("recipe_add_result"), Sense::click());
        add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t.recipe_count));
        if add.on_hover_text(t.recipe_count).clicked() {
            self.draft.count = (self.draft.count + 1).min(64);
        }
        painter.text(
            result.center_bottom() + vec2(0., 10.),
            Align2::CENTER_TOP,
            t.recipe_output,
            FontId::proportional(12.),
            EMI_INK,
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
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.set_min_height(20.);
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
                        ui.add_sized(
                            [(ui.available_width() - 28.).max(12.), 20.],
                            Label::new(RichText::new(title).strong()).truncate(),
                        )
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
        busy: bool,
        height: f32,
    ) -> (bool, Vec<String>) {
        let Some(registry) = registry else {
            ui.weak(t.registry_hint);
            let build = ui
                .add_enabled(!busy, Button::new(t.registry_build))
                .clicked();
            return (build, Vec::new());
        };
        let result = ItemPickerWidget {
            id: "recipe_items",
            registry,
            files,
            textures: &self.textures,
            height: height - 32.,
            tags: true,
            enabled: true,
            selected: self.held.as_deref(),
        }
        .show_with_actions(ui, t, true);
        if result.page_changed {
            self.icons = None;
        }
        let visible = result
            .visible
            .into_iter()
            .map(|entry| entry.id.clone())
            .collect();
        let picked_id = result.picked.map(|entry| entry.id.clone());
        let context = result.context;
        if let Some(id) = picked_id {
            self.held = Some(id);
        }
        if context.is_some() {
            self.pending_context = context;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            let hand_width = (ui.available_width() * 0.40).clamp(100., 340.);
            ui.allocate_ui_with_layout(vec2(hand_width, 32.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(hand_width);
                self.in_hand_bar(ui, t, Some(registry));
            });
            let button_width = ui
                .painter()
                .layout_no_wrap(
                    t.recipe_use_id.to_owned(),
                    TextStyle::Button.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x
                + 2. * ui.spacing().button_padding.x;
            let input_width = (ui.available_width() - button_width - 8.).max(40.);
            ui.add_sized(
                [input_width, 32.],
                TextEdit::singleline(&mut self.manual).hint_text(t.recipe_manual),
            );
            let id = self.manual.trim();
            if ui
                .add_enabled(
                    recipes::valid_id(id.strip_prefix('#').unwrap_or(id)),
                    Button::new(t.recipe_use_id).min_size(vec2(button_width, 32.)),
                )
                .clicked()
            {
                self.held = Some(id.into());
            }
        });
        (false, visible)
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
                    ui.horizontal(|ui| {
                        ui.label(t.recipe_ticks);
                        ui.add(DragValue::new(&mut self.draft.ticks).range(1..=1_000_000));
                        ui.weak(ticks_in_seconds(t, f64::from(self.draft.ticks)));
                    });
                }
            });
        }
        let width = ui.available_width();
        let caption_width = |text, font| {
            ui.painter()
                .layout_no_wrap(text, font, Color32::WHITE)
                .size()
                .x
        };
        let label_width = caption_width(t.recipe_id_optional.to_owned(), FontId::proportional(12.));
        let checkbox_width = caption_width(
            t.recipe_replace.to_owned(),
            TextStyle::Button.resolve(ui.style()),
        ) + ui.spacing().icon_width
            + ui.spacing().icon_spacing;
        let reserved = label_width + checkbox_width + 2. * ui.spacing().item_spacing.x + 8.;
        let input_width = (width - reserved).clamp(112., 320.);
        let row = |ui: &mut Ui| {
            ui.label(RichText::new(t.recipe_id_optional).size(12.).weak());
            ui.add(
                TextEdit::singleline(&mut self.draft.id)
                    .desired_width(input_width)
                    .hint_text("kubejs:custom_recipe"),
            );
            ui.checkbox(&mut self.draft.replaces, t.recipe_replace);
        };
        if width >= reserved + input_width {
            ui.horizontal(row);
        } else {
            ui.horizontal_wrapped(row);
        }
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
                let Some(_) = registry else {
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
                    .max_height(ui.available_height().max(80.))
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

    fn diagram(&self, ui: &mut Ui, t: &Text, r: &UniversalRecipe, visible: &mut Vec<String>) {
        let layout = StationLayout::resolve(r);
        let cols = layout
            .slots
            .iter()
            .map(|s| s.1 + 1)
            .max()
            .unwrap_or(9)
            .max(5);
        let rows = layout
            .slots
            .iter()
            .map(|s| s.2 + 1)
            .chain(layout.decorations.iter().map(|d| d.2 + 1))
            .max()
            .unwrap_or(1);
        let side = (ui.available_width() / cols as f32).clamp(18., 54.);
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), rows as f32 * side + 8.),
            Sense::hover(),
        );
        let cell = |x: usize, y: usize| {
            Rect::from_min_size(
                pos2(
                    rect.center().x - side * cols as f32 / 2. + side * x as f32,
                    rect.top() + 4. + side * y as f32,
                ),
                Vec2::splat(side),
            )
        };
        let mut input = 0;
        let mut output = 0;
        for (role, x, y) in layout.slots {
            let slot = cell(x, y);
            let stack = match role {
                Role::Fuel => None,
                Role::Output => {
                    output += 1;
                    r.outputs
                        .get(output - 1)
                        .map(|o| (&o.value, o.count, o.chance))
                }
                _ => {
                    input += 1;
                    let s = if r.inputs.first().is_some_and(|s| s.grid_pos.is_some())
                        && r.recipe_type.starts_with("minecraft:")
                    {
                        r.inputs.iter().find(|s| s.grid_pos == Some((x, y)))
                    } else {
                        r.inputs.get(input - 1)
                    };
                    s.map(|s| (&s.value, s.count, 1.))
                }
            };
            if !ui.is_rect_visible(slot) {
                continue;
            }
            let response = ui.interact(slot, ui.id().with(("diagram", x, y)), Sense::hover());
            draw_jei_slot(ui, slot, response.hovered(), role == Role::Output);
            if role == Role::Fuel {
                response.on_hover_text(t.recipe_fuel);
                continue;
            }
            if role == Role::Catalyst {
                ui.painter().text(
                    slot.left_top(),
                    Align2::LEFT_TOP,
                    "◆",
                    FontId::proportional(12.),
                    Color32::GOLD,
                );
            }
            if let Some((value, count, chance)) = stack {
                let chance = chance.clamp(0., 1.);
                let label = value.label();
                let id = match value {
                    crate::recipe_ir::Ingredient::Item(id, _) => id.as_str(),
                    _ => label.as_str(),
                };
                let tags = self
                    .browser
                    .data
                    .as_ref()
                    .map(|d| &d.tags)
                    .or_else(|| self.machines.as_ref().map(|m| &m.tags));
                let id = tags.map_or(id, |tags| browser::cycle(ui.ctx(), id, tags));
                visible.push(id.into());
                let painter = ui.painter().with_clip_rect(slot.intersect(ui.clip_rect()));
                if let Some(Some(texture)) = self.textures.get(id) {
                    painter.image(
                        texture.id(),
                        slot.shrink(side * 0.12),
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                } else {
                    let short = id
                        .split_once(':')
                        .map_or(id, |x| x.1)
                        .chars()
                        .take(4)
                        .collect::<String>();
                    painter.text(
                        slot.center(),
                        Align2::CENTER_CENTER,
                        short,
                        FontId::monospace((side / 4.).min(13.)),
                        Color32::WHITE,
                    );
                }
                if count != 1 {
                    painter.text(
                        slot.right_bottom() - vec2(3., 2.),
                        Align2::RIGHT_BOTTOM,
                        count,
                        FontId::monospace(13.),
                        Color32::WHITE,
                    );
                }
                if chance != 1. {
                    painter.text(
                        slot.left_top() + vec2(2., 2.),
                        Align2::LEFT_TOP,
                        format!("{}%", chance * 100.),
                        FontId::monospace(11.),
                        Color32::GOLD,
                    );
                }
                if label.starts_with('#') {
                    painter.text(
                        slot.left_top(),
                        Align2::LEFT_TOP,
                        "#",
                        FontId::monospace(13.),
                        Color32::WHITE,
                    );
                }
                response.on_hover_ui(|ui| {
                    ui.label(format!("{label} × {count} · {:.1}%", chance * 100.));
                    if let Some(items) = tags.and_then(|m| m.get(&label)) {
                        ui.label(items.join(", "));
                    }
                });
            }
        }
        for (dec, x, y) in layout.decorations {
            let slot = cell(x, y);
            match dec {
                Decoration::Fire => draw_jei_flame(ui.painter(), slot.shrink(side * 0.2)),
                Decoration::Tank => {
                    ui.painter().rect_filled(
                        Rect::from_min_size(slot.min + vec2(3., 4.), vec2(3., side - 8.)),
                        0,
                        Color32::LIGHT_BLUE,
                    );
                }
                Decoration::Shapeless => {
                    draw_shapeless_icon(ui.painter(), slot.center() - vec2(10., 7.))
                }
                Decoration::Arrow => draw_jei_arrow(
                    ui.painter(),
                    Rect::from_center_size(slot.center(), vec2(side * 1.5, side * 0.55)),
                ),
            }
        }
        ui.horizontal_wrapped(|ui| {
            for p in &r.params {
                let mut value = p
                    .value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| p.value.to_string());
                if is_tick_param(&p.key)
                    && let Some(n) = p.value.as_f64()
                {
                    value += &ticks_in_seconds(t, n)
                }
                ui.small(format!("{} · {value}", param_label(t, &p.key)));
            }
        });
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
        let ir = UniversalRecipe::parse(self.draft.id.clone(), recipe.clone());
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt("machine_fields")
            .max_height(ui.available_height().max(80.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.diagram(ui, t, &ir, visible);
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
                            ui.horizontal_wrapped(|ui| {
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
                                if is_tick_param(&param.key)
                                    && let Some(ticks) = number.as_f64()
                                {
                                    ui.weak(ticks_in_seconds(t, ticks));
                                }
                            })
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
        let parsed = if self.draft.custom.len() <= 2 * 1024 * 1024 {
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
                        .max_height(ui.available_height().max(80.))
                        .auto_shrink([false, false])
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

    fn set_kind(&mut self, kind: Kind) {
        self.browser.active = false;
        if self.draft.kind != kind {
            self.draft.kind = kind;
            self.draft.ticks = kind.default_ticks();
            self.reset_scroll = true;
        }
    }

    fn station_tabs(&mut self, ui: &mut Ui, t: &Text) -> Rect {
        let count = Kind::ALL.len() as f32;
        let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
        let width = (strip.width() / count).min(40.);
        let mut active_tab = Rect::NOTHING;
        for (index, kind) in Kind::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_max(
                pos2(strip.left() + (width * index as f32).round(), strip.top()),
                pos2(
                    (strip.left() + (width * (index + 1) as f32).round() - 2.).min(strip.right()),
                    strip.bottom(),
                ),
            );
            let title = label(t, kind);
            let response = ui.interact(rect, ui.id().with(("station", index)), Sense::click());
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    true,
                    self.draft.kind == kind,
                    title,
                )
            });
            if response.clicked() {
                self.set_kind(kind);
            }
            let active = self.draft.kind == kind;
            draw_jei_panel(ui, rect);
            let painter = ui.painter();
            if !active && !response.hovered() {
                painter.rect_filled(
                    rect.shrink(4.),
                    CornerRadius::ZERO,
                    Color32::from_black_alpha(20),
                );
            }
            let icon = self
                .textures
                .get(category_item(kind))
                .and_then(Option::as_ref);
            let font = FontId::proportional(12.);
            if let Some(texture) = icon {
                painter.image(
                    texture.id(),
                    Rect::from_center_size(rect.center(), Vec2::splat(24.)),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                let short: String = title.chars().take(2).collect();
                painter.text(rect.center(), Align2::CENTER_CENTER, short, font, EMI_INK);
            }
            if response.has_focus() {
                painter.rect_stroke(
                    rect.shrink(4.),
                    CornerRadius::ZERO,
                    Stroke::new(1_f32, EMI_INK),
                    StrokeKind::Inside,
                );
            }
            if active {
                active_tab = rect;
            }
            response.on_hover_text(title);
        }
        active_tab
    }

    pub fn reload_saved_entries(&mut self) {
        self.loaded_game = None;
    }
    fn ensure_my_recipes(&mut self, game: &Path) {
        if self.loaded_game.as_deref() == Some(game) {
            return;
        }
        if self.loaded_game.is_some() {
            self.manual_backend = None;
        }
        self.loaded_game = Some(game.to_path_buf());
        self.my_recipes = recipes::load_custom_recipes(game).unwrap_or_default();
        self.editing_entry_id = None;
    }

    pub fn show_header(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        assets: &Source,
    ) -> Option<Action> {
        self.poll(ui.ctx());
        self.browser.poll(ui.ctx());
        if let Some(data) = self.browser.data.as_mut().and_then(std::sync::Arc::get_mut)
            && let Some(machines) = &mut self.machines
        {
            for (id, items) in machines.tags.drain() {
                data.tags.entry(id).or_insert(items);
            }
        }
        if let Some(registry) = registry
            && self.machines.is_none()
            && self.machine_scan.is_none()
        {
            let tags = registry
                .entries
                .iter()
                .filter(|e| {
                    e.kind == ResourceKind::Tag && e.tag_registry.as_deref() == Some("item")
                })
                .map(|e| RecipeRef {
                    id: e.id.clone(),
                    source: e.source.clone(),
                })
                .collect();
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
            let profile = self.profile;
            let ctx = ui.ctx().clone();
            let (sender, receiver) = mpsc::channel();
            self.machine_scan = Some(receiver);
            std::thread::spawn(move || {
                let mut machines = assets.catalog(profile, recipes);
                machines.tags = assets.item_tags(tags);
                let _ = sender.send(machines);
                ctx.request_repaint();
            });
        }

        self.ensure_my_recipes(&assets.game);
        let mut close = false;
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} › {}", t.gameplay, t.recipe_builder))
                    .size(18.)
                    .color(Color32::from_gray(236)),
            );
            if let Some(d) = &self.browser.data {
                let title = t.recipe_dump.replacen("{}", &d.viewer, 1).replacen(
                    "{}",
                    &d.categories.len().to_string(),
                    1,
                );
                let mut info = d.game.join(".modklin").join("dump").display().to_string();
                for note in &d.notes {
                    info.push('\n');
                    info.push_str(note);
                }
                if ui
                    .selectable_label(self.browser.active, title)
                    .on_hover_text(info)
                    .clicked()
                {
                    self.show_my_recipes = false;
                    self.importing = None;
                    self.browser.query.clear();
                    self.browser.filter(None);
                }
            }
            if self.browser.pending.is_some() {
                ui.spinner();
                ui.weak(t.recipe_loading_dump);
            } else if !self.browser.active {
                let response = ui.weak(t.recipe_static);
                if let Some(error) = &self.browser.error {
                    response.on_hover_text(format!("{}\n{error}", t.recipe_dump_error));
                }
            }
            ComboBox::from_id_salt("recipe_category_select")
                .selected_text(if self.browser.active {
                    t.recipe_builder
                } else {
                    label(t, self.draft.kind)
                })
                .show_ui(ui, |ui| {
                    for kind in Kind::ALL {
                        if ui
                            .selectable_label(kind == self.draft.kind, label(t, kind))
                            .clicked()
                        {
                            self.show_my_recipes = false;
                            self.set_kind(kind);
                        }
                    }
                });
            let my_label = format!("{} ({})", t.recipe_my_recipes, self.my_recipes.len());
            let my_btn = if self.show_my_recipes {
                Button::new(
                    RichText::new(my_label)
                        .strong()
                        .color(Color32::from_gray(20)),
                )
                .fill(crate::design::ACCENT)
            } else {
                Button::new(my_label)
            };
            if ui.add(my_btn).clicked() {
                self.show_my_recipes = !self.show_my_recipes;
            }
            if ui.button(t.config_close).clicked() {
                close = true;
            }
        });
        if !self.show_my_recipes {
            ui.add_space(6.);
            if self.browser.active {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(
                            TextEdit::singleline(&mut self.browser.query)
                                .hint_text(t.recipe_search_recipes),
                        )
                        .changed()
                    {
                        self.browser.filter(None);
                    }
                    if let Some(original) = registry.and_then(|r| self.browser.original(r))
                        && ui
                            .button(t.recipe_original)
                            .on_hover_text(&original.id)
                            .clicked()
                    {
                        self.browser.active = false;
                        self.recipe_query = original.id.clone();
                        self.output_query = None;
                        self.recipe_page = 0;
                        self.import_recipe(ui.ctx(), assets, original, true);
                    }
                });
            } else if let Some(a) = self.recipe_search(ui, t, registry, assets) {
                action = Some(a);
            }
        }
        if close { Some(Action::Close) } else { action }
    }

    fn recipe_search(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        assets: &Source,
    ) -> Option<Action> {
        let mut action = None;
        let width = ui.available_width();
        let can_choose_machine = self.draft.kind == Kind::Custom
            && (!self.choose_machine || !self.draft.custom.is_empty());
        let machine_width = if can_choose_machine {
            ui.painter()
                .layout_no_wrap(
                    t.recipe_machine_choose.to_owned(),
                    TextStyle::Button.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x
                + 2. * ui.spacing().button_padding.x
                + 8.
        } else {
            0.
        };
        let row = |ui: &mut Ui| {
            let query_width = (width - machine_width - 245.).clamp(115., 240.);
            if ui
                .add_sized(
                    [query_width, 30.],
                    TextEdit::singleline(&mut self.recipe_query).hint_text(t.recipe_search_recipes),
                )
                .changed()
            {
                self.recipe_page = 0;
                self.output_query = None;
                self.pending_output = false;
            }
            let outputs = self
                .output_query
                .as_ref()
                .and_then(|id| self.machines.as_ref()?.outputs.get(id));
            let needle = crate::item_names::normalize(&self.recipe_query);
            let matches: Vec<_> = registry
                .into_iter()
                .flat_map(|registry| &registry.entries)
                .filter(|entry| {
                    entry.kind == ResourceKind::Recipe
                        && if self.output_query.is_some() {
                            outputs.is_some_and(|ids| ids.contains(&entry.id))
                        } else {
                            entry.search_score(&needle).is_some()
                        }
                })
                .collect();
            let previous = self.recipe_page;
            let pages = matches.len();
            self.recipe_page = self.recipe_page.min(pages.saturating_sub(1));
            if ui
                .add_enabled(self.recipe_page > 0, Button::new("‹"))
                .clicked()
            {
                self.recipe_page -= 1;
            }
            ui.label(format!(
                "{} / {pages}",
                if pages == 0 { 0 } else { self.recipe_page + 1 }
            ));
            if ui
                .add_enabled(self.recipe_page + 1 < pages, Button::new("›"))
                .clicked()
            {
                self.recipe_page += 1;
            }
            self.recipe_match = matches.get(self.recipe_page).map(|entry| RecipeRef {
                id: entry.id.clone(),
                source: entry.source.clone(),
            });
            let auto = self.pending_output && self.machines.is_some();
            if auto {
                self.pending_output = false
            }
            if let Some(recipe) = self.recipe_match.clone() {
                let id_width = (width - query_width - machine_width - 145.).clamp(96., 320.);
                if ui
                    .add_enabled_ui(self.importing.is_none(), |ui| {
                        ui.add_sized([id_width, 26.], Button::new(&recipe.id).truncate())
                    })
                    .inner
                    .on_hover_text(format!("{} · {}", t.recipe_existing, recipe.id))
                    .clicked()
                    || auto
                    || previous != self.recipe_page
                {
                    self.import_recipe(ui.ctx(), assets, recipe, true);
                }
            } else if self.pending_output {
                ui.spinner();
            } else if !self.recipe_query.is_empty() {
                ui.weak(t.no_matches);
            }
            let remove_target = if self.draft.replaces && recipes::valid_id(self.draft.id.trim()) {
                Some(self.draft.id.trim().to_owned())
            } else {
                self.recipe_match.as_ref().map(|r| r.id.clone())
            };
            if let Some(target_id) = remove_target {
                let rm_btn = Button::new(
                    RichText::new(t.recipe_remove_from_game).color(ui.visuals().error_fg_color),
                );
                if ui.add(rm_btn).clicked() {
                    action = Some(self.remove_game_recipe(t, target_id));
                }
            }
            if can_choose_machine && ui.button(t.recipe_machine_choose).clicked() {
                self.choose_machine = !self.choose_machine;
                self.show_json = false;
                self.reset_scroll = true;
            }
            if self.importing.is_some() {
                ui.spinner();
            } else if self.import_failed {
                ui.colored_label(ui.visuals().error_fg_color, t.recipe_archive_error);
            }
        };
        if width >= 920. {
            ui.horizontal(row);
        } else {
            ui.horizontal_wrapped(row);
        }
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
        minecraft: Option<&str>,
    ) -> Option<Action> {
        self.ensure_my_recipes(&assets.game);
        if self.show_my_recipes {
            return self.show_my_recipes_tab(ui, t, registry, files, assets, availability);
        }
        let width = ui.available_width();
        let height = ui.available_height().max(80.);
        let reset_scroll = std::mem::take(&mut self.reset_scroll);
        let mut visible = Vec::new();
        let mut action = None;
        let mut left = |this: &mut Self, ui: &mut Ui| {
            let controls_id = ui.make_persistent_id("recipe_bottom_controls_height");
            let controls_height = ui
                .data(|data| data.get_temp::<f32>(controls_id))
                .unwrap_or(230.);
            let station_height =
                (height - controls_height - 12. - 2. * ui.spacing().item_spacing.y).max(235.);
            ui.vertical(|ui| {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    if this.browser.active {
                        ui.spacing_mut().item_spacing.y = 4.;
                        let w = ui.available_width().min(610.);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.add_space((ui.available_width() - w) * 0.5);
                            ui.vertical(|ui| {
                                ui.set_width(w);
                                this.dump_card(ui, t, &mut visible, minecraft);
                            });
                        });
                        return;
                    }
                    let active_tab = this.station_tabs(ui, t);
                    let body_height = station_height - active_tab.height();
                    if this.draft.kind == Kind::Custom {
                        let response = Frame::new()
                            .fill(EMI_SURFACE)
                            .stroke(Stroke::new(2_f32, Color32::BLACK))
                            .inner_margin(12)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_height((body_height - 28.).max(140.));
                                *ui.visuals_mut() = crate::design::visuals(true);
                                ui.spacing_mut().item_spacing.y = 5.;
                                if this.draft.custom.trim().is_empty() {
                                    ui.weak(t.recipe_pick_machine_or_existing);
                                }
                                this.machine_template(
                                    ui,
                                    t,
                                    registry,
                                    files,
                                    assets,
                                    availability.busy,
                                )
                            });
                        draw_jei_bevel(
                            ui.painter(),
                            response.response.rect.shrink(2.),
                            Color32::WHITE,
                            EMI_SHADOW,
                        );
                        join_station_tab(ui.painter(), active_tab, response.response.rect);
                        let (build, items) = response.inner;
                        visible.extend(items);
                        if build {
                            action = Some(Action::Build);
                        }
                    } else {
                        this.slots(ui, t, active_tab);
                    }
                });
            });
            ui.add_space(12.);
            let controls = ui.vertical(|ui| {
                if this.browser.active && this.browser.pages.is_empty() {
                    return;
                }
                this.fields(ui, t);
                ui.add_space(6.);
                if let Some(next) = this.script_panel(ui, t, registry, &availability, minecraft) {
                    action = Some(next);
                }
            });
            let measured = controls.response.rect.height();
            if (measured - controls_height).abs() > 0.5 {
                ui.data_mut(|data| data.insert_temp(controls_id, measured));
                ui.ctx().request_repaint();
            }
        };
        let right = |this: &mut Self, ui: &mut Ui| {
            Frame::group(ui.style())
                .fill(Color32::from_rgb(28, 28, 31))
                .inner_margin(16)
                .corner_radius(10)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    this.picker(ui, t, registry, files, availability.busy, height)
                })
                .inner
        };
        let left_scroll = ScrollArea::vertical()
            .id_salt("recipe_builder")
            .max_height(height)
            .auto_shrink([false, false]);
        let left_scroll = if reset_scroll {
            left_scroll.vertical_scroll_offset(0.)
        } else {
            left_scroll
        };
        let (build, items) = if width >= 850. {
            let left_width = ((width - 24.) * 0.55).floor();
            let right_width = width - 24. - left_width;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 24.;
                ui.allocate_ui_with_layout(
                    vec2(left_width, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(left_width);
                        left_scroll
                            .max_width(left_width)
                            .show(ui, |ui| left(self, ui));
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(right_width, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(right_width);
                        ScrollArea::vertical()
                            .id_salt("recipe_item_catalog")
                            .max_width(right_width)
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| right(self, ui))
                            .inner
                    },
                )
                .inner
            })
            .inner
        } else {
            left_scroll
                .max_width(width)
                .show(ui, |ui| {
                    left(self, ui);
                    ui.add_space(16.);
                    right(self, ui)
                })
                .inner
        };
        if build && action.is_none() {
            action = Some(Action::Build);
        }
        if let Some(ctx_action) = self.pending_context.take() {
            match ctx_action {
                ContextAction::RemoveByOutput(item_id) => {
                    let filter = RemoveFilter {
                        output: Some(item_id.clone()),
                        ..Default::default()
                    };
                    action = Some(self.add_remove_filter(t, filter, Some(item_id)));
                }
                ContextAction::RemoveByInput(item_id) => {
                    let filter = RemoveFilter {
                        input: Some(item_id.clone()),
                        ..Default::default()
                    };
                    action = Some(self.add_remove_filter(t, filter, Some(item_id)));
                }
                ContextAction::ShowRecipes(item_id) => {
                    if self.browser.data.is_some() {
                        self.browser.query = item_id.clone();
                        self.browser.filter(Some(&item_id));
                    } else {
                        self.output_query = Some(item_id.clone());
                        self.pending_output = true;
                        self.recipe_query = item_id;
                    }
                    self.recipe_page = 0;
                    self.show_my_recipes = false;
                }
            }
        }
        visible.extend(items);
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
                .filter_map(|id| {
                    let tags = self
                        .browser
                        .data
                        .as_ref()
                        .map(|d| &d.tags)
                        .or_else(|| self.machines.as_ref().map(|m| &m.tags));
                    resource(
                        registry,
                        tags.map_or(id, |tags| browser::cycle(ui.ctx(), id, tags)),
                    )
                })
                .collect();
            self.load_icons(ui.ctx(), assets, wants);
        }
        action
    }

    fn backend_selector(&mut self, ui: &mut Ui, t: &Text) {
        let (backend, p) = self.export();
        let v = p.version;
        ComboBox::from_id_salt("recipe_export_backend")
            .selected_text(format!("{} · {}.{}.{}", backend.name(), v.0, v.1, v.2))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.manual_backend, None, t.recipe_auto);
                for b in [
                    Backend::KubeJsV7,
                    Backend::KubeJsV6,
                    Backend::KubeJsLegacy,
                    Backend::CraftTweaker,
                ] {
                    ui.selectable_value(&mut self.manual_backend, Some(b), b.name());
                }
            });
    }
    fn script_panel(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        mode: &Availability,
        minecraft: Option<&str>,
    ) -> Option<Action> {
        let mut script = Err(Error::Unsupported);
        let mut action = None;
        Frame::group(ui.style())
            .fill(Color32::from_gray(20))
            .inner_margin(10)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong(t.recipe_code);
                    self.backend_selector(ui, t);
                    let (backend, p) = self.export();
                    if backend == Backend::CraftTweaker {
                        ui.weak("scripts/modklin_recipes.zs");
                    } else {
                        ui.add(TextEdit::singleline(&mut self.filename).desired_width(150.))
                            .on_hover_text(format!(
                                "{} · kubejs/server_scripts/",
                                t.recipe_save_where
                            ));
                    }
                    let id = if backend != Backend::CraftTweaker {
                        String::new()
                    } else {
                        self.editing_entry_id.clone().unwrap_or_else(|| {
                            if self.draft.id.trim().is_empty() {
                                self.next_auto_id()
                            } else {
                                self.draft.id.trim().into()
                            }
                        })
                    };
                    script = backend.preview(&self.draft, p, &id);
                });
                ui.separator();
                ScrollArea::both()
                    .id_salt("recipe_script")
                    .max_height(100.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match &script {
                        Ok(code) => {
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
                        }
                        Err(error) => {
                            ui.weak(match error {
                                Error::Ingredient => t.recipe_wrong_input,
                                Error::Output => t.recipe_wrong_output,
                                Error::Id => t.recipe_wrong_id,
                                Error::Custom if self.draft.custom.trim().is_empty() => {
                                    t.recipe_pick_machine_or_existing
                                }
                                Error::Custom => t.recipe_wrong_custom,
                                Error::Cooking => t.recipe_wrong_cooking,
                                Error::Unsupported => t.recipe_unsupported,
                            });
                        }
                    });
            });
        ui.vertical(|ui| {
            let ct = self.export().0 == Backend::CraftTweaker;
            let installed = if ct { self.ct } else { mode.kubejs };
            if !installed {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "{} · {}",
                        t.recipe_no_mod,
                        if ct { "CraftTweaker" } else { "KubeJS" }
                    ),
                );
            }
            ui.add_space(2.);
            let enabled = mode.writable
                && installed
                && !mode.busy
                && self.importing.is_none()
                && (ct
                    || self.filename.trim().ends_with(".js")
                        && !self.filename.contains(['/', '\\']))
                && script.is_ok();
            let export = self.draft.recipe_json(minecraft);
            let controls = |ui: &mut Ui| {
                if ui
                    .add(Button::new(t.recipe_clear).min_size(vec2(0., 34.)))
                    .clicked()
                {
                    let kind = self.draft.kind;
                    self.draft = Draft {
                        kind,
                        ticks: kind.default_ticks(),
                        ..Draft::default()
                    };
                    self.held = None;
                    self.choose_machine = true;
                    self.template_origin = None;
                    self.show_json = false;
                    self.copied = false;
                }
                let mut buttons = |ui: &mut Ui| {
                    let export_button = ui.add_enabled(
                        !mode.busy && export.is_some(),
                        Button::new(t.recipe_export_json).min_size(vec2(0., 34.)),
                    );
                    if export.is_none() {
                        export_button
                            .clone()
                            .on_disabled_hover_text(t.recipe_export_unavailable);
                    }
                    if export_button.clicked()
                        && let Some(data) = &export
                    {
                        let filename = recipes::export_filename(self.draft.id.trim());
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .set_file_name(filename)
                            .save_file()
                        {
                            action = Some(Action::Export(path, data.clone()));
                        }
                    }
                    if ui
                        .add_enabled(
                            script.is_ok(),
                            Button::new(t.recipe_copy).min_size(vec2(0., 34.)),
                        )
                        .clicked()
                        && let Ok(code) = &script
                    {
                        ui.ctx().copy_text(code.clone());
                        self.copied = true;
                    }
                    let save = Button::new(
                        RichText::new(t.recipe_save)
                            .strong()
                            .color(Color32::from_gray(20)),
                    )
                    .fill(crate::design::ACCENT);
                    let disabled_alpha = ui.visuals().disabled_alpha;
                    ui.visuals_mut().disabled_alpha = 0.45;
                    let save_response = ui.add_enabled(enabled, save.min_size(vec2(0., 34.)));
                    ui.visuals_mut().disabled_alpha = disabled_alpha;
                    if save_response.clicked()
                        && let Ok(fragment) = self.draft.fragment()
                    {
                        action = Some(self.save_current_recipe(t, registry, fragment));
                    }
                };
                let button_width = [t.recipe_export_json, t.recipe_copy, t.recipe_save]
                    .into_iter()
                    .map(|text| {
                        let mut label = RichText::new(text);
                        if text == t.recipe_save {
                            label = label.strong();
                        }
                        WidgetText::from(label)
                            .into_galley(
                                ui,
                                Some(TextWrapMode::Extend),
                                f32::INFINITY,
                                TextStyle::Button,
                            )
                            .size()
                            .x
                            + 2. * ui.spacing().button_padding.x
                    })
                    .sum::<f32>()
                    + 2. * ui.spacing().item_spacing.x;
                let slack = ui.available_width() - button_width - 4.;
                if slack > ui.spacing().item_spacing.x {
                    ui.add_space(slack);
                }
                buttons(ui);
            };
            if ui.available_width() >= 570. {
                ui.horizontal(controls);
            } else {
                ui.horizontal_wrapped(controls);
            }
            if self.copied {
                ui.weak(t.recipe_copied);
            }
        });
        action
    }

    fn next_auto_id(&self) -> String {
        let mut n = 1usize;
        loop {
            let candidate = format!("modklin:recipe_{n}");
            if self.my_recipes.iter().all(|e| e.id != candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    fn station_title(&self, t: &Text) -> String {
        if self.draft.kind == Kind::Custom
            && let Some(origin) = &self.template_origin
        {
            return origin.clone();
        }
        label(t, self.draft.kind).to_string()
    }

    fn save_current_recipe(
        &mut self,
        t: &Text,
        registry: Option<&Registry>,
        fragment: String,
    ) -> Action {
        let target_file = self.filename.trim().to_owned();
        let raw_id = self.draft.id.trim().to_owned();
        let entry_id = if let Some(editing) = &self.editing_entry_id {
            editing.clone()
        } else if !raw_id.is_empty() {
            raw_id.clone()
        } else {
            self.next_auto_id()
        };

        let result_item = self.draft.output.clone();
        let title = result_item
            .as_deref()
            .and_then(|id| registry.and_then(|r| resource(r, id)))
            .map(|e| e.display_name(t.russian).to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if !raw_id.is_empty() {
                    raw_id.clone()
                } else {
                    entry_id.clone()
                }
            });

        let entry = CustomRecipeEntry {
            id: entry_id.clone(),
            kind: CustomRecipeKind::Add,
            enabled: true,
            station: self.station_title(t),
            result_item,
            title,
            target_file: target_file.clone(),
            payload: Some(RecipePayload::from_draft(
                &self.draft,
                self.template_origin.clone(),
            )),
            remove_filter: None,
            kubejs_fragment: fragment,
        };

        let mut affected = vec![target_file];
        if let Some(pos) = self.my_recipes.iter().position(|e| e.id == entry_id) {
            let old_file = self.my_recipes[pos].target_file.clone();
            if !affected.contains(&old_file) {
                affected.push(old_file);
            }
            self.my_recipes[pos] = entry;
        } else {
            self.my_recipes.push(entry);
        }
        self.editing_entry_id = Some(entry_id);
        Action::Sync(self.my_recipes.clone(), affected)
    }

    fn remove_game_recipe(&mut self, t: &Text, target_id: String) -> Action {
        let filter = RemoveFilter {
            recipe_id: Some(target_id),
            ..Default::default()
        };
        self.add_remove_filter(t, filter, self.draft.output.clone())
    }

    fn add_remove_filter(
        &mut self,
        t: &Text,
        filter: RemoveFilter,
        result_item: Option<String>,
    ) -> Action {
        let target_file = self.filename.trim().to_owned();
        let summary = filter.summary();
        let entry_id = format!("remove:{summary}");
        let kubejs_fragment = filter
            .to_kubejs_fragment()
            .unwrap_or_else(|| "  // empty remove filter".to_string());
        let entry = CustomRecipeEntry {
            id: entry_id.clone(),
            kind: CustomRecipeKind::Remove,
            enabled: true,
            station: t.recipe_station_remove.to_string(),
            result_item,
            title: summary,
            target_file: target_file.clone(),
            payload: None,
            remove_filter: Some(filter),
            kubejs_fragment,
        };

        let mut affected = vec![target_file];
        if let Some(pos) = self.my_recipes.iter().position(|e| e.id == entry_id) {
            let old_file = self.my_recipes[pos].target_file.clone();
            if !affected.contains(&old_file) {
                affected.push(old_file);
            }
            self.my_recipes[pos] = entry;
        } else {
            self.my_recipes.push(entry);
        }
        Action::Sync(self.my_recipes.clone(), affected)
    }

    fn show_my_recipes_tab(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        availability: Availability,
    ) -> Option<Action> {
        let mut action = None;
        let mut icons_needed = Vec::new();
        ui.horizontal_wrapped(|ui| {
            self.backend_selector(ui, t);
            let ct = self.export().0 == Backend::CraftTweaker;
            let installed = if ct { self.ct } else { availability.kubejs };
            if ui
                .add_enabled(
                    availability.writable
                        && !availability.busy
                        && installed
                        && !self.my_recipes.is_empty(),
                    Button::new(t.recipe_sync),
                )
                .clicked()
            {
                action = Some(Action::Sync(self.my_recipes.clone(), vec![]));
            }
            if !installed {
                ui.weak(format!(
                    "{} · {}",
                    t.recipe_no_mod,
                    if ct { "CraftTweaker" } else { "KubeJS" }
                ));
            }
        });
        let ct_target = self.export().0 == Backend::CraftTweaker;

        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.my_recipes_query)
                    .hint_text(t.recipe_my_search)
                    .desired_width((ui.available_width() - 240.).clamp(140., 340.)),
            );
            let toggle_btn = if self.remove_builder.open {
                Button::new(
                    RichText::new(t.recipe_rm_panel)
                        .strong()
                        .color(Color32::from_gray(20)),
                )
                .fill(crate::design::ACCENT)
            } else {
                Button::new(t.recipe_rm_panel)
            };
            if ui.add(toggle_btn).clicked() {
                self.remove_builder.open = !self.remove_builder.open;
            }
        });
        ui.add_space(6.);

        if self.remove_builder.open {
            Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .corner_radius(6)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mode_label = |m: RemoveMode| match m {
                        RemoveMode::Output => t.recipe_rm_mode_output,
                        RemoveMode::Input => t.recipe_rm_mode_input,
                        RemoveMode::Mod => t.recipe_rm_mode_mod,
                        RemoveMode::Type => t.recipe_rm_mode_type,
                        RemoveMode::Id => t.recipe_rm_mode_id,
                    };
                    ui.horizontal_wrapped(|ui| {
                        ComboBox::from_id_salt("recipe_rm_mode")
                            .width(190.)
                            .selected_text(mode_label(self.remove_builder.mode))
                            .show_ui(ui, |ui| {
                                for m in [
                                    RemoveMode::Output,
                                    RemoveMode::Input,
                                    RemoveMode::Mod,
                                    RemoveMode::Type,
                                    RemoveMode::Id,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.remove_builder.mode,
                                            m,
                                            mode_label(m),
                                        )
                                        .changed()
                                    {
                                        self.remove_builder.value.clear();
                                    }
                                }
                            });

                        match self.remove_builder.mode {
                            RemoveMode::Mod => {
                                let mut mods: Vec<String> = files
                                    .iter()
                                    .filter(|f| f.enabled == Some(true))
                                    .flat_map(|f| f.mods.iter().map(|m| m.id.clone()))
                                    .collect();
                                if let Some(reg) = registry {
                                    for entry in &reg.entries {
                                        if let Some((ns, _)) = entry.id.split_once(':')
                                            && ns != "minecraft"
                                        {
                                            mods.push(ns.to_string());
                                        }
                                    }
                                }
                                mods.sort();
                                mods.dedup();
                                if self.remove_builder.value.is_empty()
                                    && let Some(first) = mods.first()
                                {
                                    self.remove_builder.value = first.clone();
                                }
                                ComboBox::from_id_salt("recipe_rm_mod_select")
                                    .width(200.)
                                    .selected_text(&self.remove_builder.value)
                                    .show_ui(ui, |ui| {
                                        for m in &mods {
                                            ui.selectable_value(
                                                &mut self.remove_builder.value,
                                                m.clone(),
                                                m,
                                            );
                                        }
                                    });
                            }
                            RemoveMode::Output | RemoveMode::Input => {
                                ui.add(
                                    TextEdit::singleline(&mut self.remove_builder.value)
                                        .hint_text("minecraft:iron_ingot / #tag")
                                        .desired_width(210.),
                                );
                                if let Some(held) = &self.held
                                    && ui.button(t.recipe_rm_take_hand).clicked()
                                {
                                    self.remove_builder.value = held.clone();
                                }
                                ui.label(t.recipe_rm_station_filter);
                                let station_options: [(&str, &str); 9] = [
                                    ("", t.recipe_rm_any_station),
                                    ("minecraft:crafting_shaped", t.recipe_shaped),
                                    ("minecraft:crafting_shapeless", t.recipe_shapeless),
                                    ("minecraft:smelting", t.recipe_smelting),
                                    ("minecraft:blasting", t.recipe_blasting),
                                    ("minecraft:smoking", t.recipe_smoking),
                                    ("minecraft:campfire_cooking", t.recipe_campfire),
                                    ("minecraft:stonecutting", t.recipe_stonecutting),
                                    ("minecraft:smithing_transform", t.recipe_smithing),
                                ];
                                let cur_station = station_options
                                    .iter()
                                    .find(|(id, _)| *id == self.remove_builder.station_type)
                                    .map(|(_, l)| *l)
                                    .unwrap_or(self.remove_builder.station_type.as_str());
                                ComboBox::from_id_salt("recipe_rm_station")
                                    .width(170.)
                                    .selected_text(cur_station)
                                    .show_ui(ui, |ui| {
                                        for (id, label) in station_options {
                                            ui.selectable_value(
                                                &mut self.remove_builder.station_type,
                                                id.to_string(),
                                                label,
                                            );
                                        }
                                    });
                            }
                            RemoveMode::Type => {
                                ui.add(
                                    TextEdit::singleline(&mut self.remove_builder.value)
                                        .hint_text("minecraft:smelting")
                                        .desired_width(220.),
                                );
                            }
                            RemoveMode::Id => {
                                ui.add(
                                    TextEdit::singleline(&mut self.remove_builder.value)
                                        .hint_text("minecraft:stick")
                                        .desired_width(220.),
                                );
                            }
                        }

                        let val = self.remove_builder.value.trim().to_string();
                        let can_add =
                            !val.is_empty() && availability.writable && !availability.busy;
                        if ui
                            .add_enabled(can_add, Button::new(t.recipe_rm_add_rule))
                            .clicked()
                        {
                            let st = self.remove_builder.station_type.trim();
                            let st_opt = (!st.is_empty()).then(|| st.to_string());
                            let (filter, result_item) = match self.remove_builder.mode {
                                RemoveMode::Output => (
                                    RemoveFilter {
                                        output: Some(val.clone()),
                                        recipe_type: st_opt,
                                        ..Default::default()
                                    },
                                    Some(val),
                                ),
                                RemoveMode::Input => (
                                    RemoveFilter {
                                        input: Some(val),
                                        recipe_type: st_opt,
                                        ..Default::default()
                                    },
                                    None,
                                ),
                                RemoveMode::Mod => (
                                    RemoveFilter {
                                        mod_id: Some(val),
                                        ..Default::default()
                                    },
                                    None,
                                ),
                                RemoveMode::Type => (
                                    RemoveFilter {
                                        recipe_type: Some(val),
                                        ..Default::default()
                                    },
                                    None,
                                ),
                                RemoveMode::Id => (
                                    RemoveFilter {
                                        recipe_id: Some(val),
                                        ..Default::default()
                                    },
                                    None,
                                ),
                            };
                            action = Some(self.add_remove_filter(t, filter, result_item));
                            self.remove_builder.value.clear();
                        }
                    });
                });
            ui.add_space(6.);
        }

        let q = self.my_recipes_query.trim().to_lowercase();
        let indices: Vec<usize> = self
            .my_recipes
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if q.is_empty() {
                    return true;
                }
                e.title.to_lowercase().contains(&q)
                    || e.id.to_lowercase().contains(&q)
                    || e.station.to_lowercase().contains(&q)
                    || e.target_file.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();

        if indices.is_empty() {
            ui.add_space(20.);
            ui.weak(t.recipe_my_empty);
            return None;
        }

        let mut toggle_idx = None;
        let mut edit_idx = None;
        let mut delete_idx = None;

        ScrollArea::vertical()
            .id_salt("recipe_my_list")
            .max_height((ui.available_height() - 8.).max(120.))
            .show(ui, |ui| {
                for idx in indices {
                    let entry = &self.my_recipes[idx];
                    if let Some(item_id) = &entry.result_item {
                        icons_needed.push(item_id.clone());
                    }
                    Frame::new()
                        .fill(ui.visuals().faint_bg_color)
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                // Icon
                                let (icon_rect, _) =
                                    ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
                                let painter = ui.painter_at(icon_rect);
                                if entry.kind == CustomRecipeKind::Remove
                                    && entry
                                        .result_item
                                        .as_ref()
                                        .and_then(|id| self.textures.get(id))
                                        .and_then(Option::as_ref)
                                        .is_none()
                                {
                                    painter.rect_filled(
                                        icon_rect,
                                        6.,
                                        Color32::from_rgb(90, 36, 36),
                                    );
                                    painter.text(
                                        icon_rect.center(),
                                        Align2::CENTER_CENTER,
                                        "🗑",
                                        FontId::proportional(16.),
                                        Color32::from_rgb(245, 160, 160),
                                    );
                                } else if let Some(item_id) = &entry.result_item
                                    && let Some(Some(tex)) = self.textures.get(item_id)
                                {
                                    painter.image(
                                        tex.id(),
                                        icon_rect,
                                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                        Color32::WHITE,
                                    );
                                } else {
                                    painter.rect_filled(
                                        icon_rect,
                                        6.,
                                        ui.visuals().extreme_bg_color,
                                    );
                                }

                                ui.add_space(6.);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        let title_color = if entry.enabled {
                                            ui.visuals().text_color()
                                        } else {
                                            ui.visuals().weak_text_color()
                                        };
                                        ui.label(
                                            RichText::new(&entry.title)
                                                .strong()
                                                .size(13.)
                                                .color(title_color),
                                        );
                                        let (badge_text, badge_bg, badge_fg) = match entry.kind {
                                            CustomRecipeKind::Add => (
                                                t.recipe_badge_added,
                                                Color32::from_rgb(42, 74, 52),
                                                Color32::from_rgb(165, 232, 182),
                                            ),
                                            CustomRecipeKind::Remove => (
                                                t.recipe_badge_removed,
                                                Color32::from_rgb(86, 40, 40),
                                                Color32::from_rgb(245, 165, 165),
                                            ),
                                        };
                                        Frame::new()
                                            .fill(badge_bg)
                                            .corner_radius(4)
                                            .inner_margin(Margin::symmetric(6, 1))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(badge_text)
                                                        .size(10.5)
                                                        .color(badge_fg),
                                                );
                                            });
                                    });
                                    ui.weak(
                                        RichText::new(format!(
                                            "{} · {} · {}",
                                            entry.id,
                                            entry.station,
                                            if ct_target {
                                                "modklin_recipes.zs"
                                            } else {
                                                entry.target_file.as_str()
                                            }
                                        ))
                                        .size(11.),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let del_btn = Button::new(
                                        RichText::new(t.recipe_delete_btn)
                                            .color(ui.visuals().error_fg_color),
                                    );
                                    if ui
                                        .add_enabled(
                                            availability.writable && !availability.busy,
                                            del_btn,
                                        )
                                        .clicked()
                                    {
                                        delete_idx = Some(idx);
                                    }
                                    if entry.payload.is_some()
                                        && ui.button(t.recipe_edit_btn).clicked()
                                    {
                                        edit_idx = Some(idx);
                                    }
                                    let mut enabled = entry.enabled;
                                    if ui
                                        .add_enabled(
                                            availability.writable && !availability.busy,
                                            Checkbox::new(&mut enabled, ""),
                                        )
                                        .changed()
                                    {
                                        toggle_idx = Some(idx);
                                    }
                                });
                            });
                        });
                    ui.add_space(4.);
                }
            });

        if !icons_needed.is_empty()
            && let Some(reg) = registry
        {
            let wants: Vec<&Entry> = icons_needed
                .iter()
                .filter_map(|id| resource(reg, id))
                .collect();
            self.load_icons(ui.ctx(), assets, wants);
        }

        if let Some(idx) = toggle_idx {
            let entry = &mut self.my_recipes[idx];
            entry.enabled = !entry.enabled;
            let file = entry.target_file.clone();
            action = Some(Action::Sync(self.my_recipes.clone(), vec![file]));
        } else if let Some(idx) = edit_idx {
            let entry = &self.my_recipes[idx];
            if let Some(payload) = &entry.payload {
                self.browser.active = false;
                self.draft = payload.to_draft();
                self.filename = entry.target_file.clone();
                self.template_origin = payload.template_origin.clone();
                self.editing_entry_id = Some(entry.id.clone());
                self.choose_machine = false;
                self.show_my_recipes = false;
            }
        } else if let Some(idx) = delete_idx {
            let removed = self.my_recipes.remove(idx);
            if self.editing_entry_id.as_ref() == Some(&removed.id) {
                self.editing_entry_id = None;
            }
            action = Some(Action::Sync(
                self.my_recipes.clone(),
                vec![removed.target_file],
            ));
        }

        action
    }
}

fn param_label<'a>(t: &'a Text, key: &'a str) -> &'a str {
    if is_tick_param(key) {
        t.recipe_ticks
    } else if key == "experience" {
        t.recipe_experience
    } else {
        key
    }
}

fn is_tick_param(key: &str) -> bool {
    matches!(
        key,
        "cooking_time"
            | "processing_time"
            | "processingTime"
            | "ticks"
            | "cookingtime"
            | "duration"
            | "time"
    ) || key.ends_with("_ticks")
        || key.ends_with("Ticks")
}

fn ticks_in_seconds(t: &Text, ticks: f64) -> String {
    let seconds = format!("{:.2}", ticks / 20.);
    let seconds = seconds.trim_end_matches('0').trim_end_matches('.');
    format!("({seconds} {})", t.recipe_seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use serde_json::json;

    #[test]
    fn taller_window_grows_the_machine_panel_and_keeps_code_preview_compact() {
        let context = Context::default();
        let assets = Source {
            game: Default::default(),
            client: None,
            asset_sources: Default::default(),
        };
        let mut view = RecipeView::default();
        view.set_kind(Kind::Custom);
        view.choose_machine = false;
        view.draft.custom = serde_json::json!({
            "type": "create:sequenced_assembly",
            "ingredient": {"item": "minecraft:iron_ingot"},
            "results": (0..20).map(|index| serde_json::json!({"id": format!("example:result_{index}")})).collect::<Vec<_>>(),
            "sequence": [{"type": "create:pressing", "ingredients": [{"item": "minecraft:iron_ingot"}]}],
            "loops": 5
        }).to_string();
        let mut heights = Vec::new();
        for height in [860., 1160.] {
            let mut output = FullOutput::default();
            for _ in 0..3 {
                output = context.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500., height))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            view.show(
                                ui,
                                Language::English.text(),
                                None,
                                &[],
                                &assets,
                                Availability {
                                    kubejs: true,
                                    writable: true,
                                    busy: false,
                                },
                                None,
                            );
                        });
                    },
                );
            }
            let panel = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    Shape::Rect(rect) if rect.fill == EMI_SURFACE && rect.rect.height() > 200. => {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .max_by(|a, b| a.height().total_cmp(&b.height()))
                .unwrap();
            heights.push(panel.height());
            let code = output.shapes.iter().find(|shape| {
                matches!(&shape.shape, Shape::Text(text) if text.galley.text().starts_with("ServerEvents.recipes"))
            }).expect("script visible");
            assert!(
                (90. ..=110.).contains(&code.clip_rect.height()),
                "{:?}",
                code.clip_rect
            );
            assert!(code.clip_rect.top() > panel.bottom());
        }
        assert!(heights[1] - heights[0] >= 290., "{heights:?}");
    }

    #[test]
    fn cooking_parameters_stay_below_the_station_and_display_current_seconds() {
        let context = Context::default();
        let assets = Source {
            game: Default::default(),
            client: None,
            asset_sources: Default::default(),
        };
        let mut view = RecipeView::default();
        for language in [Language::Russian, Language::English] {
            let t = language.text();
            for kind in [
                Kind::Smelting,
                Kind::Blasting,
                Kind::Smoking,
                Kind::Campfire,
            ] {
                view.set_kind(kind);
                for ticks in [kind.default_ticks(), 201] {
                    view.draft.ticks = ticks;
                    let output = context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 840.))),
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| {
                                view.show(
                                    ui,
                                    t,
                                    None,
                                    &[],
                                    &assets,
                                    Availability {
                                        kubejs: true,
                                        writable: true,
                                        busy: false,
                                    },
                                    None,
                                );
                            });
                        },
                    );
                    let board_bottom = output
                        .shapes
                        .iter()
                        .filter_map(|shape| match &shape.shape {
                            Shape::Rect(rect)
                                if rect.fill == EMI_SURFACE
                                    && rect.rect.width() > 500.
                                    && rect.rect.height() > 100. =>
                            {
                                Some(rect.rect.bottom())
                            }
                            _ => None,
                        })
                        .fold(f32::NEG_INFINITY, f32::max);
                    assert!(board_bottom.is_finite(), "station has a full panel");
                    let text_y = |value| {
                        output.shapes.iter().find_map(|shape| match &shape.shape {
                            Shape::Text(text) if text.galley.text() == value => Some(text.pos.y),
                            _ => None,
                        })
                    };
                    let params_top = text_y(t.recipe_ticks).expect("time control visible");
                    assert!(
                        params_top >= board_bottom + 12.,
                        "parameters must clear the full station"
                    );
                    let suffix = if ticks == 201 {
                        format!("(10.05 {})", t.recipe_seconds)
                    } else {
                        format!("({} {})", ticks / 20, t.recipe_seconds)
                    };
                    assert!(text_y(&suffix).is_some(), "updated seconds must be visible");
                }
            }
        }
    }

    #[test]
    fn my_recipes_tab_adds_toggles_edits_removes_and_deletes_game_recipe() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut view = RecipeView::default();
        let t = Language::Russian.text();

        view.draft.output = Some("minecraft:diamond".into());
        view.draft.ingredients[4] = Some("minecraft:coal".into());
        view.draft.id = "modklin:test_diamond".into();

        let frag = view.draft.fragment().unwrap();
        let Action::Sync(entries, affected) = view.save_current_recipe(t, None, frag) else {
            panic!("expected Sync action");
        };
        recipes::sync_scripts(root, &entries, &affected)?;
        assert_eq!(view.my_recipes.len(), 1);

        let Action::Sync(entries2, affected2) =
            view.remove_game_recipe(t, "minecraft:stick".into())
        else {
            panic!("expected Sync action");
        };
        recipes::sync_scripts(root, &entries2, &affected2)?;
        assert_eq!(view.my_recipes.len(), 2);

        let js = std::fs::read_to_string(root.join("kubejs/server_scripts/modklin-recipes.js"))?;
        assert!(js.contains("modklin:test_diamond"));
        assert!(js.contains(r#"event.remove({ id: "minecraft:stick" })"#));

        view.show_my_recipes = true;
        let ctx = Context::default();
        let assets = Source {
            game: root.to_path_buf(),
            asset_sources: Default::default(),
            client: None,
        };
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = view.show_header(ui, t, None, &assets);
                let _ = view.show(
                    ui,
                    t,
                    None,
                    &[],
                    &assets,
                    Availability {
                        kubejs: true,
                        writable: true,
                        busy: false,
                    },
                    None,
                );
            });
        });
        Ok(())
    }

    #[test]
    fn imports_standard_recipes_to_emi_tabs_and_builds_remove_filters() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut view = RecipeView::default();
        let t = Language::Russian.text();

        // Standard shaped recipe switches to Kind::Shaped
        view.apply_imported_recipe(
            "minecraft:cherry_boat".into(),
            json!({
                "type": "minecraft:crafting_shaped",
                "pattern": ["# #", "###"],
                "key": { "#": { "tag": "minecraft:planks" } },
                "result": { "id": "minecraft:cherry_boat", "count": 1 }
            })
            .to_string(),
            true,
        );
        assert_eq!(view.draft.kind, Kind::Shaped);
        assert_eq!(view.draft.output.as_deref(), Some("minecraft:cherry_boat"));
        assert_eq!(
            view.draft.ingredients[0].as_deref(),
            Some("#minecraft:planks")
        );
        assert!(view.draft.replaces);

        // Modded recipe switches to Kind::Custom
        view.apply_imported_recipe(
            "create:mixing/brass".into(),
            r#"{"type": "create:mixing", "ingredients": [], "results": []}"#.into(),
            false,
        );
        assert_eq!(view.draft.kind, Kind::Custom);

        // Add combined remove filter
        let Action::Sync(entries, affected) = view.add_remove_filter(
            t,
            RemoveFilter {
                output: Some("minecraft:iron_ingot".into()),
                recipe_type: Some("minecraft:smelting".into()),
                ..Default::default()
            },
            Some("minecraft:iron_ingot".into()),
        ) else {
            panic!("expected Sync");
        };
        recipes::sync_scripts(root, &entries, &affected)?;
        let js = std::fs::read_to_string(root.join("kubejs/server_scripts/modklin-recipes.js"))?;
        assert!(js.contains(
            r#"event.remove({ output: "minecraft:iron_ingot", type: "minecraft:smelting" })"#
        ));
        Ok(())
    }
}
