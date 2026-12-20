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

#[path = "../scripts/astages_view.rs"]
pub mod astages_view;
#[path = "recipe_browser.rs"]
mod browser;
#[path = "../quests/ftb_quests_view.rs"]
pub mod ftb_quests_view;
#[path = "../loot/loot_rules_view.rs"]
pub mod loot_rules_view;
#[path = "singularities_view.rs"]
pub mod singularities_view;
#[path = "../scripts/startup_content_view.rs"]
pub mod startup_content_view;
#[path = "../scripts/tag_view.rs"]
pub mod tag_view;
#[path = "../scripts/unifier_view.rs"]
pub mod unifier_view;
#[path = "../scripts/viewer_tooltips_view.rs"]
pub mod viewer_tooltips_view;
#[path = "../world/worldgen_rules_view.rs"]
pub mod worldgen_rules_view;
type Icons = (String, Option<Icon>);
type ImportedRecipe = std::io::Result<(String, String, bool)>;

pub enum Action {
    Gate(Box<astages_view::Gate>),
    Build,
    Sync(Vec<CustomRecipeEntry>, Vec<String>),
    Export(std::path::PathBuf, String),
}

pub struct Availability {
    pub kubejs: bool,
    pub writable: bool,
    pub busy: bool,
}

pub struct RecipeView {
    browser: browser::Browser,
    pack_language: crate::pack_lang::Panel,
    profile: VersionProfile,
    automatic: Backend,

    ct: bool,

    draft: Draft,
    held: Option<String>,
    held_domain: Option<crate::recipe_patch::ResourceDomain>,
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
    slot_index: Option<usize>,
    machine_slot: Option<MachineSlot>,
}

impl Default for RecipeView {
    fn default() -> Self {
        Self {
            browser: Default::default(),
            pack_language: Default::default(),
            profile: Default::default(),
            automatic: Default::default(),

            ct: false,
            draft: Draft::default(),
            held: None,
            held_domain: None,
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
            slot_index: None,
            machine_slot: None,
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

const EMI_SURFACE: Color32 = mc::BG_PANEL;
const EMI_INK: Color32 = Color32::WHITE;
const EMI_SHADOW: Color32 = mc::BORDER_DARK;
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

use crate::ui::mc_theme::{self as mc, bevel as draw_jei_bevel, mc_button};
fn draw_jei_panel(ui: &Ui, rect: Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, EMI_SURFACE);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(2_f32, Color32::BLACK),
        StrokeKind::Inside,
    );
    draw_jei_bevel(painter, rect.shrink(2.), mc::EDGE, EMI_SHADOW);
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
    mc::mc_slot(painter, rect, is_hovered, false);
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
    selection: (&mut Option<usize>, usize),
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
    if response.has_focus() || *selection.0 == Some(selection.1) {
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(2_f32, mc::GOLD),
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
    if response.clicked() || response.secondary_clicked() {
        *selection.0 = Some(selection.1);
    }
    if response.secondary_clicked() {
        *slot = None;
    }
    if response.clicked()
        && let Some(id) = held
        && (role != t.recipe_output || !id.starts_with('#'))
    {
        *slot = Some(id.clone());
    }
    response.on_hover_ui(|ui| {
        ui.strong(role);
        if let Some(id) = slot {
            ui.label(id.as_str());
            if let Some(items) = crate::recipe_dump::members(tags, id) {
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

// Dragging across recipe slots belongs to the brush, including on narrow layouts.
fn recipe_scroll(editing: bool) -> ScrollArea {
    ScrollArea::vertical().scroll_source(scroll_area::ScrollSource {
        drag: !editing,
        ..Default::default()
    })
}

impl RecipeView {
    pub fn filters(&self) -> crate::settings::Filters {
        crate::settings::Filters {
            hide_removed: self.browser.hide_removed,
            show_readonly: self.browser.show_readonly,
        }
    }
    pub fn restore_filters(&mut self, f: crate::settings::Filters) {
        self.browser.hide_removed = f.hide_removed;
        self.browser.show_readonly = f.show_readonly;
    }
    pub fn can_reload(&self) -> bool {
        !self.browser.editing
            && self.importing.is_none()
            && (self.browser.active || self.browser.data.is_none())
    }
    pub fn dump_pending(&self) -> bool {
        self.browser.pending.is_some()
    }
    pub fn load_dump(&mut self, game: PathBuf) {
        self.icons = None;
        self.textures.clear();
        self.browser.start(game);
    }
    pub fn configure(&mut self, profile: VersionProfile, _kube: bool, ct: bool) {
        self.profile = profile;
        self.ct = ct;
        use crate::mc_version_profile::ScriptBackend;
        self.automatic = match profile.script_backend {
            ScriptBackend::CraftTweaker => Backend::CraftTweaker,
            ScriptBackend::KubeJS => Backend::detect(profile, true, false),
            ScriptBackend::DatapackOnly => Backend::DatapackOnly,
        };
    }
    pub fn export(&self) -> (Backend, VersionProfile) {
        (self.automatic, self.profile)
    }
    fn installed_backend(&self, ct: bool, kube: bool) -> bool {
        if self.automatic == Backend::DatapackOnly {
            return false;
        }
        if let Some(d) = self
            .browser
            .data
            .as_ref()
            .filter(|d| d.schema_version == 2 && !d.mods.is_empty())
        {
            return d
                .mod_version(if ct { "crafttweaker" } else { "kubejs" })
                .is_some();
        }
        if ct { self.ct } else { kube }
    }

    pub fn reset_catalog(&mut self) {
        self.icons = None;
        self.textures.clear();
        self.machines = None;
        self.machine_scan = None;
        if self.browser.error.is_some() {
            self.browser.data = None;
            self.browser.active = false;
        }
        self.importing = None;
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
                    if self.browser.active && self.browser.editing && replace {
                        self.browser.bind_original(&self.draft);
                    }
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
        self.slot_index = None;
        self.machine_slot = None;
        self.held = None;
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
                original_furnace: None,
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

    fn load_icons(&mut self, ctx: &Context, assets: &Source, visible: Vec<(String, String)>) {
        if self.icons.is_some() {
            return;
        }
        let wanted: HashSet<_> = visible.iter().map(|(id, _)| id.clone()).collect();
        let mut seen = HashSet::new();
        let requests: Vec<_> = visible
            .into_iter()
            .filter(|(id, _)| !self.textures.contains_key(id) && seen.insert(id.clone()))
            .take(160)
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
        let dump = self.browser.data.clone();
        let game = self
            .browser
            .data
            .as_ref()
            .map(|d| d.game.clone())
            .unwrap_or_else(|| assets.game.clone());
        std::thread::spawn(move || {
            let mut fallback = vec![];
            let dump_icons = crate::bridge_v1::icon_patterns(&game);
            for (key, source) in requests {
                let material = if key.starts_with("chemical/") {
                    crate::recipe_dump::Material::Chemical
                } else {
                    crate::recipe_dump::Material::Fluid
                };
                let resource = key
                    .strip_prefix("fluid/")
                    .or_else(|| key.strip_prefix("chemical/"));
                let entry =
                    resource.and_then(|id| material.catalog(dump.as_deref()?)?.entries.get(id));
                let texture = entry.and_then(|v| v.texture.as_deref());
                let icon = if let Some(id) = resource {
                    crate::recipe_dump::substance_icon(
                        &game,
                        id,
                        key.starts_with("chemical/"),
                        texture,
                        dump_icons.as_ref(),
                    )
                } else {
                    dump_icons
                        .as_ref()
                        .and_then(|p| crate::recipe_dump::icon(&game, &key, false, p))
                };
                // Legacy fluids can still use their item model. Never borrow an
                // unrelated item texture for a catalog entry with the same ID.
                let use_pixel_fallback =
                    texture.is_none() && (entry.is_some() || key.starts_with("chemical/"));
                if icon.is_some() || use_pixel_fallback {
                    if sender.send((key, icon)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                } else {
                    fallback.push((key, source, texture.map(|v| format!("sprite/{v}"))));
                }
            }
            let keys: Vec<_> = fallback.iter().map(|(k, _, _)| k.clone()).collect();
            let mut keys = keys.into_iter();
            assets.stream_icons(
                fallback
                    .into_iter()
                    .map(|(key, s, sprite)| {
                        (
                            sprite.unwrap_or_else(|| key.trim_start_matches("fluid/").to_owned()),
                            s,
                        )
                    })
                    .collect(),
                |(_, icon)| {
                    let result = (keys.next().unwrap(), icon);
                    if sender.send(result).is_err() {
                        return false;
                    }
                    ctx.request_repaint();
                    true
                },
            );
            drop(sender);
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
                    (&mut self.slot_index, index),
                    &self.textures,
                    t.recipe_ingredient,
                    tags,
                );
            }
        } else if kind == Kind::Smithing {
            for (index, role) in [t.recipe_template, t.recipe_base, t.recipe_addition]
                .into_iter()
                .skip(usize::from(!self.profile.smithing_has_template))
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
                    (&mut self.slot_index, index),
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
                (&mut self.slot_index, 0),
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
            (&mut self.slot_index, 9),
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
                    if self.browser.picking_output {
                        ui.colored_label(mc::GOLD, t.recipe_pick_output);
                        return;
                    }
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
                            if crate::design::small_icon_button(
                                ui,
                                true,
                                crate::design::paint_clear,
                            )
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
        let mut height = height;
        if self.browser.active && self.browser.data.is_some() {
            if let Some(visible) = self.resource_picker(ui, t, height) {
                return (false, visible);
            }
            height -= mc::ACTION_HEIGHT + ui.spacing().item_spacing.y;
        }
        let Some(registry) = registry else {
            ui.weak(t.registry_hint);
            let build = ui
                .add_enabled(!busy, mc_button(t.registry_build).emerald())
                .clicked();
            return (build, Vec::new());
        };
        let result = ItemPickerWidget {
            id: "recipe_items",
            registry,
            files,
            textures: &self.textures,
            height: height - if self.browser.active { 0. } else { 42. },
            tags: true,
            enabled: true,
            selected: self.held.as_deref(),
        }
        .show_with_actions(ui, t, self.browser.active && !self.browser.editing);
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
            if self.browser.active {
                if self.browser.editing {
                    self.pick_brush_item(id);
                } else {
                    self.browser.pick = Some(id);
                }
                ui.ctx().request_repaint();
            } else if let Some(i) = self.slot_index {
                if i == 9 {
                    if !id.starts_with('#') {
                        self.draft.output = Some(id)
                    }
                } else {
                    self.draft.ingredients[i] = Some(id)
                }
            } else if let Some(slot) = &self.machine_slot {
                if (!slot.is_result || !id.starts_with('#'))
                    && let Ok(mut json) = serde_json::from_str(&self.draft.custom)
                    && recipes::set_machine_slot_id(&mut json, slot, &id)
                {
                    self.draft.custom = serde_json::to_string_pretty(&json).unwrap();
                }
            } else {
                self.held = Some(id)
            }
        }
        if context.is_some() {
            self.browser.filter_kind = Default::default();
            self.pending_context = context;
        }
        if self.browser.active {
            return (false, visible);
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
                    mc_button(t.recipe_use_id).min_size(vec2(button_width, 32.)),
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
        let reserved = label_width + ui.spacing().item_spacing.x + 8.;
        let input_width = (width - reserved).clamp(112., 320.);
        if self.draft.replaces {
            ui.label(format!("{} · {}", t.recipe_replace, self.draft.id));
            return;
        }
        let row = |ui: &mut Ui| {
            ui.label(RichText::new(t.recipe_id_optional).size(12.).weak());
            ui.add(
                TextEdit::singleline(&mut self.draft.id)
                    .desired_width(input_width)
                    .hint_text("kubejs:custom_recipe"),
            );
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
        mc::mc_panel_frame(ui).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(Label::new(RichText::new(t.recipe_machine_hint).weak()).wrap());
            let Some(_) = registry else {
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(t.recipe_machine_loading);
                    });
                } else {
                    build = ui.add(mc_button(t.registry_build).emerald()).clicked();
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
                        let subtitle =
                            format!("{mod_name}, {}: {}", t.recipe_machine_count, machine.count);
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
        let fluid_key;
        let lookup = if slot.id_key == "fluid" {
            fluid_key = format!("fluid/{}", slot.id);
            &fluid_key
        } else {
            &slot.id
        };
        if !lookup.is_empty() && !slot.id.starts_with('#') {
            visible.push(lookup.to_owned());
        }
        let stroke = if self
            .machine_slot
            .as_ref()
            .is_some_and(|selected| selected.id_pointer == slot.id_pointer)
        {
            crate::design::ACCENT
        } else if ui.visuals().dark_mode {
            Color32::from_white_alpha(20)
        } else {
            Color32::from_black_alpha(20)
        };
        Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(Stroke::new(1.0_f32, stroke))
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
                    if response.secondary_clicked() {
                        changed |= recipes::set_machine_slot_id(recipe, slot, "");
                        self.machine_slot = None;
                    }
                    if response.clicked() {
                        self.machine_slot = Some(slot.clone());
                        if let Some(held) = self.held.as_deref()
                            && (!slot.is_result || !held.starts_with('#'))
                        {
                            changed |= recipes::set_machine_slot_id(recipe, slot, held);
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
                            .add(mc_button("×").min_size(vec2(24., 24.)))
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
                        if slot.chance.is_some_and(|v| v > 1.) {
                            ui.label(
                                crate::recipe_ir::OutputDisplay::new(
                                    slot.count.unwrap_or(1),
                                    slot.chance.unwrap(),
                                )
                                .summary,
                            );
                        } else if slot.supports_chance
                            && supports_probability(
                                recipe["type"].as_str().unwrap_or_default(),
                                slot.chance.is_some(),
                            )
                        {
                            let mut chance = slot.chance.unwrap_or(1.0).max(0.0);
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
                crate::design::paint_diamond(
                    ui.painter(),
                    Rect::from_min_size(slot.left_top() + vec2(2., 2.), vec2(10., 10.)),
                    Color32::GOLD,
                );
            }
            if let Some((value, count, chance)) = stack {
                let display = crate::recipe_ir::OutputDisplay::new(count, chance);
                let label = value.label();
                let fluid_key;
                let id = match value {
                    crate::recipe_ir::Ingredient::Fluid(id) => {
                        fluid_key = format!("fluid/{id}");
                        fluid_key.as_str()
                    }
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
                if display.count != 1 || chance > 1. {
                    painter.text(
                        slot.right_bottom() - vec2(3., 2.),
                        Align2::RIGHT_BOTTOM,
                        display.count,
                        FontId::monospace(13.),
                        Color32::WHITE,
                    );
                }
                if role == Role::Output
                    && chance != 1.
                    && let Some(percent) = &display.badge
                {
                    painter.text(
                        slot.left_top() + vec2(2., 2.),
                        Align2::LEFT_TOP,
                        percent,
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
                    ui.label(format!("{label} {}", display.summary));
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
                            .add_sized(
                                vec2(ui.available_width(), 28.),
                                mc_button(t.recipe_add).emerald(),
                            )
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
                            .add_sized(
                                vec2(ui.available_width(), 28.),
                                mc_button(t.recipe_add).emerald(),
                            )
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
        mc::mc_panel_frame(ui).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let heading = ui
                    .add(Label::new(RichText::new(machine_title).monospace().strong()).truncate());
                if let Some(origin) = &self.template_origin {
                    heading.on_hover_text(format!("{} · {origin}", t.recipe_template_from));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(mc_button(t.recipe_json).selected(self.show_json))
                        .clicked()
                    {
                        self.show_json = !self.show_json;
                    }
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
            let changed = self.machine_body(ui, t, registry, &template, &mut recipe, &mut visible);
            if changed && let Ok(json) = serde_json::to_string_pretty(&recipe) {
                self.draft.custom = json;
            }
        });
        (false, visible)
    }

    fn set_kind(&mut self, kind: Kind) {
        self.browser.active = false;
        self.slot_index = None;
        self.machine_slot = None;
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
            if response.clicked() && !self.draft.replaces {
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
                    Stroke::new(2_f32, mc::GOLD),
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

        self.loaded_game = Some(game.to_path_buf());
        self.my_recipes = recipes::load_custom_recipes(game).unwrap_or_default();
        self.editing_entry_id = None;
    }

    pub fn leave_builder(&mut self) {
        self.importing = None;
        self.browser.resume();
        self.show_my_recipes = false;
        self.import_failed = false;
        self.held = None;
    }
    pub fn show_header(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        assets: &Source,
    ) {
        self.poll(ui.ctx());
        if self.browser.data.is_none()
            && self.browser.pending.is_none()
            && self.browser.error.is_none()
        {
            self.load_dump(assets.game.clone());
        }
        self.browser.poll(ui.ctx());
        self.browser
            .poll_filter(ui.ctx(), &self.my_recipes, registry);
        if self.browser.error.is_some()
            && self.browser.data.is_none()
            && let Some(m) = &mut self.machines
        {
            self.browser.data = Some(std::sync::Arc::new(crate::recipe_dump::Dump {
                enchantments: Default::default(),
                schema_version: 1,
                mods: vec![],
                game: assets.game.clone(),
                viewer: String::new(),
                notes: vec![],
                categories: std::mem::take(&mut m.categories).into_values().collect(),
                resources: Default::default(),
                fluids: Default::default(),
                tags: Default::default(),
            }));
            self.browser.filter(None);
        }

        if let Some(data) = self.browser.data.as_mut().and_then(std::sync::Arc::get_mut)
            && let Some(machines) = &mut self.machines
        {
            machines.categories.clear();
            for (id, items) in machines.tags.drain() {
                data.tags.entry(id).or_insert(items);
            }
        }
        if let Some(registry) = registry
            && self.browser.pending.is_none()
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
            let static_view = self.browser.error.is_some();
            self.machine_scan = Some(receiver);
            std::thread::spawn(move || {
                let mut machines = assets.catalog(profile, recipes, static_view);
                machines.tags = assets.item_tags(tags);
                let _ = sender.send(machines);
                ctx.request_repaint();
            });
        }

        self.ensure_my_recipes(&assets.game);
        if self.browser.active
            && !self.browser.editing
            && self.browser.pending.is_none()
            && self.browser.data.is_some()
            && !self
                .browser
                .error
                .as_ref()
                .is_some_and(|e| e.contains("bridge_schema_version"))
        {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.browser.active && self.browser.editing {
                ui.strong(if self.browser.creating() {
                    t.recipe_mode_new_crumb
                } else {
                    t.recipe_mode_editing_crumb
                });
            }
            if self.browser.pending.is_some() {
                ui.spinner();
                ui.weak(t.recipe_loading_dump);
            } else if let Some(error) = self
                .browser
                .error
                .as_ref()
                .filter(|e| e.contains("bridge_schema_version"))
            {
                ui.colored_label(ui.visuals().warn_fg_color, t.profile_labels()[9])
                    .on_hover_text(error);
            } else if self.browser.data.is_none() {
                let response = ui.weak(t.recipe_static);
                if let Some(error) = &self.browser.error {
                    let title = t.recipe_dump_error;
                    response.on_hover_text(format!("{title}\n{error}"));
                }
            }
            if !self.browser.active
                && self.browser.data.is_some()
                && !self.draft.replaces
                && self.importing.is_none()
            {
                ComboBox::from_id_salt("recipe_category_select")
                    .selected_text(label(t, self.draft.kind))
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
            }
        });
        if !self.show_my_recipes
            && self.browser.data.is_some()
            && (!self.browser.active || self.browser.editing)
        {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                if ui.add(mc_button(t.recipe_back)).clicked() {
                    self.importing = None;
                    self.browser.resume();
                    self.browser.apply_status_filter(&self.my_recipes, registry);
                    self.import_failed = false;
                    self.held = None;
                    self.reset_scroll = true;
                }
                if let Some(origin) = &self.template_origin
                    && self.draft.kind == Kind::Custom
                    && !self.draft.replaces
                    && !self.browser.active
                {
                    ui.add_sized(
                        [ui.available_width().min(280.), 24.],
                        Label::new(origin).truncate(),
                    )
                    .on_hover_text(origin);
                }
                if self.draft.kind == Kind::Custom
                    && !self.draft.replaces
                    && !self.browser.active
                    && ui.add(mc_button(t.recipe_machine_choose)).clicked()
                {
                    self.choose_machine = !self.choose_machine;
                    self.show_json = false;
                    self.reset_scroll = true;
                }
                if self.browser.active && self.browser.creating() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(mc_button(t.recipe_classic)).clicked() {
                            self.browser.resume();
                            self.draft = Draft::default();
                            self.editing_entry_id = None;
                            self.template_origin = None;
                            self.choose_machine = true;
                            self.show_json = false;
                            self.held = None;
                            self.set_kind(Kind::Shaped);
                        }
                    });
                }
            });
        }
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
        if self.browser.pending.is_some()
            || self.browser.error.is_some() && self.browser.data.is_none()
        {
            if registry.is_none() && !availability.busy {
                return ui
                    .add(mc_button(t.registry_build).emerald())
                    .clicked()
                    .then_some(Action::Build);
            }
            ui.spinner();
            return None;
        }
        if self.browser.active && self.browser.data.is_some() {
            return self.show_three_column_browser(
                ui,
                t,
                registry,
                files,
                assets,
                availability,
                minecraft,
            );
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
                    if this.importing.is_some() {
                        ui.spinner();
                        return;
                    }
                    if this.import_failed {
                        ui.weak(t.recipe_archive_error);
                        return;
                    }
                    if this.browser.active {
                        ui.spacing_mut().item_spacing.y = 4.;
                        let w = ui.available_width().min(960.);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.add_space((ui.available_width() - w) * 0.5);
                            ui.vertical(|ui| {
                                ui.set_width(w);
                                this.dump_card(ui, t, registry, &mut visible);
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
                                // Keep the machine parameters visible beneath the larger action rows.
                                ui.set_height((body_height - 28.).max(if height >= 500. {
                                    360.
                                } else {
                                    140.
                                }));
                                *ui.visuals_mut() = crate::design::visuals(false);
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
                            mc::EDGE,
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
                if this.browser.pending.is_some() {
                    return;
                }
                if this.browser.active && !this.browser.editing {
                    let target = this.browser.target(registry);
                    let edit_key = target
                        .clone()
                        .or_else(|| this.removal_filter(None).map(|f| f.summary()));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(edit_key.is_some(), mc_button(t.recipe_edit_exact))
                            .clicked()
                            && let Some(id) = edit_key
                        {
                            this.edit_target(ui.ctx(), assets, registry, id);
                        }
                        if ui
                            .add_enabled(
                                this.removal_filter(target.clone()).is_some()
                                    && availability.writable
                                    && !availability.busy,
                                mc_button(t.recipe_remove_from_game).red(),
                            )
                            .clicked()
                            && let Some(filter) = this.removal_filter(target)
                        {
                            action =
                                Some(this.add_remove_filter(t, filter, this.draft.output.clone()));
                        }
                        if ui
                            .add_enabled(
                                this.browser.can_create(),
                                mc_button(t.recipe_create_new).emerald(),
                            )
                            .clicked()
                        {
                            this.draft = Draft::default();
                            this.editing_entry_id = None;
                            this.template_origin = None;
                            this.held = None;
                            this.choose_machine = true;
                            this.show_json = false;
                            this.slot_index = None;
                            this.machine_slot = None;
                            this.reset_scroll = true;
                            this.browser.create();
                        }
                    });
                    return;
                }
                if this.browser.patch_failed {
                    ui.colored_label(ui.visuals().warn_fg_color, t.recipe_slot_mismatch);
                    return;
                }
                if this.browser.energy_invalid || this.browser.param_invalid {
                    return;
                }
                if this.browser.creating() && this.browser.pages.is_empty() {
                    return;
                }
                if this.importing.is_some() || this.import_failed {
                    return;
                }
                this.fields(ui, t);
                if this.draft.kind != Kind::Custom
                    && let Some(json) = this.draft.recipe_json(minecraft)
                {
                    ui.collapsing(t.recipe_json, |ui| {
                        ui.monospace(json);
                    });
                }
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
            mc::mc_panel_frame(ui)
                .fill(mc::BG_PANEL)
                .inner_margin(16)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    this.picker(ui, t, registry, files, availability.busy, height - 34.)
                })
                .inner
        };
        let left_scroll = recipe_scroll(self.browser.editing)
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
            let uses = matches!(ctx_action, ContextAction::Uses(_));
            let (ContextAction::Uses(id) | ContextAction::ShowRecipes(id)) = ctx_action;
            self.browser.begin_navigation(Some(&id), uses);
            self.browser.apply_status_filter(&self.my_recipes, registry);
            self.reset_scroll = true;
            ui.ctx().request_repaint();
        }
        visible.extend(items);
        {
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
                .map(|id| {
                    let tags = self
                        .browser
                        .data
                        .as_ref()
                        .map(|d| &d.tags)
                        .or_else(|| self.machines.as_ref().map(|m| &m.tags));
                    let key = tags.map_or(id, |tags| browser::cycle(ui.ctx(), id, tags));
                    let source = registry
                        .and_then(|r| resource(r, key.trim_start_matches("fluid/")))
                        .map(|e| e.source.to_string())
                        .unwrap_or_default();
                    (key.to_owned(), source)
                })
                .collect();
            self.load_icons(ui.ctx(), assets, wants);
        }
        action
    }

    fn backend_selector(&mut self, ui: &mut Ui, t: &Text) {
        let (backend, p) = self.export();
        let v = p.version;
        if p.script_backend == crate::mc_version_profile::ScriptBackend::DatapackOnly {
            ui.weak(t.scripts_disabled(p.capabilities));
            return;
        }
        ui.label(format!("{} · {}.{}.{}", backend.name(), v.0, v.1, v.2))
            .on_hover_text(t.profile_labels()[0]);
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
        mc::mc_panel_frame(ui)
            .fill(mc::BG_DEEP)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong(t.recipe_code);
                    self.backend_selector(ui, t);
                    let (backend, p) = self.export();
                    if backend == Backend::CraftTweaker {
                        ui.weak("scripts/modklin/recipes.zs");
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
            let installed = self.installed_backend(ct, mode.kubejs);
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
                if !self.draft.replaces
                    && ui
                        .add(mc_button(t.recipe_clear).min_size(vec2(0., 34.)))
                        .clicked()
                {
                    if self.browser.creating() {
                        self.browser.clear_template();
                        self.editing_entry_id = None;
                    }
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
                        mc_button(t.recipe_export_json).min_size(vec2(0., 34.)),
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
                            mc_button(t.recipe_copy).min_size(vec2(0., 34.)),
                        )
                        .clicked()
                        && let Ok(code) = &script
                    {
                        ui.ctx().copy_text(code.clone());
                        self.copied = true;
                    }
                    let save = mc_button(t.recipe_save).emerald();
                    let disabled_alpha = ui.visuals().disabled_alpha;
                    ui.visuals_mut().disabled_alpha = 0.45;
                    let save_response = ui.add_enabled(enabled, save.min_size(vec2(0., 34.)));
                    ui.visuals_mut().disabled_alpha = disabled_alpha;
                    if save_response.clicked() {
                        action = Some(self.save_current_recipe(t, registry));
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

    fn save_current_recipe(&mut self, t: &Text, registry: Option<&Registry>) -> Action {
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
            kubejs_fragment: String::new(),
        };

        let mut affected = vec![target_file];
        let exact_id = self.draft.replaces.then(|| {
            self.draft
                .original_furnace
                .as_ref()
                .map(RemoveFilter::summary)
                .unwrap_or_else(|| self.draft.id.clone())
        });
        let pos = self.my_recipes.iter().position(|e| {
            e.id == entry_id
                || exact_id
                    .as_deref()
                    .is_some_and(|id| browser::matches_removed_recipe(e, id))
        });
        if let Some(pos) = pos {
            let old_file = self.my_recipes[pos].target_file.clone();
            if !affected.contains(&old_file) {
                affected.push(old_file);
            }
            self.my_recipes[pos] = entry;
            if let Some(id) = exact_id.as_deref() {
                let mut idx = 0;
                self.my_recipes.retain(|e| {
                    let keep = idx == pos || !browser::matches_removed_recipe(e, id);
                    if !keep && !affected.contains(&e.target_file) {
                        affected.push(e.target_file.clone());
                    }
                    idx += 1;
                    keep
                });
            }
        } else {
            self.my_recipes.push(entry);
        }
        self.editing_entry_id = Some(entry_id);
        Action::Sync(self.my_recipes.clone(), affected)
    }

    fn edit_target(
        &mut self,
        ctx: &Context,
        assets: &Source,
        registry: Option<&Registry>,
        id: String,
    ) {
        self.held = None;
        self.browser.editing = true;
        if let Some((entry, payload)) = browser::replacement(&id, &self.my_recipes) {
            self.filename = entry.target_file.clone();
            self.editing_entry_id = Some(entry.id.clone());
            self.draft = payload.to_draft();
            self.template_origin = payload.template_origin.clone();
            self.browser.bind_original(&self.draft);
            if let Some(category) = self.browser.category_id().map(str::to_owned)
                && let Some(recipe) = self.browser.current_recipe()
            {
                let mut slots =
                    crate::recipe_dump::normalize_crafting_slots(&category, recipe.slots.clone());
                self.browser.grid =
                    crate::recipe_patch::project_slots(&category, &self.draft, &mut slots);
                self.browser.edit_base = Some(slots.clone());
                self.browser.slots = slots;
            }
        } else if self.profile.format == crate::mc_version_profile::Format::Ore
            && self.browser.data.as_ref().is_some_and(|d| d.bridge_v1())
            && let Some(r) = self.browser.current_recipe()
        {
            self.draft.original_furnace = crate::bridge_v1::furnace_filter(r);
            self.draft.id = r.id.clone();
            self.draft.replaces = true;
            self.browser.bind_original(&self.draft);
        } else if let Some(raw) = self
            .browser
            .current_recipe()
            .and_then(|r| r.raw_json.as_ref())
        {
            self.draft.kind = Kind::Custom;
            self.draft.custom = serde_json::to_string_pretty(raw).unwrap();
            self.draft.id = id;
            self.draft.replaces = true;
            self.browser.bind_original(&self.draft);
        } else if let Some(original) =
            registry.and_then(|reg| browser::Browser::original(reg, id.clone()))
        {
            self.draft = Draft::default();
            self.import_recipe(ctx, assets, original, true);
        } else {
            self.draft.id = id;
            self.draft.replaces = true;
        }
    }

    fn removal_filter(&self, target: Option<String>) -> Option<RemoveFilter> {
        if let Some(target_id) = target {
            let filter = RemoveFilter {
                recipe_id: Some(target_id),
                furnace: self.browser.category_id() == Some("minecraft:smelting"),
                ..Default::default()
            };
            return Some(filter);
        }
        if self.automatic == Backend::CraftTweaker
            && self.profile.format == crate::mc_version_profile::Format::Ore
        {
            return crate::bridge_v1::furnace_filter(self.browser.current_recipe()?);
        }
        None
    }
    #[cfg(test)]
    fn remove_game_recipe(&mut self, t: &Text, target_id: String) -> Action {
        self.add_remove_filter(
            t,
            self.removal_filter(Some(target_id)).unwrap(),
            self.draft.output.clone(),
        )
    }

    fn add_remove_filter(
        &mut self,
        t: &Text,
        filter: RemoveFilter,
        result_item: Option<String>,
    ) -> Action {
        let target_file = filter
            .exact_id()
            .and_then(|id| browser::replacement(id, &self.my_recipes))
            .map(|(entry, _)| entry.target_file.clone())
            .unwrap_or_else(|| self.filename.trim().to_owned());
        let summary = filter.summary();
        let entry_id = format!("remove:{summary}");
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
            kubejs_fragment: String::new(),
        };

        let mut affected = vec![target_file];
        let exact_id = entry
            .remove_filter
            .as_ref()
            .and_then(|f| f.exact_id())
            .map(str::to_owned)
            .or_else(|| {
                entry
                    .remove_filter
                    .as_ref()
                    .filter(|f| f.furnace)
                    .map(RemoveFilter::summary)
            });
        self.my_recipes.retain(|e| {
            let replace = e.id == entry_id
                || exact_id.as_deref().is_some_and(|id| {
                    browser::matches_removed_recipe(e, id)
                        || (e.enabled
                            && browser::matches_added_recipe(e, id)
                            && e.payload.as_ref().is_some_and(|p| p.replaces))
                });
            if replace && !affected.contains(&e.target_file) {
                affected.push(e.target_file.clone());
            }
            !replace
        });
        self.my_recipes.push(entry);
        Action::Sync(self.my_recipes.clone(), affected)
    }

    fn show_my_recipes_tab(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        _files: &[ProjectFile],
        assets: &Source,
        availability: Availability,
    ) -> Option<Action> {
        let mut action = None;
        let mut icons_needed = Vec::new();
        ui.horizontal_wrapped(|ui| {
            self.backend_selector(ui, t);
            let ct = self.export().0 == Backend::CraftTweaker;
            let installed = self.installed_backend(ct, availability.kubejs);
            if ui
                .add_enabled(
                    availability.writable
                        && !availability.busy
                        && installed
                        && !self.my_recipes.is_empty(),
                    mc_button(t.recipe_sync).emerald(),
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
        });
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
                                    crate::design::paint_trash(
                                        &painter,
                                        icon_rect.shrink(6.),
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
                                                "recipes.zs"
                                            } else {
                                                entry.target_file.as_str()
                                            }
                                        ))
                                        .size(11.),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let del_btn = mc_button(t.recipe_delete_btn).red();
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
                                        && ui.add(mc_button(t.recipe_edit_btn)).clicked()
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
            let wants = icons_needed
                .iter()
                .map(|id| {
                    (
                        id.clone(),
                        resource(reg, id)
                            .map(|e| e.source.to_string())
                            .unwrap_or_default(),
                    )
                })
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
                self.browser.resume();
                self.browser.active = false;
                self.slot_index = None;
                self.machine_slot = None;
                self.held = None;
                self.importing = None;
                self.import_failed = false;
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

    fn discard_patch(&mut self, target_id: &str, status: browser::RecipeStatus) -> Action {
        use browser::RecipeStatus;
        let mut affected = Vec::new();
        self.my_recipes.retain(|e| {
            let matches = e.enabled
                && match status {
                    RecipeStatus::Removed => {
                        e.kind == CustomRecipeKind::Remove
                            && (browser::patch_target(e) == target_id
                                || browser::matches_removed_recipe(e, target_id))
                    }
                    RecipeStatus::Modified | RecipeStatus::New => {
                        browser::matches_added_recipe(e, target_id)
                            && e.payload.as_ref().is_some_and(|p| p.replaces)
                                == (status == RecipeStatus::Modified)
                    }
                    RecipeStatus::Normal => false,
                };
            if matches && !affected.contains(&e.target_file) {
                affected.push(e.target_file.clone());
            }
            !matches
        });
        self.editing_entry_id = None;
        Action::Sync(self.my_recipes.clone(), affected)
    }

    fn show_station_sidebar(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        visible: &mut Vec<String>,
        registry: Option<&Registry>,
        height: f32,
    ) {
        let dark = ui.visuals().dark_mode;
        let panel_bg = if dark {
            crate::design::BG_PANEL
        } else {
            ui.visuals().faint_bg_color
        };
        let border = if dark {
            Stroke::new(1.0_f32, crate::design::BORDER_DARK)
        } else {
            Stroke::new(1.0_f32, Color32::from_gray(210))
        };
        let locked = self.browser.editing && !self.browser.creating();

        Frame::new()
            .fill(panel_bg)
            .stroke(border)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height((height - 22.).max(140.));

                if !locked {
                    ui.horizontal(|ui| {
                        let (sr, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                        crate::design::paint_search(
                            ui.painter(),
                            sr,
                            ui.visuals().weak_text_color(),
                        );
                        let clear_w = if self.browser.station_query.is_empty() {
                            0.
                        } else {
                            22.
                        };
                        let edit_w = (ui.available_width() - 22. - clear_w).max(60.);
                        ui.add(
                            TextEdit::singleline(&mut self.browser.station_query)
                                .hint_text(t.recipe_stations_search)
                                .desired_width(edit_w),
                        );
                        if !self.browser.station_query.is_empty()
                            && crate::design::small_icon_button(
                                ui,
                                true,
                                crate::design::paint_clear,
                            )
                            .clicked()
                        {
                            self.browser.station_query.clear();
                        }
                    });
                    ui.add_space(6.);
                }

                let Some(d) = self.browser.data.clone() else {
                    return;
                };
                let sq = if locked {
                    String::new()
                } else {
                    self.browser.station_query.trim().to_lowercase()
                };
                let mut next_cat = None;
                let list_h = (ui.available_height() - 32.).max(40.);
                let cur_idx = self
                    .browser
                    .category
                    .min(self.browser.pages.len().saturating_sub(1));
                let active_ns = self
                    .browser
                    .pages
                    .get(cur_idx)
                    .map(|(ci, _)| category_namespace(&d.categories[*ci].id).to_owned());
                let indices: Vec<usize> = if locked {
                    std::iter::once(cur_idx)
                        .chain((0..self.browser.pages.len()).filter(|&i| i != cur_idx))
                        .collect()
                } else {
                    (0..self.browser.pages.len()).collect()
                };
                let render_row = |ui: &mut Ui,
                                  idx: usize,
                                  visible: &mut Vec<String>,
                                  next_cat: &mut Option<usize>| {
                    let Some((ci, recipes_in_cat)) = self.browser.pages.get(idx) else {
                        return;
                    };
                    let c = &d.categories[*ci];
                    let icon_id = browser::category_icon_id(c).to_string();
                    visible.push(icon_id.clone());
                    let active = self.browser.category == idx;
                    let background = ui.painter().add(Shape::Noop);
                    let row_frame =
                        Frame::new()
                            .inner_margin(Margin::symmetric(12, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
                                    if let Some(Some(tex)) = self.textures.get(&icon_id) {
                                        ui.painter().image(
                                            tex.id(),
                                            rect,
                                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                            if locked && !active {
                                                Color32::from_white_alpha(110)
                                            } else {
                                                Color32::WHITE
                                            },
                                        );
                                    }
                                    let count_str = recipes_in_cat.len().to_string();
                                    let label_w = (ui.available_width() - 48.).max(40.);
                                    ui.allocate_ui(vec2(label_w, 18.), |ui| {
                                        let text_color = if active {
                                            ui.visuals().strong_text_color()
                                        } else if locked {
                                            ui.visuals().weak_text_color()
                                        } else {
                                            ui.visuals().text_color()
                                        };
                                        ui.add(
                                            Label::new(
                                                RichText::new(browser::category_title(c, t))
                                                    .size(14.)
                                                    .color(text_color),
                                            )
                                            .selectable(false)
                                            .truncate(),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if locked && active {
                                            let (lr, _) = ui.allocate_exact_size(
                                                vec2(14., 14.),
                                                Sense::hover(),
                                            );
                                            crate::design::paint_lock(
                                                ui.painter(),
                                                lr,
                                                ui.visuals().weak_text_color(),
                                            );
                                        } else if !locked {
                                            Frame::new()
                                                .fill(if dark {
                                                    Color32::from_rgb(38, 43, 54)
                                                } else {
                                                    Color32::from_gray(215)
                                                })
                                                .inner_margin(Margin::symmetric(6, 1))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(count_str)
                                                            .size(10.5)
                                                            .color(ui.visuals().weak_text_color()),
                                                    );
                                                });
                                        }
                                    });
                                });
                                if browser::readonly(c) {
                                    ui.small(t.recipe_readonly);
                                }
                            });
                    let resp = row_frame.response.interact(if locked {
                        Sense::hover()
                    } else {
                        Sense::click()
                    });
                    let r = row_frame.response.rect;
                    let fill = if active {
                        ui.visuals().selection.bg_fill
                    } else if resp.hovered() && !locked {
                        mc::EDGE
                    } else {
                        mc::GRAY
                    };
                    ui.painter().set(background, Shape::rect_filled(r, 0, fill));
                    ui.painter().rect_stroke(
                        r,
                        0,
                        Stroke::new(1_f32, if active { mc::GOLD } else { mc::BORDER_DARK }),
                        StrokeKind::Inside,
                    );
                    let (hi, lo) = if resp.is_pointer_button_down_on() {
                        (mc::BORDER_DARK, mc::EDGE)
                    } else {
                        (
                            Color32::from_white_alpha(55),
                            Color32::from_black_alpha(110),
                        )
                    };
                    mc::bevel(ui.painter(), r.shrink(1.), hi, lo);
                    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !locked, &c.id));
                    if resp
                        .on_hover_text(format!("{}\n{}", browser::category_title(c, t), c.id))
                        .clicked()
                        && !locked
                    {
                        *next_cat = Some(idx);
                    }
                };
                ScrollArea::vertical()
                    .id_salt("recipe_station_sidebar_scroll")
                    .auto_shrink([false, false])
                    .max_height(list_h)
                    .show(ui, |ui| {
                        if locked {
                            for idx in indices {
                                render_row(ui, idx, visible, &mut next_cat);
                            }
                            return;
                        }
                        let mut groups: std::collections::BTreeMap<String, Vec<usize>> =
                            std::collections::BTreeMap::new();
                        for idx in indices {
                            let Some((ci, _)) = self.browser.pages.get(idx) else {
                                continue;
                            };
                            let c = &d.categories[*ci];
                            if !matches_station_query(c, browser::category_title(c, t), &sq) {
                                continue;
                            }
                            groups
                                .entry(category_namespace(&c.id).to_owned())
                                .or_default()
                                .push(idx);
                        }
                        let mut ordered: Vec<(String, Vec<usize>)> =
                            Vec::with_capacity(groups.len());
                        if let Some(mc_group) = groups.remove("minecraft") {
                            ordered.push(("minecraft".into(), mc_group));
                        }
                        ordered.extend(groups);
                        for (ns, cat_indices) in ordered {
                            let header_id = ui.id().with(("station_mod_open", &ns));
                            let stored = ui.ctx().data(|data| data.get_temp::<bool>(header_id));
                            let default_open = active_ns.as_deref() == Some(ns.as_str());
                            let is_open = !sq.is_empty() || stored.unwrap_or(default_open);
                            let total_recipes: usize = cat_indices
                                .iter()
                                .filter_map(|&idx| {
                                    self.browser.pages.get(idx).map(|(_, r)| r.len())
                                })
                                .sum();
                            let bg_shape = ui.painter().add(Shape::Noop);
                            let header =
                                Frame::new()
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let (chev, _) = ui.allocate_exact_size(
                                                Vec2::splat(14.),
                                                Sense::hover(),
                                            );
                                            crate::design::paint_chevron_down(
                                                ui.painter(),
                                                chev,
                                                is_open,
                                                if is_open {
                                                    mc::GOLD
                                                } else {
                                                    ui.visuals().weak_text_color()
                                                },
                                            );
                                            ui.add(
                                                Label::new(
                                                    RichText::new(&ns).size(12.5).strong().color(
                                                        if is_open {
                                                            ui.visuals().strong_text_color()
                                                        } else {
                                                            ui.visuals().text_color()
                                                        },
                                                    ),
                                                )
                                                .selectable(false)
                                                .truncate(),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(
                                                            cat_indices.len().to_string(),
                                                        )
                                                        .size(10.5)
                                                        .color(ui.visuals().weak_text_color()),
                                                    );
                                                },
                                            );
                                        });
                                    });
                            let hresp = header
                                .response
                                .interact(Sense::click())
                                .on_hover_text(format!("@{ns} · {total_recipes}"));
                            let hr = header.response.rect;
                            let hfill = if hresp.hovered() {
                                Color32::from_rgb(44, 49, 60)
                            } else {
                                Color32::from_rgb(31, 35, 43)
                            };
                            ui.painter().set(bg_shape, Shape::rect_filled(hr, 0, hfill));
                            ui.painter().rect_stroke(
                                hr,
                                0,
                                Stroke::new(1_f32, mc::BORDER_DARK),
                                StrokeKind::Inside,
                            );
                            if hresp.clicked() && sq.is_empty() {
                                ui.ctx()
                                    .data_mut(|data| data.insert_temp(header_id, !is_open));
                            }
                            if is_open {
                                for idx in cat_indices {
                                    render_row(ui, idx, visible, &mut next_cat);
                                }
                                ui.add_space(3.);
                            }
                        }
                    });
                if ui
                    .add_enabled(
                        !self.browser.editing,
                        Checkbox::new(
                            &mut self.browser.show_readonly,
                            RichText::new(t.recipe_show_readonly).size(12.),
                        ),
                    )
                    .changed()
                {
                    self.browser.apply_status_filter(&self.my_recipes, registry);
                    return;
                }
                if let Some(idx) = next_cat {
                    self.browser.category = idx;
                    self.browser.page = 0;
                }
            });
    }

    fn show_brush_bar(&mut self, ui: &mut Ui, t: &Text, registry: Option<&Registry>) {
        let dark = ui.visuals().dark_mode;
        let bg = if dark {
            crate::design::BG_CARD
        } else {
            ui.visuals().faint_bg_color
        };
        let border = if dark {
            Stroke::new(1.0_f32, crate::design::BORDER_DARK)
        } else {
            Stroke::new(1.0_f32, Color32::from_gray(210))
        };
        Frame::new()
            .fill(bg)
            .stroke(border)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.set_min_height(22.);
                    ui.label(
                        RichText::new(t.recipe_brush)
                            .size(12.)
                            .strong()
                            .color(ui.visuals().weak_text_color()),
                    );
                    if self.browser.picking_output {
                        ui.colored_label(mc::GOLD, t.recipe_pick_output);
                        return;
                    }
                    if let Some(id) = self.held.clone() {
                        let lookup = id.strip_prefix('#').unwrap_or(&id);
                        let domain = self.held_domain.unwrap_or_else(|| {
                            crate::recipe_patch::ResourceDomain::from_material(self.browser.tab)
                        });
                        let tex_key = domain
                            .to_material()
                            .map_or_else(|| lookup.to_owned(), |m| m.key(lookup));
                        if let Some(Some(texture)) = self
                            .textures
                            .get(&tex_key)
                            .or_else(|| self.textures.get(lookup))
                        {
                            ui.add(Image::new((texture.id(), vec2(20., 20.))));
                        }
                        let substance_name = self.browser.data.as_deref().and_then(|d| {
                            domain
                                .to_material()
                                .and_then(|m| m.catalog(d))
                                .and_then(|c| c.entries.get(lookup))
                                .map(|s| s.name(t.russian))
                        });
                        let title = substance_name
                            .or_else(|| {
                                registry
                                    .and_then(|reg| resource(reg, lookup))
                                    .map(|entry| entry.display_name(t.russian))
                            })
                            .unwrap_or(id.as_str());
                        let label_w = (ui.available_width() - 36.).max(40.);
                        ui.allocate_ui(vec2(label_w, 20.), |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(format!("{title} [{}]", domain.label(t)))
                                        .size(12.5)
                                        .strong()
                                        .color(ui.visuals().strong_text_color()),
                                )
                                .truncate(),
                            )
                            .on_hover_text(format!("{id} ({})", domain.label(t)));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::design::small_icon_button(
                                ui,
                                true,
                                crate::design::paint_clear,
                            )
                            .on_hover_text(t.clear_selection)
                            .clicked()
                            {
                                self.held = None;
                                self.held_domain = None;
                            }
                        });
                    } else {
                        ui.add(
                            Label::new(
                                RichText::new(t.recipe_brush_hint)
                                    .size(11.5)
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .truncate(),
                        );
                    }
                });
            });
    }

    pub(super) fn set_brush(&mut self, id: String, domain: crate::recipe_patch::ResourceDomain) {
        self.held = Some(id);
        self.held_domain = Some(domain);
    }

    fn pick_brush_item(&mut self, id: String) {
        if !self.browser.picking_output {
            self.set_brush(id, crate::recipe_patch::ResourceDomain::Item);
            return;
        }
        if !recipes::valid_id(&id) {
            return;
        }
        self.browser.picking_output = false;
        self.add_output_item(&id);
    }

    fn add_output_item(&mut self, id: &str) {
        let b = &mut self.browser;
        let Some(base) = b
            .edit_base
            .as_deref()
            .or_else(|| b.current_recipe().map(|r| r.slots.as_slice()))
        else {
            return;
        };
        if b.slots
            .iter()
            .filter(|s| s.output() && !s.entries.is_empty())
            .count()
            >= 32
        {
            return;
        }
        let vacant = b
            .slots
            .iter()
            .enumerate()
            .skip(base.len())
            .find_map(|(i, s)| (s.output() && s.entries.is_empty()).then_some(i));
        b.selected = if let Some(i) = vacant {
            let slot = &mut b.slots[i];
            slot.entries = vec![id.to_owned()];
            slot.count = 1;
            slot.chance = 1.;
            Some(i)
        } else {
            crate::recipe_patch::append_output(&mut b.slots, id)
        };
        b.bonus_slot = None;
        self.sync_browser_slots();
    }

    fn output_controls(&mut self, ui: &mut Ui, t: &Text) {
        let b = &mut self.browser;
        if b.grid.is_some() || !b.editing {
            return;
        }
        let Some(base) = b
            .edit_base
            .as_deref()
            .or_else(|| b.current_recipe().map(|r| r.slots.as_slice()))
        else {
            return;
        };
        let Some(raw) = b.original_json.as_ref() else {
            return;
        };
        if crate::recipe_patch::output_array(raw, base).is_none() {
            return;
        }
        let filled = b
            .slots
            .iter()
            .filter(|s| s.output() && !s.entries.is_empty())
            .count();
        let selected = b.selected.filter(|&i| {
            b.slots
                .get(i)
                .is_some_and(|s| s.output() && !s.entries.is_empty())
        });
        let mut changed = false;
        let mut add = None;
        ui.horizontal_wrapped(|ui| {
            if b.picking_output {
                if ui.add(mc_button(t.cancel)).clicked() {
                    b.picking_output = false;
                }
                ui.colored_label(mc::GOLD, t.recipe_pick_output);
                return;
            }
            if ui
                .add_enabled(filled < 32, mc_button(t.recipe_add_output).emerald())
                .clicked()
            {
                if let Some(id) = self.held.as_deref().filter(|id| recipes::valid_id(id)) {
                    add = Some(id.to_owned());
                } else {
                    b.picking_output = true;
                    ui.ctx().request_repaint();
                }
            }
            if ui
                .add_enabled(
                    filled > 1 && selected.is_some(),
                    mc_button(t.recipe_remove_output).red(),
                )
                .clicked()
                && let Some(i) = selected
            {
                b.slots[i].entries.clear();
                b.selected = None;
                changed = true;
            }
        });
        if let Some(id) = add {
            self.add_output_item(&id);
            ui.ctx().request_repaint();
            return;
        }
        if changed {
            b.bonus_slot = None;
            self.sync_browser_slots();
            ui.ctx().request_repaint();
        }
    }

    fn selected_slot_parameters(&mut self, ui: &mut Ui, t: &Text, i: usize) {
        let b = &mut self.browser;
        let original = b
            .edit_base
            .as_deref()
            .or_else(|| b.current_recipe().map(|r| r.slots.as_slice()));
        let editable = b.slots[i].output()
            && b.category_id().is_some_and(|id| {
                supports_probability(
                    id,
                    b.slots[i].chance != 1.
                        || b.original_json.as_ref().is_some_and(|raw| {
                            crate::recipes::parse_machine_template(raw)
                                .is_some_and(|t| t.results.iter().any(|r| r.chance.is_some()))
                        }),
                )
            })
            && match (&b.original_json, original, &b.data) {
                (Some(raw), Some(slots), Some(data)) => {
                    crate::recipe_patch::editable_chance(raw, slots, i, &data.tags)
                }
                (None, _, _) => true,
                _ => false,
            };
        let allow_bonus = original
            .and_then(|slots| slots.get(i))
            .is_some_and(|s| s.chance > 1.)
            || b.category_id().is_some_and(|id| id.starts_with("thermal:"));
        let s = &mut b.slots[i];
        let is_liquid = matches!(
            s.material(),
            crate::recipe_dump::Material::Fluid | crate::recipe_dump::Material::Chemical
        );
        let mut count = if editable {
            crate::recipe_ir::guaranteed_count(s.count, s.chance)
        } else {
            s.count
        };
        if is_liquid && let Some(id) = s.entries.first() {
            ui.label(RichText::new(id).monospace().size(12.).weak());
        }
        ui.label(RichText::new(format!("{}:", t.recipe_count)).size(12.5));
        let mut drag = DragValue::new(&mut count).range(1..=1_000_000);
        if is_liquid {
            drag = drag.speed(10.0);
        }
        let mut changed = ui.add(drag).changed();
        if is_liquid {
            ui.label(RichText::new("mB").size(12.).weak());
            for preset in [100_u64, 250, 500, 1000] {
                if ui
                    .selectable_label(
                        count == preset,
                        RichText::new(preset.to_string()).size(11.5),
                    )
                    .clicked()
                    && count != preset
                {
                    count = preset;
                    changed = true;
                }
            }
        }
        if editable {
            let mut bonus = s.chance > 1. || b.bonus_slot == Some(i);
            let mut percent = if bonus { s.chance.fract() } else { s.chance } * 100.;
            if (allow_bonus || bonus) && ui.checkbox(&mut bonus, t.recipe_bonus_mode).changed() {
                percent = if bonus { 0. } else { 100. };
                changed = true;
            }
            let (label, range) = if bonus {
                (t.recipe_extra_percent, 0.0..=99.)
            } else {
                (t.recipe_percent, 1.0..=100.)
            };
            ui.label(RichText::new(label).size(12.5));
            changed |= ui
                .add(
                    DragValue::new(&mut percent)
                        .range(range)
                        .clamp_existing_to_range(false)
                        .speed(0.1)
                        .max_decimals(2),
                )
                .changed();
            if changed {
                b.bonus_slot = bonus.then_some(i);
                s.set_output_percent(count, percent, bonus);
            }
        } else if changed {
            s.count = count;
        }
        if changed {
            self.sync_browser_slots();
            ui.ctx().request_repaint();
        }
    }

    fn show_edit_parameters_card(&mut self, ui: &mut Ui, t: &Text, minecraft: Option<&str>) {
        let dark = ui.visuals().dark_mode;
        let card_bg = if dark {
            crate::design::BG_CARD
        } else {
            ui.visuals().faint_bg_color
        };
        let card_border = if dark {
            Stroke::new(1.0_f32, crate::design::BORDER_DARK)
        } else {
            Stroke::new(1.0_f32, Color32::from_gray(210))
        };

        Frame::new()
            .fill(card_bg)
            .stroke(card_border)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.output_controls(ui, t);
                let is_crafting = self
                    .browser
                    .category_id()
                    .is_some_and(crate::recipe_dump::is_crafting_category)
                    || matches!(self.draft.kind, Kind::Shaped | Kind::Shapeless);
                if is_crafting
                    && self.browser.grid.is_none()
                    && (self.browser.original_json.is_none() || self.browser.craft_mode.is_some())
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(t.recipe_craft_mode)
                                .size(12.5)
                                .color(ui.visuals().text_color()),
                        );
                        let shaped =
                            self.browser.craft_mode.unwrap_or(self.draft.kind) != Kind::Shapeless;
                        for (active, kind, text_label) in [
                            (shaped, Kind::Shaped, t.recipe_craft_shaped),
                            (!shaped, Kind::Shapeless, t.recipe_craft_shapeless),
                        ] {
                            let btn = mc_button(text_label).selected(active);
                            if ui.add(btn).clicked() && !active {
                                if self.browser.original_json.is_some() {
                                    self.browser.craft_mode = Some(kind)
                                } else {
                                    self.draft.kind = kind
                                }
                                self.sync_browser_slots();
                            }
                        }
                    });
                    ui.add_space(6.);
                }
                ui.horizontal_wrapped(|ui| {
                    if self.draft.kind != Kind::Custom {
                        ui.label(
                            RichText::new(format!("{}:", t.recipe_count))
                                .size(12.5)
                                .color(ui.visuals().text_color()),
                        );
                        if ui.add(mc_button("−").min_size(vec2(24., 24.))).clicked() {
                            self.draft.count = self.draft.count.saturating_sub(1).max(1);
                        }
                        ui.add(
                            DragValue::new(&mut self.draft.count)
                                .range(1..=64)
                                .speed(0.2),
                        );
                        if ui.add(mc_button("+").min_size(vec2(24., 24.))).clicked() {
                            self.draft.count = self.draft.count.saturating_add(1).min(64);
                        }
                        if self.draft.kind.cooking() {
                            ui.add_space(6.);
                            ui.label(RichText::new(t.recipe_experience).size(12.).weak());
                            ui.add(
                                DragValue::new(&mut self.draft.experience)
                                    .range(0.0..=1000.)
                                    .speed(0.05),
                            );
                            ui.label(RichText::new(t.recipe_ticks).size(12.).weak());
                            ui.add(DragValue::new(&mut self.draft.ticks).range(1..=1_000_000));
                            ui.weak(ticks_in_seconds(t, f64::from(self.draft.ticks)));
                        }
                        ui.add_space(10.);
                    } else if self.browser.grid.is_none()
                        && let Some(i) = self.browser.selected
                        && self
                            .browser
                            .slots
                            .get(i)
                            .is_some_and(|s| s.role != "catalyst")
                    {
                        self.selected_slot_parameters(ui, t, i);
                        ui.add_space(10.);
                    }

                    if self.draft.replaces {
                        ui.label(RichText::new(t.recipe_replace_with_id).size(12.).weak());
                        ui.label(
                            RichText::new(&self.draft.id)
                                .monospace()
                                .size(12.)
                                .color(ui.visuals().strong_text_color()),
                        );
                        if self.browser.original_json.is_some()
                            && ui.small_button(t.config_discard).clicked()
                        {
                            self.discard_slot_edits();
                        }
                    } else {
                        ui.label(RichText::new(t.recipe_id_short).size(12.).weak());
                        let w = (ui.available_width() - 80.).clamp(140., 280.);
                        ui.add(
                            TextEdit::singleline(&mut self.draft.id)
                                .desired_width(w)
                                .hint_text("kubejs:custom_recipe"),
                        );
                    }
                });

                ui.add_space(4.);
                ui.collapsing(t.recipe_json, |ui| {
                    if self.draft.kind == Kind::Custom {
                        if self.browser.original_json.is_none()
                            && (self.browser.creating() || self.template_origin.is_none())
                        {
                            ui.weak(t.recipe_inferred);
                        }
                        ui.weak(t.recipe_json_rebuild);
                        ui.add(
                            TextEdit::multiline(&mut self.draft.custom)
                                .code_editor()
                                .desired_rows(6)
                                .desired_width(ui.available_width()),
                        );
                    } else if let Some(json) = self.draft.recipe_json(minecraft) {
                        ScrollArea::horizontal()
                            .id_salt("edit_raw_json_scroll")
                            .show(ui, |ui| {
                                ui.monospace(json);
                            });
                    }
                });
            });
    }

    fn show_edit_script_and_actions(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        mode: &Availability,
        minecraft: Option<&str>,
    ) -> Option<Action> {
        let dark = ui.visuals().dark_mode;
        let panel_bg = if dark {
            crate::design::BG_PANEL
        } else {
            ui.visuals().faint_bg_color
        };
        let panel_border = if dark {
            Stroke::new(1.0_f32, crate::design::BORDER_DARK)
        } else {
            Stroke::new(1.0_f32, Color32::from_gray(210))
        };

        let mut script = Err(Error::Unsupported);
        let mut action = None;

        Frame::new()
            .fill(panel_bg)
            .stroke(panel_border)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("</>")
                            .monospace()
                            .size(12.5)
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.label(
                        RichText::new(t.recipe_code)
                            .size(12.5)
                            .strong()
                            .color(ui.visuals().strong_text_color()),
                    );
                    let id = if self.export().0 != Backend::CraftTweaker {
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
                    let (backend, p) = self.export();
                    script = backend.preview(&self.draft, p, &id);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if backend == Backend::CraftTweaker {
                            ui.weak("scripts/modklin/recipes.zs");
                        } else {
                            ui.add(TextEdit::singleline(&mut self.filename).desired_width(145.))
                                .on_hover_text(format!(
                                    "{} · kubejs/server_scripts/",
                                    t.recipe_save_where
                                ));
                        }
                        self.backend_selector(ui, t);
                    });
                });
                ui.add_space(6.);
                Frame::new()
                    .stroke(Stroke::new(1_f32, mc::BORDER_DARK))
                    .fill(if dark {
                        crate::design::BG_DEEP
                    } else {
                        Color32::from_gray(242)
                    })
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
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
            });

        let ct = self.export().0 == Backend::CraftTweaker;
        let installed = self.installed_backend(ct, mode.kubejs);
        if !installed {
            ui.add_space(4.);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "{} · {}",
                    t.recipe_no_mod,
                    if ct { "CraftTweaker" } else { "KubeJS" }
                ),
            );
        }
        ui.add_space(8.);

        let enabled = mode.writable
            && installed
            && !mode.busy
            && self.importing.is_none()
            && (ct
                || self.filename.trim().ends_with(".js") && !self.filename.contains(['/', '\\']))
            && script.is_ok();
        let export = self.draft.recipe_json(minecraft);

        ui.horizontal_wrapped(|ui| {
            if !self.draft.replaces
                && ui
                    .add(mc_button(t.recipe_clear).min_size(vec2(0., 34.)))
                    .clicked()
            {
                self.clear_create_grid();
            }
            let export_button = ui.add_enabled(
                !mode.busy && export.is_some(),
                mc_button(t.recipe_export_json).min_size(vec2(0., 34.)),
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
                    mc_button(t.recipe_copy).min_size(vec2(0., 34.)),
                )
                .clicked()
                && let Ok(code) = &script
            {
                ui.ctx().copy_text(code.clone());
                self.copied = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save = mc_button(t.recipe_save).emerald();
                let disabled_alpha = ui.visuals().disabled_alpha;
                ui.visuals_mut().disabled_alpha = 0.45;
                let save_response = ui.add_enabled(enabled, save.min_size(vec2(0., 34.)));
                ui.visuals_mut().disabled_alpha = disabled_alpha;
                if save_response.clicked() {
                    action = Some(self.save_current_recipe(t, registry));
                }
            });
        });
        if self.copied {
            ui.weak(t.recipe_copied);
        }
        action
    }

    #[allow(clippy::too_many_arguments)]
    fn show_three_column_browser(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        availability: Availability,
        minecraft: Option<&str>,
    ) -> Option<Action> {
        let width = ui.available_width();
        let height = ui.available_height().max(120.);
        let reset_scroll = std::mem::take(&mut self.reset_scroll);
        let mut visible = Vec::new();
        let mut action = None;
        let dark = ui.visuals().dark_mode;

        let mod_count = self
            .my_recipes
            .iter()
            .filter(|e| {
                e.enabled
                    && e.kind == CustomRecipeKind::Add
                    && e.payload.as_ref().is_some_and(|p| {
                        p.replaces
                            && browser::entry_status(&p.id, &self.my_recipes)
                                == browser::RecipeStatus::Modified
                    })
            })
            .count();
        let rem_count = self
            .my_recipes
            .iter()
            .filter(|e| e.enabled && e.kind == CustomRecipeKind::Remove)
            .count();
        let new_count = self
            .my_recipes
            .iter()
            .filter(|e| {
                e.enabled
                    && e.kind == CustomRecipeKind::Add
                    && !e.payload.as_ref().is_some_and(|p| p.replaces)
            })
            .count();

        let mut center = |this: &mut Self, ui: &mut Ui, col_h: f32, visible: &mut Vec<String>| {
            let top = ui.cursor().top();
            let bottom = top + col_h - ui.spacing().item_spacing.y;
            let writable = availability.writable && !availability.busy;
            let editing = this.browser.editing;
            let row_height = mc::ACTION_HEIGHT;
            let max_card = if editing {
                col_h
            } else {
                (col_h - row_height - 104.).max(100.)
            };
            let center_scroll = recipe_scroll(editing)
                .id_salt("recipe_center_browser_scroll")
                .max_height(max_card);
            let center_scroll = if reset_scroll {
                center_scroll.vertical_scroll_offset(0.)
            } else {
                center_scroll
            };
            center_scroll.show(ui, |ui| {
                if this.browser.editing {
                    if this.importing.is_some() {
                        ui.spinner();
                        return;
                    }
                    if this.import_failed {
                        ui.weak(t.recipe_archive_error);
                        return;
                    }
                    if (this.held.is_some() || this.browser.picking_output)
                        && ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        this.browser.picking_output = false;
                        this.held = None;
                        ui.ctx().request_repaint();
                    }
                    this.show_brush_bar(ui, t, registry);
                    ui.add_space(6.);
                    this.dump_card(ui, t, registry, visible);
                    ui.add_space(8.);
                    if this.browser.patch_failed {
                        ui.colored_label(ui.visuals().warn_fg_color, t.recipe_slot_mismatch);
                        ui.add_space(6.);
                    }
                    if this.browser.creating() && this.browser.pages.is_empty() {
                        return;
                    }
                    this.show_edit_parameters_card(ui, t, minecraft);
                    ui.add_space(8.);
                    if !this.browser.patch_failed
                        && !this.browser.energy_invalid
                        && !this.browser.param_invalid
                        && let Some(next) = this.show_edit_script_and_actions(
                            ui,
                            t,
                            registry,
                            &availability,
                            minecraft,
                        )
                    {
                        action = Some(next);
                    }
                    return;
                }
                // Row 1: Search bar + clear × | Segmented toggle: How to craft (R) / Uses (U)
                let mut refilter = false;
                ui.horizontal_wrapped(|ui| {
                    let toggle_w = 90.;
                    let search_w = (ui.available_width() - toggle_w - 30.).max(120.);
                    Frame::new()
                        .fill(if dark {
                            crate::design::BG_PANEL
                        } else {
                            ui.visuals().faint_bg_color
                        })
                        .stroke(if dark {
                            Stroke::new(1.0_f32, crate::design::BORDER_DARK)
                        } else {
                            Stroke::new(1.0_f32, Color32::from_gray(210))
                        })
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_width(search_w);
                            ui.horizontal(|ui| {
                                let (sr, _) =
                                    ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                                crate::design::paint_search(
                                    ui.painter(),
                                    sr,
                                    ui.visuals().weak_text_color(),
                                );
                                let edit_w = (search_w - 50.).max(80.);
                                if ui
                                    .add(
                                        TextEdit::singleline(&mut this.browser.query)
                                            .frame(false)
                                            .hint_text(t.recipe_search_recipes)
                                            .desired_width(edit_w),
                                    )
                                    .changed()
                                {
                                    this.browser.schedule_filter(ui.ctx());
                                }
                                if !this.browser.query.is_empty()
                                    && crate::design::small_icon_button(
                                        ui,
                                        true,
                                        crate::design::paint_clear,
                                    )
                                    .clicked()
                                {
                                    this.browser.query.clear();
                                    this.browser.uses = None;
                                    refilter = true;
                                }
                            });
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let is_uses = this.browser.uses == Some(true);
                        let is_craft = this.browser.uses == Some(false);
                        if ui
                            .add(mc_button(t.recipe_shortcuts[1]).selected(is_uses))
                            .on_hover_text(t.recipe_mode_use)
                            .clicked()
                        {
                            let q = this.browser.query.trim().to_owned();
                            if !q.is_empty() {
                                this.browser.begin_navigation(Some(&q), true);
                                this.browser.apply_status_filter(&this.my_recipes, registry);
                            }
                        }
                        if ui
                            .add(mc_button(t.recipe_shortcuts[0]).selected(is_craft))
                            .on_hover_text(t.recipe_mode_craft)
                            .clicked()
                        {
                            let q = this.browser.query.trim().to_owned();
                            if !q.is_empty() {
                                this.browser.begin_navigation(Some(&q), false);
                                this.browser.apply_status_filter(&this.my_recipes, registry);
                            }
                        }
                    });
                });
                ui.add_space(6.);

                // Row 2: Compact filter tabs + Hide removed checkbox
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    for (st, label) in [
                        (browser::StatusFilter::All, t.recipe_tab_all.to_string()),
                        (
                            browser::StatusFilter::Active,
                            t.recipe_tab_active.to_string(),
                        ),
                        (
                            browser::StatusFilter::Modified,
                            format!("{} ({mod_count})", t.recipe_tab_modified),
                        ),
                        (
                            browser::StatusFilter::Removed,
                            format!("{} ({rem_count})", t.recipe_tab_removed),
                        ),
                        (
                            browser::StatusFilter::New,
                            format!("{} ({new_count})", t.recipe_tab_new),
                        ),
                    ] {
                        let active = this.browser.status_filter == st;
                        let btn = mc_button(&label).selected(active);
                        if ui.add(btn).clicked() {
                            this.browser.select_status(st);
                            this.reset_scroll = true;
                            refilter = true;
                        }
                    }
                    if ui
                        .checkbox(
                            &mut this.browser.hide_removed,
                            RichText::new(t.recipe_hide_removed).size(12.),
                        )
                        .changed()
                    {
                        refilter = true;
                    }
                });
                if refilter {
                    this.browser.apply_status_filter(&this.my_recipes, registry);
                }
                ui.add_space(8.);

                if !this.browser.unlisted.is_empty() {
                    ui.strong(t.recipe_without_card);
                    let mut discard = None;
                    for id in &this.browser.unlisted {
                        let (status, label) = match this.browser.status_filter {
                            browser::StatusFilter::Removed => {
                                (browser::RecipeStatus::Removed, t.recipe_restore)
                            }
                            browser::StatusFilter::Modified => {
                                (browser::RecipeStatus::Modified, t.recipe_reset_patch)
                            }
                            browser::StatusFilter::New => {
                                (browser::RecipeStatus::New, t.recipe_delete_custom)
                            }
                            _ => continue,
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.monospace(id);
                            if ui.add_enabled(writable, mc_button(label)).clicked() {
                                discard = Some((id.to_owned(), status));
                            }
                        });
                    }
                    if let Some((id, status)) = discard {
                        action = Some(this.discard_patch(&id, status));
                        this.browser.apply_status_filter(&this.my_recipes, registry);
                        ui.ctx().request_repaint();
                        return;
                    }
                    if this.browser.pages.is_empty() {
                        return;
                    }
                    ui.separator();
                }
                // Dark recipe card
                this.dump_card(ui, t, registry, visible);
                ui.add_space(8.);
            });
            if editing || action.is_some() {
                return;
            }
            if this.browser.current_recipe().is_none() {
                return;
            }
            // Contextual action bar
            let target = this.browser.target(registry);
            let edit_key = target
                .clone()
                .or_else(|| this.removal_filter(None).map(|f| f.summary()));
            let cur_id = edit_key.clone().unwrap_or_default();
            let cur_status = if cur_id.is_empty() {
                browser::RecipeStatus::Normal
            } else {
                browser::entry_status(&cur_id, &this.my_recipes)
            };

            let discard = match cur_status {
                browser::RecipeStatus::Modified => Some(t.recipe_reset_patch),
                browser::RecipeStatus::New => Some(t.recipe_delete_custom),
                browser::RecipeStatus::Removed => Some(t.recipe_restore),
                browser::RecipeStatus::Normal => None,
            };
            let preview_h = (bottom - ui.cursor().top() - row_height - 10.).max(60.);
            let header = CollapsingHeader::new(t.recipe_preview_title)
                .id_salt("recipe_script_preview")
                .default_open(true);
            header.show_unindented(ui, |ui| {
                Frame::new()
                    .fill(mc::BG_DEEP)
                    .stroke(Stroke::new(1_f32, mc::BORDER_DARK))
                    .inner_margin(7)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::both()
                            .id_salt("preview_body")
                            .min_scrolled_height(20.)
                            .auto_shrink([false, false])
                            .max_height((preview_h - 45.).max(24.))
                            .show(ui, |ui| {
                                let preview_entry = this.my_recipes.iter().find(|e| {
                                    e.enabled
                                        && !cur_id.is_empty()
                                        && browser::matches_recipe_entry(e, &cur_id)
                                });
                                let code = if let Some(entry) = preview_entry {
                                    let fragment = this
                                        .automatic
                                        .entry_fragment(entry, this.profile)
                                        .unwrap_or_default();
                                    Some(if this.automatic == Backend::CraftTweaker {
                                        format!(
                                            "// scripts/modklin/recipes.zs\n{}",
                                            fragment.trim()
                                        )
                                    } else {
                                        format!(
                                            "// server_scripts/{}\n{}",
                                            entry.target_file,
                                            fragment.trim()
                                        )
                                    })
                                } else if this.automatic == Backend::CraftTweaker
                                    && this.browser.data.as_ref().is_some_and(|d| d.bridge_v1())
                                {
                                    this.automatic
                                        .preview(&this.draft, this.profile, &this.next_auto_id())
                                        .ok()
                                } else {
                                    None
                                };
                                if let Some(code) = code {
                                    ui.add(
                                        Label::new(
                                            RichText::new(code)
                                                .monospace()
                                                .size(12.)
                                                .color(Color32::WHITE),
                                        )
                                        .extend(),
                                    );
                                } else {
                                    ui.weak(RichText::new(t.recipe_not_modified).size(12.));
                                }
                            });
                    });
            });
            ui.add_space((bottom - ui.cursor().top() - row_height).max(0.));

            let can_remove = matches!(
                cur_status,
                browser::RecipeStatus::Normal | browser::RecipeStatus::Modified
            );
            let count = 3 + usize::from(can_remove) + usize::from(discard.is_some());
            ui.columns(count, |columns| {
                let button_width = columns[0].available_width();
                let mut iter = columns.iter_mut();
                let ui = iter.next().unwrap();
                if let Some(recipe) = this.browser.current_recipe()
                    && ui
                        .add_enabled(
                            writable
                                && recipe.source == crate::recipe_dump::Source::RecipeManager
                                && crate::recipe_dump::exact_id(&recipe.id),
                            mc_button(t.stages().gate).fit(button_width),
                        )
                        .clicked()
                {
                    action = Some(Action::Gate(Box::new(astages_view::Gate::new(
                        recipe,
                        &assets.game,
                    ))));
                }
                let ui = iter.next().unwrap();
                if ui
                    .add_enabled(
                        edit_key.is_some(),
                        mc_button(t.recipe_edit_exact).fit(button_width),
                    )
                    .clicked()
                    && let Some(id) = edit_key
                {
                    this.edit_target(ui.ctx(), assets, registry, id);
                }

                if let Some(label) = discard
                    && iter
                        .next()
                        .unwrap()
                        .add_enabled(writable, mc_button(label).fit(button_width))
                        .clicked()
                {
                    action = Some(this.discard_patch(&cur_id, cur_status));
                    this.browser.apply_status_filter(&this.my_recipes, registry);
                    ui.ctx().request_repaint();
                }
                if can_remove
                    && iter
                        .next()
                        .unwrap()
                        .add_enabled(
                            this.removal_filter(target.clone()).is_some()
                                && availability.writable
                                && !availability.busy,
                            mc_button(t.recipe_remove_from_game).red().fit(button_width),
                        )
                        .clicked()
                    && let Some(filter) = this.removal_filter(target)
                {
                    action = Some(this.add_remove_filter(t, filter, this.draft.output.clone()));
                    this.browser.apply_status_filter(&this.my_recipes, registry);
                    ui.ctx().request_repaint();
                }

                if iter
                    .next()
                    .unwrap()
                    .add_enabled(
                        this.browser.can_create(),
                        mc_button(t.recipe_create_new).emerald().fit(button_width),
                    )
                    .clicked()
                {
                    this.draft = Draft::default();
                    this.editing_entry_id = None;
                    this.template_origin = None;
                    this.held = None;
                    this.choose_machine = true;
                    this.show_json = false;
                    this.slot_index = None;
                    this.machine_slot = None;
                    this.reset_scroll = true;
                    this.browser.create();
                }
            });
        };
        let right_panel = |this: &mut Self, ui: &mut Ui, col_h: f32| {
            let panel_bg = if dark {
                crate::design::BG_PANEL
            } else {
                ui.visuals().faint_bg_color
            };
            let border = if dark {
                Stroke::new(1.0_f32, crate::design::BORDER_DARK)
            } else {
                Stroke::new(1.0_f32, Color32::from_gray(210))
            };
            Frame::new()
                .fill(panel_bg)
                .stroke(border)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(col_h - 26.);
                    this.picker(ui, t, registry, files, availability.busy, col_h - 28.)
                })
                .inner
        };

        let (build, items) = if width >= 820. && height >= 360. {
            let left_w = (width * 0.21).clamp(176., 280.);
            let right_w = (width * 0.24).clamp(192., 390.);
            let center_w = width - left_w - right_w - 16.;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                ui.allocate_ui_with_layout(
                    vec2(left_w, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(left_w);
                        self.show_station_sidebar(ui, t, &mut visible, registry, height);
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(center_w, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(center_w);
                        mc::mc_panel_frame(ui).inner_margin(8).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_min_height(height - 18.);
                            center(self, ui, height - 18., &mut visible);
                        });
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(right_w, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(right_w);
                        right_panel(self, ui, height)
                    },
                )
                .inner
            })
            .inner
        } else {
            recipe_scroll(self.browser.editing)
                .id_salt("recipe_browser_narrow_scroll")
                .max_height(height)
                .show(ui, |ui| {
                    if self.browser.editing {
                        self.show_station_sidebar(ui, t, &mut visible, registry, 105.);
                        ui.add_space(10.);
                        center(self, ui, height.min(420.), &mut visible);
                    } else {
                        center(self, ui, height.min(420.), &mut visible);
                        ui.add_space(10.);
                        self.show_station_sidebar(ui, t, &mut visible, registry, 190.);
                    }
                    ui.add_space(10.);
                    right_panel(self, ui, 340.)
                })
                .inner
        };

        if build && action.is_none() {
            action = Some(Action::Build);
        }
        if let Some(ctx_action) = self.pending_context.take() {
            let uses = matches!(ctx_action, ContextAction::Uses(_));
            let (ContextAction::Uses(id) | ContextAction::ShowRecipes(id)) = ctx_action;
            self.browser.begin_navigation(Some(&id), uses);
            self.browser.apply_status_filter(&self.my_recipes, registry);
            ui.ctx().request_repaint();
        }
        visible.extend(items);
        let tags = self
            .browser
            .data
            .as_ref()
            .map(|d| &d.tags)
            .or_else(|| self.machines.as_ref().map(|m| &m.tags));
        let wants = self
            .draft
            .ingredients
            .iter()
            .filter_map(Option::as_deref)
            .chain(self.draft.output.as_deref())
            .chain(self.held.as_deref())
            .chain(visible.iter().map(String::as_str))
            .map(|id| {
                let key = tags.map_or(id, |tags| browser::cycle(ui.ctx(), id, tags));
                let source = registry
                    .and_then(|r| resource(r, key.trim_start_matches("fluid/")))
                    .map(|e| e.source.to_string())
                    .unwrap_or_default();
                (key.to_owned(), source)
            })
            .collect();
        self.load_icons(ui.ctx(), assets, wants);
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

        let Action::Sync(entries, affected) = view.save_current_recipe(t, None) else {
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
                view.show_header(ui, t, None, &assets);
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
        let mut view = RecipeView::default();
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

        let filter = RemoveFilter {
            output: Some("minecraft:iron_ingot".into()),
            ..Default::default()
        };
        assert!(filter.exact_id().is_none());
        Ok(())
    }

    #[test]
    fn bridge_112_catalog_cards_and_zen() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let root = game.join(".modklin/dump");
        std::fs::create_dir_all(&root)?;
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/bridge_112.json"))?;
        for key in ["manifest", "registries", "names", "tags"] {
            std::fs::write(root.join(format!("{key}.json")), fixture[key].to_string())?;
        }
        let mut fixture = fixture;
        let mut shapeless = fixture["recipes"][1].clone();
        shapeless["recipe_type"] = serde_json::json!("minecraft:crafting_shapeless");
        shapeless["raw_json"]["type"] = shapeless["recipe_type"].clone();
        shapeless["id"] = serde_json::json!("demo:shapeless");
        fixture["recipes"].as_array_mut().unwrap().push(shapeless);
        let lines = fixture["recipes"]
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(root.join("recipes.ndjson"), format!("{{broken\n{lines}"))?;
        let profile = VersionProfile::detect(Some("1.12.2"), Some("forge"));
        let reg = crate::registry::build(game, None, None, &[]);
        for (meta, name) in ["Oak", "Spruce", "Birch", "Jungle"].iter().enumerate() {
            let e = reg
                .entries
                .iter()
                .find(|e| e.id == format!("minecraft:leaves:{meta}"))
                .unwrap();
            assert_eq!(e.display_name(true), format!("{name} Leaves"));
        }
        let tags = crate::tags::load_for(game, profile)?;
        assert!(tags.catalogs["item"].tags["logWood"].contains("minecraft:log:*"));
        assert!(crate::bridge_v1::icon_patterns(game).is_none());
        fixture["manifest"]["capabilities"]["categories"] =
            serde_json::json!({"status":"complete","file":"categories.json"});
        std::fs::write(root.join("manifest.json"), fixture["manifest"].to_string())?;
        let categories = serde_json::json!([
            {"id":"minecraft.crafting","title":"Crafting","width":116,"height":54,
             "recipe_types":["minecraft:crafting_shaped","minecraft:crafting_shapeless"],
             "icon_item":{"id":"minecraft:crafting_table","legacy_meta":0},
             "slots":[{"kind":"item","role":"output","x":94,"y":18,"width":18,"height":18}],
             "background_png":"backgrounds/crafting.png"},
            {"id":"minecraft.smelting","width":116,"height":54,"recipe_types":["minecraft:smelting"],
             "slots":[{"kind":"item","role":"input","x":0,"y":0,"width":18,"height":18},
                      {"kind":"item","role":"input","x":0,"y":36,"width":18,"height":18},
                      {"kind":"item","role":"output","x":90,"y":14,"width":26,"height":26}],
             "background_png":"backgrounds/smelting.png"}
        ]);
        std::fs::write(root.join("categories.json"), categories.to_string())?;
        std::fs::create_dir_all(root.join("backgrounds"))?;
        for name in ["crafting", "smelting"] {
            image::RgbaImage::new(232, 108)
                .save(root.join(format!("backgrounds/{name}.png")))
                .unwrap();
        }
        assert!(reg.entries.iter().any(|e| e.id == "#plankWood"));
        assert!(
            crate::tags::TagPatchset::default()
                .reverse(&tags.catalogs["item"].tags, "minecraft:log:2")
                .contains("logWood")
        );
        let data = std::sync::Arc::new(crate::recipe_dump::load(game).unwrap());
        assert_eq!(data.categories.len(), 3);
        assert!(data.categories.iter().all(|c| !browser::readonly(c)));
        let assets = Source {
            game: game.into(),
            client: None,
            asset_sources: Default::default(),
        };
        for c in &data.categories[..2] {
            assert_eq!(
                c.background_png.as_deref(),
                Some("backgrounds/crafting.png")
            );
            assert_eq!(c.icon_item.as_deref(), Some("minecraft:crafting_table:0"));
            assert_eq!((c.width, c.height), (116, 54));
            let r = &c.recipes[0];
            assert!(!r.grid_fallback);
            // The recipe supplies x=90 even though the category template uses 94.
            assert_eq!(r.slots.iter().find(|s| s.output()).unwrap().x, 90);
        }
        let furnace = &data.categories[2];
        assert_eq!(
            furnace.background_png.as_deref(),
            Some("backgrounds/smelting.png")
        );
        let slots = &furnace.recipes[0].slots;
        assert_eq!(slots.len(), 2);
        assert_eq!((slots[0].y, slots[1].y, slots[1].width), (18, 18, 18));
        let piston = &data.categories[0].recipes[0];
        let planks = &data.tags["plankWood"][0];
        assert_eq!(planks, "minecraft:planks:*");
        let icons = root.join("icons/items/minecraft");
        std::fs::create_dir_all(&icons)?;
        image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255]))
            .save(icons.join("planks.png"))
            .unwrap();
        for id in [
            planks.as_str(),
            "minecraft:planks:32767",
            "minecraft:planks:3",
        ] {
            assert!(crate::recipe_dump::icon(game, id, false, &serde_json::Value::Null).is_some());
        }
        assert!(piston.slots[0].matches("minecraft:planks:3", &data.tags));
        for lang in [Language::English, Language::Russian] {
            let mut view = RecipeView::default();
            view.configure(profile, false, true);
            view.browser.data = Some(data.clone());
            view.browser.filter(None);
            view.browser.apply_status_filter(&[], Some(&reg));
            assert_eq!(
                view.browser.pages,
                vec![(0, vec![0, 1]), (1, vec![0]), (2, vec![0])]
            );
            let ctx = Context::default();
            let labels = data
                .categories
                .iter()
                .map(|c| browser::category_title(c, lang.text()))
                .collect::<Vec<_>>();
            assert_eq!(
                labels,
                if lang.text().russian {
                    ["Верстак (фигурные)", "Верстак (бесформенные)", "Печь"]
                } else {
                    ["Crafting (shaped)", "Crafting (shapeless)", "Furnace"]
                }
            );
            for (category, page, expected) in [
                (0, 0, "<ore:plankWood>"),
                (0, 1, "<minecraft:sandstone:2> * 4"),
                (1, 0, "addShapeless"),
                (
                    2,
                    0,
                    "furnace.addRecipe(<minecraft:iron_nugget>, <minecraft:iron_sword:*>, 0.1);",
                ),
            ] {
                view.browser.category = category;
                view.browser.page = page;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(820., 720.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            view.dump_card(ui, lang.text(), Some(&reg), &mut Vec::new())
                        });
                    },
                );
                let target = view.browser.target(None);
                assert_eq!(target.is_some(), category != 2);
                let key = target
                    .clone()
                    .unwrap_or_else(|| view.removal_filter(None).unwrap().summary());
                view.edit_target(&ctx, &assets, Some(&reg), key.clone());
                assert!(view.draft.replaces);
                let zs = Backend::CraftTweaker
                    .preview(&view.draft, profile, "demo:test")
                    .unwrap();
                assert!(zs.contains(expected), "{zs}");
                assert!(!zs.contains(":0>"));
                if let Some(id) = target {
                    assert!(zs.contains(&format!("recipes.removeByRecipeName(\"{id}\")")));
                } else {
                    view.draft.output = Some("minecraft:gold_ingot:0".into());
                    view.save_current_recipe(lang.text(), Some(&reg));
                    let saved = Backend::CraftTweaker
                        .entry_fragment(&view.my_recipes[0], profile)
                        .unwrap();
                    assert!(saved.contains(
                        "furnace.remove(<minecraft:iron_nugget>, <minecraft:iron_sword:*>);"
                    ));
                    assert!(saved.contains("furnace.addRecipe(<minecraft:gold_ingot>"));
                    assert_eq!(
                        browser::entry_status(&key, &view.my_recipes),
                        browser::RecipeStatus::Modified
                    );
                }
                view.browser.editing = false;
            }
            let filter = view.removal_filter(None).unwrap();
            assert!(filter.recipe_id.is_none());
            let summary = filter.summary();
            view.add_remove_filter(lang.text(), filter, view.draft.output.clone());
            let zs = Backend::CraftTweaker
                .entry_fragment(&view.my_recipes[0], profile)
                .unwrap();
            assert_eq!(
                zs,
                "furnace.remove(<minecraft:iron_nugget>, <minecraft:iron_sword:*>);"
            );
            assert_eq!(
                browser::entry_status(&summary, &view.my_recipes),
                browser::RecipeStatus::Removed
            );
            view.browser.create();
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    view.dump_card(ui, lang.text(), Some(&reg), &mut Vec::new())
                });
            });
            assert_eq!(view.draft.experience, 0.1);
            assert_eq!(
                view.draft.ingredients[0].as_deref(),
                Some("minecraft:iron_sword:*")
            );
            view.save_current_recipe(lang.text(), Some(&reg));
            Backend::CraftTweaker.sync_scripts(game, &view.my_recipes, &[], profile)?;
            let script = std::fs::read_to_string(game.join("scripts/modklin/recipes.zs"))?;
            assert_eq!(
                script.trim_end(),
                format!(
                    "// Generated by Modklin\n{zs}\nfurnace.addRecipe(<minecraft:iron_nugget>, <minecraft:iron_sword:*>, 0.1);"
                )
            );
        }
        Ok(())
    }

    #[test]
    fn v2_edit_save_reload_and_preview_in_both_languages() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join(".modklin/dump");
        std::fs::create_dir_all(&root)?;
        std::fs::write(
            root.join("meta.json"),
            json!({"schema_version":2,"mods":[{"id":"kubejs","version":"7"}]}).to_string(),
        )?;
        std::fs::write(
            root.join("categories.json"),
            json!([{"id":"minecraft:crafting","title":"Crafting","width":118,"height":54}])
                .to_string(),
        )?;
        let raw = json!({"type":"minecraft:crafting_shapeless","group":"test","ingredients":[{"item":"demo:a"}],"result":{"id":"demo:x","count":1,"components":{"demo:data":42}}});
        let record = json!({"id":"demo:exact/path","category_id":"minecraft:crafting","source":"recipe_manager","raw_json":raw,"slots":[
            {"x":0,"y":0,"width":18,"height":18,"role":"input","kind":"item","entries":["demo:a"]},
            {"x":90,"y":18,"width":18,"height":18,"role":"output","kind":"item","entries":["demo:x"]}]});
        let mut emi = record.clone();
        emi["source"] = json!("synthetic_emi");
        let mut map = record.clone();
        map["source"] = json!("datamap");
        std::fs::write(
            root.join("recipes.json"),
            json!([record, emi, map]).to_string(),
        )?;
        let data = std::sync::Arc::new(crate::recipe_dump::load(dir.path()).unwrap());
        let assets = Source {
            game: dir.path().to_owned(),
            asset_sources: Default::default(),
            client: None,
        };
        for lang in [Language::English, Language::Russian] {
            let t = lang.text();
            let mut view = RecipeView::default();
            view.configure(VersionProfile::default(), false, true);
            view.browser.data = Some(data.clone());
            view.browser.show_readonly = true;
            view.browser.filter(None);
            let ctx = Context::default();
            ctx.enable_accesskit();
            for page in [1, 2, 0] {
                view.browser.page = page;
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(820., 720.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default()
                            .show(ctx, |ui| view.dump_card(ui, t, None, &mut Vec::new()));
                    },
                );
                if page != 0 {
                    assert!(view.browser.target(None).is_none());
                    let label = if page == 1 {
                        t.recipe_synthetic
                    } else {
                        t.recipe_datamap
                    };
                    fn rendered(shape: &Shape, label: &str) -> bool {
                        match shape {
                            Shape::Text(text) => text.galley.text() == label,
                            Shape::Vec(shapes) => shapes.iter().any(|s| rendered(s, label)),
                            _ => false,
                        }
                    }
                    assert!(
                        output.shapes.iter().any(|s| rendered(&s.shape, label)),
                        "{label}"
                    );
                }
            }
            let id = view.browser.target(None).unwrap();
            view.edit_target(&ctx, &assets, None, id);
            assert_eq!(view.browser.craft_mode, Some(Kind::Shapeless));
            view.browser.slots[0].entries = vec!["demo:b".into()];
            view.browser.slots[9].count = 3;
            view.sync_browser_slots();
            assert!(!view.browser.patch_failed);
            let mut expected = raw.clone();
            expected["ingredients"][0]["item"] = json!("demo:b");
            expected["result"]["count"] = json!(3);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&view.draft.custom).unwrap(),
                expected
            );
            let Action::Sync(entries, affected) = view.save_current_recipe(t, None) else {
                panic!()
            };
            let (backend, profile) = view.export();
            assert_eq!(backend, Backend::KubeJsV7);
            backend.sync_scripts(dir.path(), &entries, &affected, profile)?;
            let saved = crate::recipes::load_custom_recipes(dir.path())?;
            assert!(saved[0].kubejs_fragment.is_empty());
            let script = backend.entry_fragment(&saved[0], profile).unwrap();
            assert!(script.contains(r#"event.remove({ id: "demo:exact/path" })"#));
            assert!(script.contains(&format!(
                "event.custom(JSON.parse({}))",
                json!(expected.to_string())
            )));
        }
        Ok(())
    }

    #[test]
    fn replacement_toggle_and_remove_survive_project_reload() -> std::io::Result<()> {
        use browser::{RecipeStatus, StatusFilter};
        use serde_json::json;
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let assets = Source {
            game: game.into(),
            asset_sources: Default::default(),
            client: None,
        };
        for (station, mechanical) in [
            ("minecraft:crafting", false),
            ("create:mechanical_crafting", true),
        ] {
            let t = if mechanical {
                Language::Russian
            } else {
                Language::English
            }
            .text();
            let root = game.join(".modklin/dump");
            std::fs::create_dir_all(&root)?;
            std::fs::write(root.join("meta.json"), r#"{"schema_version":2}"#)?;
            std::fs::write(
                root.join("categories.json"),
                json!([{"id":station,"title":"Test","width":118,"height":54}]).to_string(),
            )?;
            let record = |id: &str| {
                json!({"id":id,"category_id":station,"source":"recipe_manager","slots":[
                {"x":0,"y":0,"role":"input","width":18,"height":18,"kind":"item","entries":["demo:old"]},
                {"x":90,"y":18,"role":"output","width":18,"height":18,"kind":"item","entries":["demo:first"]}]})
            };
            std::fs::write(
                root.join("recipes.json"),
                json!([record("demo:edit"), record("demo:gone")]).to_string(),
            )?;
            let mut writer = RecipeView::default();
            writer.configure(
                VersionProfile::detect(Some("1.21.1"), Some("NeoForge")),
                true,
                false,
            );
            writer.remove_game_recipe(t, "demo:gone".into());
            let kind = if mechanical {
                station
            } else {
                "minecraft:crafting_shaped"
            };
            let raw = json!({"type":kind,"pattern":["A A"," A "],"key":{"A":{"item":"demo:new"}},"result":{"id":"demo:last","count":5}});
            writer.draft = Draft {
                kind: Kind::Custom,
                id: "demo:edit".into(),
                custom: raw.to_string(),
                replaces: true,
                ..Default::default()
            };
            let Action::Sync(entries, affected) = writer.save_current_recipe(t, None) else {
                panic!()
            };
            let (backend, profile) = writer.export();
            backend.sync_scripts(game, &entries, &affected, profile)?;
            let mut view = RecipeView::default();
            view.ensure_my_recipes(game);
            assert_eq!(view.my_recipes.len(), 2);
            assert_eq!(
                browser::entry_status("demo:gone", &view.my_recipes),
                RecipeStatus::Removed
            );
            assert_eq!(
                browser::entry_status("demo:edit", &view.my_recipes),
                RecipeStatus::Modified
            );
            view.browser.data = Some(std::sync::Arc::new(crate::recipe_dump::load(game).unwrap()));
            view.browser.status_filter = StatusFilter::Removed;
            view.browser.apply_status_filter(&view.my_recipes, None);
            assert_eq!(view.browser.pages, vec![(0, vec![1])]);
            let ctx = Context::default();
            let draw = |v: &mut RecipeView, events| {
                ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default()
                            .show(ctx, |ui| v.dump_card(ui, t, None, &mut Vec::new()));
                    },
                )
            };
            let click = |v: &mut RecipeView, label: &str| {
                let out = draw(v, vec![]);
                let pos = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(text) if text.galley.text() == label => {
                            Some(text.pos + text.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap();
                for pressed in [true, false] {
                    draw(
                        v,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                }
            };
            for filter in [StatusFilter::All, StatusFilter::Modified] {
                view.browser.status_filter = filter;
                view.browser.apply_status_filter(&view.my_recipes, None);
                draw(&mut view, vec![]);
                assert_eq!(
                    view.browser.grid.map(|g| (g.width, g.height)),
                    mechanical.then_some((3, 2))
                );
                assert_eq!(view.browser.slots[0].entries, ["demo:new"]);
                assert!(view.browser.slots[1].entries.is_empty());
                assert_eq!(view.browser.slots.last().unwrap().count, 5);
                click(&mut view, t.recipe_view_original);
                assert!(view.browser.grid.is_none());
                assert_eq!(view.browser.slots[0].entries, ["demo:old"]);
                click(&mut view, t.recipe_view_custom);
                assert_eq!(view.browser.slots.last().unwrap().entries, ["demo:last"]);
                click(&mut view, t.recipe_view_original);
            }
            for (item, uses) in [("demo:last", false), ("demo:new", true)] {
                view.browser.navigate(Some(item), uses);
                view.browser.apply_status_filter(&view.my_recipes, None);
                assert_eq!(view.browser.pages, vec![(0, vec![0])]);
                draw(&mut view, vec![]);
                assert!(!view.browser.show_original);
            }
            view.edit_target(&ctx, &assets, None, "demo:edit".into());
            assert_eq!(view.browser.slots[0].entries, ["demo:new"]);
            view.browser.slots.last_mut().unwrap().count = 6;
            view.sync_browser_slots();
            assert!(!view.browser.patch_failed);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&view.draft.custom).unwrap()["result"]["count"],
                6
            );
        }
        Ok(())
    }

    #[test]
    fn patch_actions_rewrite_the_owning_script() -> std::io::Result<()> {
        use browser::RecipeStatus;
        let t = Language::English.text();
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let profile = VersionProfile::detect(Some("1.21.1"), Some("NeoForge"));
        let sync = |action: Action| -> std::io::Result<String> {
            let Action::Sync(entries, files) = action else {
                panic!()
            };
            assert!(files.iter().any(|name| name == "custom.js"));
            Backend::KubeJsV7.sync_scripts(game, &entries, &files, profile)?;
            assert_eq!(recipes::load_custom_recipes(game)?, entries);
            std::fs::read_to_string(game.join("kubejs/server_scripts/custom.js"))
        };
        for (replaces, remove) in [(true, false), (true, true), (false, false)] {
            let mut view = RecipeView::default();
            view.filename = "custom.js".into();
            view.draft=Draft{
                id:"demo:test".into(),kind:Kind::Custom,replaces,
                custom:r#"{"type":"minecraft:smelting","ingredient":"demo:a","result":{"id":"demo:b"}}"#.into(),
                ..Draft::default()
            };
            let before = sync(view.save_current_recipe(t, None))?;
            assert!(before.contains("event.custom("));
            assert_eq!(before.contains("event.remove("), replaces);
            let mut reopened = RecipeView::default();
            reopened.ensure_my_recipes(game);
            let status = browser::entry_status("demo:test", &reopened.my_recipes);
            let action = if remove {
                reopened.remove_game_recipe(t, "demo:test".into())
            } else {
                reopened.discard_patch("demo:test", status)
            };
            let after = sync(action)?;
            assert!(!after.contains("event.custom("));
            assert_eq!(after.matches("event.remove(").count(), usize::from(remove));
            if remove {
                assert!(after.contains(r#"event.remove({ id: "demo:test" })"#));
                assert_eq!(reopened.my_recipes.len(), 1);
                assert_eq!(reopened.my_recipes[0].kind, CustomRecipeKind::Remove);
            } else {
                assert!(reopened.my_recipes.is_empty());
                assert_eq!(
                    browser::entry_status("demo:test", &reopened.my_recipes),
                    RecipeStatus::Normal
                );
            }
        }
        Ok(())
    }

    #[test]
    fn status_switch_finds_another_station_and_keeps_missing_ids() {
        use crate::recipe_dump::{Category, Dump};
        use browser::StatusFilter;
        use serde_json::json;
        let mut view = RecipeView::default();
        let categories = ["demo:first", "demo:second"]
            .into_iter()
            .map(|id| {
                let mut c: Category =
                    serde_json::from_value(json!({"id":id,"title":id,"width":90,"height":54}))
                        .unwrap();
                c.recipes.push(
                    serde_json::from_value(
                        json!({"id":id,"category_id":id,"source":"recipe_manager","slots":[]}),
                    )
                    .unwrap(),
                );
                c
            })
            .collect();
        view.browser.data = Some(std::sync::Arc::new(Dump {
            enchantments: Default::default(),
            schema_version: 2,
            categories,
            mods: vec![],
            notes: vec![],
            tags: Default::default(),
            resources: Default::default(),
            fluids: Default::default(),
            game: Default::default(),
            viewer: String::new(),
        }));
        view.browser.filter(None);
        let t = Language::English.text();
        view.remove_game_recipe(t, "demo:second".into());
        view.remove_game_recipe(t, "demo:missing".into());
        let b = &mut view.browser;
        assert_eq!(b.category_id(), Some("demo:first"));
        b.query = "demo:unrelated".into();
        b.uses = Some(true);
        b.station_query = "first".into();
        b.hide_removed = true;
        b.select_status(StatusFilter::Removed);
        b.apply_status_filter(&view.my_recipes, None);
        assert_eq!(b.category_id(), Some("demo:second"));
        assert_eq!(b.unlisted, ["demo:missing"]);
        assert!(b.station_query.is_empty());
        b.select_status(StatusFilter::Active);
        b.apply_status_filter(&view.my_recipes, None);
        assert_eq!(b.category_id(), Some("demo:first"));
        assert!(b.unlisted.is_empty());
    }

    #[test]
    fn three_column_remove_dedup_preview_and_restore_cycle() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let dump_dir = game.join(".modklin/dump");
        std::fs::create_dir_all(dump_dir.join("recipes"))?;
        std::fs::write(dump_dir.join("meta.json"), r#"{"viewer":"emi"}"#)?;
        std::fs::write(
            dump_dir.join("categories.json"),
            r#"[{"id":"minecraft:crafting","title":"Crafting","width":116,"height":54}]"#,
        )?;
        let r1 = json!({
            "id": "minecraft:chest",
            "category_id": "minecraft:crafting",
            "slots": [
                {"x":1,"y":1,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:oak_planks"]},
                {"x":95,"y":19,"width":26,"height":26,"role":"output","kind":"item","entries":["minecraft:chest"],"count":4}
            ]
        });
        let r2 = json!({
            "id": "minecraft:stick",
            "category_id": "minecraft:crafting",
            "slots": [
                {"x":1,"y":1,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:oak_planks"]},
                {"x":95,"y":19,"width":26,"height":26,"role":"output","kind":"item","entries":["minecraft:stick"],"count":4}
            ]
        });
        std::fs::write(
            dump_dir.join("recipes/all.json"),
            json!([r1, r2]).to_string(),
        )?;
        let data = crate::recipe_dump::load(game).unwrap();

        let mut view = RecipeView::default();
        view.browser.data = Some(std::sync::Arc::new(data));
        view.browser.filter(None);

        let ctx = Context::default();
        ctx.enable_accesskit();
        crate::design::apply_theme(&ctx, false);
        let t = Language::Russian.text();
        let assets = Source {
            game: game.to_path_buf(),
            asset_sources: Default::default(),
            client: None,
        };

        let text_pos = |output: &FullOutput, needle: &str| -> Option<Pos2> {
            fn find(shape: &Shape, needle: &str) -> Option<Pos2> {
                match shape {
                    Shape::Text(text) if text.galley.text() == needle => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, needle)),
                    _ => None,
                }
            }
            output.shapes.iter().find_map(|c| find(&c.shape, needle))
        };
        let has_text_containing = |output: &FullOutput, needle: &str| -> bool {
            fn find(shape: &Shape, needle: &str) -> bool {
                match shape {
                    Shape::Text(text) => text.galley.text().contains(needle),
                    Shape::Vec(shapes) => shapes.iter().any(|s| find(s, needle)),
                    _ => false,
                }
            }
            output.shapes.iter().any(|c| find(&c.shape, needle))
        };
        let render = |view: &mut RecipeView, events: Vec<Event>| -> FullOutput {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.show_header(ui, t, None, &assets);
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
                            Some("1.21.1"),
                        );
                    });
                },
            )
        };
        let click_at = |view: &mut RecipeView, pos: Pos2| {
            for pressed in [true, false] {
                render(
                    view,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };

        // 1. Active state before removal
        let out = render(&mut view, vec![]);
        let remove_btn_pos = text_pos(&out, t.recipe_remove_from_game).unwrap();
        assert!(text_pos(&out, t.recipe_restore).is_none());
        assert!(text_pos(&out, t.recipe_status_removed).is_none());
        assert!(has_text_containing(&out, t.recipe_not_modified));
        assert!(text_pos(&out, "4").is_some());

        // 2. Click Remove from game -> status becomes Removed, no duplicates on repeat
        click_at(&mut view, remove_btn_pos);
        assert_eq!(view.my_recipes.len(), 1);
        assert_eq!(
            browser::entry_status("minecraft:chest", &view.my_recipes),
            browser::RecipeStatus::Removed
        );
        let _ = view.remove_game_recipe(t, "minecraft:chest".into());
        assert_eq!(view.my_recipes.len(), 1);

        // 3. Re-render shows REMOVED badge, Restore button, and event.remove preview
        let out_removed = render(&mut view, vec![]);
        assert!(text_pos(&out_removed, t.recipe_status_removed).is_some());
        assert!(text_pos(&out_removed, t.recipe_restore).is_some());
        assert!(text_pos(&out_removed, t.recipe_remove_from_game).is_none());
        assert!(has_text_containing(
            &out_removed,
            r#"event.remove({ id: "minecraft:chest" })"#
        ));

        // 4. Filter tab "Removed (1)" shows only the removed recipe
        let rem_tab_label = format!("{} (1)", t.recipe_tab_removed);
        let rem_tab_pos = text_pos(&out_removed, &rem_tab_label).unwrap();
        click_at(&mut view, rem_tab_pos);
        assert_eq!(view.browser.status_filter, browser::StatusFilter::Removed);
        assert_eq!(view.browser.pages, vec![(0, vec![0])]);

        // 5. Click Restore -> entry removed, status returns to Normal/Active
        let out_rem_tab = render(&mut view, vec![]);
        let restore_btn_pos = text_pos(&out_rem_tab, t.recipe_restore).unwrap();
        click_at(&mut view, restore_btn_pos);
        assert!(view.my_recipes.is_empty());
        assert_eq!(
            browser::entry_status("minecraft:chest", &view.my_recipes),
            browser::RecipeStatus::Normal
        );

        let empty = render(&mut view, vec![]);
        assert!(text_pos(&empty, t.recipe_no_matches).is_some());
        for label in [
            t.recipe_edit_exact,
            t.recipe_remove_from_game,
            t.recipe_preview_title,
        ] {
            assert!(!has_text_containing(&empty, label));
        }
        let all_tab_pos = text_pos(&out_rem_tab, t.recipe_tab_all).unwrap();
        click_at(&mut view, all_tab_pos);
        let out_restored = render(&mut view, vec![]);
        assert!(text_pos(&out_restored, t.recipe_remove_from_game).is_some());
        assert!(text_pos(&out_restored, t.recipe_status_removed).is_none());
        assert!(has_text_containing(&out_restored, t.recipe_not_modified));
        view.remove_game_recipe(t, "demo:missing".into());
        let out = render(&mut view, vec![]);
        click_at(&mut view, text_pos(&out, &rem_tab_label).unwrap());
        let missing = render(&mut view, vec![]);
        assert!(text_pos(&missing, "demo:missing").is_some());
        assert!(text_pos(&missing, t.recipe_no_matches).is_none());
        click_at(&mut view, text_pos(&missing, t.recipe_restore).unwrap());
        assert!(view.my_recipes.is_empty());

        view.draft.id = "demo:added".into();
        view.draft.replaces = false;
        view.save_current_recipe(t, None);
        let out = render(&mut view, vec![]);
        click_at(
            &mut view,
            text_pos(&out, &format!("{} (1)", t.recipe_tab_new)).unwrap(),
        );
        let added = render(&mut view, vec![]);
        assert!(text_pos(&added, t.recipe_remove_from_game).is_none());
        click_at(&mut view, text_pos(&added, t.recipe_delete_custom).unwrap());
        assert!(view.my_recipes.is_empty());

        view.draft.id = "minecraft:chest".into();
        view.draft.replaces = true;
        view.save_current_recipe(t, None);
        let out = render(&mut view, vec![]);
        let modified_tab = format!("{} (1)", t.recipe_tab_modified);
        click_at(&mut view, text_pos(&out, &modified_tab).unwrap());
        let modified = render(&mut view, vec![]);
        assert!(text_pos(&modified, t.recipe_remove_from_game).is_some());
        click_at(
            &mut view,
            text_pos(&modified, t.recipe_reset_patch).unwrap(),
        );
        assert!(view.my_recipes.is_empty());
        let out = render(&mut view, vec![]);
        click_at(&mut view, text_pos(&out, t.recipe_tab_all).unwrap());
        render(&mut view, vec![]);
        assert_eq!(view.browser.slots[0].entries, ["minecraft:oak_planks"]);
        Ok(())
    }

    #[test]
    fn three_column_create_and_edit_workspace_layout() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let dump_dir = game.join(".modklin/dump");
        std::fs::create_dir_all(dump_dir.join("recipes"))?;
        std::fs::write(dump_dir.join("meta.json"), r#"{"viewer":"emi"}"#)?;
        std::fs::write(
            dump_dir.join("categories.json"),
            r#"[{"id":"minecraft:crafting","title":"Crafting","width":116,"height":54},{"id":"minecraft:smelting","title":"Smelting","width":82,"height":38}]"#,
        )?;
        let r1 = json!({
            "id": "minecraft:chest",
            "category_id": "minecraft:crafting",
            "slots": [
                {"x":1,"y":1,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:oak_planks"]},
                {"x":95,"y":19,"width":26,"height":26,"role":"output","kind":"item","entries":["minecraft:chest"],"count":1}
            ]
        });
        let r2 = json!({
            "id": "minecraft:stone",
            "category_id": "minecraft:smelting",
            "slots": [
                {"x":1,"y":1,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:cobblestone"]},
                {"x":61,"y":19,"width":26,"height":26,"role":"output","kind":"item","entries":["minecraft:stone"],"count":1}
            ]
        });
        std::fs::write(
            dump_dir.join("recipes/all.json"),
            json!([r1, r2]).to_string(),
        )?;
        let data = crate::recipe_dump::load(game).unwrap();

        let mut view = RecipeView::default();
        view.browser.data = Some(std::sync::Arc::new(data));
        view.browser.filter(None);

        let ctx = Context::default();
        ctx.enable_accesskit();
        crate::design::apply_theme(&ctx, false);
        let t = Language::Russian.text();
        let assets = Source {
            game: game.to_path_buf(),
            asset_sources: Default::default(),
            client: None,
        };

        let text_pos = |output: &FullOutput, needle: &str| -> Option<Pos2> {
            fn find(shape: &Shape, needle: &str) -> Option<Pos2> {
                match shape {
                    Shape::Text(text) if text.galley.text() == needle => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, needle)),
                    _ => None,
                }
            }
            output.shapes.iter().find_map(|c| find(&c.shape, needle))
        };
        let has_text_containing = |output: &FullOutput, needle: &str| -> bool {
            fn find(shape: &Shape, needle: &str) -> bool {
                match shape {
                    Shape::Text(text) => text.galley.text().contains(needle),
                    Shape::Vec(shapes) => shapes.iter().any(|s| find(s, needle)),
                    _ => false,
                }
            }
            output.shapes.iter().any(|c| find(&c.shape, needle))
        };
        let render = |view: &mut RecipeView, events: Vec<Event>| -> FullOutput {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.show_header(ui, t, None, &assets);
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
                            Some("1.21.1"),
                        );
                    });
                },
            )
        };
        let click_at = |view: &mut RecipeView, pos: Pos2| {
            for pressed in [true, false] {
                render(
                    view,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };

        // 1. Enter Create mode via UI
        let out_browse = render(&mut view, vec![]);
        click_at(
            &mut view,
            text_pos(&out_browse, t.recipe_create_new).unwrap(),
        );
        assert!(view.browser.creating());

        let out_create = render(&mut view, vec![]);
        assert!(has_text_containing(&out_create, t.recipe_mode_new_crumb));
        assert!(text_pos(&out_create, t.recipe_back).is_some());
        assert!(text_pos(&out_create, t.recipe_classic).is_some());
        assert!(text_pos(&out_create, t.recipe_badge_new_recipe).is_some());
        assert!(text_pos(&out_create, t.recipe_clear).is_some());
        assert!(text_pos(&out_create, "1 / 1").is_none());
        assert!(text_pos(&out_create, t.recipe_id_short).is_some());
        assert!(text_pos(&out_create, t.recipe_json).is_some());
        assert!(text_pos(&out_create, t.recipe_code).is_some());
        assert!(text_pos(&out_create, t.recipe_export_json).is_some());
        assert!(text_pos(&out_create, t.recipe_copy).is_some());
        assert!(text_pos(&out_create, t.recipe_save).is_some());
        assert!(crate::item_picker::item_position(&out_create, "minecraft:smelting").is_some());

        // Switch station in left sidebar to Smelting -> updates card & keeps 3-column layout
        let smelting_pos =
            crate::item_picker::item_position(&out_create, "minecraft:smelting").unwrap();
        click_at(&mut view, smelting_pos);
        let out_smelt = render(&mut view, vec![]);
        assert_eq!(view.browser.category_id(), Some("minecraft:smelting"));
        assert!(text_pos(&out_smelt, "Smelting").is_some());

        // 2. Back to Browse, then enter Edit mode
        click_at(&mut view, text_pos(&out_smelt, t.recipe_back).unwrap());
        assert!(!view.browser.editing);
        let out_back = render(&mut view, vec![]);
        click_at(&mut view, text_pos(&out_back, t.recipe_edit_exact).unwrap());
        assert!(view.browser.editing && !view.browser.creating());

        let out_edit = render(&mut view, vec![]);
        assert!(has_text_containing(&out_edit, t.recipe_mode_editing_crumb));
        assert!(text_pos(&out_edit, t.recipe_badge_editing).is_some());
        assert!(text_pos(&out_edit, t.recipe_replace_with_id).is_some());
        assert!(text_pos(&out_edit, t.recipe_json).is_some());
        assert!(text_pos(&out_edit, t.recipe_code).is_some());
        assert!(text_pos(&out_edit, t.recipe_save).is_some());
        assert!(text_pos(&out_edit, "1 / 2").is_none());
        Ok(())
    }

    #[test]
    fn three_column_brush_drag_paint_and_shapeless_toggle() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let dump_dir = game.join(".modklin/dump");
        std::fs::create_dir_all(dump_dir.join("recipes"))?;
        std::fs::write(dump_dir.join("meta.json"), r#"{"viewer":"emi"}"#)?;
        std::fs::write(
            dump_dir.join("categories.json"),
            r#"[{"id":"minecraft:crafting","title":"Crafting","width":116,"height":54}]"#,
        )?;
        // Incomplete 5-slot cross recipe (missing 4 corners)
        let cross = json!({
            "id": "demo:cross",
            "category_id": "minecraft:crafting",
            "slots": [
                {"x":18,"y":0,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:string"]},
                {"x":0,"y":18,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:leather"]},
                {"x":18,"y":18,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:chest"]},
                {"x":36,"y":18,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:leather"]},
                {"x":18,"y":36,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:leather"]},
                {"x":94,"y":18,"width":26,"height":26,"role":"output","kind":"item","entries":["demo:backpack"],"count":1}
            ]
        });
        std::fs::write(
            dump_dir.join("recipes/all.json"),
            json!([cross]).to_string(),
        )?;
        let data = crate::recipe_dump::load(game).unwrap();

        let mut view = RecipeView::default();
        view.browser.data = Some(std::sync::Arc::new(data));
        view.browser.filter(None);

        let ctx = Context::default();
        ctx.enable_accesskit();
        crate::design::apply_theme(&ctx, false);
        let t = Language::Russian.text();
        let assets = Source {
            game: game.to_path_buf(),
            asset_sources: Default::default(),
            client: None,
        };
        let render = |view: &mut RecipeView, events: Vec<Event>| -> FullOutput {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.show_header(ui, t, None, &assets);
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
                            Some("1.21.1"),
                        );
                    });
                },
            )
        };
        let text_pos = |output: &FullOutput, needle: &str| -> Option<Pos2> {
            fn find(shape: &Shape, needle: &str) -> Option<Pos2> {
                match shape {
                    Shape::Text(text) if text.galley.text() == needle => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, needle)),
                    _ => None,
                }
            }
            output.shapes.iter().find_map(|c| find(&c.shape, needle))
        };
        let input_slot_bounds = |output: &FullOutput| -> Vec<Pos2> {
            let update = output.platform_output.accesskit_update.as_ref().unwrap();
            let mut pts: Vec<Pos2> = update
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    if node.label() == Some("input") {
                        let b = node.bounds()?;
                        Some(pos2(
                            ((b.x0 + b.x1) * 0.5) as f32,
                            ((b.y0 + b.y1) * 0.5) as f32,
                        ))
                    } else {
                        None
                    }
                })
                .collect();
            pts.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
            pts
        };

        // 1. In Browse mode, incomplete 5-slot recipe is normalized to 9 input slots (4 empty corners)
        let out_browse = render(&mut view, vec![]);
        assert_eq!(input_slot_bounds(&out_browse).len(), 4);

        // 2. Enter Edit mode -> set brush -> LMB drag across two empty corner slots -> both painted!
        let edit_pos = text_pos(&out_browse, t.recipe_edit_exact).unwrap();
        for pressed in [true, false] {
            render(
                &mut view,
                vec![
                    Event::PointerMoved(edit_pos),
                    Event::PointerButton {
                        pos: edit_pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        view.held = Some("minecraft:gold_ingot".into());
        let out_edit = render(&mut view, vec![]);
        let corners = input_slot_bounds(&out_edit);
        assert_eq!(corners.len(), 4);
        let p0 = corners[0];
        let p1 = corners[1];
        render(
            &mut view,
            vec![
                Event::PointerMoved(p0),
                Event::PointerButton {
                    pos: p0,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        render(&mut view, vec![Event::PointerMoved(p1)]);
        render(
            &mut view,
            vec![Event::PointerButton {
                pos: p1,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(
            view.browser.slots[0].entries,
            vec!["minecraft:gold_ingot".to_string()]
        );
        assert_eq!(
            view.browser.slots[2].entries,
            vec!["minecraft:gold_ingot".to_string()]
        );

        // 3. MMB eyedropper picks minecraft:string from top-center slot, Esc clears brush
        let string_pos = crate::item_picker::item_position(&out_edit, "minecraft:string").unwrap();
        for pressed in [true, false] {
            render(
                &mut view,
                vec![
                    Event::PointerMoved(string_pos),
                    Event::PointerButton {
                        pos: string_pos,
                        button: PointerButton::Middle,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(view.held.as_deref(), Some("minecraft:string"));
        render(
            &mut view,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(view.held.is_none());

        // 4. Switch Shaped -> Shapeless toggle -> generates event.shapeless(...) and crafting_shapeless JSON
        let out_before_toggle = render(&mut view, vec![]);
        let shapeless_pos = text_pos(&out_before_toggle, t.recipe_craft_shapeless).unwrap();
        for pressed in [true, false] {
            render(
                &mut view,
                vec![
                    Event::PointerMoved(shapeless_pos),
                    Event::PointerButton {
                        pos: shapeless_pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(view.draft.kind, Kind::Shapeless);
        let frag = view.draft.fragment().unwrap();
        assert!(frag.contains("event.shapeless("), "{frag}");
        let raw_json = view.draft.recipe_json(Some("1.21.1")).unwrap();
        assert!(
            raw_json.contains("minecraft:crafting_shapeless"),
            "{raw_json}"
        );

        // 5. Importing an existing crafting_shapeless recipe keeps Shapeless mode
        view.apply_imported_recipe(
            "minecraft:oak_planks".into(),
            json!({
                "type": "minecraft:crafting_shapeless",
                "ingredients": [{"item": "minecraft:oak_log"}],
                "result": {"id": "minecraft:oak_planks", "count": 4}
            })
            .to_string(),
            true,
        );
        assert_eq!(view.draft.kind, Kind::Shapeless);
        assert!(view.draft.fragment().unwrap().contains("event.shapeless("));
        Ok(())
    }
}

fn supports_probability(id: &str, explicit: bool) -> bool {
    !id.starts_with("minecraft:")
        && (explicit
            || matches!(
                id,
                "create:crushing"
                    | "create:milling"
                    | "create:splashing"
                    | "create:haunting"
                    | "create:mixing"
                    | "create:compacting"
                    | "create:pressing"
                    | "create:cutting"
                    | "create:deploying"
                    | "create:filling"
                    | "create:emptying"
                    | "thermal:centrifuge"
                    | "thermal:pulverizer"
                    | "thermal:smelter"
                    | "thermal:sawmill"
                    | "thermal:press"
                    | "thermal:furnace"
                    | "thermal:induction_smelter"
            ))
}
#[test]
fn deterministic_probability_controls() {
    for id in [
        "minecraft:smithing_transform",
        "minecraft:smithing_trim",
        "minecraft:smelting",
        "example:fixed",
    ] {
        assert!(!supports_probability(id, false));
    }
    assert!(!supports_probability("minecraft:smithing_transform", true));
    assert!(supports_probability("example:machine", true));
}

fn category_namespace(id: &str) -> &str {
    id.split_once(':').map(|(ns, _)| ns).unwrap_or("minecraft")
}

fn matches_station_query(c: &crate::recipe_dump::Category, title: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let ns = category_namespace(&c.id).to_lowercase();
    let title_lc = title.to_lowercase();
    let id_lc = c.id.to_lowercase();
    q.split_whitespace().all(|token| {
        if let Some(mod_filter) = token.strip_prefix('@') {
            mod_filter.is_empty() || ns.contains(mod_filter)
        } else {
            title_lc.contains(token) || id_lc.contains(token)
        }
    })
}

#[test]
fn matches_station_queries_with_at_mod_filter() {
    let c = |id: &str| crate::recipe_dump::Category {
        id: id.into(),
        title: String::new(),
        width: 100,
        height: 50,
        workstations: vec![],
        icon_item: None,
        background_png: None,
        frame_slots: vec![],
        recipes: vec![],
    };
    assert_eq!(category_namespace("create:crushing"), "create");
    assert_eq!(category_namespace("crafting"), "minecraft");

    let crushing = c("create:crushing");
    assert!(matches_station_query(&crushing, "Дробление", ""));
    assert!(matches_station_query(&crushing, "Дробление", "@create"));
    assert!(matches_station_query(&crushing, "Дробление", "@cre дроб"));
    assert!(matches_station_query(&crushing, "Дробление", "@"));
    assert!(!matches_station_query(&crushing, "Дробление", "@mekanism"));
    assert!(!matches_station_query(
        &crushing,
        "Дробление",
        "@create пила"
    ));
}
