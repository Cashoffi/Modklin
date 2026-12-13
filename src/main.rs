#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod advancements;
mod advancements_view;
mod bulk;
mod config_editor;
mod config_files;
mod config_text;
mod custom_content;
mod custom_content_view;
mod design;
mod diagnostics;
mod fabric;
mod folder_snapshot;
mod gameplay;
mod gameplay_view;
mod home;
mod item_names;
mod item_picker;
mod item_properties;
mod item_properties_view;
mod item_sort;
mod jar;
mod locale;
mod loot_table_view;
mod loot_tables;
mod maven;
mod mc_icon_cache;
mod mc_model_renderer;
mod mc_version_profile;
mod neoforge;
mod patchouli;
mod patchouli_view;
mod prism;
mod project;
mod recipe_assets;
mod recipe_dump;
mod recipe_export;
mod recipe_ir;
mod recipe_view;
mod recipes;
mod registry;
mod registry_view;
mod report;
mod starter_kit;
mod starter_kit_view;
mod station_layouts;
mod tooltip_view;
mod tooltips;
mod trade_view;
mod trades;
mod versions;
mod workspace;
mod world_rules;
mod world_rules_view;
mod worldgen;
mod worldgen_view;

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

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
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
            if let Some(path) = path {
                app.open(&context.egui_ctx, path);
            }
            Ok(Box::new(app))
        }),
    )
}

struct Modklin {
    language: Language,
    light_theme: bool,
    page: Page,
    recent: Vec<home::RecentProject>,
    project: Option<Project>,
    workspace: workspace::Workspace,
    configs: config_editor::ConfigEditor,
    gameplay: gameplay_view::GameplayView,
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
    Gameplay,
    Diagnostics,
    Settings,
}

impl Page {
    fn is_workspace(self) -> bool {
        matches!(
            self,
            Self::Files | Self::Configs | Self::Tools | Self::Gameplay | Self::Diagnostics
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
        let light_theme = context
            .storage
            .and_then(|storage| storage.get_string("theme"))
            .as_deref()
            == Some("light");
        design::apply_theme(&context.egui_ctx, light_theme);
        let recent = context
            .storage
            .and_then(|storage| eframe::get_value(storage, home::RECENT_KEY))
            .unwrap_or_default();
        Self {
            language,
            light_theme,
            page: Page::Projects,
            recent,
            project: None,
            workspace: workspace::Workspace::default(),
            configs: config_editor::ConfigEditor::default(),
            gameplay: gameplay_view::GameplayView::default(),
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
                    self.workspace = workspace::Workspace::default();
                    self.configs = config_editor::ConfigEditor::default();
                    self.gameplay = gameplay_view::GameplayView::default();
                } else {
                    self.workspace.refresh(&project, !watch);
                    self.gameplay.invalidate();
                }
                if changed_project || !watch {
                    self.configs.load_dump(
                        project
                            .prism_game
                            .as_ref()
                            .unwrap_or(&project.source)
                            .clone(),
                    );
                }
                home::remember(&mut self.recent, &project);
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
        ui.heading(egui::RichText::new(text.projects).size(28.0));
        if self.configs.dirty() {
            ui.label(text.config_finish);
            if ui.button(text.configs).clicked() {
                self.page = Page::Configs;
            }
        } else if self.configs.busy() {
            ui.label(text.config_working);
        }
        ui.add_space(12.0);
        egui::Frame::group(ui.style())
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.heading(text.heading);
                ui.label(text.intro);
                ui.add_space(8.0);
                ui.add_enabled_ui(can_open, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(text.open_folder).clicked()
                            && let Some(path) = rfd::FileDialog::new().pick_folder()
                        {
                            self.open(context, path);
                        }
                        if ui.button(text.open_archive).clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("Modrinth", &["mrpack"])
                                .pick_file()
                        {
                            self.open(context, path);
                        }
                    });
                });
            });
        ui.add_space(18.0);
        match home::show_recent(ui, text, &self.recent, can_open) {
            Some(home::Action::Open(path)) => self.open(context, path),
            Some(home::Action::Forget(index)) => {
                self.recent.remove(index);
            }
            None => {}
        }
    }

    fn show_settings(&mut self, ui: &mut egui::Ui, text: &Text) {
        ui.heading(egui::RichText::new(text.settings).size(28.0));
        ui.add_space(12.0);
        egui::Frame::group(ui.style())
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(text.interface_language).strong());
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.language, Language::English, "English");
                    ui.selectable_value(&mut self.language, Language::Russian, "Русский");
                });
                ui.add_space(12.0);
                ui.label(egui::RichText::new(text.theme).strong());
                let previous = self.light_theme;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.light_theme, false, text.dark);
                    ui.selectable_value(&mut self.light_theme, true, text.light);
                });
                if previous != self.light_theme {
                    design::apply_theme(ui.ctx(), self.light_theme);
                }
            });
    }

    fn show_sidebar(&mut self, context: &egui::Context, text: &Text) {
        egui::SidePanel::left("navigation")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(230.0)
            .frame(
                egui::Frame::new()
                    .fill(context.style().visuals.extreme_bg_color)
                    .inner_margin(egui::Margin::symmetric(10, 16)),
            )
            .show(context, |ui| {
                ui.set_width(210.0);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("Modklin").size(20.0).strong());
                });
                ui.add_space(22.0);
                design::group(ui, text.navigation);
                design::navigation(ui, &mut self.page, Page::Projects, text.projects);
                if let Some(project) = &self.project {
                    ui.add_space(18.0);
                    design::group(ui, text.current_project);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.add(
                            egui::Label::new(egui::RichText::new(&project.name).strong())
                                .truncate(),
                        )
                        .on_hover_text(project.source.display().to_string());
                    });
                    ui.add_space(5.0);
                    design::navigation(ui, &mut self.page, Page::Files, text.files);
                    design::navigation(ui, &mut self.page, Page::Configs, text.configs);
                    design::navigation(ui, &mut self.page, Page::Tools, text.recipe_tools);
                    design::navigation(ui, &mut self.page, Page::Gameplay, text.gameplay);
                    let issues = project
                        .diagnostics
                        .as_ref()
                        .map_or(0, |report| report.count());
                    let diagnostics = if issues > 0 {
                        format!("{} · {issues}", text.diagnostics)
                    } else {
                        text.diagnostics.to_owned()
                    };
                    design::navigation(ui, &mut self.page, Page::Diagnostics, &diagnostics);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    design::navigation(ui, &mut self.page, Page::Settings, text.settings);
                });
            });
    }
}
impl eframe::App for Modklin {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let value = match self.language {
            Language::English => "en",
            Language::Russian => "ru",
        };
        storage.set_string("language", value.to_owned());
        storage.set_string(
            "theme",
            if self.light_theme { "light" } else { "dark" }.to_owned(),
        );
        eframe::set_value(storage, home::RECENT_KEY, &self.recent);
    }

    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_open();
        self.configs.poll();
        let text = self.language.text();
        if context.input(|input| input.viewport().close_requested())
            && (self.configs.dirty() || self.configs.busy())
        {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.page = Page::Configs;
        }
        if let Some(project) = &self.project {
            design::status_bar(context, project, text);
        }
        self.show_sidebar(context, text);
        egui::TopBottomPanel::top("shell_gap")
            .exact_height(9.)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(context.style().visuals.extreme_bg_color))
            .show(context, |_| {});

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(context.style().visuals.extreme_bg_color)
                    .inner_margin(20),
            )
            .show(context, |ui| {
                design::surface(ui);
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
                        ui.set_max_width(920.0);
                        self.show_projects(ui, context, text);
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
                        if let Some(project) = &self.project {
                            self.configs.show_tools(ui, text, project);
                        }
                    }
                    Page::Gameplay => {
                        if let Some(project) = &self.project
                            && let Some(action) = self.gameplay.show(
                                ui,
                                text,
                                project,
                                self.configs.registry(),
                                self.configs.busy(),
                            )
                        {
                            match action {
                                gameplay_view::Action::OpenConfig(path) => {
                                    self.configs.open_file(context, project, path);
                                    self.page = Page::Configs;
                                }
                                gameplay_view::Action::EnsureRegistry => {
                                    self.configs.ensure_registry(context, project);
                                }
                            }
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
        self.watch_folder(context);
    }
}
