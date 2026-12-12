use std::ffi::OsString;

use eframe::egui;

use crate::locale::Text;
use crate::neoforge::Side;
use crate::project::{Project, ProjectFile};

#[derive(Default)]
pub struct Workspace {
    search: String,
    filter: FileFilter,
    sort: Sort,
    selected: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum FileFilter {
    #[default]
    All,
    Mods,
    ResourcePacks,
    Shaders,
}

impl FileFilter {
    fn matches(self, path: &str) -> bool {
        match self {
            Self::All => true,
            Self::Mods => path.starts_with("mods/"),
            Self::ResourcePacks => path.starts_with("resourcepacks/"),
            Self::Shaders => path.starts_with("shaderpacks/"),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Name,
    Size,
}

impl Workspace {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        text: &Text,
        project: &Project,
        diagnostics: bool,
        can_edit: bool,
    ) -> Option<OsString> {
        ui.heading(egui::RichText::new(&project.name).size(27.0));
        ui.horizontal_wrapped(|ui| {
            if let Some(version) = &project.minecraft {
                ui.label(format!("Minecraft {version}"));
            }
            if let Some(loader) = &project.loader {
                ui.label(loader);
            }
            ui.weak(format!("{} · {}", text.files, project.files.len()));
        })
        .response
        .on_hover_text(project.source.display().to_string());
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(5.0);

        if diagnostics {
            ui.heading(text.diagnostics);
            show_diagnostics(ui, text, project);
            return None;
        }

        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(text.search)
                    .desired_width(235.0),
            );
            egui::ComboBox::from_id_salt("file_sort")
                .selected_text(match self.sort {
                    Sort::Name => text.sort_name,
                    Sort::Size => text.sort_size,
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.sort, Sort::Name, text.sort_name);
                    ui.selectable_value(&mut self.sort, Sort::Size, text.sort_size);
                });
        });
        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (FileFilter::All, text.all_files),
                (FileFilter::Mods, text.mods),
                (FileFilter::ResourcePacks, text.resourcepacks),
                (FileFilter::Shaders, text.shaders),
            ] {
                ui.selectable_value(&mut self.filter, filter, label);
            }
        });
        if project.prism_game.is_some() && cfg!(windows) {
            ui.weak(text.prism_edit_hint);
        }
        ui.add_space(6.0);

        if project.files.is_empty() {
            ui.weak(text.empty);
            return None;
        }
        let query = self.search.trim().to_lowercase();
        let mut files: Vec<_> = project
            .files
            .iter()
            .filter(|file| {
                self.filter.matches(&file.path)
                    && (query.is_empty()
                        || file.path.to_lowercase().contains(&query)
                        || file.name().to_lowercase().contains(&query)
                        || file.mods.iter().any(|entry| entry.id.contains(&query)))
            })
            .collect();
        match self.sort {
            Sort::Name => files.sort_by_cached_key(|file| file.name().to_lowercase()),
            Sort::Size => files.sort_by_key(|file| std::cmp::Reverse(file.bytes)),
        }
        if files.is_empty() {
            ui.weak(text.no_matches);
            return None;
        }

        if let Some(key) = &self.selected
            && let Some(file) = project
                .files
                .iter()
                .find(|file| &file.path == key)
                .or_else(|| {
                    project
                        .files
                        .iter()
                        .find(|file| file.key() == key.strip_suffix(".disabled").unwrap_or(key))
                })
        {
            show_details(ui, text, file, &mut self.selected);
        }

        let width = (ui.available_width() - 5.0 * ui.spacing().item_spacing.x - 12.0).max(0.0);
        let columns = [
            width * 0.35,
            width * 0.16,
            width * 0.13,
            width * 0.15,
            width * 0.10,
            width * 0.11,
        ];
        ui.horizontal(|ui| {
            for (width, label) in columns.into_iter().zip([
                text.name,
                text.version,
                text.source,
                text.side,
                text.size,
                text.status,
            ]) {
                cell(ui, width, egui::RichText::new(label).weak().strong());
            }
        });
        ui.separator();
        let mut toggle = None;
        egui::ScrollArea::vertical().show_rows(ui, 30.0, files.len(), |ui, range| {
            for index in range {
                let file = files[index];
                if index % 2 == 0 {
                    let rect = egui::Rect::from_min_size(
                        ui.cursor().min,
                        egui::vec2(ui.available_width(), 30.0),
                    );
                    ui.painter()
                        .rect_filled(rect, 3.0, ui.visuals().faint_bg_color);
                }
                ui.horizontal(|ui| {
                    let selected = self.selected.as_deref() == Some(&file.path);
                    let size = egui::vec2(columns[0], 30.0);
                    if ui
                        .allocate_ui_with_layout(
                            size,
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Button::selectable(selected, file.name())
                                        .min_size(size)
                                        .truncate(),
                                )
                            },
                        )
                        .inner
                        .on_hover_text(&file.path)
                        .clicked()
                    {
                        self.selected = Some(file.path.clone());
                    }
                    for (width, value) in columns[1..5].iter().zip([
                        file.version().unwrap_or("—").to_owned(),
                        file.catalog.unwrap_or("—").to_owned(),
                        file.side()
                            .map(|side| side_name(text, side))
                            .unwrap_or("—")
                            .to_owned(),
                        format_size(file.bytes),
                    ]) {
                        cell(ui, *width, value);
                    }
                    if let Some(enabled) = file.enabled {
                        let label = if enabled { text.on } else { text.off };
                        let action = if enabled { text.disable } else { text.enable };
                        if let Some(name) = &file.editable_mod {
                            let response = ui
                                .add_enabled_ui(can_edit, |ui| {
                                    ui.add_sized(
                                        [columns[5], 24.0],
                                        egui::Button::selectable(enabled, label),
                                    )
                                })
                                .inner
                                .on_hover_text(action);
                            if response.clicked() {
                                toggle = Some(name.clone());
                            }
                        } else {
                            cell(ui, columns[5], label);
                        }
                    } else {
                        cell(ui, columns[5], "—");
                    }
                });
            }
        });
        toggle
    }
}

fn cell(ui: &mut egui::Ui, width: f32, label: impl Into<egui::WidgetText>) {
    let label = label.into();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 30.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| ui.add(egui::Label::new(label.clone()).truncate()),
    )
    .inner
    .on_hover_text(label);
}

fn format_size(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if bytes >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    } else {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    }
}

fn side_name(text: &Text, side: Side) -> &'static str {
    match side {
        Side::Both => text.both,
        Side::Client => text.client,
        Side::Server => text.server,
    }
}

fn show_details(ui: &mut egui::Ui, text: &Text, file: &ProjectFile, selected: &mut Option<String>) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong(file.name());
                if ui.small_button(text.close_details).clicked() {
                    *selected = None;
                }
            });
            ui.weak(&file.path);
            egui::ScrollArea::vertical()
                .id_salt("file_details")
                .max_height(145.0)
                .show(ui, |ui| {
                    if let Some(channel) = file
                        .index
                        .as_ref()
                        .and_then(|entry| entry.channel.as_deref())
                    {
                        ui.label(format!("{} · {channel}", text.channel));
                    }
                    for entry in &file.mods {
                        ui.label(format!("{} · {}", entry.name(), entry.id));
                        if let Some(authors) = &entry.authors {
                            ui.label(format!("{} · {authors}", text.authors));
                        }
                        if let Some(license) = &entry.license {
                            ui.label(format!("{} · {license}", text.license));
                        }
                        if let Some(description) = &entry.description {
                            ui.label(description);
                        }
                        for dependency in entry
                            .dependencies
                            .iter()
                            .filter(|dependency| dependency.required())
                        {
                            ui.weak(format!(
                                "{} {} {} · {}",
                                text.requires,
                                dependency.id,
                                dependency.version_range.as_deref().unwrap_or(""),
                                side_name(text, dependency.side)
                            ));
                        }
                    }
                });
        });
    ui.add_space(8.0);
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
                let side = side_name(text, issue.side);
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
