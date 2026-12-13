use crate::{
    design, gameplay,
    locale::Text,
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::item_pick_row,
    registry::{self, Entry, Kind as ResourceKind, Registry},
    trades::{
        self, BUILTIN_PROFESSIONS, LevelRule, ProfessionTrades, TradeCost, TradeOffer,
        WANDERING_TRADER_ID,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotKind {
    CostA,
    CostB,
    Output,
}

#[derive(Clone, PartialEq, Eq)]
struct ActiveSlot {
    profession: String,
    level: u8,
    trade_idx: usize,
    kind: SlotKind,
}

pub struct TradeView {
    loaded_root: Option<PathBuf>,
    loading: Option<Receiver<io::Result<Vec<ProfessionTrades>>>>,
    saving: Option<Receiver<io::Result<Option<String>>>>,
    entries: Vec<ProfessionTrades>,
    selected_prof: String,
    new_prof_id: String,
    active_slot: Option<ActiveSlot>,
    item_query: String,
    num_drafts: HashMap<Id, String>,
    dirty: bool,
    saved_notice: bool,
    error: Option<String>,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl Default for TradeView {
    fn default() -> Self {
        Self {
            loaded_root: None,
            loading: None,
            saving: None,
            entries: Vec::new(),
            selected_prof: "minecraft:armorer".to_owned(),
            new_prof_id: String::new(),
            active_slot: None,
            item_query: String::new(),
            num_drafts: HashMap::new(),
            dirty: false,
            saved_notice: false,
            error: None,
            textures: HashMap::new(),
            icons: None,
        }
    }
}

impl TradeView {
    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.loading = None;
    }

    fn poll(&mut self, ctx: &Context) -> Option<Action> {
        let mut action = None;
        if let Some(receiver) = &self.loading {
            match receiver.try_recv() {
                Ok(Ok(entries)) => {
                    self.loading = None;
                    self.entries = entries;
                    self.num_drafts.clear();
                    self.dirty = false;
                    self.saved_notice = false;
                    self.error = None;
                }
                Ok(Err(error)) => {
                    self.loading = None;
                    self.error = Some(error.to_string());
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.error = Some(String::new());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.saving {
            match receiver.try_recv() {
                Ok(Ok(_saved_rel)) => {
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
                                format!("modklin trade {id}"),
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

    fn ensure_loaded(&mut self, ctx: &Context, root: &PathBuf) {
        if self.loaded_root.as_ref() == Some(root) || self.loading.is_some() {
            return;
        }
        self.loaded_root = Some(root.clone());
        self.error = None;
        let path = root.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.loading = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(trades::load(&path));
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
        if let Some(root_path) = &root {
            self.ensure_loaded(ctx, root_path);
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
        let writable = project.prism_game.is_some() && cfg!(windows);
        let has_mods = gameplay::has_mod(project, "kubejs") && gameplay::has_mod(project, "morejs");

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("villager_trades_dialog");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - 32.);
                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.gp_villagers).size(16.));
                    if self.loading.is_some() || self.saving.is_some() {
                        ui.spinner();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t.config_close).clicked() {
                            action = Some(Action::Close);
                        }
                    });
                });
                ui.separator();

                let body_height = (height - 116.).max(140.);
                let mut visible_items = Vec::new();
                ui.scope(|ui| {
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    let wide = ui.available_width() >= 820.;
                    if wide {
                        let avail = ui.available_width();
                        let left_w = (avail * 0.21).clamp(220., 360.);
                        let right_w = (avail * 0.25).clamp(250., 440.);
                        let center_w = (avail - left_w - right_w - 24.).max(320.);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(left_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(left_w);
                                    self.show_professions(ui, t, body_height);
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
                            .id_salt("trades_dialog_narrow")
                            .max_height(body_height)
                            .show(ui, |ui| {
                                self.show_professions(ui, t, 170.);
                                ui.separator();
                                self.show_editor(ui, t, registry, &mut visible_items, 280.);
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
                    ui.weak(t.vt_saved);
                }
                if !has_mods {
                    ui.colored_label(ui.visuals().warn_fg_color, t.vt_no_mods);
                }
                ui.add(
                    Label::new(
                        RichText::new(t.vt_original_note)
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                ui.add_space(4.);
                let save_enabled = writable
                    && root.is_some()
                    && self.dirty
                    && self.saving.is_none()
                    && self.loading.is_none();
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
                        let entries = self.entries.clone();
                        let ctx = ctx.clone();
                        let (sender, receiver) = mpsc::channel();
                        self.saving = Some(receiver);
                        self.saved_notice = false;
                        self.error = None;
                        std::thread::spawn(move || {
                            let res = trades::save(&root_path, &entries);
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

    fn show_professions(&mut self, ui: &mut Ui, t: &Text, max_height: f32) {
        let mut prof_ids: Vec<String> = BUILTIN_PROFESSIONS
            .iter()
            .map(|p| p.id.to_owned())
            .collect();
        for entry in &self.entries {
            if !prof_ids.iter().any(|id| id == &entry.profession) {
                prof_ids.push(entry.profession.clone());
            }
        }
        if !prof_ids.iter().any(|id| id == &self.selected_prof) {
            prof_ids.push(self.selected_prof.clone());
        }

        let list_h = (max_height - 36.).max(80.);
        ScrollArea::vertical()
            .id_salt("trade_professions_list")
            .max_height(list_h)
            .show(ui, |ui| {
                for prof_id in &prof_ids {
                    let selected = &self.selected_prof == prof_id;
                    let edited = self.entries.iter().any(|entry| {
                        &entry.profession == prof_id
                            && entry
                                .levels
                                .iter()
                                .any(|lvl| lvl.remove_original || !lvl.trades.is_empty())
                    });
                    let name = trades::profession_display_name(prof_id, t.russian);
                    let caption = if edited {
                        format!("● {name}")
                    } else {
                        name.to_owned()
                    };
                    if profession_row(ui, prof_id, &caption, selected).clicked() {
                        self.selected_prof = prof_id.clone();
                    }
                }
            });

        ui.add_space(4.);
        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 32.).max(80.);
            ui.add(
                TextEdit::singleline(&mut self.new_prof_id)
                    .hint_text(t.vt_new_prof_hint)
                    .desired_width(input_w),
            );
            let candidate = self.new_prof_id.trim();
            if ui
                .add_enabled(trades::valid_profession(candidate), Button::new("+"))
                .clicked()
            {
                let id = candidate.to_owned();
                self.selected_prof = id;
                self.new_prof_id.clear();
            }
        });
    }

    fn show_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        let prof_id = self.selected_prof.clone();
        let prof_name = trades::profession_display_name(&prof_id, t.russian);
        ui.strong(RichText::new(prof_name).size(15.));
        ui.weak(&prof_id);
        ui.add_space(8.);

        let levels: &[(u8, &str)] = if prof_id == WANDERING_TRADER_ID {
            &[(1, t.vt_trader_common), (2, t.vt_trader_rare)]
        } else {
            &[
                (1, t.vt_level_novice),
                (2, t.vt_level_apprentice),
                (3, t.vt_level_journeyman),
                (4, t.vt_level_expert),
                (5, t.vt_level_master),
            ]
        };

        let mut changed = false;
        let drafts = &mut self.num_drafts;
        let prof_idx = self.entries.iter().position(|p| p.profession == prof_id);
        let mut prof_copy = prof_idx
            .map(|idx| self.entries[idx].clone())
            .unwrap_or_else(|| ProfessionTrades {
                profession: prof_id.clone(),
                levels: Vec::new(),
            });

        ScrollArea::vertical()
            .id_salt(("trade_levels", &prof_id))
            .max_height((max_height - 52.).max(100.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for &(level_num, level_name) in levels {
                    let lvl_idx = prof_copy.levels.iter().position(|l| l.level == level_num);
                    let mut rule = lvl_idx
                        .map(|idx| prof_copy.levels[idx].clone())
                        .unwrap_or_else(|| LevelRule {
                            level: level_num,
                            remove_original: false,
                            trades: Vec::new(),
                        });
                    let mut rule_changed = false;
                    let border = if ui.visuals().dark_mode {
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
                                ui.strong(level_name);
                                ui.add_space(8.);
                                if ui
                                    .checkbox(&mut rule.remove_original, t.vt_remove_original)
                                    .changed()
                                {
                                    rule_changed = true;
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.button(t.vt_add_trade).clicked() {
                                        let new_idx = rule.trades.len();
                                        rule.trades.push(TradeOffer::default());
                                        self.active_slot = Some(ActiveSlot {
                                            profession: prof_id.clone(),
                                            level: level_num,
                                            trade_idx: new_idx,
                                            kind: SlotKind::Output,
                                        });
                                        rule_changed = true;
                                    }
                                });
                            });

                            if !rule.trades.is_empty() {
                                ui.add_space(6.);
                                ui.separator();
                                ui.add_space(6.);
                            }
                            let trade_len = rule.trades.len();
                            let mut remove_trade_idx = None;
                            for (trade_idx, offer) in rule.trades.iter_mut().enumerate() {
                                ui.push_id((level_num, trade_idx), |ui| {
                                    if !offer.cost_a.id.is_empty() {
                                        visible_items.push(offer.cost_a.id.clone());
                                    }
                                    if let Some(cost_b) = &offer.cost_b
                                        && !cost_b.id.is_empty()
                                    {
                                        visible_items.push(cost_b.id.clone());
                                    }
                                    if !offer.output_id.is_empty() {
                                        visible_items.push(offer.output_id.clone());
                                    }

                                    ui.horizontal_wrapped(|ui| {
                                        let slot_a = ActiveSlot {
                                            profession: prof_id.clone(),
                                            level: level_num,
                                            trade_idx,
                                            kind: SlotKind::CostA,
                                        };
                                        let active_a = self.active_slot.as_ref() == Some(&slot_a);
                                        if trade_slot_box(
                                            ui,
                                            registry,
                                            &self.textures,
                                            &offer.cost_a.id,
                                            t.vt_cost_label,
                                            active_a,
                                            t.russian,
                                        )
                                        .clicked()
                                        {
                                            self.active_slot = Some(slot_a);
                                        }
                                        count_pair(
                                            ui,
                                            t,
                                            drafts,
                                            Id::new(("cost_a", level_num, trade_idx)),
                                            &mut offer.cost_a,
                                            &mut rule_changed,
                                        );
                                        ui.add(Label::new(RichText::new("›").size(16.)));
                                        let slot_out = ActiveSlot {
                                            profession: prof_id.clone(),
                                            level: level_num,
                                            trade_idx,
                                            kind: SlotKind::Output,
                                        };
                                        let active_out =
                                            self.active_slot.as_ref() == Some(&slot_out);
                                        if trade_slot_box(
                                            ui,
                                            registry,
                                            &self.textures,
                                            &offer.output_id,
                                            t.vt_output_placeholder,
                                            active_out,
                                            t.russian,
                                        )
                                        .clicked()
                                        {
                                            self.active_slot = Some(slot_out);
                                        }
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 3.;
                                            ui.add(Label::new(
                                                RichText::new(t.vt_count_label)
                                                    .size(11.)
                                                    .color(ui.visuals().weak_text_color()),
                                            ));
                                            if let Some(cnt) = int_field(
                                                ui,
                                                drafts,
                                                Id::new(("out_cnt", level_num, trade_idx)),
                                                offer.output_count,
                                                1..=64,
                                                48.,
                                            ) {
                                                offer.output_count = cnt;
                                                rule_changed = true;
                                            }
                                        });
                                    });

                                    ui.add_space(6.);
                                    if let Some(cost_b) = &mut offer.cost_b {
                                        let mut clear_b = false;
                                        ui.horizontal_wrapped(|ui| {
                                            let slot_b = ActiveSlot {
                                                profession: prof_id.clone(),
                                                level: level_num,
                                                trade_idx,
                                                kind: SlotKind::CostB,
                                            };
                                            let active_b =
                                                self.active_slot.as_ref() == Some(&slot_b);
                                            if trade_slot_box(
                                                ui,
                                                registry,
                                                &self.textures,
                                                &cost_b.id,
                                                t.vt_cost_label,
                                                active_b,
                                                t.russian,
                                            )
                                            .clicked()
                                            {
                                                self.active_slot = Some(slot_b);
                                            }
                                            count_pair(
                                                ui,
                                                t,
                                                drafts,
                                                Id::new(("cost_b", level_num, trade_idx)),
                                                cost_b,
                                                &mut rule_changed,
                                            );
                                            if ui
                                                .small_button("×")
                                                .on_hover_text(t.recipe_remove)
                                                .clicked()
                                            {
                                                clear_b = true;
                                            }
                                        });
                                        if clear_b {
                                            offer.cost_b = None;
                                            rule_changed = true;
                                        }
                                    } else if ui.button(t.vt_add_second_cost).clicked() {
                                        offer.cost_b = Some(TradeCost::default());
                                        self.active_slot = Some(ActiveSlot {
                                            profession: prof_id.clone(),
                                            level: level_num,
                                            trade_idx,
                                            kind: SlotKind::CostB,
                                        });
                                        rule_changed = true;
                                    }

                                    ui.add_space(6.);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.;
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 3.;
                                            ui.add(Label::new(
                                                RichText::new(t.vt_uses_label)
                                                    .size(11.)
                                                    .color(ui.visuals().weak_text_color()),
                                            ));
                                            if let Some(uses) = int_field(
                                                ui,
                                                drafts,
                                                Id::new(("uses", level_num, trade_idx)),
                                                offer.max_uses,
                                                1..=999,
                                                54.,
                                            ) {
                                                offer.max_uses = uses;
                                                rule_changed = true;
                                            }
                                        });
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 3.;
                                            ui.add(Label::new(
                                                RichText::new(t.vt_xp_label)
                                                    .size(11.)
                                                    .color(ui.visuals().weak_text_color()),
                                            ));
                                            if let Some(xp) = int_field(
                                                ui,
                                                drafts,
                                                Id::new(("xp", level_num, trade_idx)),
                                                offer.xp,
                                                0..=999,
                                                50.,
                                            ) {
                                                offer.xp = xp;
                                                rule_changed = true;
                                            }
                                        });
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 3.;
                                            ui.add(Label::new(
                                                RichText::new(t.vt_price_mult_label)
                                                    .size(11.)
                                                    .color(ui.visuals().weak_text_color()),
                                            ));
                                            if let Some(mult) = float_field(
                                                ui,
                                                drafts,
                                                Id::new(("mult", level_num, trade_idx)),
                                                offer.price_multiplier,
                                                62.,
                                            ) {
                                                offer.price_multiplier = mult;
                                                rule_changed = true;
                                            }
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button("×")
                                                    .on_hover_text(t.recipe_remove)
                                                    .clicked()
                                                {
                                                    remove_trade_idx = Some(trade_idx);
                                                }
                                            },
                                        );
                                    });
                                });
                                if trade_idx + 1 < trade_len {
                                    ui.add_space(6.);
                                    ui.separator();
                                    ui.add_space(6.);
                                }
                            }
                            if let Some(rm_idx) = remove_trade_idx {
                                rule.trades.remove(rm_idx);
                                drafts.clear();
                                self.active_slot = None;
                                rule_changed = true;
                            }
                        });
                    if rule_changed {
                        if let Some(pos) = lvl_idx {
                            if !rule.remove_original && rule.trades.is_empty() {
                                prof_copy.levels.remove(pos);
                            } else {
                                prof_copy.levels[pos] = rule;
                            }
                        } else if rule.remove_original || !rule.trades.is_empty() {
                            prof_copy.levels.push(rule);
                        }
                        changed = true;
                    }
                    ui.add_space(6.);
                }
            });

        if changed {
            if let Some(idx) = prof_idx {
                if prof_copy.levels.is_empty() {
                    self.entries.remove(idx);
                } else {
                    self.entries[idx] = prof_copy;
                }
            } else if !prof_copy.levels.is_empty() {
                self.entries.push(prof_copy);
            }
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
                RichText::new(t.vt_pick_hint)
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
        let mut picked_id = None;
        let has_slot = self.active_slot.is_some();
        ScrollArea::vertical()
            .id_salt(("trade_item_picker", &needle))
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
                        picked_id = Some(entry.id.clone());
                    }
                }
            });
        if let (Some(id), Some(slot)) = (picked_id, &self.active_slot)
            && let Some(prof) = self
                .entries
                .iter_mut()
                .find(|p| p.profession == slot.profession)
            && let Some(lvl) = prof.levels.iter_mut().find(|l| l.level == slot.level)
            && let Some(offer) = lvl.trades.get_mut(slot.trade_idx)
        {
            match slot.kind {
                SlotKind::CostA => offer.cost_a.id = id,
                SlotKind::CostB => {
                    if let Some(cost_b) = &mut offer.cost_b {
                        cost_b.id = id;
                    }
                }
                SlotKind::Output => offer.output_id = id,
            }
            self.dirty = true;
            self.saved_notice = false;
        }
    }
}

fn count_pair(
    ui: &mut Ui,
    t: &Text,
    drafts: &mut HashMap<Id, String>,
    key_prefix: Id,
    cost: &mut TradeCost,
    changed: &mut bool,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.add(Label::new(
            RichText::new(t.vt_count_label)
                .size(11.)
                .color(ui.visuals().weak_text_color()),
        ));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if let Some(min_val) =
                int_field(ui, drafts, key_prefix.with("min"), cost.min, 1..=64, 42.)
            {
                cost.min = min_val;
                cost.max = cost.max.max(min_val);
                *changed = true;
            }
            ui.weak("–");
            if let Some(max_val) =
                int_field(ui, drafts, key_prefix.with("max"), cost.max, 1..=64, 42.)
            {
                cost.max = max_val;
                cost.min = cost.min.min(max_val);
                *changed = true;
            }
        });
    });
}

fn trade_slot_box(
    ui: &mut Ui,
    registry: Option<&Registry>,
    textures: &HashMap<String, Option<TextureHandle>>,
    item_id: &str,
    placeholder: &str,
    active: bool,
    russian: bool,
) -> Response {
    let slot_w = 190.;
    let slot_h = 44.;
    let (rect, response) = ui.allocate_exact_size(vec2(slot_w, slot_h), Sense::click());
    let bg = if active || response.hovered() {
        ui.visuals().widgets.hovered.weak_bg_fill
    } else {
        ui.visuals().extreme_bg_color
    };
    let stroke = if active {
        Stroke::new(1.2_f32, design::ACCENT)
    } else {
        Stroke::new(
            1.0_f32,
            if ui.visuals().dark_mode {
                Color32::from_white_alpha(26)
            } else {
                Color32::from_black_alpha(26)
            },
        )
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, 6, bg, stroke, StrokeKind::Inside);

    let icon_rect = Rect::from_min_size(rect.left_top() + vec2(6., 6.), Vec2::splat(32.));
    let tex = (!item_id.is_empty())
        .then(|| textures.get(item_id).and_then(Option::as_ref))
        .flatten();
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            icon_rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(icon_rect, 4, ui.visuals().faint_bg_color);
        if item_id.is_empty() {
            painter.text(
                icon_rect.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(15.),
                ui.visuals().weak_text_color(),
            );
        } else if item_id.starts_with('#') {
            painter.text(
                icon_rect.center(),
                Align2::CENTER_CENTER,
                "#",
                FontId::monospace(14.),
                ui.visuals().weak_text_color(),
            );
        }
    }

    let title = if item_id.is_empty() {
        placeholder.to_owned()
    } else {
        registry
            .and_then(|reg| find_resource(reg, item_id))
            .map_or_else(
                || item_id.to_owned(),
                |entry| entry.display_name(russian).to_owned(),
            )
    };
    let sub = if item_id.is_empty() {
        placeholder
    } else {
        item_id
    };
    let left_x = rect.left() + 44.;
    for (text_val, size, color, y) in [
        (
            title.as_str(),
            13.,
            ui.visuals().text_color(),
            rect.top() + 6.,
        ),
        (sub, 10.5, ui.visuals().weak_text_color(), rect.top() + 23.),
    ] {
        let mut job = text::LayoutJob::simple_singleline(
            text_val.to_owned(),
            FontId::proportional(size),
            color,
        );
        job.wrap.max_width = (rect.width() - 50.).max(0.);
        job.wrap.max_rows = 1;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        painter.galley(pos2(left_x, y), galley, color);
    }
    response.on_hover_text(if item_id.is_empty() {
        placeholder
    } else {
        item_id
    })
}

fn profession_row(ui: &mut Ui, id: &str, caption: &str, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, caption));
    let painter = ui.painter_at(rect);
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 6, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if selected || response.has_focus() {
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0., 4.), vec2(2., 20.)),
            1,
            design::ACCENT,
        );
    }
    let mut job = text::LayoutJob::simple_singleline(
        caption.to_owned(),
        FontId::proportional(13.),
        ui.visuals().text_color(),
    );
    job.wrap.max_width = (rect.width() - 14.).max(0.);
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

fn float_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: f64,
    width: f32,
) -> Option<f64> {
    let mut text = drafts.get(&key).cloned().unwrap_or_else(|| {
        if (value - value.round()).abs() < 1e-6 {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
        }
    });
    let resp = ui.add_sized(
        vec2(width, 28.),
        TextEdit::singleline(&mut text)
            .id(key)
            .horizontal_align(Align::Center)
            .vertical_align(Align::Center)
            .char_limit(6),
    );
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
            updated = Some(parsed.clamp(0.0, 10.0));
        }
    } else if resp.lost_focus() {
        if let Some(draft) = drafts.remove(&key)
            && let Ok(parsed) = draft.parse::<f64>()
        {
            let clamped = parsed.clamp(0.0, 10.0);
            if (clamped - value).abs() > 1e-6 {
                updated = Some(clamped);
            }
        }
    } else if !resp.has_focus() {
        drafts.remove(&key);
    }
    updated
}

fn find_resource<'a>(registry: &'a Registry, id: &str) -> Option<&'a Entry> {
    let bare = id.strip_prefix('#').unwrap_or(id);
    if id.starts_with('#') {
        let index = registry
            .entries
            .binary_search_by(|entry| (entry.kind, entry.id.as_str()).cmp(&(ResourceKind::Tag, id)))
            .ok()?;
        return registry.entries.get(index);
    }
    [ResourceKind::Item, ResourceKind::Block]
        .into_iter()
        .find_map(|kind| {
            let index = registry
                .entries
                .binary_search_by(|entry| (entry.kind, entry.id.as_str()).cmp(&(kind, bare)))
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
    fn trade_modal_adds_picks_and_saves_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let jar = File::create(root.join("minecraft/mods/morejs-test.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        let opts = SimpleFileOptions::default();
        zip.start_file("META-INF/neoforge.mods.toml", opts)?;
        zip.write_all(
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"kubejs\"\ndisplayName=\"KubeJS\"\n[[mods]]\nmodId=\"morejs\"\ndisplayName=\"MoreJS\"\n",
        )?;
        zip.start_file("assets/minecraft/items/emerald.json", opts)?;
        zip.write_all(b"{}")?;
        zip.start_file("assets/minecraft/items/diamond.json", opts)?;
        zip.write_all(b"{}")?;
        zip.start_file("assets/minecraft/lang/en_us.json", opts)?;
        zip.write_all(
            br#"{"item.minecraft.emerald":"Emerald","item.minecraft.diamond":"Diamond"}"#,
        )?;
        zip.start_file("assets/minecraft/lang/ru_ru.json", opts)?;
        zip.write_all(
            r#"{"item.minecraft.emerald":"Изумруд","item.minecraft.diamond":"Алмаз"}"#.as_bytes(),
        )?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;
        let registry = registry::build(
            &root.join("minecraft"),
            None,
            None,
            &["mods/morejs-test.jar".into()],
        );

        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1200., 740.), true)] {
                let context = Context::default();
                design::apply_theme(&context, light);
                let mut view = TradeView::default();
                let frame = |view: &mut TradeView, events| {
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
                let click = |view: &mut TradeView, point: Pos2| {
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
                    if view.loading.is_none() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }

                let mut output = frame(&mut view, vec![]);
                for _ in 0..6 {
                    if position(&output, text.vt_add_trade).is_some() {
                        break;
                    }
                    let target = position(&output, text.vt_level_novice)
                        .unwrap_or(pos2(size.x * 0.5, size.y * 0.5));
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
                let add_btn = position(&output, text.vt_add_trade).unwrap();
                click(&mut view, add_btn);
                assert!(view.dirty);
                assert!(view.active_slot.is_some());

                if cfg!(windows) && size.x >= 1000. {
                    let output = frame(&mut view, vec![]);
                    let diamond_label = if language == Language::Russian {
                        "Алмаз"
                    } else {
                        "Diamond"
                    };
                    let diamond = position(&output, diamond_label).unwrap();
                    click(&mut view, diamond);
                    assert_eq!(
                        view.entries[0].levels[0].trades[0].output_id,
                        "minecraft:diamond"
                    );

                    let output = frame(&mut view, vec![]);
                    let save_pos = position(&output, text.lt_save).unwrap();
                    click(&mut view, save_pos);
                    let start = std::time::Instant::now();
                    while start.elapsed() < Duration::from_secs(3) {
                        let _ = frame(&mut view, vec![]);
                        if view.saving.is_none() && !view.dirty {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    let script_path = root.join("minecraft").join(trades::SCRIPT_REL);
                    assert!(script_path.exists());
                    fs::remove_file(script_path)?;
                }
            }
        }
        Ok(())
    }
}
