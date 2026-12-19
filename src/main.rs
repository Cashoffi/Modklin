#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[path = "progression/advancements.rs"]
mod advancements;
#[path = "progression/advancements_view.rs"]
mod advancements_view;
#[path = "scripts/astages.rs"]
mod astages;
#[path = "bridge/bridge_v1.rs"]
mod bridge_v1;
#[path = "app/bulk.rs"]
mod bulk;
#[path = "config/config_editor.rs"]
mod config_editor;
#[path = "config/config_files.rs"]
mod config_files;
#[path = "config/config_text.rs"]
mod config_text;
#[path = "scripts/crafttweaker_gen.rs"]
mod crafttweaker_gen;
#[path = "diagnostics/crash_analyzer.rs"]
mod crash_analyzer;
#[path = "diagnostics/crash_view.rs"]
mod crash_view;
#[path = "ui/design.rs"]
mod design;
mod ui {
    pub mod mc_theme;
}
#[path = "diagnostics/diagnostics.rs"]
mod diagnostics;
#[allow(dead_code)]
#[path = "bridge/dump_registries.rs"]
mod dump_registries;
#[path = "app/dumper.rs"]
mod dumper;
#[path = "app/dumper_releases.rs"]
mod dumper_releases;
#[path = "app/dumper_view.rs"]
mod dumper_view;
#[path = "recipes/enchantments.rs"]
mod enchantments;
#[path = "mods/fabric.rs"]
mod fabric;
#[path = "project/folder_snapshot.rs"]
mod folder_snapshot;
#[allow(dead_code)]
#[path = "quests/ftb_quests.rs"]
mod ftb_quests;
#[path = "git/git_view.rs"]
mod git_view;
#[path = "git/github.rs"]
mod github;
#[path = "app/home.rs"]
mod home;
#[path = "resources/item_names.rs"]
mod item_names;
#[path = "resources/item_picker.rs"]
mod item_picker;
#[path = "resources/item_sort.rs"]
mod item_sort;
#[path = "mods/jar.rs"]
mod jar;
#[path = "diagnostics/launch_tuner.rs"]
mod launch_tuner;
#[path = "diagnostics/launch_view.rs"]
mod launch_view;
#[path = "ui/locale.rs"]
mod locale;
#[path = "loot/loot_export.rs"]
mod loot_export;
#[path = "loot/loot_rules.rs"]
mod loot_rules;
#[path = "loot/loot_tables.rs"]
mod loot_tables;
#[path = "mods/maven.rs"]
mod maven;
#[path = "resources/mc_icon_cache.rs"]
mod mc_icon_cache;
#[path = "resources/mc_model_renderer.rs"]
mod mc_model_renderer;
#[path = "project/mc_version_profile.rs"]
mod mc_version_profile;
#[path = "mods/neoforge.rs"]
mod neoforge;
#[path = "scripts/pack_lang.rs"]
mod pack_lang;
#[path = "progression/patchouli.rs"]
mod patchouli;
#[path = "progression/patchouli_view.rs"]
mod patchouli_view;
#[path = "project/prism.rs"]
mod prism;
#[path = "project/project.rs"]
mod project;
#[path = "git/project_git.rs"]
mod project_git;
#[path = "project/project_profile.rs"]
mod project_profile;
#[allow(dead_code)]
#[path = "quests/quest_chain.rs"]
mod quest_chain;
#[path = "resources/recipe_assets.rs"]
mod recipe_assets;
#[path = "bridge/recipe_dump.rs"]
mod recipe_dump;
#[path = "recipes/recipe_export.rs"]
mod recipe_export;
#[path = "recipes/recipe_ir.rs"]
mod recipe_ir;
#[path = "recipes/recipe_params.rs"]
mod recipe_params;
#[path = "recipes/recipe_params_view.rs"]
mod recipe_params_view;
#[path = "recipes/recipe_patch.rs"]
mod recipe_patch;
#[path = "recipes/recipe_view.rs"]
mod recipe_view;
#[path = "recipes/recipes.rs"]
mod recipes;
#[path = "resources/registry.rs"]
mod registry;
#[path = "resources/registry_view.rs"]
mod registry_view;
#[path = "diagnostics/report.rs"]
mod report;
#[path = "app/settings.rs"]
mod settings;
#[path = "recipes/singularities.rs"]
mod singularities;
#[allow(dead_code)]
#[path = "quests/snbt.rs"]
mod snbt;
#[path = "world/starter_kit.rs"]
mod starter_kit;
#[path = "world/starter_kit_view.rs"]
mod starter_kit_view;
#[path = "scripts/startup_content.rs"]
mod startup_content;
#[path = "recipes/station_layouts.rs"]
mod station_layouts;
#[path = "scripts/tags.rs"]
mod tags;
#[path = "scripts/tooltips.rs"]
mod tooltips;
#[path = "world/trade_view.rs"]
mod trade_view;
#[path = "world/trades.rs"]
mod trades;
#[path = "scripts/unifier.rs"]
mod unifier;
#[path = "app/updater.rs"]
mod updater;
#[path = "mods/versions.rs"]
mod versions;
#[path = "scripts/viewer_tooltips.rs"]
mod viewer_tooltips;
#[path = "app/workspace.rs"]
mod workspace;
#[path = "world/world_rules.rs"]
mod world_rules;
#[path = "world/world_rules_view.rs"]
mod world_rules_view;
#[path = "world/worldgen_export.rs"]
mod worldgen_export;
#[path = "world/worldgen_rules.rs"]
mod worldgen_rules;

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;
use locale::{Language, Text};
use project::Project;

fn app_icon() -> &'static egui::IconData {
    static ICON: std::sync::OnceLock<egui::IconData> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/modklin.png"))
            .expect("valid embedded Modklin icon")
    })
}

fn load_logo_texture(context: &egui::Context) -> egui::TextureHandle {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/modklin-logo.png"))
        .expect("valid embedded Modklin sidebar logo");
    context.load_texture(
        "modklin_sidebar_logo",
        egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        ),
        egui::TextureOptions::LINEAR,
    )
}

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        persistence_path: settings::portable_data().map(|dir| dir.join("app.ron")),
        viewport: egui::ViewportBuilder::default()
            .with_icon(app_icon().clone())
            .with_inner_size([1200.0, 740.0])
            .with_min_inner_size([760.0, 460.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Modklin",
        options,
        Box::new(|context| {
            let mut app = Modklin::new(context);
            let last = app
                .recent
                .first()
                .filter(|_| app.settings.reopen)
                .map(|p| p.source.clone());
            if let Some(path) = path.or(last) {
                app.open(&context.egui_ctx, path);
            }
            Ok(Box::new(app))
        }),
    )
}

struct Modklin {
    dumper: dumper_view::Manager,
    logo_texture: egui::TextureHandle,
    settings: settings::Settings,
    preferences: settings::Panel,
    git: git_view::GitView,
    page: Page,
    recent: Vec<home::RecentProject>,
    project_icons: home::ProjectIcons,
    home_query: String,
    home_sort: home::SortOrder,
    project: Option<Project>,
    workspace: workspace::Workspace,
    configs: config_editor::ConfigEditor,
    pending: Option<Pending>,
    next_watch: Instant,
    error: Option<OpenError>,
}

struct Pending {
    result: Receiver<Result<Option<Project>, OpenError>>,
    watch: bool,
}

const WATCH_INTERVAL: Duration = Duration::from_millis(650);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Projects,
    Files,
    Configs,
    Tools,
    Diagnostics,
    Git,
    Settings,
}

impl Page {
    fn is_workspace(self) -> bool {
        matches!(
            self,
            Self::Files | Self::Configs | Self::Tools | Self::Diagnostics | Self::Git
        )
    }
}

enum OpenError {
    Read(io::Error),
    Edit(io::Error),
    Refresh(io::Error),
    Watch(io::Error),
    Worker,
}

impl Modklin {
    fn new(context: &eframe::CreationContext<'_>) -> Self {
        let language = match context
            .storage
            .and_then(|storage| storage.get_string("language"))
            .as_deref()
        {
            Some("ru") => Language::Russian,
            _ => Language::English,
        };
        let settings = settings::Settings::load(
            context.storage.and_then(|s| s.get_string("settings")),
            language,
        );
        context.egui_ctx.set_zoom_factor(settings.scale);
        ui::mc_theme::install(&context.egui_ctx);
        settings.apply_appearance(&context.egui_ctx);
        let logo_texture = load_logo_texture(&context.egui_ctx);
        let recent = context
            .storage
            .and_then(|storage| eframe::get_value(storage, home::RECENT_KEY))
            .unwrap_or_default();
        Self {
            logo_texture,
            settings,
            preferences: Default::default(),
            git: Default::default(),
            page: Page::Projects,
            recent,
            project_icons: Default::default(),
            home_query: String::new(),
            home_sort: home::SortOrder::Recent,
            project: None,
            dumper: Default::default(),
            workspace: workspace::Workspace::default(),
            configs: config_editor::ConfigEditor::default(),
            pending: None,
            next_watch: Instant::now(),
            error: None,
        }
    }

    fn open(&mut self, context: &egui::Context, path: PathBuf) {
        self.start_task(context, false, move || {
            project::open(path).map(Some).map_err(OpenError::Read)
        });
    }

    fn edit_files(&mut self, context: &egui::Context, edit: prism::Edit) {
        let Some(project) = &self.project else { return };
        let Some(game) = project.prism_game.clone() else {
            return;
        };
        let source = project.source.clone();
        let Some(snapshot) = project.snapshot.clone() else {
            return;
        };
        self.start_task(context, false, move || {
            if folder_snapshot::Snapshot::capture(&source, &game).map_err(OpenError::Edit)?
                != *snapshot
            {
                return Err(OpenError::Edit(io::ErrorKind::Interrupted.into()));
            }
            prism::apply(&game, &edit).map_err(OpenError::Edit)?;
            project::open(source).map(Some).map_err(OpenError::Refresh)
        });
    }

    fn watch_folder(&mut self, context: &egui::Context) {
        let Some(project) = &self.project else { return };
        let Some(snapshot) = project.snapshot.clone() else {
            return;
        };
        let now = Instant::now();
        if self.pending.is_some() {
            return;
        }
        if now < self.next_watch {
            context.request_repaint_after(self.next_watch - now);
            return;
        }
        let source = project.source.clone();
        let game = project.prism_game.clone().unwrap_or_else(|| source.clone());
        self.next_watch = now + WATCH_INTERVAL;
        self.start_task(context, true, move || {
            let current =
                folder_snapshot::Snapshot::capture(&source, &game).map_err(OpenError::Watch)?;
            if current == *snapshot {
                Ok(None)
            } else {
                project::open(source).map(Some).map_err(OpenError::Watch)
            }
        });
    }

    fn start_task(
        &mut self,
        context: &egui::Context,
        watch: bool,
        task: impl FnOnce() -> Result<Option<Project>, OpenError> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        self.pending = Some(Pending {
            result: receiver,
            watch,
        });
        if !watch {
            self.error = None;
        }
        std::thread::spawn(move || {
            let _ = sender.send(task());
            context.request_repaint();
        });
    }

    fn poll_open(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        let watch = pending.watch;
        match pending.result.try_recv() {
            Ok(Ok(Some(project))) => {
                let changed_project = self
                    .project
                    .as_ref()
                    .is_none_or(|current| current.source != project.source);
                if changed_project {
                    self.git = Default::default();
                    self.workspace = workspace::Workspace::default();
                    self.configs = config_editor::ConfigEditor::default();
                    self.configs
                        .recipe_view
                        .restore_filters(self.settings.filters);
                } else {
                    self.workspace.refresh(&project, !watch);
                    self.configs.invalidate_screens();
                }
                if changed_project || !watch {
                    self.configs.load_dump(project.source.clone());
                    self.configs.worldgen.start(&project);
                    self.configs
                        .loot
                        .start(project.prism_game.as_ref().unwrap_or(&project.source));
                    self.configs.tags.start(
                        project.prism_game.as_ref().unwrap_or(&project.source),
                        project.profile,
                    );
                }
                home::remember(&mut self.recent, &project);
                self.project_icons.invalidate();
                self.dumper.project(&project);
                self.project = Some(project);
                if !watch
                    && self.page != Page::Settings
                    && (changed_project || !self.page.is_workspace())
                {
                    self.page = Page::Files;
                }
                if matches!(self.error, Some(OpenError::Watch(_))) {
                    self.error = None;
                }
            }
            Ok(Ok(None)) => {
                if matches!(self.error, Some(OpenError::Watch(_))) {
                    self.error = None;
                }
            }
            Ok(Err(error)) => {
                if matches!(error, OpenError::Refresh(_)) {
                    self.project = None;
                    if self.page.is_workspace() {
                        self.page = Page::Projects;
                    }
                }
                self.error = Some(error);
            }
            Err(TryRecvError::Disconnected) => self.error = Some(OpenError::Worker),
            Err(TryRecvError::Empty) => return,
        }
        self.pending = None;
    }

    fn show_projects(&mut self, ui: &mut egui::Ui, context: &egui::Context, text: &Text) {
        let can_open = self.pending.is_none() && !self.configs.dirty() && !self.configs.busy();

        // Support dragging and dropping a folder or .mrpack onto the window
        if can_open
            && let Some(dropped) =
                context.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            self.open(context, dropped);
        }

        if home::project_header(
            ui,
            text,
            &mut self.home_query,
            &mut self.home_sort,
            can_open,
        ) && let Some(path) = self.settings.dialog().pick_folder()
        {
            self.open(context, path);
        }
        if self.configs.dirty() {
            ui.add_space(6.0);
            ui.label(text.config_finish);
            if ui.button(text.configs).clicked() {
                self.page = Page::Configs;
            }
        } else if self.configs.busy() {
            ui.add_space(6.0);
            ui.label(text.config_working);
        }
        ui.add_space(14.0);

        let dark = ui.visuals().dark_mode;
        let card_bg = if dark {
            design::BG_PANEL
        } else {
            ui.visuals().faint_bg_color
        };
        let inner_card_bg = if dark {
            design::BG_CARD
        } else {
            egui::Color32::WHITE
        };
        let border = if dark {
            egui::Stroke::new(1.0_f32, design::BORDER_DARK)
        } else {
            egui::Stroke::new(1.0_f32, egui::Color32::from_gray(210))
        };

        // Top Area — "Откройте сборку"
        egui::Frame::new()
            .fill(card_bg)
            .stroke(border)
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new(text.heading)
                        .size(17.0)
                        .strong()
                        .color(ui.visuals().strong_text_color()),
                );
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(text.intro)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                );
                ui.add_space(14.0);

                ui.add_enabled_ui(can_open, |ui| {
                    let avail = ui.available_width();
                    let two_cols = avail >= 560.0;
                    let col_w = if two_cols {
                        ((avail - 14.0) * 0.5).floor()
                    } else {
                        avail
                    };
                    let mut open_prism = false;
                    let mut open_mrpack = false;

                    let draw_card = |ui: &mut egui::Ui,
                                     paint_icon: fn(&egui::Painter, egui::Rect, egui::Color32),
                                     title: &str,
                                     desc: &str,
                                     w: f32|
                     -> bool {
                        let resp = egui::Frame::new()
                            .fill(inner_card_bg)
                            .stroke(border)
                            .inner_margin(egui::Margin::symmetric(16, 14))
                            .show(ui, |ui| {
                                ui.set_width((w - 34.0).max(120.0));
                                ui.horizontal(|ui| {
                                    egui::Frame::new()
                                        .fill(if dark {
                                            egui::Color32::from_rgb(34, 39, 50)
                                        } else {
                                            egui::Color32::from_gray(235)
                                        })
                                        .inner_margin(egui::Margin::same(10))
                                        .show(ui, |ui| {
                                            let (icon_rect, _) = ui.allocate_exact_size(
                                                egui::vec2(20., 20.),
                                                egui::Sense::hover(),
                                            );
                                            paint_icon(
                                                ui.painter(),
                                                icon_rect,
                                                ui.visuals().strong_text_color(),
                                            );
                                        });
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(title)
                                                .size(14.0)
                                                .strong()
                                                .color(ui.visuals().strong_text_color()),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(desc)
                                                    .size(12.0)
                                                    .color(ui.visuals().weak_text_color()),
                                            )
                                            .wrap(),
                                        );
                                    });
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_stroke(
                                resp.rect,
                                8,
                                egui::Stroke::new(1.2_f32, design::ACCENT),
                                egui::StrokeKind::Inside,
                            );
                        }
                        resp.clicked()
                    };

                    if two_cols {
                        ui.horizontal(|ui| {
                            open_prism = draw_card(
                                ui,
                                design::paint_folder,
                                text.home_open_prism,
                                text.home_open_prism_desc,
                                col_w,
                            );
                            ui.add_space(14.0);
                            open_mrpack = draw_card(
                                ui,
                                design::paint_archive,
                                text.home_import_mrpack,
                                text.home_import_mrpack_desc,
                                col_w,
                            );
                        });
                    } else {
                        open_prism = draw_card(
                            ui,
                            design::paint_folder,
                            text.home_open_prism,
                            text.home_open_prism_desc,
                            col_w,
                        );
                        ui.add_space(10.0);
                        open_mrpack = draw_card(
                            ui,
                            design::paint_archive,
                            text.home_import_mrpack,
                            text.home_import_mrpack_desc,
                            col_w,
                        );
                    }

                    if open_prism && let Some(path) = self.settings.dialog().pick_folder() {
                        self.open(context, path);
                    }
                    if open_mrpack
                        && let Some(path) = self
                            .settings
                            .dialog()
                            .add_filter("Modrinth", &["mrpack"])
                            .pick_file()
                    {
                        self.open(context, path);
                    }
                });

                ui.add_space(12.0);
                // Dashed dropzone strip
                let (drop_rect, drop_resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 44.0),
                    egui::Sense::click(),
                );
                let is_hover_drop = context.input(|i| !i.raw.hovered_files.is_empty());
                let drop_stroke = if is_hover_drop || drop_resp.hovered() {
                    egui::Stroke::new(1.4_f32, design::ACCENT)
                } else {
                    egui::Stroke::new(
                        1.0_f32,
                        if dark {
                            egui::Color32::from_rgb(56, 63, 78)
                        } else {
                            egui::Color32::from_gray(190)
                        },
                    )
                };
                ui.painter().rect_filled(drop_rect, 8, inner_card_bg);
                ui.painter().add(egui::Shape::dashed_line(
                    &[
                        drop_rect.left_top(),
                        drop_rect.right_top(),
                        drop_rect.right_bottom(),
                        drop_rect.left_bottom(),
                        drop_rect.left_top(),
                    ],
                    drop_stroke,
                    6.0,
                    4.0,
                ));
                let hint_galley = ui.painter().layout_no_wrap(
                    text.home_drop_hint.to_owned(),
                    egui::FontId::proportional(12.5),
                    ui.visuals().weak_text_color(),
                );
                let total_w = 18.0 + hint_galley.size().x;
                let start_x = drop_rect.center().x - total_w * 0.5;
                let upload_rect = egui::Rect::from_center_size(
                    egui::pos2(start_x + 7.0, drop_rect.center().y),
                    egui::vec2(14.0, 14.0),
                );
                design::paint_upload(ui.painter(), upload_rect, ui.visuals().weak_text_color());
                ui.painter().galley(
                    egui::pos2(
                        start_x + 18.0,
                        drop_rect.center().y - hint_galley.size().y * 0.5,
                    ),
                    hint_galley,
                    ui.visuals().weak_text_color(),
                );
                if can_open
                    && drop_resp.clicked()
                    && let Some(path) = self.settings.dialog().pick_folder()
                {
                    self.open(context, path);
                }
            });

        ui.add_space(18.0);

        // Middle Area — "Недавно открытые" (leave room for bottom banner)
        let banner_h = 46.0;
        let list_h = (ui.available_height() - banner_h - 10.0).max(120.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), list_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| match home::show_recent(
                ui,
                text,
                &self.recent,
                &mut self.project_icons,
                &self.home_query,
                self.home_sort,
                can_open,
            ) {
                Some(home::Action::Open(path)) => self.open(context, path),
                Some(home::Action::Reveal(path)) => {
                    #[cfg(windows)]
                    {
                        let _ = std::process::Command::new("explorer").arg(&path).spawn();
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = path;
                    }
                }
                Some(home::Action::Forget(index)) => {
                    self.recent.remove(index);
                    self.project_icons.invalidate();
                }
                None => {}
            },
        );

        ui.add_space(8.0);
        // Bottom Info Banner
        egui::Frame::new()
            .fill(card_bg)
            .stroke(border)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (bolt_rect, _) =
                        ui.allocate_exact_size(egui::vec2(14., 14.), egui::Sense::hover());
                    design::paint_bolt(ui.painter(), bolt_rect, design::ACCENT);
                    ui.label(
                        egui::RichText::new(text.home_banner_note)
                            .size(12.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            });
    }

    fn show_settings(&mut self, ui: &mut egui::Ui, text: &Text) {
        let old_font = self.settings.pixel_everywhere;
        let scale = self.settings.scale;
        self.preferences.show(ui, text, &mut self.settings);
        if old_font != self.settings.pixel_everywhere {
            self.settings.apply_appearance(ui.ctx());
        }
        if scale != self.settings.scale {
            ui.ctx().set_zoom_factor(self.settings.scale);
        }
    }

    fn show_shell_header(&mut self, context: &egui::Context, t: &Text) {
        use crate::ui::mc_theme::{mc_button, slate};
        use egui::*;
        let tool = if self.page == Page::Tools {
            self.configs.tool_title(t)
        } else {
            None
        };
        let recipes = self.page == Page::Tools && self.configs.recipes_open();
        let title = match self.page {
            Page::Projects => t.projects,
            Page::Files => t.files,
            Page::Configs => t.configs,
            Page::Tools => tool.unwrap_or(t.recipe_tools),
            Page::Diagnostics => t.diagnostics,
            Page::Git => t.git().title,
            Page::Settings => t.settings,
        };
        let mut refresh = false;
        TopBottomPanel::top("shell_header")
            .exact_height(60.)
            .frame(Frame::new().inner_margin(Margin::symmetric(14, 7)))
            .show(context, |ui| {
                slate(ui, ui.max_rect().expand(14.));
                ui.horizontal_centered(|ui| {
                    let p = self.project.as_ref();
                    let actions = if p.is_none() {
                        0.
                    } else if recipes {
                        270.
                    } else {
                        235.
                    };
                    let width = (ui.available_width() - actions).max(85.);
                    ui.allocate_ui_with_layout(
                        vec2(width, 46.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 1.;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.;
                                if tool.is_some() {
                                    if ui.link(RichText::new(t.recipe_tools).size(12.)).clicked() {
                                        crate::ui::mc_theme::request_back(context);
                                    }
                                } else if self.page != Page::Projects
                                    && ui
                                        .add_enabled(
                                            !self.git.busy(),
                                            Link::new(RichText::new(t.projects).size(12.)),
                                        )
                                        .clicked()
                                {
                                    self.page = Page::Projects;
                                }
                                if tool.is_some() || self.page != Page::Projects {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                                    design::paint_chevron(
                                        ui.painter(),
                                        r,
                                        true,
                                        ui.visuals().weak_text_color(),
                                    );
                                }
                                ui.add(
                                    Label::new(RichText::new(title).weak().size(12.)).truncate(),
                                );
                            });
                            let name = p.map_or_else(
                                || t.status_waiting.to_owned(),
                                |p| {
                                    format!(
                                        "{}  {}",
                                        p.name,
                                        p.minecraft.as_deref().unwrap_or_default()
                                    )
                                },
                            );
                            ui.add(Label::new(RichText::new(&name).heading()).truncate())
                                .on_hover_text(name);
                        },
                    );
                    if let Some(p) = p {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let free = self.pending.as_ref().is_none_or(|job| job.watch)
                                && !self.configs.busy()
                                && !self.configs.dirty()
                                && !self.git.busy()
                                && self.configs.recipe_view.can_reload();
                            if recipes {
                                if ui
                                    .add_enabled(
                                        free && !self.configs.recipe_view.dump_pending(),
                                        mc_button(t.shell_dump).emerald().action(),
                                    )
                                    .clicked()
                                {
                                    self.configs.load_dump(p.source.clone());
                                }
                            } else if ui
                                .add_enabled(free, mc_button(t.git().refresh).emerald().action())
                                .clicked()
                            {
                                refresh = true;
                            }
                            if ui
                                .add_enabled(free, mc_button(t.shell_check).emerald().action())
                                .clicked()
                            {
                                self.page = Page::Diagnostics;
                                self.workspace.recheck = true;
                            }
                        });
                    }
                });
            });
        if refresh && let Some(p) = &self.project {
            self.open(context, p.source.clone());
        }
    }
    fn show_sidebar(&mut self, context: &egui::Context, text: &Text) {
        egui::SidePanel::left("navigation")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(196.0)
            .frame(
                egui::Frame::new()
                    .fill(context.style().visuals.extreme_bg_color)
                    .inner_margin(egui::Margin::symmetric(12, 16)),
            )
            .show(context, |ui| {
                ui::mc_theme::slate(ui, ui.max_rect().expand(16.));
                ui.set_width(172.0);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    let (emblem_rect, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                    ui.painter().image(
                        self.logo_texture.id(),
                        emblem_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Modklin").size(20.0).strong());
                });
                ui.add_space(20.0);
                if self.git.busy() {
                    ui.disable();
                }
                egui::ScrollArea::vertical()
                    .id_salt("shell_navigation")
                    .max_height((ui.available_height() - 84.).max(40.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        design::group(ui, text.navigation);
                        design::navigation(ui, &mut self.page, Page::Projects, text.projects);
                        project_navigation(ui, &mut self.page, text, self.project.as_ref());
                        if self.project.is_some() {
                            self.dumper.sidebar(ui, text);
                        }
                    });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    let account = self
                        .preferences
                        .account_login()
                        .map_or_else(|| text.shell_login.to_owned(), |user| format!("@{user}"));
                    if ui
                        .add_sized(
                            [ui.available_width(), 36.],
                            ui::mc_theme::mc_button(&account),
                        )
                        .on_hover_text(&account)
                        .clicked()
                    {
                        self.preferences.open_git_tab();
                        self.page = Page::Settings;
                    }
                    design::navigation(ui, &mut self.page, Page::Settings, text.settings);
                });
            });
    }
}
impl eframe::App for Modklin {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Ok(value) = serde_json::to_string(&self.settings) {
            storage.set_string("settings", value);
        }
        eframe::set_value(storage, home::RECENT_KEY, &self.recent);
    }

    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_open();
        self.dumper.poll(context);
        if self.dumper.busy() && context.input(|i| i.viewport().close_requested()) {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.configs.poll();
        self.preferences.poll(context);
        self.preferences
            .updates
            .poll(context, self.settings.check_updates);
        if self.preferences.updates.installing()
            && context.input(|i| i.viewport().close_requested())
        {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.git.poll()
            && let Some(project) = &self.project
        {
            self.configs.refresh_after_git();
            self.open(context, project.source.clone());
        }
        if self.git.busy() && context.input(|i| i.viewport().close_requested()) {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.configs
            .external_editor
            .clone_from(&self.settings.editor);
        if self.settings.remember && self.project.is_some() {
            self.settings.filters = self.configs.recipe_view.filters();
        }
        let text = self.settings.language.text();
        if context.input(|input| input.viewport().close_requested())
            && (self.configs.dirty() || self.configs.busy())
        {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.page = Page::Configs;
        }
        self.preferences.restore_account(context);
        if self.page != Page::Git {
            self.git.leave();
            if let Some(p) = self.project.as_ref().filter(|p| p.snapshot.is_some()) {
                self.git.refresh_status(context, &p.source, &self.settings);
            }
        }
        let status = if self.project.as_ref().is_some_and(|p| p.snapshot.is_some()) {
            self.git.summary(text)
        } else {
            text.git_none.to_owned()
        };
        design::status_bar(
            context,
            self.project.as_ref(),
            text,
            &status,
            self.preferences.account_login(),
            self.settings.scale,
        );
        self.show_sidebar(context, text);
        self.show_shell_header(context, text);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(context.style().visuals.extreme_bg_color)
                    .inner_margin(20),
            )
            .show(context, |ui| {
                design::surface(ui);
                if self.page != Page::Settings && self.preferences.updates.notify() {
                    self.preferences
                        .updates
                        .show(ui, &self.settings.language.preferences(), true);
                }
                if self.pending.as_ref().is_some_and(|job| !job.watch) {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(text.opening);
                    });
                }
                if let Some(error) = &self.error {
                    let message = match error {
                        OpenError::Read(error) if error.kind() == io::ErrorKind::Unsupported => {
                            text.unsupported
                        }
                        OpenError::Read(error) => {
                            ui.colored_label(egui::Color32::LIGHT_RED, text.failed)
                                .on_hover_text(error.to_string());
                            ""
                        }
                        OpenError::Edit(error) => {
                            ui.colored_label(egui::Color32::LIGHT_RED, text.edit_failed)
                                .on_hover_text(error.to_string());
                            ""
                        }
                        OpenError::Refresh(error) => {
                            ui.colored_label(egui::Color32::LIGHT_RED, text.refresh_failed)
                                .on_hover_text(error.to_string());
                            ""
                        }
                        OpenError::Watch(error) => {
                            ui.colored_label(egui::Color32::LIGHT_RED, text.watch_failed)
                                .on_hover_text(error.to_string());
                            ""
                        }
                        OpenError::Worker => text.worker_failed,
                    };
                    if !message.is_empty() {
                        ui.colored_label(egui::Color32::LIGHT_RED, message);
                    }
                }

                match self.page {
                    Page::Projects => {
                        self.show_projects(ui, context, text);
                    }
                    Page::Git => {
                        if let Some(project) = &self.project {
                            self.git.show(
                                ui,
                                text,
                                &project.source,
                                self.preferences.git_settings(&self.settings),
                                self.configs.dirty()
                                    || self.dumper.busy()
                                    || self.configs.busy()
                                    || self.pending.as_ref().is_some_and(|job| !job.watch),
                            );
                        }
                    }
                    Page::Settings => {
                        ui.set_max_width(640.0);
                        self.show_settings(ui, text);
                    }
                    Page::Configs => {
                        if let Some(project) = &self.project {
                            self.configs.show(ui, text, project);
                        }
                    }
                    Page::Tools => {
                        if let Some(project) = &mut self.project {
                            self.configs.profile_settings(ui, text, project);
                            self.dumper.sync_profile(project);
                            self.configs.show_tools(ui, text, project);
                        }
                    }
                    Page::Files | Page::Diagnostics => {
                        if let Some(project) = &self.project
                            && let Some(edit) = self.workspace.show(
                                ui,
                                text,
                                project,
                                self.page == Page::Diagnostics,
                                self.pending.is_none()
                                    && !self.dumper.busy()
                                    && !self.configs.dirty()
                                    && !self.configs.busy(),
                            )
                        {
                            self.edit_files(context, edit);
                        } else if std::mem::take(&mut self.workspace.recheck) {
                            if let Some(project) = &self.project {
                                self.open(context, project.source.clone());
                            }
                        } else if std::mem::take(&mut self.workspace.show_file) {
                            self.page = Page::Files;
                        }
                    }
                }
            });
        if self.project.is_some() {
            self.dumper.show(
                context,
                text,
                self.git.busy() || self.pending.as_ref().is_some_and(|p| !p.watch),
            );
        }
        if !self.git.busy() {
            self.watch_folder(context);
        }
    }
}

fn project_navigation(
    ui: &mut egui::Ui,
    page: &mut Page,
    text: &Text,
    project: Option<&project::Project>,
) {
    if let Some(project) = project {
        ui.add_space(14.0);
        design::group(ui, text.current_project);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.add(egui::Label::new(egui::RichText::new(&project.name).strong()).truncate())
                .on_hover_text(project.source.display().to_string());
        });
        ui.add_space(5.0);
        design::navigation(ui, page, Page::Files, text.files);
        design::navigation(ui, page, Page::Configs, text.configs);
        design::navigation(ui, page, Page::Tools, text.recipe_tools);
        let issues = project
            .diagnostics
            .as_ref()
            .map_or(0, |report| report.count());
        let diagnostics = if issues > 0 {
            format!("{} · {issues}", text.diagnostics)
        } else {
            text.diagnostics.to_owned()
        };
        design::navigation(ui, page, Page::Diagnostics, &diagnostics);
        if project.snapshot.is_some() {
            design::navigation(ui, page, Page::Git, text.git().title);
        }
    } else {
        ui.add_space(6.0);
        design::navigation_locked(ui, Page::Files, text.files, text.nav_no_pack);
        design::navigation_locked(ui, Page::Configs, text.configs, text.nav_no_pack);
        design::navigation_locked(ui, Page::Tools, text.recipe_tools, text.nav_no_pack);
        design::navigation_locked(ui, Page::Diagnostics, text.diagnostics, text.nav_no_pack);
    }
}
