use crate::{
    diagnostics::Issue, jar::Loader, locale::Text, project::Project, workspace::side_name,
};
use eframe::egui::*;

pub enum Command {
    Check,
    Open(String),
    Disable(String),
}

pub fn show(ui: &mut Ui, t: &Text, project: &Project, idle: bool) -> Option<Command> {
    let Some(report) = &project.diagnostics else {
        ui.label(t.diagnostics_local_only);
        return None;
    };
    let mut command = None;
    ui.add_space(5.);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(idle, crate::ui::mc_theme::mc_button(t.recheck).emerald())
            .clicked()
        {
            command = Some(Command::Check)
        }
        ui.strong(format!("{} · {}", t.issues, report.count()));
        ui.weak(format!("{} · {}", t.recognized, report.recognized_jars));
        if report.unrecognized_jars > 0 {
            ui.weak(format!("{} · {}", t.unrecognized, report.unrecognized_jars));
        }
        if report.unchecked > 0 {
            ui.weak(format!("{} · {}", t.unchecked, report.unchecked));
        }
    });
    ui.weak(t.dependency_scope);
    ui.add_space(6.);
    ScrollArea::vertical()
        .id_salt("diagnostic_cards")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(1120.));
            if report.count() == 0 {
                ui.label(if report.recognized_jars == 0 {
                    t.no_metadata
                } else {
                    t.none_missing
                });
            }
            let mut card = |path: &str, warning: bool, title: String, detail: String| {
                let dark = ui.visuals().dark_mode;
                let color = match (warning, dark) {
                    (true, true) => Color32::from_rgb(235, 185, 104),
                    (true, false) => Color32::from_rgb(141, 84, 8),
                    (false, true) => Color32::from_rgb(240, 110, 110),
                    (false, false) => Color32::from_rgb(172, 47, 47),
                };
                let editable = project.prism_game.is_some()
                    && project
                        .files
                        .binary_search_by(|f| f.path.as_str().cmp(path))
                        .ok()
                        .is_some_and(|i| project.files[i].editable);
                Frame::new()
                    .fill(if dark {
                        Color32::from_gray(37)
                    } else {
                        ui.visuals().faint_bg_color
                    })
                    .stroke(Stroke::new(1_f32, color.gamma_multiply(0.45)))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(14, 11))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            Frame::new()
                                .fill(color.gamma_multiply(0.12))
                                .inner_margin(Margin::symmetric(6, 2))
                                .corner_radius(4)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(if warning {
                                            t.warning_badge
                                        } else {
                                            t.error_badge
                                        })
                                        .size(12.)
                                        .color(color),
                                    );
                                });
                            ui.add(Label::new(RichText::new(title).strong()).wrap());
                        });
                        ui.add(Label::new(detail).wrap());
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(crate::ui::mc_theme::mc_button(t.open_file).emerald())
                                .clicked()
                            {
                                command = Some(Command::Open(path.into()));
                            }
                            if editable
                                && ui
                                    .add_enabled(
                                        idle,
                                        crate::ui::mc_theme::mc_button(t.disable).red(),
                                    )
                                    .clicked()
                            {
                                command = Some(Command::Disable(path.into()));
                            }
                            ui.add(Label::new(RichText::new(path).weak().size(12.)).truncate())
                                .on_hover_text(path);
                        });
                    });
                ui.add_space(3.);
            };
            for (path, error) in &report.unreadable {
                card(path, false, t.unreadable.into(), error.clone())
            }
            for f in &report.findings {
                let path = &f.path;
                match &f.issue {
                    Issue::Loader(loader) => {
                        let name = project
                            .files
                            .binary_search_by(|f| f.path.cmp(path))
                            .ok()
                            .map_or(path.as_str(), |i| project.files[i].name());
                        let found = match loader {
                            Loader::Fabric => "Fabric",
                            Loader::NeoForge => "NeoForge",
                        };
                        card(
                            path,
                            true,
                            format!("{name} · {} ({found})", t.wrong_loader),
                            if report.forgified_api {
                                t.connector_api_hint.into()
                            } else if report.connector {
                                t.connector_hint.into()
                            } else {
                                format!(
                                    "{} · {}",
                                    t.current_project,
                                    project.loader.as_deref().unwrap_or("—")
                                )
                            },
                        );
                    }
                    Issue::Duplicate(id, other) => card(
                        path,
                        false,
                        format!("{} · {id}", t.duplicate),
                        other.clone(),
                    ),
                    Issue::Version {
                        owner,
                        id,
                        wanted,
                        actual,
                    } => card(
                        path,
                        false,
                        format!("{} · {owner}", t.wrong_version),
                        format!(
                            "{owner} {} {id} {wanted}  ·  {} {actual}",
                            t.requires, t.installed
                        ),
                    ),
                    Issue::Conflict {
                        owner,
                        id,
                        range,
                        actual,
                        warning,
                    } => card(
                        path,
                        *warning,
                        format!("{} · {owner}", t.conflict),
                        format!("{owner} × {id} {range}  ·  {} {actual}", t.installed),
                    ),
                }
            }
            for issue in &report.missing {
                card(
                    &issue.source,
                    false,
                    format!("{} · {}", t.possible_missing, issue.dependency_id),
                    format!(
                        "{} ({}) {} {} {} · {}",
                        issue.mod_name,
                        issue.mod_id,
                        t.requires,
                        issue.dependency_id,
                        issue.version_range.as_deref().unwrap_or("*"),
                        side_name(t, issue.side)
                    ),
                );
            }
        });
    command
}
