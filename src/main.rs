#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod locale;
mod neoforge;
mod project;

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
    project: Option<Project>,
    search: String,
    diagnostics_open: bool,
    pending: Option<Receiver<io::Result<Project>>>,
    error: Option<OpenError>,
}

enum OpenError {
    Read(io::Error),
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
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(23, 30, 34);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(41, 106, 92);
        context.egui_ctx.set_visuals(visuals);
        Self {
            language,
            project: None,
            search: String::new(),
            diagnostics_open: false,
            pending: None,
            error: None,
        }
    }

    fn open(&mut self, context: &egui::Context, path: PathBuf) {
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        self.pending = Some(receiver);
        self.error = None;
        std::thread::spawn(move || {
            let _ = sender.send(project::open(path));
            context.request_repaint();
        });
    }

    fn poll_open(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        match pending.try_recv() {
            Ok(Ok(project)) => {
                self.project = Some(project);
                self.search.clear();
                self.diagnostics_open = false;
            }
            Ok(Err(error)) => self.error = Some(OpenError::Read(error)),
            Err(TryRecvError::Disconnected) => self.error = Some(OpenError::Worker),
            Err(TryRecvError::Empty) => return,
        }
        self.pending = None;
    }
}

impl eframe::App for Modklin {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let value = match self.language {
            Language::English => "en",
            Language::Russian => "ru",
        };
        storage.set_string("language", value.to_owned());
    }

    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_open();
        egui::TopBottomPanel::top("toolbar").show(context, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Modklin");
                ui.separator();
                ui.add_enabled_ui(self.pending.is_none(), |ui| {
                    let text = self.language.text();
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("language")
                        .selected_text(match self.language {
                            Language::English => "English",
                            Language::Russian => "Русский",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.language, Language::English, "English");
                            ui.selectable_value(&mut self.language, Language::Russian, "Русский");
                        });
                });
            });
            ui.add_space(6.0);
        });

        let text = self.language.text();
        egui::CentralPanel::default().show(context, |ui| {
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
                    OpenError::Worker => text.worker_failed,
                };
                if !message.is_empty() {
                    ui.colored_label(egui::Color32::LIGHT_RED, message);
                }
            }

            if let Some(project) = &self.project {
                show_project(
                    ui,
                    text,
                    project,
                    &mut self.search,
                    &mut self.diagnostics_open,
                );
            } else if self.pending.is_none() {
                ui.add_space(36.0);
                ui.heading(text.heading);
                ui.label(text.intro);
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
) {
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
        return;
    }

    ui.add(egui::TextEdit::singleline(search).hint_text(text.search));
    ui.separator();

    if project.files.is_empty() {
        ui.weak(text.empty);
        return;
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
        return;
    }

    file_row(ui, text.file, text.file, text.version, text.size, true);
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
            file_row(
                ui,
                if names.is_empty() { &file.path } else { &names },
                &file.path,
                &versions,
                &format!("{:.1} KiB", file.bytes as f64 / 1024.0),
                false,
            );
        }
    });
}

fn file_row(ui: &mut egui::Ui, name: &str, path: &str, version: &str, size: &str, header: bool) {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        let style = |label| {
            let label = egui::RichText::new(label);
            if header { label.strong() } else { label }
        };
        ui.add_sized(
            [(width - 246.0).max(0.0), 24.0],
            egui::Label::new(style(name))
                .halign(egui::Align::Min)
                .truncate(),
        )
        .on_hover_text(path);
        ui.add_sized(
            [140.0, 24.0],
            egui::Label::new(style(version))
                .halign(egui::Align::Min)
                .truncate(),
        )
        .on_hover_text(version);
        ui.label(style(size));
    });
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
