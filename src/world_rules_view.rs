use crate::{
    design,
    locale::Text,
    loot_tables::{self, SaveMode},
    project::Project,
    world_rules::{self, ApplyMode, BoolRule, DifficultyOpt, WorldRulesConfig},
};
use eframe::egui::*;
use std::path::PathBuf;

pub enum Action {
    Close,
    Saved,
}

#[derive(Default)]
struct NumericBufs {
    world_border: String,
    players_sleeping: String,
    spawn_radius: String,
    max_cramming: String,
    random_tick: String,
}

impl NumericBufs {
    fn from_config(cfg: &WorldRulesConfig) -> Self {
        Self {
            world_border: cfg.world_border.map(|v| v.to_string()).unwrap_or_default(),
            players_sleeping: cfg
                .players_sleeping_percentage
                .map(|v| v.to_string())
                .unwrap_or_default(),
            spawn_radius: cfg.spawn_radius.map(|v| v.to_string()).unwrap_or_default(),
            max_cramming: cfg
                .max_entity_cramming
                .map(|v| v.to_string())
                .unwrap_or_default(),
            random_tick: cfg
                .random_tick_speed
                .map(|v| v.to_string())
                .unwrap_or_default(),
        }
    }
}

#[derive(Default)]
pub struct WorldRulesView {
    loaded_root: Option<PathBuf>,
    config: WorldRulesConfig,
    bufs: NumericBufs,
    dirty: bool,
    status: Option<(String, bool)>,
}

impl WorldRulesView {
    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.dirty = false;
        self.status = None;
    }

    fn ensure_loaded(&mut self, project: &Project, root: &PathBuf) {
        if self.loaded_root.as_ref() == Some(root) {
            return;
        }
        let mode = loot_tables::save_mode(project);
        match world_rules::load(root, mode) {
            Ok(cfg) => {
                self.bufs = NumericBufs::from_config(&cfg);
                self.config = cfg;
                self.status = None;
            }
            Err(err) => {
                self.config = WorldRulesConfig::default();
                self.bufs = NumericBufs::default();
                self.status = Some((err.to_string(), true));
            }
        }
        self.loaded_root = Some(root.clone());
        self.dirty = false;
    }

    pub fn show(&mut self, ctx: &Context, t: &Text, project: &Project) -> Option<Action> {
        let root = project
            .prism_game
            .as_ref()
            .unwrap_or(&project.source)
            .clone();
        self.ensure_loaded(project, &root);
        let mode = loot_tables::save_mode(project);
        let mc_version = project.minecraft.as_deref().unwrap_or("1.21.1");
        let mut action = None;

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("world_rules_modal");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((width - 32.).max(320.));
                ui.set_min_height((height - 32.).max(260.));

                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.wr_title).size(16.));
                });
                ui.add_space(8.);

                // Mode toggle bar
                let bar_w = ui.available_width();
                Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .corner_radius(8)
                    .inner_margin(Margin::same(3))
                    .show(ui, |ui| {
                        ui.set_width(bar_w);
                        ui.horizontal(|ui| {
                            if mode_tab(
                                ui,
                                t.wr_mode_once,
                                self.config.apply_mode == ApplyMode::OnceNewWorld,
                            ) {
                                self.config.apply_mode = ApplyMode::OnceNewWorld;
                                self.dirty = true;
                            }
                            if mode_tab(
                                ui,
                                t.wr_mode_every,
                                self.config.apply_mode == ApplyMode::EveryLoad,
                            ) {
                                self.config.apply_mode = ApplyMode::EveryLoad;
                                self.dirty = true;
                            }
                        });
                    });
                ui.add_space(6.);

                let hint = match self.config.apply_mode {
                    ApplyMode::OnceNewWorld => t.wr_hint_once,
                    ApplyMode::EveryLoad => t.wr_hint_every,
                };
                ui.add(
                    Label::new(
                        RichText::new(hint)
                            .size(12.)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                ui.add_space(10.);

                // Difficulty & World Border row
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.weak(RichText::new(t.wr_difficulty).size(11.5));
                        ui.add_space(3.);
                        let mut changed = false;
                        ComboBox::from_id_salt("wr_difficulty_combo")
                            .width(175.)
                            .selected_text(diff_label(t, self.config.difficulty))
                            .show_ui(ui, |ui| {
                                for opt in DifficultyOpt::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut self.config.difficulty,
                                            opt,
                                            diff_label(t, opt),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                        if changed {
                            self.dirty = true;
                        }
                    });
                    ui.add_space(16.);
                    ui.vertical(|ui| {
                        ui.weak(RichText::new(t.wr_world_border).size(11.5));
                        ui.add_space(3.);
                        if edit_opt_i64(
                            ui,
                            &mut self.bufs.world_border,
                            &mut self.config.world_border,
                            t.wr_no_border,
                            175.,
                            1,
                            30_000_000,
                        ) {
                            self.dirty = true;
                        }
                    });
                });

                ui.add_space(10.);
                ui.separator();
                ui.add_space(8.);

                let footer_reserve = if mode == SaveMode::Datapack {
                    112.
                } else {
                    84.
                };
                let scroll_h = (height - 220. - footer_reserve).max(160.);
                ScrollArea::vertical()
                    .id_salt("wr_scroll")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail = ui.available_width();
                        if avail >= 1060. {
                            let gap = 28.;
                            let left_w = ((avail - gap) * 0.63).floor();
                            let right_w = (avail - gap - left_w).max(260.);
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, 0.),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        self.show_player_section(ui, t, true);
                                        ui.add_space(18.);
                                        self.show_mobs_section(ui, t, true);
                                    },
                                );
                                ui.add_space(gap);
                                ui.allocate_ui_with_layout(
                                    vec2(right_w, 0.),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        self.show_world_section(ui, t);
                                        ui.add_space(16.);
                                        self.show_loot_section(ui, t);
                                        ui.add_space(16.);
                                        self.show_chat_section(ui, t);
                                    },
                                );
                            });
                        } else {
                            self.show_player_section(ui, t, false);
                            ui.add_space(14.);
                            self.show_mobs_section(ui, t, false);
                            ui.add_space(14.);
                            self.show_world_section(ui, t);
                            ui.add_space(14.);
                            self.show_loot_section(ui, t);
                            ui.add_space(14.);
                            self.show_chat_section(ui, t);
                        }
                    });

                ui.add_space(8.);
                ui.separator();
                ui.add_space(6.);

                if mode == SaveMode::Datapack {
                    ui.colored_label(ui.visuals().warn_fg_color, t.lt_no_datapack_mod);
                    ui.add_space(4.);
                }

                let changed = self.config.changed_count();
                let dir = world_rules::output_rel_dir(mode);
                ui.add(
                    Label::new(
                        RichText::new(format!(
                            "{}: {changed}. {} {dir}.",
                            t.wr_changed_count, t.wr_footer_note
                        ))
                        .size(11.5)
                        .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                if let Some((msg, is_err)) = &self.status {
                    ui.add_space(2.);
                    if *is_err {
                        ui.colored_label(ui.visuals().error_fg_color, msg);
                    } else {
                        ui.weak(msg);
                    }
                }
                ui.add_space(6.);

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save_btn = if self.dirty {
                        Button::new(RichText::new(t.lt_save).color(Color32::from_gray(20)))
                            .fill(design::ACCENT)
                    } else {
                        Button::new(t.lt_save)
                    };
                    if ui.add_enabled(self.dirty, save_btn).clicked() {
                        match world_rules::save(&root, mode, mc_version, &self.config) {
                            Ok(()) => {
                                self.dirty = false;
                                self.status = Some((t.wr_saved.to_string(), false));
                                action = Some(Action::Saved);
                            }
                            Err(err) => {
                                self.status = Some((err.to_string(), true));
                            }
                        }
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

    fn show_player_section(&mut self, ui: &mut Ui, t: &Text, two_cols: bool) {
        section_heading(ui, t.wr_sec_player);
        let hint_sleep = format!("100, {}", t.wr_as_in_game.to_lowercase());
        let hint_spawn = format!("10, {}", t.wr_as_in_game.to_lowercase());
        if two_cols {
            let col_w = ((ui.available_width() - 24.) * 0.5).floor();
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "keep_inv",
                        t.wr_keep_inventory,
                        &mut self.config.keep_inventory,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "nat_regen",
                        t.wr_natural_regen,
                        &mut self.config.natural_regeneration,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "imm_respawn",
                        t.wr_immediate_respawn,
                        &mut self.config.do_immediate_respawn,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if int_rule_row(
                        ui,
                        t.wr_players_sleeping,
                        &mut self.bufs.players_sleeping,
                        &mut self.config.players_sleeping_percentage,
                        &hint_sleep,
                        0,
                        100,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if int_rule_row(
                        ui,
                        t.wr_spawn_radius,
                        &mut self.bufs.spawn_radius,
                        &mut self.config.spawn_radius,
                        &hint_spawn,
                        0,
                        1000,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "fall_dmg",
                        t.wr_fall_damage,
                        &mut self.config.fall_damage,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "fire_dmg",
                        t.wr_fire_damage,
                        &mut self.config.fire_damage,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "drown_dmg",
                        t.wr_drowning_damage,
                        &mut self.config.drowning_damage,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "freeze_dmg",
                        t.wr_freeze_damage,
                        &mut self.config.freeze_damage,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "pearls_vanish",
                        t.wr_ender_pearls_vanish,
                        &mut self.config.ender_pearls_vanish_on_death,
                    ) {
                        self.dirty = true;
                    }
                });
            });
        } else {
            if bool_rule_row(
                ui,
                t,
                "keep_inv",
                t.wr_keep_inventory,
                &mut self.config.keep_inventory,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "nat_regen",
                t.wr_natural_regen,
                &mut self.config.natural_regeneration,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "imm_respawn",
                t.wr_immediate_respawn,
                &mut self.config.do_immediate_respawn,
            ) {
                self.dirty = true;
            }
            if int_rule_row(
                ui,
                t.wr_players_sleeping,
                &mut self.bufs.players_sleeping,
                &mut self.config.players_sleeping_percentage,
                &hint_sleep,
                0,
                100,
            ) {
                self.dirty = true;
            }
            if int_rule_row(
                ui,
                t.wr_spawn_radius,
                &mut self.bufs.spawn_radius,
                &mut self.config.spawn_radius,
                &hint_spawn,
                0,
                1000,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "fall_dmg",
                t.wr_fall_damage,
                &mut self.config.fall_damage,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "fire_dmg",
                t.wr_fire_damage,
                &mut self.config.fire_damage,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "drown_dmg",
                t.wr_drowning_damage,
                &mut self.config.drowning_damage,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "freeze_dmg",
                t.wr_freeze_damage,
                &mut self.config.freeze_damage,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "pearls_vanish",
                t.wr_ender_pearls_vanish,
                &mut self.config.ender_pearls_vanish_on_death,
            ) {
                self.dirty = true;
            }
        }
    }

    fn show_mobs_section(&mut self, ui: &mut Ui, t: &Text, two_cols: bool) {
        section_heading(ui, t.wr_sec_mobs);
        let hint_cram = format!("24, {}", t.wr_as_in_game.to_lowercase());
        if two_cols {
            let col_w = ((ui.available_width() - 24.) * 0.5).floor();
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "mob_spawn",
                        t.wr_do_mob_spawning,
                        &mut self.config.do_mob_spawning,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "mob_grief",
                        t.wr_mob_griefing,
                        &mut self.config.mob_griefing,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "insomnia",
                        t.wr_do_insomnia,
                        &mut self.config.do_insomnia,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "patrol",
                        t.wr_do_patrol_spawning,
                        &mut self.config.do_patrol_spawning,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "trader",
                        t.wr_do_trader_spawning,
                        &mut self.config.do_trader_spawning,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "warden",
                        t.wr_do_warden_spawning,
                        &mut self.config.do_warden_spawning,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "raids",
                        t.wr_raids_enabled,
                        &mut self.config.raids_enabled,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "forgive",
                        t.wr_forgive_dead,
                        &mut self.config.forgive_dead_players,
                    ) {
                        self.dirty = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if bool_rule_row(
                        ui,
                        t,
                        "univ_anger",
                        t.wr_universal_anger,
                        &mut self.config.universal_anger,
                    ) {
                        self.dirty = true;
                    }
                });
                ui.add_space(24.);
                ui.allocate_ui(vec2(col_w, 0.), |ui| {
                    if int_rule_row(
                        ui,
                        t.wr_max_cramming,
                        &mut self.bufs.max_cramming,
                        &mut self.config.max_entity_cramming,
                        &hint_cram,
                        0,
                        1000,
                    ) {
                        self.dirty = true;
                    }
                });
            });
        } else {
            if bool_rule_row(
                ui,
                t,
                "mob_spawn",
                t.wr_do_mob_spawning,
                &mut self.config.do_mob_spawning,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "mob_grief",
                t.wr_mob_griefing,
                &mut self.config.mob_griefing,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "insomnia",
                t.wr_do_insomnia,
                &mut self.config.do_insomnia,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "patrol",
                t.wr_do_patrol_spawning,
                &mut self.config.do_patrol_spawning,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "trader",
                t.wr_do_trader_spawning,
                &mut self.config.do_trader_spawning,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "warden",
                t.wr_do_warden_spawning,
                &mut self.config.do_warden_spawning,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "raids",
                t.wr_raids_enabled,
                &mut self.config.raids_enabled,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "forgive",
                t.wr_forgive_dead,
                &mut self.config.forgive_dead_players,
            ) {
                self.dirty = true;
            }
            if bool_rule_row(
                ui,
                t,
                "univ_anger",
                t.wr_universal_anger,
                &mut self.config.universal_anger,
            ) {
                self.dirty = true;
            }
            if int_rule_row(
                ui,
                t.wr_max_cramming,
                &mut self.bufs.max_cramming,
                &mut self.config.max_entity_cramming,
                &hint_cram,
                0,
                1000,
            ) {
                self.dirty = true;
            }
        }
    }

    fn show_world_section(&mut self, ui: &mut Ui, t: &Text) {
        section_heading(ui, t.wr_sec_world);
        let hint_tick = format!("3, {}", t.wr_as_in_game.to_lowercase());
        if bool_rule_row(
            ui,
            t,
            "daylight",
            t.wr_daylight_cycle,
            &mut self.config.do_daylight_cycle,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "weather",
            t.wr_weather_cycle,
            &mut self.config.do_weather_cycle,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "fire_tick",
            t.wr_fire_tick,
            &mut self.config.do_fire_tick,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "vines",
            t.wr_vines_spread,
            &mut self.config.do_vines_spread,
        ) {
            self.dirty = true;
        }
        if int_rule_row(
            ui,
            t.wr_random_tick,
            &mut self.bufs.random_tick,
            &mut self.config.random_tick_speed,
            &hint_tick,
            0,
            1000,
        ) {
            self.dirty = true;
        }
    }

    fn show_loot_section(&mut self, ui: &mut Ui, t: &Text) {
        section_heading(ui, t.wr_sec_loot);
        if bool_rule_row(
            ui,
            t,
            "tile_drops",
            t.wr_tile_drops,
            &mut self.config.do_tile_drops,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "mob_loot",
            t.wr_mob_loot,
            &mut self.config.do_mob_loot,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "entity_drops",
            t.wr_entity_drops,
            &mut self.config.do_entity_drops,
        ) {
            self.dirty = true;
        }
    }

    fn show_chat_section(&mut self, ui: &mut Ui, t: &Text) {
        section_heading(ui, t.wr_sec_chat);
        if bool_rule_row(
            ui,
            t,
            "announce_adv",
            t.wr_announce_advancements,
            &mut self.config.announce_advancements,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "death_msg",
            t.wr_show_death_messages,
            &mut self.config.show_death_messages,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "lim_craft",
            t.wr_limited_crafting,
            &mut self.config.do_limited_crafting,
        ) {
            self.dirty = true;
        }
        if bool_rule_row(
            ui,
            t,
            "red_debug",
            t.wr_reduced_debug,
            &mut self.config.reduced_debug_info,
        ) {
            self.dirty = true;
        }
    }
}

fn mode_tab(ui: &mut Ui, label: &str, active: bool) -> bool {
    let text_color = if active {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let fill = if active {
        ui.visuals().faint_bg_color
    } else {
        Color32::TRANSPARENT
    };
    let btn = Button::new(RichText::new(label).size(12.5).color(text_color))
        .fill(fill)
        .corner_radius(6)
        .min_size(vec2(170., 26.));
    ui.add(btn).clicked()
}

fn section_heading(ui: &mut Ui, title: &str) {
    ui.weak(RichText::new(title).size(11.).strong());
    ui.add_space(6.);
}

fn diff_label(t: &Text, d: DifficultyOpt) -> &str {
    match d {
        DifficultyOpt::Unchanged => t.wr_diff_unchanged,
        DifficultyOpt::Peaceful => t.wr_diff_peaceful,
        DifficultyOpt::Easy => t.wr_diff_easy,
        DifficultyOpt::Normal => t.wr_diff_normal,
        DifficultyOpt::Hard => t.wr_diff_hard,
    }
}

fn bool_label(t: &Text, b: BoolRule) -> &str {
    match b {
        BoolRule::Unchanged => t.wr_as_in_game,
        BoolRule::Yes => t.wr_yes,
        BoolRule::No => t.wr_no,
    }
}

fn bool_rule_row(ui: &mut Ui, t: &Text, id: &str, label: &str, val: &mut BoolRule) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(30.);
        let control_w = 132.;
        let label_w = (ui.available_width() - control_w - 8.).max(80.);
        ui.allocate_ui_with_layout(
            vec2(label_w, 28.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(Label::new(RichText::new(label).size(12.5)).wrap());
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ComboBox::from_id_salt(("wr_bool", id))
                .width(control_w)
                .selected_text(bool_label(t, *val))
                .show_ui(ui, |ui| {
                    for opt in BoolRule::ALL {
                        if ui.selectable_value(val, opt, bool_label(t, opt)).changed() {
                            changed = true;
                        }
                    }
                });
        });
    });
    ui.add_space(4.);
    changed
}

fn int_rule_row(
    ui: &mut Ui,
    label: &str,
    buf: &mut String,
    val: &mut Option<i32>,
    hint: &str,
    min: i32,
    max: i32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(30.);
        let control_w = 132.;
        let label_w = (ui.available_width() - control_w - 8.).max(80.);
        ui.allocate_ui_with_layout(
            vec2(label_w, 28.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(Label::new(RichText::new(label).size(12.5)).wrap());
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let resp = ui.add(
                TextEdit::singleline(buf)
                    .hint_text(hint)
                    .desired_width(control_w)
                    .horizontal_align(Align::Center),
            );
            if resp.changed() {
                let trimmed = buf.trim();
                if trimmed.is_empty() {
                    if val.is_some() {
                        *val = None;
                        changed = true;
                    }
                } else if let Ok(parsed) = trimmed.parse::<i32>() {
                    let clamped = parsed.clamp(min, max);
                    if *val != Some(clamped) {
                        *val = Some(clamped);
                        changed = true;
                    }
                }
            }
        });
    });
    ui.add_space(4.);
    changed
}

fn edit_opt_i64(
    ui: &mut Ui,
    buf: &mut String,
    val: &mut Option<i64>,
    hint: &str,
    width: f32,
    min: i64,
    max: i64,
) -> bool {
    let mut changed = false;
    let resp = ui.add(
        TextEdit::singleline(buf)
            .hint_text(hint)
            .desired_width(width)
            .horizontal_align(Align::Center),
    );
    if resp.changed() {
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            if val.is_some() {
                *val = None;
                changed = true;
            }
        } else if let Ok(parsed) = trimmed.parse::<i64>() {
            let clamped = parsed.clamp(min, max);
            if *val != Some(clamped) {
                *val = Some(clamped);
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs;
    use std::io;

    #[test]
    fn world_rules_modal_renders_and_saves_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/kubejs"))?;
        let project = crate::project::open(root.into())?;

        let mut view = WorldRulesView::default();
        for language in [Language::Russian, Language::English] {
            let t = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1380., 840.), true)] {
                let ctx = Context::default();
                design::apply_theme(&ctx, light);
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = view.show(ctx, t, &project);
                    },
                );
            }
        }

        view.config.keep_inventory = BoolRule::Yes;
        view.config.random_tick_speed = Some(5);
        view.dirty = true;
        assert_eq!(view.config.changed_count(), 2);
        let save_root = project.prism_game.as_ref().unwrap_or(&project.source);
        world_rules::save(
            save_root,
            SaveMode::KubeJs,
            project.minecraft.as_deref().unwrap_or("1.21.1"),
            &view.config,
        )?;
        assert!(
            save_root
                .join("kubejs/data/modklin/function/world_rules.mcfunction")
                .is_file()
        );
        Ok(())
    }
}
