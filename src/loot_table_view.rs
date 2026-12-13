use crate::{
    design,
    locale::Text,
    loot_tables::{self, Category, EntryKind, SaveMode},
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::{item_pick_row, source_label},
    recipes::valid_id,
    registry::{self, Entry, Kind as ResourceKind, Registry},
};
use eframe::egui::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Icons = Vec<(String, Option<Icon>)>;
type LoadedTable = io::Result<(String, Option<String>, String)>;

pub enum Action {
    Close,
    EnsureRegistry,
    Saved,
}

#[derive(Default)]
pub struct LootTableView {
    overrides_root: Option<PathBuf>,
    overrides_scan: Option<Receiver<BTreeMap<String, String>>>,
    overrides: BTreeMap<String, String>,
    category: Category,
    table_query: String,
    new_table_id: String,
    selected_id: Option<String>,
    selected_source: Option<String>,
    raw_json: String,
    dirty: bool,
    selected_pool: usize,
    show_json: bool,
    num_drafts: HashMap<Id, String>,
    loading: Option<Receiver<LoadedTable>>,
    saving: Option<Receiver<io::Result<(String, String)>>>,
    removing: Option<Receiver<io::Result<String>>>,
    error: Option<String>,
    saved_notice: bool,
    item_query: String,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl LootTableView {
    pub fn invalidate(&mut self) {
        self.overrides_root = None;
        self.overrides_scan = None;
    }

    fn poll(
        &mut self,
        ctx: &Context,
        root: Option<PathBuf>,
        registry: Option<&Registry>,
        assets: &Source,
    ) -> Option<Action> {
        let mut action = None;
        if let Some(receiver) = &self.overrides_scan {
            match receiver.try_recv() {
                Ok(map) => {
                    self.overrides_scan = None;
                    self.overrides = map;
                }
                Err(TryRecvError::Disconnected) => self.overrides_scan = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.loading {
            match receiver.try_recv() {
                Ok(Ok((id, source, json))) => {
                    self.loading = None;
                    self.selected_id = Some(id);
                    self.selected_source = source;
                    self.raw_json = json;
                    self.dirty = false;
                    self.selected_pool = 0;
                    self.num_drafts.clear();
                    self.error = None;
                    self.saved_notice = false;
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.error = Some(String::new());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.saving {
            match receiver.try_recv() {
                Ok(Ok((id, rel_path))) => {
                    self.saving = None;
                    self.dirty = false;
                    self.saved_notice = true;
                    self.error = None;
                    self.overrides.insert(id, rel_path.clone());
                    self.selected_source = Some(rel_path);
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
        if let Some(receiver) = &self.removing {
            match receiver.try_recv() {
                Ok(Ok(id)) => {
                    self.removing = None;
                    self.overrides.remove(&id);
                    self.dirty = false;
                    self.num_drafts.clear();
                    self.saved_notice = false;
                    self.error = None;
                    action = Some(Action::Saved);
                    let orig_source = registry.and_then(|reg| {
                        reg.entries.iter().find_map(|entry| {
                            (entry.kind == ResourceKind::LootTable && entry.id == id)
                                .then(|| entry.source.to_string())
                        })
                    });
                    if let Some(orig) = orig_source {
                        self.open_table(ctx, root, assets, id, Some(orig));
                    } else if self.selected_id.as_deref() == Some(id.as_str()) {
                        self.selected_id = None;
                        self.selected_source = None;
                        self.raw_json.clear();
                    }
                }
                Ok(Err(error)) => {
                    self.removing = None;
                    self.error = Some(error.to_string());
                }
                Err(TryRecvError::Disconnected) => {
                    self.removing = None;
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
                                format!("modklin loot {id}"),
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

    fn ensure_overrides(&mut self, ctx: &Context, root: &PathBuf) {
        if self.overrides_root.as_ref() == Some(root) || self.overrides_scan.is_some() {
            return;
        }
        self.overrides_root = Some(root.clone());
        let path = root.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.overrides_scan = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(loot_tables::local_overrides(&path));
            ctx.request_repaint();
        });
    }

    fn open_table(
        &mut self,
        ctx: &Context,
        root: Option<PathBuf>,
        assets: &Source,
        id: String,
        registry_source: Option<String>,
    ) {
        let local_path = self.overrides.get(&id).cloned();
        let display_source = local_path.clone().or_else(|| registry_source.clone());
        let assets = assets.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.loading = Some(receiver);
        self.error = None;
        self.saved_notice = false;
        std::thread::spawn(move || {
            let result = loot_tables::load_table(
                root.as_deref(),
                &assets,
                &id,
                local_path.as_deref(),
                registry_source.as_deref(),
            )
            .map(|json| (id, display_source, json));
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

    pub fn show(
        &mut self,
        ctx: &Context,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
    ) -> Option<Action> {
        let root = project_root(project);
        if let Some(root_path) = &root {
            self.ensure_overrides(ctx, root_path);
        }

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
        let mut action = self.poll(ctx, root.clone(), registry, &assets);
        if registry.is_none() && !busy_registry {
            action = action.or(Some(Action::EnsureRegistry));
        }
        let writable = project.prism_game.is_some() && cfg!(windows);
        let mode = loot_tables::save_mode(project);

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("loot_tables_dialog");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - 32.);
                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.gp_loot_tables).size(16.));
                    if self.loading.is_some() || self.saving.is_some() || self.removing.is_some() {
                        ui.spinner();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t.config_close).clicked() {
                            action = Some(Action::Close);
                        }
                    });
                });
                ui.separator();

                let body_height = (height - 104.).max(140.);
                let mut visible_items = Vec::new();
                ui.scope(|ui| {
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    let wide = ui.available_width() >= 820.;
                    if wide {
                        let avail = ui.available_width();
                        let left_w = (avail * 0.24).clamp(245., 440.);
                        let right_w = (avail * 0.26).clamp(260., 480.);
                        let center_w = (avail - left_w - right_w - 24.).max(300.);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(left_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(left_w);
                                    self.show_table_list(
                                        ui,
                                        t,
                                        project,
                                        root.clone(),
                                        registry,
                                        &assets,
                                        body_height,
                                    );
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(center_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(center_w);
                                    self.show_editor(
                                        ui,
                                        t,
                                        project,
                                        registry,
                                        &mut visible_items,
                                        body_height,
                                    );
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(right_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(right_w);
                                    self.show_item_picker(
                                        ui,
                                        t,
                                        project,
                                        registry,
                                        busy_registry,
                                        &mut visible_items,
                                        body_height,
                                    );
                                },
                            );
                        });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("loot_dialog_narrow")
                            .max_height(body_height)
                            .show(ui, |ui| {
                                self.show_table_list(
                                    ui,
                                    t,
                                    project,
                                    root.clone(),
                                    registry,
                                    &assets,
                                    180.,
                                );
                                ui.separator();
                                self.show_editor(
                                    ui,
                                    t,
                                    project,
                                    registry,
                                    &mut visible_items,
                                    260.,
                                );
                                ui.separator();
                                self.show_item_picker(
                                    ui,
                                    t,
                                    project,
                                    registry,
                                    busy_registry,
                                    &mut visible_items,
                                    220.,
                                );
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
                    ui.weak(t.lt_saved);
                }
                if mode == SaveMode::Datapack {
                    ui.colored_label(ui.visuals().warn_fg_color, t.lt_no_datapack_mod);
                }
                let save_dir = match mode {
                    SaveMode::KubeJs => "kubejs/data",
                    SaveMode::Paxi => "config/paxi/datapacks/modklin",
                    SaveMode::Datapack => "datapacks/modklin",
                };
                ui.horizontal(|ui| {
                    ui.add(
                        Label::new(
                            RichText::new(t.lt_save_dir_hint.replace("{}", save_dir))
                                .size(11.5)
                                .color(ui.visuals().weak_text_color()),
                        )
                        .wrap(),
                    );
                });
                ui.add_space(4.);
                let parsed_ok = self.selected_id.is_some()
                    && !self.raw_json.trim().is_empty()
                    && serde_json::from_str::<serde_json::Value>(&self.raw_json).is_ok();
                let save_enabled = writable
                    && root.is_some()
                    && self.dirty
                    && parsed_ok
                    && self.saving.is_none()
                    && self.removing.is_none()
                    && self.loading.is_none();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save_btn = if save_enabled {
                        Button::new(RichText::new(t.lt_save).color(Color32::from_gray(20)))
                            .fill(design::ACCENT)
                    } else {
                        Button::new(t.lt_save)
                    };
                    if ui.add_enabled(save_enabled, save_btn).clicked()
                        && let (Some(root_path), Some(id)) =
                            (root.clone(), self.selected_id.clone())
                    {
                        let raw = self.raw_json.clone();
                        let mc = project.minecraft.clone();
                        let ctx = ctx.clone();
                        let (sender, receiver) = mpsc::channel();
                        self.saving = Some(receiver);
                        self.saved_notice = false;
                        self.error = None;
                        std::thread::spawn(move || {
                            let res =
                                loot_tables::save_table(&root_path, mode, mc.as_deref(), &id, &raw)
                                    .map(|rel| (id, rel));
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

    #[allow(clippy::too_many_arguments)]
    fn show_table_list(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        root: Option<PathBuf>,
        registry: Option<&Registry>,
        assets: &Source,
        max_height: f32,
    ) {
        ui.add(
            TextEdit::singleline(&mut self.table_query)
                .hint_text(t.lt_search_table)
                .desired_width(ui.available_width()),
        );
        ui.horizontal_wrapped(|ui| {
            for cat in Category::ALL {
                let label = match cat {
                    Category::Mobs => t.lt_mobs,
                    Category::Blocks => t.lt_blocks,
                    Category::Chests => t.lt_chests,
                    Category::Other => t.lt_other,
                    Category::Edited => t.lt_edited,
                };
                ui.selectable_value(&mut self.category, cat, label);
            }
        });
        let needle = crate::item_names::normalize(&self.table_query);
        let mut combined: BTreeMap<String, Option<&Entry>> = BTreeMap::new();
        if let Some(registry) = registry {
            for entry in &registry.entries {
                if entry.kind == ResourceKind::LootTable {
                    combined.insert(entry.id.clone(), Some(entry));
                }
            }
        }
        for id in self.overrides.keys() {
            combined.entry(id.clone()).or_insert(None);
        }
        let mut rows: Vec<(u8, String, Option<&Entry>)> = combined
            .into_iter()
            .filter_map(|(id, entry)| {
                let is_edited = self.overrides.contains_key(&id);
                let cat_ok = match self.category {
                    Category::Edited => is_edited,
                    other => loot_tables::classify(&id) == other,
                };
                if !cat_ok {
                    return None;
                }
                let score = if needle.is_empty() {
                    0
                } else if let Some(entry) = entry {
                    entry.search_score(&needle)?
                } else if id.to_ascii_lowercase().contains(&needle) {
                    2
                } else {
                    return None;
                };
                Some((score, id, entry))
            })
            .collect();
        if !needle.is_empty() {
            rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        }
        let list_height = (max_height - 102.).max(90.);
        if rows.is_empty() {
            ui.weak(t.no_matches);
        }
        let mut clicked_row = None;
        ScrollArea::vertical()
            .id_salt(("loot_table_rows", self.category, &needle))
            .max_height(list_height)
            .show_rows(ui, 42., rows.len(), |ui, range| {
                for index in range {
                    let (_, id, entry) = &rows[index];
                    let selected = self.selected_id.as_ref() == Some(id);
                    let display = loot_tables::display_id(id);
                    let edited = self.overrides.contains_key(id);
                    let loc_name = entry
                        .map(|e| e.display_name(t.russian))
                        .filter(|name| *name != id && *name != display);
                    let title = match loc_name {
                        Some(name) if edited => format!("● {name}"),
                        Some(name) => name.to_owned(),
                        None if edited => format!("● {display}"),
                        None => display.to_owned(),
                    };
                    let subtitle = match entry {
                        Some(entry) => {
                            let mod_name = source_label(&project.files, &entry.source);
                            if loc_name.is_some() {
                                format!("{display}, {mod_name}")
                            } else {
                                format!("{id}, {mod_name}")
                            }
                        }
                        None => id.clone(),
                    };
                    let resp = table_pick_row(ui, id, &title, &subtitle, selected);
                    if resp.clicked() {
                        clicked_row = Some((id.clone(), entry.map(|e| e.source.to_string())));
                    }
                }
            });
        if let Some((id, source)) = clicked_row {
            self.open_table(ui.ctx(), root, assets, id, source);
        }
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.new_table_id)
                    .hint_text(t.lt_new_table_hint)
                    .desired_width((ui.available_width() - 34.).max(80.)),
            );
            let candidate = self.new_table_id.trim();
            if ui
                .add_enabled(valid_id(candidate), Button::new("+"))
                .clicked()
            {
                let id = candidate.to_owned();
                let value = loot_tables::new_table(self.category);
                if let Ok(json) = serde_json::to_string_pretty(&value) {
                    self.selected_id = Some(id);
                    self.selected_source = None;
                    self.raw_json = json;
                    self.dirty = true;
                    self.selected_pool = 0;
                    self.num_drafts.clear();
                    self.error = None;
                    self.saved_notice = false;
                }
            }
        });
    }

    fn show_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        let Some(table_id) = self.selected_id.clone() else {
            ui.weak(t.lt_select_table);
            return;
        };
        let override_rel = self.overrides.get(&table_id).cloned();
        let subtitle = override_rel.clone().unwrap_or_else(|| {
            self.selected_source
                .as_deref()
                .map(|src| source_label(&project.files, src).to_owned())
                .unwrap_or_else(|| "Modklin".to_owned())
        });
        let root = project_root(project);
        let can_revert = cfg!(windows)
            && project.prism_game.is_some()
            && root.is_some()
            && self.loading.is_none()
            && self.saving.is_none()
            && self.removing.is_none();
        ui.horizontal(|ui| {
            let buttons_w = if override_rel.is_some() { 220. } else { 85. };
            let info_w = (ui.available_width() - buttons_w - 8.).max(120.);
            ui.allocate_ui_with_layout(vec2(info_w, 36.), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(info_w);
                ui.add(Label::new(RichText::new(&table_id).strong()).truncate());
                ui.add(
                    Label::new(
                        RichText::new(&subtitle)
                            .size(12.)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .truncate(),
                )
                .on_hover_text(&subtitle);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(rel_path) = override_rel
                    && ui
                        .add_enabled(can_revert, Button::new(t.lt_revert))
                        .on_hover_text(t.lt_revert_hint)
                        .clicked()
                    && let Some(root_path) = root
                {
                    let id = table_id.clone();
                    let ctx = ui.ctx().clone();
                    let (sender, receiver) = mpsc::channel();
                    self.removing = Some(receiver);
                    self.saved_notice = false;
                    self.error = None;
                    std::thread::spawn(move || {
                        let res = loot_tables::remove_override(&root_path, &rel_path).map(|()| id);
                        let _ = sender.send(res);
                        ctx.request_repaint();
                    });
                }
                ui.toggle_value(&mut self.show_json, "<> JSON");
            });
        });
        ui.add_space(4.);

        let parsed_val = if self.raw_json.len() <= 512 * 1024 {
            serde_json::from_str::<serde_json::Value>(&self.raw_json).ok()
        } else {
            None
        };
        let parsed_table = parsed_val.as_ref().and_then(loot_tables::parse_table);

        if self.show_json || parsed_table.is_none() {
            ScrollArea::both()
                .id_salt("loot_raw_json")
                .max_height((max_height - 56.).max(100.))
                .show(ui, |ui| {
                    if ui
                        .add(
                            TextEdit::multiline(&mut self.raw_json)
                                .code_editor()
                                .desired_rows(16)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        self.dirty = true;
                        self.saved_notice = false;
                    }
                });
            return;
        }

        let mut value = parsed_val.unwrap();
        let parsed = parsed_table.unwrap();
        if self.selected_pool >= parsed.pools.len() && !parsed.pools.is_empty() {
            self.selected_pool = parsed.pools.len() - 1;
        }
        let mut changed = false;

        ScrollArea::vertical()
            .id_salt("loot_pools_scroll")
            .max_height((max_height - 56.).max(100.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (pool_idx, pool) in parsed.pools.iter().enumerate() {
                    let is_selected = self.selected_pool == pool_idx;
                    let border = if is_selected {
                        design::ACCENT
                    } else if ui.visuals().dark_mode {
                        Color32::from_white_alpha(20)
                    } else {
                        Color32::from_black_alpha(20)
                    };
                    let total_weight: i64 = pool
                        .entries
                        .iter()
                        .map(|e| e.weight.max(1))
                        .sum::<i64>()
                        .max(1);
                    let drafts = &mut self.num_drafts;
                    let frame = Frame::group(ui.style())
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(8)
                        .inner_margin(vec2(14., 12.))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let header_label = format!("{} {}", t.lt_pool, pool_idx + 1);
                                let title_color = if is_selected {
                                    design::ACCENT
                                } else {
                                    ui.visuals().text_color()
                                };
                                ui.vertical(|ui| {
                                    ui.add_space(16.);
                                    let title = Label::new(
                                        RichText::new(header_label)
                                            .strong()
                                            .size(14.)
                                            .color(title_color),
                                    )
                                    .sense(Sense::click());
                                    if ui.add(title).clicked() {
                                        self.selected_pool = pool_idx;
                                    }
                                });
                                ui.add_space(8.);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.;
                                    ui.add(Label::new(
                                        RichText::new(t.lt_rolls)
                                            .size(11.5)
                                            .color(ui.visuals().weak_text_color()),
                                    ))
                                    .on_hover_text(t.lt_rolls_hint);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.;
                                        if let Some(rmin) = int_field(
                                            ui,
                                            drafts,
                                            Id::new(("pool_rmin", pool_idx)),
                                            pool.rolls_min,
                                            0..=1000,
                                            48.,
                                            t.lt_rolls_hint,
                                        ) {
                                            changed |= loot_tables::set_pool_rolls(
                                                &mut value,
                                                pool_idx,
                                                rmin,
                                                pool.rolls_max.max(rmin),
                                            );
                                        }
                                        ui.weak("–");
                                        if let Some(rmax) = int_field(
                                            ui,
                                            drafts,
                                            Id::new(("pool_rmax", pool_idx)),
                                            pool.rolls_max,
                                            0..=1000,
                                            48.,
                                            t.lt_rolls_hint,
                                        ) {
                                            changed |= loot_tables::set_pool_rolls(
                                                &mut value,
                                                pool_idx,
                                                pool.rolls_min.min(rmax),
                                                rmax,
                                            );
                                        }
                                    });
                                });
                                ui.add_space(8.);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.;
                                    ui.add(Label::new(
                                        RichText::new(t.lt_chance)
                                            .size(11.5)
                                            .color(ui.visuals().weak_text_color()),
                                    ))
                                    .on_hover_text(t.lt_chance_hint);
                                    if let Some(chance) = pct_field(
                                        ui,
                                        drafts,
                                        Id::new(("pool_chance", pool_idx)),
                                        pool.chance_pct,
                                        56.,
                                        t.lt_chance_hint,
                                    ) {
                                        changed |= loot_tables::set_pool_chance(
                                            &mut value, pool_idx, chance,
                                        );
                                    }
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .small_button("×")
                                        .on_hover_text(t.recipe_remove)
                                        .clicked()
                                        && loot_tables::remove_pool(&mut value, pool_idx)
                                    {
                                        changed = true;
                                        drafts.clear();
                                    }
                                });
                            });
                            ui.add_space(10.);
                            for (entry_idx, entry) in pool.entries.iter().enumerate() {
                                ui.push_id((pool_idx, entry_idx), |ui| {
                                    let (label_text, sub_text, icon_id, is_tag) = match &entry.kind
                                    {
                                        EntryKind::Item(id) => {
                                            visible_items.push(id.clone());
                                            let name = registry
                                                .and_then(|reg| find_resource(reg, id))
                                                .map_or(id.as_str(), |e| e.display_name(t.russian));
                                            (
                                                name.to_owned(),
                                                Some(id.clone()),
                                                Some(id.as_str()),
                                                false,
                                            )
                                        }
                                        EntryKind::Tag(tag) => {
                                            (format!("#{tag}"), None, None, true)
                                        }
                                        EntryKind::Empty => {
                                            (t.lt_empty_entry.to_owned(), None, None, false)
                                        }
                                        EntryKind::Other(kind) => (kind.clone(), None, None, false),
                                    };
                                    let pct = entry.weight as f64 / total_weight as f64 * 100.0;
                                    let has_count = matches!(
                                        entry.kind,
                                        EntryKind::Item(_) | EntryKind::Tag(_)
                                    );
                                    let tex = icon_id
                                        .and_then(|id| self.textures.get(id))
                                        .and_then(Option::as_ref)
                                        .cloned();
                                    let avail = ui.available_width();
                                    let wide_row = avail >= 440.;
                                    let controls_w = if has_count { 256. } else { 144. };
                                    ui.horizontal(|ui| {
                                        let info_w = if wide_row {
                                            (avail - controls_w - 8.).max(140.)
                                        } else {
                                            avail
                                        };
                                        ui.allocate_ui_with_layout(
                                            vec2(info_w, 48.),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.set_max_width(info_w);
                                                entry_icon(ui, tex.as_ref(), is_tag);
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 1.;
                                                    let title_resp = ui.add(
                                                        Label::new(
                                                            RichText::new(&label_text).size(13.5),
                                                        )
                                                        .truncate(),
                                                    );
                                                    if let Some(sub) = &sub_text {
                                                        title_resp.on_hover_text(sub);
                                                        ui.add(
                                                            Label::new(
                                                                RichText::new(sub).size(11.).color(
                                                                    ui.visuals().weak_text_color(),
                                                                ),
                                                            )
                                                            .truncate(),
                                                        );
                                                    }
                                                });
                                            },
                                        );
                                        if wide_row {
                                            ui.allocate_ui_with_layout(
                                                vec2(controls_w, 48.),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    entry_controls(
                                                        ui,
                                                        t,
                                                        drafts,
                                                        &mut value,
                                                        pool_idx,
                                                        entry_idx,
                                                        entry.weight,
                                                        entry.count_min,
                                                        entry.count_max,
                                                        pct,
                                                        has_count,
                                                        &mut changed,
                                                    );
                                                },
                                            );
                                        }
                                    });
                                    if !wide_row {
                                        ui.add_space(4.);
                                        ui.horizontal_wrapped(|ui| {
                                            entry_controls(
                                                ui,
                                                t,
                                                drafts,
                                                &mut value,
                                                pool_idx,
                                                entry_idx,
                                                entry.weight,
                                                entry.count_min,
                                                entry.count_max,
                                                pct,
                                                has_count,
                                                &mut changed,
                                            );
                                        });
                                    }
                                    ui.add_space(6.);
                                });
                            }
                        });
                    if frame.response.contains_pointer()
                        && ui.input(|i| i.pointer.primary_clicked())
                    {
                        self.selected_pool = pool_idx;
                    }
                    ui.add_space(6.);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t.lt_add_pool).clicked() {
                        self.selected_pool = loot_tables::add_pool(&mut value);
                        changed = true;
                    }
                    if ui
                        .add_enabled(!parsed.pools.is_empty(), Button::new(t.lt_add_empty))
                        .clicked()
                    {
                        changed |= loot_tables::add_empty_entry(&mut value, self.selected_pool);
                    }
                });
            });

        if changed && let Ok(json) = serde_json::to_string_pretty(&value) {
            self.raw_json = json;
            self.dirty = true;
            self.saved_notice = false;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_item_picker(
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
            TextEdit::singleline(&mut self.item_query)
                .hint_text(t.recipe_search_name)
                .desired_width(ui.available_width()),
        );
        ui.add(
            Label::new(
                RichText::new(t.lt_item_hint)
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );
        let needle = crate::item_names::normalize(&self.item_query);
        let mut ids = HashSet::new();
        let mut matches: Vec<_> = registry
            .entries
            .iter()
            .filter_map(|entry| {
                let allowed = matches!(entry.kind, ResourceKind::Item | ResourceKind::Block)
                    || entry.kind == ResourceKind::Tag
                        && entry.tag_registry.as_deref() == Some("item");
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
        let can_add = self.selected_id.is_some();
        let mut picked_id = None;
        ScrollArea::vertical()
            .id_salt(("loot_item_picker", &needle))
            .max_height((max_height - 76.).max(80.))
            .show_rows(ui, 48., matches.len(), |ui, range| {
                for index in range {
                    let entry = matches[index].1;
                    visible_items.push(entry.id.clone());
                    let icon = self.textures.get(&entry.id).and_then(Option::as_ref);
                    let clicked = ui
                        .add_enabled_ui(can_add, |ui| {
                            item_pick_row(ui, t, entry, &project.files, icon, false, 34., 48.)
                                .clicked()
                        })
                        .inner;
                    if clicked {
                        picked_id = Some(entry.id.clone());
                    }
                }
            });
        if let Some(id) = picked_id
            && let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&self.raw_json)
        {
            if value
                .get("pools")
                .and_then(serde_json::Value::as_array)
                .is_none_or(Vec::is_empty)
            {
                self.selected_pool = loot_tables::add_pool(&mut value);
            }
            if loot_tables::add_item_entry(&mut value, self.selected_pool, &id)
                && let Ok(json) = serde_json::to_string_pretty(&value)
            {
                self.raw_json = json;
                self.dirty = true;
                self.saved_notice = false;
            }
        }
    }
}

fn project_root(project: &Project) -> Option<PathBuf> {
    project
        .prism_game
        .as_ref()
        .or_else(|| project.snapshot.as_ref().map(|_| &project.source))
        .cloned()
}

fn find_resource<'a>(registry: &'a Registry, id: &str) -> Option<&'a Entry> {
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

fn int_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: i64,
    bounds: std::ops::RangeInclusive<i64>,
    width: f32,
    hint: &str,
) -> Option<i64> {
    let min = *bounds.start();
    let max = *bounds.end();
    let mut text = drafts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| value.to_string());
    let resp = ui
        .add_sized(
            vec2(width, 28.),
            TextEdit::singleline(&mut text)
                .id(key)
                .horizontal_align(Align::Center)
                .vertical_align(Align::Center)
                .char_limit(7),
        )
        .on_hover_text(hint);
    let mut updated = None;
    if resp.changed() {
        let filtered: String = text.chars().filter(char::is_ascii_digit).collect();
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

fn pct_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: f64,
    width: f32,
    hint: &str,
) -> Option<f64> {
    let mut text = drafts.get(&key).cloned().unwrap_or_else(|| {
        if (value - value.round()).abs() < 1e-6 {
            format!("{value:.0}")
        } else {
            format!("{value:.1}")
        }
    });
    let resp = ui
        .add_sized(
            vec2(width, 28.),
            TextEdit::singleline(&mut text)
                .horizontal_align(Align::Center)
                .vertical_align(Align::Center)
                .char_limit(6),
        )
        .on_hover_text(hint);
    let clean = |raw: &str| -> String {
        let mut dot_seen = false;
        raw.chars()
            .filter_map(|c| match c {
                '0'..='9' => Some(c),
                '.' | ',' if !dot_seen => {
                    dot_seen = true;
                    Some('.')
                }
                _ => None,
            })
            .collect()
    };
    let mut updated = None;
    if resp.changed() {
        let filtered = clean(&text);
        drafts.insert(key, filtered.clone());
        if let Ok(parsed) = filtered.parse::<f64>() {
            updated = Some(parsed.clamp(0.0, 100.0));
        }
    } else if resp.lost_focus() {
        if let Some(draft) = drafts.remove(&key)
            && let Ok(parsed) = draft.parse::<f64>()
        {
            let clamped = parsed.clamp(0.0, 100.0);
            if (clamped - value).abs() > 1e-6 {
                updated = Some(clamped);
            }
        }
    } else if !resp.has_focus() {
        drafts.remove(&key);
    }
    updated
}

#[allow(clippy::too_many_arguments)]
fn entry_controls(
    ui: &mut Ui,
    t: &Text,
    drafts: &mut HashMap<Id, String>,
    value: &mut serde_json::Value,
    pool_idx: usize,
    entry_idx: usize,
    weight: i64,
    cmin: i64,
    cmax: i64,
    pct: f64,
    has_count: bool,
    changed: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            ui.add(Label::new(
                RichText::new(t.lt_weight)
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            ))
            .on_hover_text(t.lt_weight_hint);
            if let Some(w) = int_field(
                ui,
                drafts,
                Id::new(("entry_weight", pool_idx, entry_idx)),
                weight,
                1..=100_000,
                50.,
                t.lt_weight_hint,
            ) {
                *changed |= loot_tables::set_entry_weight(value, pool_idx, entry_idx, w);
            }
        });
        if has_count {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                ui.add(Label::new(
                    RichText::new(t.lt_count_range)
                        .size(11.5)
                        .color(ui.visuals().weak_text_color()),
                ))
                .on_hover_text(t.lt_count_hint);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    if let Some(min_val) = int_field(
                        ui,
                        drafts,
                        Id::new(("entry_cmin", pool_idx, entry_idx)),
                        cmin,
                        0..=1000,
                        44.,
                        t.lt_count_hint,
                    ) {
                        *changed |= loot_tables::set_entry_count(
                            value,
                            pool_idx,
                            entry_idx,
                            min_val,
                            cmax.max(min_val),
                        );
                    }
                    ui.weak("–");
                    if let Some(max_val) = int_field(
                        ui,
                        drafts,
                        Id::new(("entry_cmax", pool_idx, entry_idx)),
                        cmax,
                        0..=1000,
                        44.,
                        t.lt_count_hint,
                    ) {
                        *changed |= loot_tables::set_entry_count(
                            value,
                            pool_idx,
                            entry_idx,
                            cmin.min(max_val),
                            max_val,
                        );
                    }
                });
            });
        }
        ui.vertical(|ui| {
            ui.add_space(17.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                ui.add(Label::new(
                    RichText::new(format!("{pct:.0}%"))
                        .size(12.5)
                        .color(design::ACCENT),
                ))
                .on_hover_text(t.lt_weight_hint);
                if ui
                    .small_button("×")
                    .on_hover_text(t.recipe_remove)
                    .clicked()
                    && loot_tables::remove_entry(value, pool_idx, entry_idx)
                {
                    *changed = true;
                    drafts.clear();
                }
            });
        });
    });
}

fn entry_icon(ui: &mut Ui, tex: Option<&TextureHandle>, is_tag: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
    let painter = ui.painter_at(rect);
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(rect, 4, ui.visuals().extreme_bg_color);
        if is_tag {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "#",
                FontId::monospace(15.),
                ui.visuals().weak_text_color(),
            );
        }
    }
}

fn table_pick_row(ui: &mut Ui, id: &str, title: &str, subtitle: &str, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            true,
            selected,
            format!("{title} · {id}"),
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
    for (value, size, color, y) in [
        (title, 13.5, ui.visuals().text_color(), rect.top() + 5.),
        (
            subtitle,
            11.,
            ui.visuals().weak_text_color(),
            rect.top() + 22.,
        ),
    ] {
        let mut job =
            text::LayoutJob::simple_singleline(value.to_owned(), FontId::proportional(size), color);
        job.wrap.max_width = (rect.width() - 16.).max(0.);
        job.wrap.max_rows = 1;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        painter.galley(pos2(rect.left() + 8., y), galley, color);
    }
    response.on_hover_text(format!("{title}\n{id}"))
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
    fn loot_table_modal_edits_and_saves_table_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let jar = File::create(root.join("minecraft/mods/ecologics-test.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        let opts = SimpleFileOptions::default();
        zip.start_file("META-INF/neoforge.mods.toml", opts)?;
        zip.write_all(
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"ecologics\"\ndisplayName=\"Ecologics\"\n",
        )?;
        zip.start_file("data/ecologics/loot_table/entities/coconut_crab.json", opts)?;
        zip.write_all(
            br#"{"type":"minecraft:entity","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"ecologics:crab_claw","weight":7}]}]}"#,
        )?;
        zip.start_file("assets/ecologics/items/crab_claw.json", opts)?;
        zip.write_all(b"{}")?;
        zip.start_file("assets/ecologics/lang/en_us.json", opts)?;
        zip.write_all(
            br#"{"item.ecologics.crab_claw":"Crab Claw","entity.ecologics.coconut_crab":"Coconut Crab"}"#,
        )?;
        zip.start_file("assets/ecologics/lang/ru_ru.json", opts)?;
        zip.write_all(
            r#"{"item.ecologics.crab_claw":"Клешня краба","entity.ecologics.coconut_crab":"Кокосовый краб"}"#
                .as_bytes(),
        )?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;
        let registry = registry::build(
            &root.join("minecraft"),
            None,
            None,
            &["mods/ecologics-test.jar".into()],
        );

        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1200., 740.), true)] {
                let context = Context::default();
                design::apply_theme(&context, light);
                let mut view = LootTableView::default();
                let frame = |view: &mut LootTableView, events| {
                    context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            let _ = view.show(ctx, text, &project, Some(&registry), false);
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
                let click = |view: &mut LootTableView, point: Pos2| {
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

                view.table_query = if language == Language::Russian {
                    "краб".into()
                } else {
                    "crab".into()
                };
                frame(&mut view, vec![]);
                let output = frame(&mut view, vec![]);
                let expected_table = if language == Language::Russian {
                    "Кокосовый краб"
                } else {
                    "Coconut Crab"
                };
                let row = position(&output, expected_table).unwrap();
                click(&mut view, row);

                let expected_item = if language == Language::Russian {
                    "Клешня краба"
                } else {
                    "Crab Claw"
                };
                let start = std::time::Instant::now();
                let mut loaded = false;
                while start.elapsed() < Duration::from_secs(3) {
                    let output = frame(&mut view, vec![]);
                    if position(&output, expected_item).is_some() {
                        loaded = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                assert!(loaded, "loot table pool and localized item should render");

                let mut output = frame(&mut view, vec![]);
                for _ in 0..8 {
                    if position(&output, text.lt_add_pool).is_some()
                        && position(&output, "7").is_some()
                    {
                        break;
                    }
                    let target = position(&output, text.lt_mobs)
                        .or_else(|| position(&output, expected_item))
                        .unwrap_or(pos2(size.x * 0.5, size.y * 0.5));
                    let _ = frame(
                        &mut view,
                        vec![
                            Event::PointerMoved(target),
                            Event::MouseWheel {
                                unit: MouseWheelUnit::Point,
                                delta: vec2(0., -60.),
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                    output = frame(&mut view, vec![]);
                }
                let weight_pos = position(&output, "7").unwrap_or_else(|| {
                    panic!(
                        "weight input not visible (russian={}) at {size:?}",
                        text.russian
                    )
                });
                click(&mut view, weight_pos);
                frame(
                    &mut view,
                    vec![
                        Event::Key {
                            key: Key::Backspace,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        },
                        Event::Key {
                            key: Key::Delete,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        },
                        Event::Text("42".into()),
                    ],
                );
                assert!(view.raw_json.contains("42"));

                let add_pool = position(&output, text.lt_add_pool).unwrap_or_else(|| {
                    panic!(
                        "lt_add_pool not visible (russian={}) at {size:?}",
                        text.russian
                    )
                });
                click(&mut view, add_pool);
                assert!(view.dirty);

                if cfg!(windows) && size.x >= 1000. {
                    let output = frame(&mut view, vec![]);
                    let save_pos = position(&output, text.lt_save).unwrap();
                    click(&mut view, save_pos);
                    let start = std::time::Instant::now();
                    while start.elapsed() < Duration::from_secs(3) {
                        let _ = frame(&mut view, vec![]);
                        if view
                            .overrides
                            .contains_key("ecologics:entities/coconut_crab")
                            && view.saving.is_none()
                        {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    let rel = view
                        .overrides
                        .get("ecologics:entities/coconut_crab")
                        .cloned()
                        .expect("override saved");
                    assert!(root.join("minecraft").join(&rel).exists());

                    let output = frame(&mut view, vec![]);
                    let revert_pos = position(&output, text.lt_revert).unwrap();
                    click(&mut view, revert_pos);
                    let start = std::time::Instant::now();
                    while start.elapsed() < Duration::from_secs(3) {
                        let _ = frame(&mut view, vec![]);
                        if !view
                            .overrides
                            .contains_key("ecologics:entities/coconut_crab")
                            && view.removing.is_none()
                            && view.loading.is_none()
                        {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    assert!(
                        !view
                            .overrides
                            .contains_key("ecologics:entities/coconut_crab")
                    );
                    assert!(!root.join("minecraft").join(&rel).exists());
                    assert!(view.raw_json.contains(": 7"));
                }
            }
        }
        Ok(())
    }
}
