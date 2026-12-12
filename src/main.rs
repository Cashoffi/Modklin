#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod folder_snapshot;
mod home;
mod locale;
mod neoforge;
mod prism;
mod project;
mod workspace;

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;
use locale::{Language, Text};
use project::Project;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 660.0])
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
    Diagnostics,
    Settings,
}

impl Page {
    fn is_workspace(self) -> bool {
        matches!(self, Self::Files | Self::Diagnostics)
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
        apply_theme(&context.egui_ctx, light_theme);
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

    fn toggle_mod(&mut self, context: &egui::Context, name: OsString) {
        let Some(project) = &self.project else { return };
        let Some(game) = project.prism_game.clone() else {
            return;
        };
        let source = project.source.clone();
        self.start_task(context, false, move || {
            prism::toggle_mod(&game, &name).map_err(OpenError::Edit)?;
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
        ui.heading(egui::RichText::new(text.projects).size(28.0));
        ui.add_space(12.0);
        egui::Frame::group(ui.style())
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.heading(text.heading);
                ui.label(text.intro);
                ui.add_space(8.0);
                ui.add_enabled_ui(self.pending.is_none(), |ui| {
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
        match home::show_recent(ui, text, &self.recent, self.pending.is_none()) {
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
                    apply_theme(ui.ctx(), self.light_theme);
                }
            });
    }

    fn show_sidebar(&mut self, context: &egui::Context, text: &Text) {
        let visuals = &context.style().visuals;
        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(206.0)
            .frame(
                egui::Frame::new()
                    .fill(visuals.extreme_bg_color)
                    .inner_margin(egui::Margin::symmetric(14, 18)),
            )
            .show(context, |ui| {
                ui.set_min_width(178.0);
                ui.label(egui::RichText::new("Modklin").size(23.0).strong());
                ui.add_space(16.0);
                navigation(ui, &mut self.page, Page::Projects, text.projects);
                ui.add_space(5.0);
                navigation(ui, &mut self.page, Page::Settings, text.settings);

                if let Some(project) = &self.project {
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(9.0);
                    ui.weak(text.current_project);
                    ui.add(
                        egui::Label::new(egui::RichText::new(&project.name).strong()).truncate(),
                    )
                    .on_hover_text(project.source.display().to_string());
                    ui.add_space(8.0);
                    navigation(ui, &mut self.page, Page::Files, text.files);
                    ui.add_space(4.0);
                    let issues = project
                        .diagnostics
                        .as_ref()
                        .map_or(0, |report| report.unreadable.len() + report.missing.len());
                    let diagnostics = if issues > 0 {
                        format!("{} · {issues}", text.diagnostics)
                    } else {
                        text.diagnostics.to_owned()
                    };
                    navigation(ui, &mut self.page, Page::Diagnostics, diagnostics);
                }
            });
    }
}

fn navigation(
    ui: &mut egui::Ui,
    page: &mut Page,
    target: Page,
    label: impl Into<egui::WidgetText>,
) {
    let active = *page == target;
    let size = egui::vec2(ui.available_width(), 31.0);
    let button = egui::Button::selectable(active, label)
        .min_size(size)
        .truncate();
    if ui
        .allocate_ui_with_layout(
            size,
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| ui.add(button),
        )
        .inner
        .clicked()
    {
        *page = target;
    }
}

fn apply_theme(context: &egui::Context, light: bool) {
    let mut visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    let rgb = egui::Color32::from_rgb;
    if light {
        visuals.panel_fill = rgb(249, 246, 239);
        visuals.extreme_bg_color = rgb(239, 233, 223);
        visuals.selection.bg_fill = rgb(233, 203, 169);
    } else {
        visuals.panel_fill = rgb(27, 35, 40);
        visuals.extreme_bg_color = rgb(19, 26, 31);
        visuals.faint_bg_color = rgb(33, 43, 49);
        visuals.selection.bg_fill = rgb(102, 69, 45);
        visuals.selection.stroke.color = rgb(255, 226, 192);
        visuals.widgets.noninteractive.fg_stroke.color = rgb(207, 220, 224);
    }
    context.set_visuals(visuals);
    context.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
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
        let text = self.language.text();
        self.show_sidebar(context, text);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&context.style()).inner_margin(egui::Margin::same(22)),
            )
            .show(context, |ui| {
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
                    Page::Files | Page::Diagnostics => {
                        if let Some(project) = &self.project
                            && let Some(name) = self.workspace.show(
                                ui,
                                text,
                                project,
                                self.page == Page::Diagnostics,
                                self.pending.is_none(),
                            )
                        {
                            self.toggle_mod(context, name);
                        }
                    }
                }
            });
        self.watch_folder(context);
    }
}
