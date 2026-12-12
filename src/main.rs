#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod home;
mod locale;
mod neoforge;
mod prism;
mod project;

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui;
use locale::{Language, Text};
use neoforge::Side;
use project::Project;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 660.0])
            .with_min_inner_size([590.0, 420.0]),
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
    search: String,
    diagnostics_open: bool,
    pending: Option<Receiver<Result<Project, OpenError>>>,
    error: Option<OpenError>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Projects,
    Workspace,
    Settings,
}

enum OpenError {
    Read(io::Error),
    Edit(io::Error),
    Refresh(io::Error),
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
            search: String::new(),
            diagnostics_open: false,
            pending: None,
            error: None,
        }
    }

    fn open(&mut self, context: &egui::Context, path: PathBuf) {
        self.start_task(context, move || {
            project::open(path).map_err(OpenError::Read)
        });
    }

    fn toggle_mod(&mut self, context: &egui::Context, name: OsString) {
        let Some(project) = &self.project else { return };
        let Some(game) = project.prism_game.clone() else {
            return;
        };
        let source = project.source.clone();
        self.start_task(context, move || {
            prism::toggle_mod(&game, &name).map_err(OpenError::Edit)?;
            project::open(source).map_err(OpenError::Refresh)
        });
    }

    fn start_task(
        &mut self,
        context: &egui::Context,
        task: impl FnOnce() -> Result<Project, OpenError> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        self.pending = Some(receiver);
        self.error = None;
        std::thread::spawn(move || {
            let _ = sender.send(task());
            context.request_repaint();
        });
    }

    fn poll_open(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        match pending.try_recv() {
            Ok(Ok(project)) => {
                if self
                    .project
                    .as_ref()
                    .is_none_or(|current| current.source != project.source)
                {
                    self.search.clear();
                    self.diagnostics_open = false;
                }
                home::remember(&mut self.recent, &project);
                self.project = Some(project);
                if self.page != Page::Settings {
                    self.page = Page::Workspace;
                }
            }
            Ok(Err(error)) => {
                if matches!(error, OpenError::Refresh(_)) {
                    self.project = None;
                    if self.page == Page::Workspace {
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
}

fn apply_theme(context: &egui::Context, light: bool) {
    let mut visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    if !light {
        visuals.panel_fill = egui::Color32::from_rgb(23, 30, 34);
        visuals.selection.bg_fill = egui::Color32::from_rgb(41, 106, 92);
    }
    context.set_visuals(visuals);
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
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(context.style().visuals.extreme_bg_color)
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(context, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Modklin").size(20.0).strong());
                    ui.separator();
                    ui.selectable_value(&mut self.page, Page::Projects, text.projects);
                    if let Some(project) = &self.project {
                        let active =
                            egui::Button::selectable(self.page == Page::Workspace, &project.name)
                                .truncate();
                        if ui
                            .add_sized([ui.available_width().clamp(0.0, 190.0), 22.0], active)
                            .clicked()
                        {
                            self.page = Page::Workspace;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.selectable_value(&mut self.page, Page::Settings, text.settings);
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&context.style()).inner_margin(egui::Margin::same(22)),
            )
            .show(context, |ui| {
                if self.pending.is_some() {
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
                    Page::Workspace => {
                        if let Some(project) = &self.project
                            && let Some(name) = show_project(
                                ui,
                                text,
                                project,
                                &mut self.search,
                                &mut self.diagnostics_open,
                                self.pending.is_none(),
                            )
                        {
                            self.toggle_mod(context, name);
                        }
                    }
                }
            });
    }
}

fn show_project(
    ui: &mut egui::Ui,
    text: &Text,
    project: &Project,
    search: &mut String,
    diagnostics_open: &mut bool,
    can_edit: bool,
) -> Option<OsString> {
    ui.heading(&project.name);
    ui.weak(project.source.display().to_string());
    ui.horizontal_wrapped(|ui| {
        if let Some(version) = &project.minecraft {
            ui.label(format!("Minecraft {version}"));
        }
        if let Some(loader) = &project.loader {
            ui.label(loader);
        }
        ui.label(format!("{} · {}", text.files, project.files.len()));
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.selectable_value(diagnostics_open, false, text.files);
        ui.selectable_value(diagnostics_open, true, text.diagnostics);
    });
    ui.separator();

    if *diagnostics_open {
        show_diagnostics(ui, text, project);
        return None;
    }

    ui.add(egui::TextEdit::singleline(search).hint_text(text.search));
    if project.prism_game.is_some() && cfg!(windows) {
        ui.weak(text.prism_edit_hint);
    }
    ui.separator();

    if project.files.is_empty() {
        ui.weak(text.empty);
        return None;
    }
    let query = search.trim().to_lowercase();
    let files: Vec<_> = project
        .files
        .iter()
        .filter(|file| {
            query.is_empty()
                || file.path.to_lowercase().contains(&query)
                || file.mods.iter().any(|entry| {
                    entry.id.contains(&query) || entry.name().to_lowercase().contains(&query)
                })
        })
        .collect();
    if files.is_empty() {
        ui.weak(text.no_matches);
        return None;
    }

    file_row(ui, text.file, text.file, text.version, text.size, None);
    let mut toggle = None;
    egui::ScrollArea::vertical().show_rows(ui, 24.0, files.len(), |ui, range| {
        for file in &files[range] {
            let names = file
                .mods
                .iter()
                .map(|entry| entry.name())
                .collect::<Vec<_>>()
                .join(", ");
            let versions = file
                .mods
                .iter()
                .map(|entry| entry.version.as_deref().unwrap_or("—"))
                .collect::<Vec<_>>()
                .join(", ");
            let action = file
                .editable_mod
                .as_ref()
                .and_then(|name| prism::mod_enabled(name))
                .map(|enabled| (if enabled { text.disable } else { text.enable }, can_edit));
            if file_row(
                ui,
                if names.is_empty() { &file.path } else { &names },
                &file.path,
                &versions,
                &format!("{:.1} KiB", file.bytes as f64 / 1024.0),
                action,
            ) {
                toggle = file.editable_mod.clone();
            }
        }
    });
    toggle
}

fn file_row(
    ui: &mut egui::Ui,
    name: &str,
    path: &str,
    version: &str,
    size: &str,
    action: Option<(&str, bool)>,
) -> bool {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.add_sized(
            [(width - 343.0).max(0.0), 24.0],
            egui::Label::new(name).halign(egui::Align::Min).truncate(),
        )
        .on_hover_text(path);
        ui.add_sized(
            [140.0, 24.0],
            egui::Label::new(version)
                .halign(egui::Align::Min)
                .truncate(),
        )
        .on_hover_text(version);
        ui.add_sized([85.0, 24.0], egui::Label::new(size));
        action.is_some_and(|(label, enabled)| {
            ui.add_enabled(enabled, egui::Button::new(label)).clicked()
        })
    })
    .inner
}

fn show_diagnostics(ui: &mut egui::Ui, text: &Text, project: &Project) {
    let Some(report) = &project.diagnostics else {
        ui.label(text.diagnostics_local_only);
        return;
    };

    ui.weak(text.dependency_scope);
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{} · {}", text.recognized, report.recognized_jars));
        ui.label(format!(
            "{} · {}",
            text.unrecognized, report.unrecognized_jars
        ));
        ui.label(format!("{} · {}", text.unreadable, report.unreadable.len()));
    });
    egui::ScrollArea::vertical().show(ui, |ui| {
        if report.recognized_jars == 0 {
            ui.label(text.no_metadata);
        } else if report.missing.is_empty() {
            ui.label(text.none_missing);
        } else {
            ui.heading(text.possible_missing);
            for issue in &report.missing {
                let side = match issue.side {
                    Side::Both => text.both,
                    Side::Client => text.client,
                    Side::Server => text.server,
                };
                let dependency = match &issue.version_range {
                    Some(range) => format!("{} {range}", issue.dependency_id),
                    None => issue.dependency_id.clone(),
                };
                ui.label(format!(
                    "{} ({}) {} {dependency} · {side}",
                    issue.mod_name, issue.mod_id, text.requires
                ))
                .on_hover_text(&issue.source);
            }
        }
        if !report.unreadable.is_empty() {
            ui.separator();
            ui.heading(text.unreadable);
            for (file, error) in &report.unreadable {
                ui.label(file).on_hover_text(error);
            }
        }
    });
}
