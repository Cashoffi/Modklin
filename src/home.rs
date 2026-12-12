use std::path::PathBuf;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::{locale::Text, project::Project};

pub const RECENT_KEY: &str = "recent_projects";
const RECENT_LIMIT: usize = 16;

#[derive(Deserialize, Serialize)]
pub struct RecentProject {
    source: PathBuf,
    name: String,
    minecraft: Option<String>,
    loader: Option<String>,
    file_count: usize,
}

pub fn remember(recent: &mut Vec<RecentProject>, project: &Project) {
    recent.retain(|entry| entry.source != project.source);
    recent.insert(
        0,
        RecentProject {
            source: project.source.clone(),
            name: project.name.clone(),
            minecraft: project.minecraft.clone(),
            loader: project.loader.clone(),
            file_count: project.files.len(),
        },
    );
    recent.truncate(RECENT_LIMIT);
}

pub enum Action {
    Open(PathBuf),
    Forget(usize),
}

pub fn show_recent(
    ui: &mut egui::Ui,
    text: &Text,
    recent: &[RecentProject],
    can_open: bool,
) -> Option<Action> {
    ui.heading(text.recent);
    ui.add_space(6.0);
    if recent.is_empty() {
        ui.weak(text.no_recent);
        return None;
    }

    let mut action = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (index, entry) in recent.iter().enumerate() {
            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let name = egui::RichText::new(&entry.name).strong();
                    if ui
                        .add_enabled(can_open, egui::Button::new(name).wrap())
                        .clicked()
                    {
                        action = Some(Action::Open(entry.source.clone()));
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(entry.source.display().to_string()).weak(),
                        )
                        .truncate(),
                    )
                    .on_hover_text(entry.source.display().to_string());
                    ui.horizontal_wrapped(|ui| {
                        if let Some(version) = &entry.minecraft {
                            ui.label(format!("Minecraft {version}"));
                        }
                        if let Some(loader) = &entry.loader {
                            ui.label(loader);
                        }
                        ui.label(format!("{} · {}", text.files, entry.file_count));
                        if ui.small_button(text.forget).clicked() {
                            action = Some(Action::Forget(index));
                        }
                    });
                });
            ui.add_space(6.0);
        }
    });
    action
}
