use crate::{
    design,
    locale::Text,
    loot_tables::{self, SaveMode},
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::item_pick_row,
    registry::{self, Entry, Kind as ResourceKind, Registry},
    worldgen::{
        self, CustomOre, CustomSpawn, Dimension, Distribution, FrequencyMode, ScannedOre,
        WorldgenConfig, WorldgenScan,
    },
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Icons = Vec<(String, Option<Icon>)>;

pub enum Action {
    Close,
    EnsureRegistry,
    Saved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Ores,
    Mobs,
}

#[derive(Default)]
pub struct WorldgenView {
    tab: Tab,
    loaded_root: Option<PathBuf>,
    scanning: Option<Receiver<WorldgenScan>>,
    loading_cfg: Option<Receiver<io::Result<WorldgenConfig>>>,
    saving: Option<Receiver<io::Result<Option<String>>>>,
    scan: WorldgenScan,
    config: WorldgenConfig,
    dimension: Dimension,
    ore_query: String,
    mob_query: String,
    block_query: String,
    entity_query: String,
    active_ore_idx: Option<usize>,
    selected_mob: Option<String>,
    num_drafts: HashMap<Id, String>,
    dirty: bool,
    saved_notice: bool,
    error: Option<String>,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl WorldgenView {
    pub fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.scanning = None;
        self.loading_cfg = None;
    }

    fn poll(&mut self, ctx: &Context) -> Option<Action> {
        let mut action = None;
        if let Some(receiver) = &self.scanning {
            match receiver.try_recv() {
                Ok(scan) => {
                    self.scanning = None;
                    self.scan = scan;
                }
                Err(TryRecvError::Disconnected) => self.scanning = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.loading_cfg {
            match receiver.try_recv() {
                Ok(Ok(cfg)) => {
                    self.loading_cfg = None;
                    self.config = cfg;
                    self.num_drafts.clear();
                    self.dirty = false;
                    self.saved_notice = false;
                    self.error = None;
                }
                Ok(Err(error)) => {
                    self.loading_cfg = None;
                    self.error = Some(error.to_string());
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading_cfg = None;
                    self.error = Some(String::new());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.saving {
            match receiver.try_recv() {
                Ok(Ok(_rel)) => {
                    self.saving = None;
                    self.dirty = false;
                    self.saved_notice = true;
                    self.error = None;
                    action = Some(Action::Saved);
                }
                Ok(Err(error)) => {
                    self.saving = None;
                    self.error = Some(error.to_string());
                }
                Err(TryRecvError::Disconnected) => {
                    self.saving = None;
                    self.error = Some(String::new());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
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
                                format!("modklin wg {id}"),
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
        action
    }

    fn ensure_loaded(&mut self, ctx: &Context, root: &PathBuf, project: &Project, assets: &Source) {
        if self.loaded_root.as_ref() == Some(root) {
            return;
        }
        self.loaded_root = Some(root.clone());
        self.error = None;

        let path = root.clone();
        let mode = loot_tables::save_mode(project);
        let ctx_cfg = ctx.clone();
        let (s_cfg, r_cfg) = mpsc::channel();
        self.loading_cfg = Some(r_cfg);
        std::thread::spawn(move || {
            let _ = s_cfg.send(worldgen::load_config(&path, mode));
            ctx_cfg.request_repaint();
        });

        let scan_assets = assets.clone();
        let jar_paths: Vec<String> = project
            .files
            .iter()
            .filter(|f| f.enabled == Some(true))
            .map(|f| f.path.clone())
            .collect();
        let ctx_scan = ctx.clone();
        let (s_scan, r_scan) = mpsc::channel();
        self.scanning = Some(r_scan);
        std::thread::spawn(move || {
            let _ = s_scan.send(worldgen::scan_sources(&scan_assets, &jar_paths));
            ctx_scan.request_repaint();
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
            .take(40)
            .map(|entry| (entry.id.clone(), entry.source.to_string()))
            .collect();
        if requests.is_empty() {
            return;
        }
        let assets = assets.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.icons = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(assets.icons(requests));
            ctx.request_repaint();
        });
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
    ) -> Option<Action> {
        let mut action = self.poll(ctx);
        if registry.is_none() && !busy_registry {
            action = action.or(Some(Action::EnsureRegistry));
        }
        let root = project
            .prism_game
            .as_ref()
            .or_else(|| project.snapshot.as_ref().map(|_| &project.source))
            .cloned();
        let assets = Source {
            game: root.clone().unwrap_or_else(|| project.source.clone()),
            asset_sources: registry
                .map(|index| index.asset_sources.clone())
                .unwrap_or_default(),
            client: registry::client_jar(
                project
                    .prism_game
                    .as_ref()
                    .map(|_| project.source.as_path()),
                project.minecraft.as_deref(),
            ),
        };
        if let Some(root_path) = &root {
            self.ensure_loaded(ctx, root_path, project, &assets);
        }
        let writable = project.prism_game.is_some() && cfg!(windows);
        let mode = loot_tables::save_mode(project);

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("worldgen_dialog");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - 32.);
                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.wg_title).size(16.));
                    if self.scanning.is_some()
                        || self.loading_cfg.is_some()
                        || self.saving.is_some()
                    {
                        ui.spinner();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t.config_close).clicked() {
                            action = Some(Action::Close);
                        }
                    });
                });
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, Tab::Ores, t.wg_tab_ores);
                    ui.selectable_value(&mut self.tab, Tab::Mobs, t.wg_tab_mobs);
                });
                ui.separator();

                let body_height = (height - 134.).max(140.);
                let mut visible_items = Vec::new();
                ui.scope(|ui| {
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    let wide = ui.available_width() >= 820.;
                    if wide {
                        let avail = ui.available_width();
                        let left_w = (avail * 0.25).clamp(245., 430.);
                        let right_w = (avail * 0.25).clamp(250., 440.);
                        let center_w = (avail - left_w - right_w - 24.).max(300.);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(left_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(left_w);
                                    match self.tab {
                                        Tab::Ores => self.show_ores_list(
                                            ui,
                                            t,
                                            registry,
                                            &mut visible_items,
                                            body_height,
                                        ),
                                        Tab::Mobs => {
                                            self.show_mobs_list(ui, t, registry, body_height)
                                        }
                                    }
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(center_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(center_w);
                                    match self.tab {
                                        Tab::Ores => self.show_ores_editor(
                                            ui,
                                            t,
                                            registry,
                                            &mut visible_items,
                                            body_height,
                                        ),
                                        Tab::Mobs => {
                                            self.show_mobs_editor(ui, t, registry, body_height)
                                        }
                                    }
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(right_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(right_w);
                                    match self.tab {
                                        Tab::Ores => self.show_block_picker(
                                            ui,
                                            t,
                                            project,
                                            registry,
                                            busy_registry,
                                            &mut visible_items,
                                            body_height,
                                        ),
                                        Tab::Mobs => {
                                            self.show_entity_picker(ui, t, registry, body_height)
                                        }
                                    }
                                },
                            );
                        });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("worldgen_narrow")
                            .max_height(body_height)
                            .show(ui, |ui| match self.tab {
                                Tab::Ores => {
                                    self.show_ores_list(ui, t, registry, &mut visible_items, 180.);
                                    ui.separator();
                                    self.show_ores_editor(
                                        ui,
                                        t,
                                        registry,
                                        &mut visible_items,
                                        240.,
                                    );
                                    ui.separator();
                                    self.show_block_picker(
                                        ui,
                                        t,
                                        project,
                                        registry,
                                        busy_registry,
                                        &mut visible_items,
                                        200.,
                                    );
                                }
                                Tab::Mobs => {
                                    self.show_mobs_list(ui, t, registry, 180.);
                                    ui.separator();
                                    self.show_mobs_editor(ui, t, registry, 240.);
                                    ui.separator();
                                    self.show_entity_picker(ui, t, registry, 200.);
                                }
                            });
                    }
                });

                if let Some(registry) = registry {
                    let wants = visible_items
                        .iter()
                        .filter_map(|id| find_resource(registry, id))
                        .collect();
                    self.load_icons(ctx, &assets, wants);
                }

                ui.separator();
                if let Some(error) = &self.error {
                    let msg = if error.is_empty() {
                        t.lt_load_error.to_owned()
                    } else {
                        error.clone()
                    };
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                } else if self.saved_notice {
                    ui.weak(t.wg_saved);
                }
                if mode == SaveMode::Datapack {
                    ui.colored_label(ui.visuals().warn_fg_color, t.lt_no_datapack_mod);
                }
                ui.add(
                    Label::new(
                        RichText::new(t.wg_method_note)
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                ui.add_space(4.);
                let save_enabled =
                    writable && root.is_some() && self.dirty && self.saving.is_none();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save_btn = if save_enabled {
                        Button::new(RichText::new(t.lt_save).color(Color32::from_gray(20)))
                            .fill(design::ACCENT)
                    } else {
                        Button::new(t.lt_save)
                    };
                    if ui.add_enabled(save_enabled, save_btn).clicked()
                        && let Some(root_path) = root.clone()
                    {
                        let cfg = self.config.clone();
                        let ctx = ctx.clone();
                        let (sender, receiver) = mpsc::channel();
                        self.saving = Some(receiver);
                        self.saved_notice = false;
                        self.error = None;
                        std::thread::spawn(move || {
                            let res = worldgen::save_config(&root_path, mode, &cfg);
                            let _ = sender.send(res);
                            ctx.request_repaint();
                        });
                    }
                    if ui.button(t.config_close).clicked() {
                        action = Some(Action::Close);
                    }
                });
            });

        if response.should_close() {
            action = Some(Action::Close);
        }
        action
    }

    fn show_ores_list(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        ui.add(
            TextEdit::singleline(&mut self.ore_query)
                .hint_text(t.wg_search_ore)
                .desired_width(ui.available_width()),
        );
        ui.horizontal_wrapped(|ui| {
            for dim in Dimension::ALL {
                ui.selectable_value(&mut self.dimension, dim, dim_label(t, dim));
            }
        });
        let needle = crate::item_names::normalize(&self.ore_query);
        let filtered: Vec<&ScannedOre> = self
            .scan
            .ores
            .iter()
            .filter(|ore| {
                if ore.dimension != self.dimension {
                    return false;
                }
                if needle.is_empty() {
                    return true;
                }
                let res = registry.and_then(|reg| find_resource(reg, &ore.block_id));
                res.is_some_and(|e| e.search_score(&needle).is_some())
                    || ore.block_id.to_ascii_lowercase().contains(&needle)
                    || ore.feature_id.to_ascii_lowercase().contains(&needle)
            })
            .collect();
        if filtered.is_empty() {
            ui.weak(t.no_matches);
            return;
        }
        let mut edit_ore: Option<ScannedOre> = None;
        let mut remove_feature: Option<String> = None;
        ScrollArea::vertical()
            .id_salt(("wg_ores_list", self.dimension, &needle))
            .max_height((max_height - 72.).max(80.))
            .show_rows(ui, 42., filtered.len(), |ui, range| {
                for idx in range {
                    let ore = filtered[idx];
                    visible_items.push(ore.block_id.clone());
                    let title = registry
                        .and_then(|reg| find_resource(reg, &ore.block_id))
                        .map_or(ore.block_id.as_str(), |e| e.display_name(t.russian));
                    let removed = self.config.removed_ores.contains(&ore.feature_id);
                    let tex = self.textures.get(&ore.block_id).and_then(Option::as_ref);
                    let sub = format!(
                        "{} {}, {} {}, Y {}..{}",
                        ore.vein_size,
                        t.wg_vein_size,
                        ore.count,
                        match ore.frequency {
                            FrequencyMode::PerChunk => t.wg_per_chunk,
                            FrequencyMode::Rarity => t.wg_freq_rarity,
                        },
                        ore.min_y,
                        ore.max_y
                    );
                    let (edit_clicked, rm_clicked) =
                        ore_list_row(ui, title, &sub, &ore.feature_id, tex, removed);
                    if edit_clicked {
                        edit_ore = Some(ore.clone());
                    }
                    if rm_clicked {
                        remove_feature = Some(ore.feature_id.clone());
                    }
                }
            });
        if let Some(ore) = edit_ore {
            self.config.custom_ores.push(CustomOre {
                block_id: ore.block_id,
                dimension: ore.dimension,
                vein_size: ore.vein_size,
                frequency: ore.frequency,
                count_per_chunk: ore.count.max(1),
                min_y: ore.min_y,
                max_y: ore.max_y,
                distribution: ore.distribution,
                replaces_feature: Some(ore.feature_id),
            });
            self.active_ore_idx = Some(self.config.custom_ores.len() - 1);
            self.dirty = true;
            self.saved_notice = false;
        }
        if let Some(feat) = remove_feature {
            if !self.config.removed_ores.remove(&feat) {
                self.config.removed_ores.insert(feat);
            }
            self.dirty = true;
            self.saved_notice = false;
        }
    }

    fn show_ores_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.strong(t.wg_ores_header);
                ui.weak(format!(
                    "{} {}",
                    t.wg_removed_count,
                    self.config.removed_ores.len()
                ));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t.wg_add_ore).clicked() {
                    self.config.custom_ores.push(CustomOre {
                        dimension: self.dimension,
                        ..CustomOre::default()
                    });
                    self.active_ore_idx = Some(self.config.custom_ores.len() - 1);
                    self.dirty = true;
                    self.saved_notice = false;
                }
            });
        });
        ui.add_space(6.);
        if self.config.custom_ores.is_empty() && self.config.removed_ores.is_empty() {
            ui.add(
                Label::new(
                    RichText::new(t.wg_ores_empty)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        }

        let drafts = &mut self.num_drafts;
        let mut changed = false;
        let mut remove_idx = None;
        let mut restore_feat = None;
        ScrollArea::vertical()
            .id_salt("wg_ores_editor")
            .max_height((max_height - 56.).max(100.))
            .show(ui, |ui| {
                for (idx, ore) in self.config.custom_ores.iter_mut().enumerate() {
                    if !ore.block_id.is_empty() {
                        visible_items.push(ore.block_id.clone());
                    }
                    let active = self.active_ore_idx == Some(idx);
                    let border = if active {
                        design::ACCENT
                    } else if ui.visuals().dark_mode {
                        Color32::from_white_alpha(22)
                    } else {
                        Color32::from_black_alpha(20)
                    };
                    Frame::group(ui.style())
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(8)
                        .inner_margin(vec2(12., 10.))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let title = if ore.block_id.is_empty() {
                                    t.wg_search_block
                                } else {
                                    registry
                                        .and_then(|reg| find_resource(reg, &ore.block_id))
                                        .map_or(ore.block_id.as_str(), |e| {
                                            e.display_name(t.russian)
                                        })
                                };
                                if let Some(tex) = (!ore.block_id.is_empty())
                                    .then(|| {
                                        self.textures.get(&ore.block_id).and_then(Option::as_ref)
                                    })
                                    .flatten()
                                {
                                    ui.add(Image::new((tex.id(), vec2(26., 26.))));
                                }
                                if ui
                                    .selectable_label(active, RichText::new(title).strong())
                                    .clicked()
                                {
                                    self.active_ore_idx = Some(idx);
                                }
                                if !ore.block_id.is_empty() {
                                    ui.weak(&ore.block_id);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .small_button("×")
                                        .on_hover_text(t.recipe_remove)
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                });
                            });
                            ui.add_space(6.);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_vein_size);
                                    if let Some(v) = int_field(
                                        ui,
                                        drafts,
                                        Id::new(("wg_vein", idx)),
                                        ore.vein_size,
                                        1..=64,
                                        54.,
                                    ) {
                                        ore.vein_size = v;
                                        changed = true;
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_freq_label);
                                    ComboBox::from_id_salt(("wg_ore_freq", idx))
                                        .selected_text(match ore.frequency {
                                            FrequencyMode::PerChunk => t.wg_freq_per_chunk,
                                            FrequencyMode::Rarity => t.wg_freq_rarity,
                                        })
                                        .show_ui(ui, |ui| {
                                            for (mode, label) in [
                                                (FrequencyMode::PerChunk, t.wg_freq_per_chunk),
                                                (FrequencyMode::Rarity, t.wg_freq_rarity),
                                            ] {
                                                if ui
                                                    .selectable_value(
                                                        &mut ore.frequency,
                                                        mode,
                                                        label,
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_veins);
                                    if let Some(v) = int_field(
                                        ui,
                                        drafts,
                                        Id::new(("wg_chunk", idx)),
                                        ore.count_per_chunk,
                                        1..=256,
                                        54.,
                                    ) {
                                        ore.count_per_chunk = v;
                                        changed = true;
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_height_y);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.;
                                        if let Some(v) = int_field(
                                            ui,
                                            drafts,
                                            Id::new(("wg_miny", idx)),
                                            ore.min_y,
                                            -64..=320,
                                            54.,
                                        ) {
                                            ore.min_y = v;
                                            changed = true;
                                        }
                                        ui.weak("–");
                                        if let Some(v) = int_field(
                                            ui,
                                            drafts,
                                            Id::new(("wg_maxy", idx)),
                                            ore.max_y,
                                            -64..=320,
                                            54.,
                                        ) {
                                            ore.max_y = v;
                                            changed = true;
                                        }
                                    });
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_dist_label);
                                    ComboBox::from_id_salt(("wg_ore_dist", idx))
                                        .selected_text(match ore.distribution {
                                            Distribution::Uniform => t.wg_dist_uniform,
                                            Distribution::Triangle => t.wg_dist_triangle,
                                        })
                                        .show_ui(ui, |ui| {
                                            for (dist, label) in [
                                                (Distribution::Uniform, t.wg_dist_uniform),
                                                (Distribution::Triangle, t.wg_dist_triangle),
                                            ] {
                                                if ui
                                                    .selectable_value(
                                                        &mut ore.distribution,
                                                        dist,
                                                        label,
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_dimension);
                                    ComboBox::from_id_salt(("wg_ore_dim", idx))
                                        .selected_text(dim_label(t, ore.dimension))
                                        .show_ui(ui, |ui| {
                                            for dim in Dimension::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut ore.dimension,
                                                        dim,
                                                        dim_label(t, dim),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                            });
                        });
                    ui.add_space(6.);
                }
                for feat in &self.config.removed_ores {
                    ui.horizontal(|ui| {
                        ui.weak(format!("× {feat}"));
                        if ui.small_button("↶").clicked() {
                            restore_feat = Some(feat.clone());
                        }
                    });
                }
            });
        if let Some(idx) = remove_idx {
            self.config.custom_ores.remove(idx);
            self.active_ore_idx = None;
            changed = true;
        }
        if let Some(feat) = restore_feat {
            self.config.removed_ores.remove(&feat);
            changed = true;
        }
        if changed {
            self.dirty = true;
            self.saved_notice = false;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_block_picker(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        let Some(registry) = registry else {
            if busy_registry {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(t.registry_local);
                });
            } else {
                ui.weak(t.registry_hint);
            }
            return;
        };
        ui.add(
            TextEdit::singleline(&mut self.block_query)
                .hint_text(t.wg_search_block)
                .desired_width(ui.available_width()),
        );
        ui.add(
            Label::new(
                RichText::new(t.wg_ores_pick_hint)
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );
        let needle = crate::item_names::normalize(&self.block_query);
        let mut ids = HashSet::new();
        let mut matches: Vec<_> = registry
            .entries
            .iter()
            .filter_map(|entry| {
                if !matches!(entry.kind, ResourceKind::Block | ResourceKind::Item) {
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
        let has_slot = self.active_ore_idx.is_some();
        let mut picked = None;
        ScrollArea::vertical()
            .id_salt(("wg_block_picker", &needle))
            .max_height((max_height - 76.).max(80.))
            .show_rows(ui, 48., matches.len(), |ui, range| {
                for index in range {
                    let entry = matches[index].1;
                    visible_items.push(entry.id.clone());
                    let icon = self.textures.get(&entry.id).and_then(Option::as_ref);
                    let clicked = ui
                        .add_enabled_ui(has_slot, |ui| {
                            item_pick_row(ui, t, entry, &project.files, icon, false, 34., 48.)
                                .clicked()
                        })
                        .inner;
                    if clicked {
                        picked = Some(entry.id.clone());
                    }
                }
            });
        if let (Some(id), Some(idx)) = (picked, self.active_ore_idx)
            && let Some(ore) = self.config.custom_ores.get_mut(idx)
        {
            ore.block_id = id;
            self.dirty = true;
            self.saved_notice = false;
        }
    }

    fn show_mobs_list(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        max_height: f32,
    ) {
        ui.add(
            TextEdit::singleline(&mut self.mob_query)
                .hint_text(t.wg_search_mob)
                .desired_width(ui.available_width()),
        );
        ui.add_space(4.);
        let needle = crate::item_names::normalize(&self.mob_query);
        let filtered: Vec<_> = self
            .scan
            .mobs
            .iter()
            .filter(|mob| {
                if needle.is_empty() {
                    return true;
                }
                let name = entity_display_name(registry, &mob.entity_id, t.russian);
                crate::item_names::normalize(name).contains(&needle)
                    || mob.entity_id.to_ascii_lowercase().contains(&needle)
            })
            .collect();
        if filtered.is_empty() {
            ui.weak(t.no_matches);
            return;
        }
        let mut clicked = None;
        ScrollArea::vertical()
            .id_salt(("wg_mobs_list", &needle))
            .max_height((max_height - 36.).max(80.))
            .show_rows(ui, 28., filtered.len(), |ui, range| {
                for idx in range {
                    let mob = filtered[idx];
                    let name = entity_display_name(registry, &mob.entity_id, t.russian);
                    let selected = self.selected_mob.as_deref() == Some(mob.entity_id.as_str());
                    if mob_count_row(ui, name, mob.biomes.len(), &mob.entity_id, selected).clicked()
                    {
                        clicked = Some(mob.entity_id.clone());
                    }
                }
            });
        if let Some(id) = clicked {
            self.selected_mob = Some(id);
        }
    }

    fn show_mobs_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        max_height: f32,
    ) {
        let Some(entity_id) = self.selected_mob.clone() else {
            ui.add(
                Label::new(
                    RichText::new(t.wg_mobs_empty)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        };
        let name = entity_display_name(registry, &entity_id, t.russian);
        let removed = self.config.removed_spawns.contains(&entity_id);
        let mut add_spawn_clicked = false;
        let mut toggle_remove_clicked = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.strong(RichText::new(name).size(15.));
                ui.weak(&entity_id);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .selectable_label(removed, t.wg_remove_everywhere)
                    .clicked()
                {
                    toggle_remove_clicked = true;
                }
                if ui.button(t.wg_add_spawn).clicked() {
                    add_spawn_clicked = true;
                }
            });
        });
        if toggle_remove_clicked {
            if removed {
                self.config.removed_spawns.remove(&entity_id);
            } else {
                self.config.removed_spawns.insert(entity_id.clone());
            }
            self.dirty = true;
            self.saved_notice = false;
        }
        if add_spawn_clicked {
            self.config.custom_spawns.push(CustomSpawn {
                entity_id: entity_id.clone(),
                ..CustomSpawn::default()
            });
            self.dirty = true;
            self.saved_notice = false;
        }
        ui.add_space(6.);

        let drafts = &mut self.num_drafts;
        let mut changed = false;
        let mut remove_spawn_idx = None;
        ScrollArea::vertical()
            .id_salt(("wg_mob_editor", &entity_id))
            .max_height((max_height - 76.).max(100.))
            .show(ui, |ui| {
                for (idx, spawn) in self.config.custom_spawns.iter_mut().enumerate() {
                    if spawn.entity_id != entity_id {
                        continue;
                    }
                    Frame::group(ui.style())
                        .corner_radius(6)
                        .inner_margin(vec2(10., 8.))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_spawn_weight);
                                    if let Some(w) = int_field(
                                        ui,
                                        drafts,
                                        Id::new(("wg_sp_w", idx)),
                                        spawn.weight,
                                        1..=1000,
                                        56.,
                                    ) {
                                        spawn.weight = w;
                                        changed = true;
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_spawn_min);
                                    if let Some(m) = int_field(
                                        ui,
                                        drafts,
                                        Id::new(("wg_sp_min", idx)),
                                        spawn.min_count,
                                        1..=32,
                                        48.,
                                    ) {
                                        spawn.min_count = m;
                                        spawn.max_count = spawn.max_count.max(m);
                                        changed = true;
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.wg_spawn_max);
                                    if let Some(m) = int_field(
                                        ui,
                                        drafts,
                                        Id::new(("wg_sp_max", idx)),
                                        spawn.max_count,
                                        1..=32,
                                        48.,
                                    ) {
                                        spawn.max_count = m;
                                        spawn.min_count = spawn.min_count.min(m);
                                        changed = true;
                                    }
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .small_button("×")
                                        .on_hover_text(t.recipe_remove)
                                        .clicked()
                                    {
                                        remove_spawn_idx = Some(idx);
                                    }
                                });
                            });
                        });
                    ui.add_space(4.);
                }
                if let Some(mob) = self.scan.mobs.iter().find(|m| m.entity_id == entity_id) {
                    ui.add_space(6.);
                    for biome in &mob.biomes {
                        ui.horizontal(|ui| {
                            ui.label(&biome.biome);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.weak(format!("{}-{}", biome.min_count, biome.max_count));
                                ui.add_space(8.);
                                ui.weak(format!("{} {}", t.wg_spawn_weight, biome.weight));
                            });
                        });
                        ui.separator();
                    }
                }
            });
        if let Some(idx) = remove_spawn_idx {
            self.config.custom_spawns.remove(idx);
            changed = true;
        }
        if changed {
            self.dirty = true;
            self.saved_notice = false;
        }
    }

    fn show_entity_picker(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        max_height: f32,
    ) {
        ui.add(
            TextEdit::singleline(&mut self.entity_query)
                .hint_text(t.wg_search_entity)
                .desired_width(ui.available_width()),
        );
        ui.add(
            Label::new(
                RichText::new(t.wg_mobs_pick_hint)
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );
        let needle = crate::item_names::normalize(&self.entity_query);
        let mut seen = HashSet::new();
        let mut entities: Vec<(String, String)> = Vec::new();
        if let Some(registry) = registry {
            for entry in &registry.entries {
                if entry.kind == ResourceKind::LootTable
                    && let Some((ns, path)) = entry.id.split_once(':')
                    && let Some(mob_path) = path.strip_prefix("entities/")
                {
                    let id = format!("{ns}:{mob_path}");
                    if seen.insert(id.clone()) {
                        entities.push((id, entry.display_name(t.russian).to_owned()));
                    }
                }
            }
        }
        for mob in &self.scan.mobs {
            if seen.insert(mob.entity_id.clone()) {
                entities.push((
                    mob.entity_id.clone(),
                    entity_display_name(registry, &mob.entity_id, t.russian).to_owned(),
                ));
            }
        }
        entities.retain(|(id, name)| {
            needle.is_empty()
                || crate::item_names::normalize(name).contains(&needle)
                || id.to_ascii_lowercase().contains(&needle)
        });
        entities.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

        let mut picked = None;
        ScrollArea::vertical()
            .id_salt(("wg_entity_picker", &needle))
            .max_height((max_height - 76.).max(80.))
            .show_rows(ui, 30., entities.len(), |ui, range| {
                for idx in range {
                    let (id, name) = &entities[idx];
                    if ui
                        .add_sized(
                            vec2(ui.available_width(), 28.),
                            Button::selectable(false, name).truncate(),
                        )
                        .on_hover_text(id)
                        .clicked()
                    {
                        picked = Some(id.clone());
                    }
                }
            });
        if let Some(id) = picked {
            self.selected_mob = Some(id.clone());
            self.config.custom_spawns.push(CustomSpawn {
                entity_id: id,
                ..CustomSpawn::default()
            });
            self.dirty = true;
            self.saved_notice = false;
        }
    }
}

fn dim_label(t: &Text, dim: Dimension) -> &'static str {
    match dim {
        Dimension::Overworld => t.wg_dim_overworld,
        Dimension::Nether => t.wg_dim_nether,
        Dimension::End => t.wg_dim_end,
        Dimension::Other => t.wg_dim_other,
    }
}

fn entity_display_name<'a>(
    registry: Option<&'a Registry>,
    entity_id: &'a str,
    russian: bool,
) -> &'a str {
    if let Some(registry) = registry
        && let Some((ns, path)) = entity_id.split_once(':')
    {
        let loot_id = format!("{ns}:entities/{path}");
        if let Ok(idx) = registry
            .entries
            .binary_search_by(|e| (e.kind, e.id.as_str()).cmp(&(ResourceKind::LootTable, &loot_id)))
            && let Some(entry) = registry.entries.get(idx)
        {
            let name = entry.display_name(russian);
            if name != loot_id {
                return name;
            }
        }
    }
    entity_id
}

fn ore_list_row(
    ui: &mut Ui,
    title: &str,
    sub: &str,
    feature_id: &str,
    tex: Option<&TextureHandle>,
    removed: bool,
) -> (bool, bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    let painter = ui.painter_at(rect);
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 18., rect.center().y), vec2(26., 26.));
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            icon_rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(icon_rect, 4, ui.visuals().extreme_bg_color);
    }

    let text_w = (rect.width() - 96.).max(40.);
    let title_color = if removed {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    for (val, size, color, y) in [
        (title, 13., title_color, rect.top() + 5.),
        (sub, 10.5, ui.visuals().weak_text_color(), rect.top() + 22.),
    ] {
        let mut job =
            text::LayoutJob::simple_singleline(val.to_owned(), FontId::proportional(size), color);
        job.wrap.max_width = text_w;
        job.wrap.max_rows = 1;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        painter.galley(pos2(rect.left() + 36., y), galley, color);
    }

    let edit_rect =
        Rect::from_center_size(pos2(rect.right() - 36., rect.center().y), vec2(22., 22.));
    let rm_rect = Rect::from_center_size(pos2(rect.right() - 12., rect.center().y), vec2(22., 22.));
    let edit_resp = ui.interact(
        edit_rect,
        ui.id().with(("ore_edit", feature_id)),
        Sense::click(),
    );
    let rm_resp = ui.interact(
        rm_rect,
        ui.id().with(("ore_rm", feature_id)),
        Sense::click(),
    );
    for (r, glyph, hovered) in [
        (edit_rect, "✎", edit_resp.hovered()),
        (rm_rect, if removed { "↶" } else { "×" }, rm_resp.hovered()),
    ] {
        if hovered {
            painter.rect_filled(r, 4, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(13.),
            if removed && glyph == "↶" {
                design::ACCENT
            } else {
                ui.visuals().weak_text_color()
            },
        );
    }
    (edit_resp.clicked(), rm_resp.clicked())
}

fn mob_count_row(ui: &mut Ui, name: &str, count: usize, id: &str, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    let painter = ui.painter_at(rect);
    if selected || response.hovered() {
        painter.rect_filled(rect, 5, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if selected {
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0., 4.), vec2(2., 18.)),
            1,
            design::ACCENT,
        );
    }
    let count_str = count.to_string();
    painter.text(
        pos2(rect.right() - 8., rect.center().y),
        Align2::RIGHT_CENTER,
        &count_str,
        FontId::proportional(11.5),
        ui.visuals().weak_text_color(),
    );
    let mut job = text::LayoutJob::simple_singleline(
        name.to_owned(),
        FontId::proportional(13.),
        ui.visuals().text_color(),
    );
    job.wrap.max_width = (rect.width() - 44.).max(0.);
    job.wrap.max_rows = 1;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    painter.galley(
        pos2(rect.left() + 8., rect.center().y - 8.),
        galley,
        ui.visuals().text_color(),
    );
    response.on_hover_text(id)
}

fn int_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: i64,
    bounds: std::ops::RangeInclusive<i64>,
    width: f32,
) -> Option<i64> {
    let min = *bounds.start();
    let max = *bounds.end();
    let mut text = drafts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| value.to_string());
    let resp = ui.add_sized(
        vec2(width, 28.),
        TextEdit::singleline(&mut text)
            .id(key)
            .horizontal_align(Align::Center)
            .vertical_align(Align::Center)
            .char_limit(5),
    );
    let mut updated = None;
    let clean = |raw: &str| -> String {
        raw.chars()
            .enumerate()
            .filter_map(|(i, c)| {
                if c.is_ascii_digit() || (i == 0 && c == '-' && min < 0) {
                    Some(c)
                } else {
                    None
                }
            })
            .collect()
    };
    if resp.changed() {
        let filtered = clean(&text);
        drafts.insert(key, filtered.clone());
        if let Ok(parsed) = filtered.parse::<i64>() {
            updated = Some(parsed.clamp(min, max));
        }
    } else if resp.lost_focus() {
        if let Some(draft) = drafts.remove(&key)
            && let Ok(parsed) = draft.parse::<i64>()
        {
            let clamped = parsed.clamp(min, max);
            if clamped != value {
                updated = Some(clamped);
            }
        }
    } else if !resp.has_focus() {
        drafts.remove(&key);
    }
    updated
}

fn find_resource<'a>(registry: &'a Registry, id: &str) -> Option<&'a Entry> {
    [ResourceKind::Block, ResourceKind::Item]
        .into_iter()
        .find_map(|kind| {
            let index = registry
                .entries
                .binary_search_by(|entry| (entry.kind, entry.id.as_str()).cmp(&(kind, id)))
                .ok()?;
            registry.entries.get(index)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs::{self, File};
    use std::io::Write;
    use std::time::Duration;
    use zip::write::SimpleFileOptions;

    #[test]
    fn worldgen_modal_adds_ore_and_switches_tabs_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let jar = File::create(root.join("minecraft/mods/wg-test.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        let opts = SimpleFileOptions::default();
        zip.start_file("data/minecraft/worldgen/biome/plains.json", opts)?;
        zip.write_all(br#"{"spawners":{"creature":[{"type":"minecraft:cow"}]}}"#)?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;

        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1200., 740.), true)] {
                let context = Context::default();
                design::apply_theme(&context, light);
                let mut view = WorldgenView::default();
                let frame = |view: &mut WorldgenView, events| {
                    context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            let _ = view.show(ctx, text, &project, None, false);
                        },
                    )
                };
                let position = |output: &FullOutput, label: &str| {
                    fn find(shape: &Shape, label: &str, clip: Rect) -> Option<Pos2> {
                        match shape {
                            Shape::Text(text) if text.galley.text() == label => {
                                let center = text.pos + text.galley.size() * 0.5;
                                clip.contains(center).then_some(center)
                            }
                            Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label, clip)),
                            _ => None,
                        }
                    }
                    output
                        .shapes
                        .iter()
                        .find_map(|clipped| find(&clipped.shape, label, clipped.clip_rect))
                };
                let click = |view: &mut WorldgenView, point: Pos2| {
                    for pressed in [true, false] {
                        frame(
                            view,
                            vec![
                                Event::PointerMoved(point),
                                Event::PointerButton {
                                    pos: point,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                },
                            ],
                        );
                    }
                };

                let start = std::time::Instant::now();
                while start.elapsed() < Duration::from_secs(3) {
                    let _ = frame(&mut view, vec![]);
                    if view.scanning.is_none() && view.loading_cfg.is_none() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }

                let mut output = frame(&mut view, vec![]);
                for _ in 0..6 {
                    if position(&output, text.wg_add_ore).is_some() {
                        break;
                    }
                    let target = pos2(size.x * 0.5, size.y * 0.5);
                    let _ = frame(
                        &mut view,
                        vec![
                            Event::PointerMoved(target),
                            Event::MouseWheel {
                                unit: MouseWheelUnit::Point,
                                delta: vec2(0., -100.),
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                    output = frame(&mut view, vec![]);
                }
                let add_ore = position(&output, text.wg_add_ore).unwrap();
                click(&mut view, add_ore);
                assert!(view.dirty);
                assert_eq!(view.config.custom_ores.len(), 1);

                let output = frame(&mut view, vec![]);
                let mobs_tab = position(&output, text.wg_tab_mobs).unwrap();
                click(&mut view, mobs_tab);
                assert_eq!(view.tab, Tab::Mobs);
            }
        }
        Ok(())
    }
}
