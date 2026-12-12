#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod locale;
mod project;

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui;
use locale::{Language, Text};
use project::Project;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 660.0])
            .with_min_inner_size([590.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Modklin",
        options,
        Box::new(|context| Ok(Box::new(Modklin::new(context)))),
    )
}

struct Modklin {
    language: Language,
    project: Option<Project>,
    search: String,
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
                show_project(ui, text, project, &mut self.search);
            } else if self.pending.is_none() {
                ui.add_space(36.0);
                ui.heading(text.heading);
                ui.label(text.intro);
            }
        });
    }
}

fn show_project(ui: &mut egui::Ui, text: &Text, project: &Project, search: &mut String) {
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
        .filter(|file| query.is_empty() || file.path.to_lowercase().contains(&query))
        .collect();
    if files.is_empty() {
        ui.weak(text.no_matches);
        return;
    }

    file_row(ui, text.file, text.size, true);
    egui::ScrollArea::vertical().show_rows(ui, 24.0, files.len(), |ui, range| {
        for file in &files[range] {
            file_row(
                ui,
                &file.path,
                &format!("{:.1} KiB", file.bytes as f64 / 1024.0),
                false,
            );
        }
    });
}

fn file_row(ui: &mut egui::Ui, name: &str, size: &str, header: bool) {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        let style = |label| {
            let label = egui::RichText::new(label);
            if header { label.strong() } else { label }
        };
        ui.add_sized(
            [width - 100.0, 24.0],
            egui::Label::new(style(name)).truncate(),
        )
        .on_hover_text(name);
        ui.label(style(size));
    });
}
