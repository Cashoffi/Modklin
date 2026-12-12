use std::ffi::OsString;

use eframe::egui::{self, *};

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

        self.toolbar(ui, text);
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

        let mut toggle = None;
        ScrollArea::horizontal()
            .id_salt("table_x")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let width = ui.available_width().max(770.);
                let (header, _) = ui.allocate_exact_size(vec2(width, 32.), Sense::hover());
                let columns = Columns::new(header);
                for (i, label) in [
                    text.name,
                    text.version,
                    text.source,
                    text.side,
                    text.size,
                    text.on,
                ]
                .into_iter()
                .enumerate()
                {
                    cell(
                        ui,
                        columns.at(i + 2, header),
                        label,
                        13.,
                        ui.visuals().weak_text_color(),
                    );
                }
                divider(ui, header);
                ScrollArea::vertical()
                    .id_salt("file_rows")
                    .auto_shrink([false, false])
                    .show_rows(ui, 44., files.len(), |ui, range| {
                        for index in range {
                            let file = files[index];
                            let (row, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
                            if ui
                                .push_id(&file.path, |ui| {
                                    self.row(ui, text, file, &columns, row, can_edit)
                                })
                                .inner
                            {
                                toggle = file.editable_mod.clone();
                            }
                        }
                    });
            });
        toggle
    }

    fn toolbar(&mut self, ui: &mut Ui, text: &Text) {
        ScrollArea::horizontal().id_salt("filters").show(ui, |ui| {
            let tabs = [
                (FileFilter::All, text.all_files),
                (FileFilter::Mods, text.mods),
                (FileFilter::ResourcePacks, text.resourcepacks),
                (FileFilter::Shaders, text.shaders),
            ];
            let widths = tabs.map(|(_, label)| {
                ui.painter()
                    .layout_no_wrap(label.to_owned(), FontId::proportional(14.), Color32::WHITE)
                    .size()
                    .x
                    .ceil()
                    + 18.
            });
            let search_width =
                (ui.available_width() - widths.iter().sum::<f32>() - 140. - 5. * 6.).max(150.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                ui.spacing_mut().interact_size.y = 32.;
                ui.spacing_mut().button_padding = vec2(8., 4.);
                ui.add_sized(
                    [search_width, 32.],
                    TextEdit::singleline(&mut self.search)
                        .hint_text(text.search)
                        .margin(Margin::symmetric(10, 0))
                        .vertical_align(Align::Center),
                );
                for ((filter, label), width) in tabs.into_iter().zip(widths) {
                    let active = self.filter == filter;
                    let v = ui.visuals();
                    let color = if active {
                        v.strong_text_color()
                    } else {
                        v.weak_text_color()
                    };
                    let fill = if active {
                        v.faint_bg_color
                    } else {
                        Color32::TRANSPARENT
                    };
                    if ui
                        .add_sized(
                            [width, 32.],
                            Button::new(RichText::new(label).color(color))
                                .fill(fill)
                                .stroke(Stroke::NONE)
                                .corner_radius(6),
                        )
                        .clicked()
                    {
                        self.filter = filter;
                    }
                }
                ComboBox::from_id_salt("file_sort")
                    .width(140.)
                    .selected_text(match self.sort {
                        Sort::Name => text.sort_name,
                        Sort::Size => text.sort_size,
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.sort, Sort::Name, text.sort_name);
                        ui.selectable_value(&mut self.sort, Sort::Size, text.sort_size);
                    });
            });
        });
    }

    fn row(
        &mut self,
        ui: &mut Ui,
        text: &Text,
        file: &ProjectFile,
        columns: &Columns,
        row: Rect,
        can_edit: bool,
    ) -> bool {
        let col = |i| columns.at(i, row);
        let selected = self.selected.as_deref().is_some_and(|path| {
            path == file.path || path.strip_suffix(".disabled").unwrap_or(path) == file.key()
        });
        let check = ui.interact(col(0), ui.id().with("check"), Sense::click());
        check.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, selected, file.name())
        });
        let details = ui
            .interact(
                col(1).union(col(2)),
                ui.id().with("details"),
                Sense::click(),
            )
            .on_hover_text(&file.path);
        details.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, file.name()));
        if details.clicked() || check.clicked() {
            self.selected = if check.clicked() && selected {
                None
            } else {
                Some(file.path.clone())
            };
        }
        let v = ui.visuals();
        let fg = v.text_color();
        let muted = v.weak_text_color();
        let p = ui.painter();
        if details.hovered() || details.has_focus() {
            p.rect_filled(row, 0, v.faint_bg_color);
        }
        let box_rect = Rect::from_center_size(col(0).center(), Vec2::splat(15.));
        if selected {
            p.rect_filled(box_rect, 3, crate::design::ACCENT);
            let c = box_rect.center();
            p.add(Shape::line(
                vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(4., -3.)],
                Stroke::new(1.6_f32, Color32::from_gray(20)),
            ));
        } else {
            p.rect_stroke(
                box_rect,
                3,
                Stroke::new(
                    1.0_f32,
                    if check.hovered() || check.has_focus() {
                        fg
                    } else {
                        muted
                    },
                ),
                StrokeKind::Inside,
            );
        }
        let tile = Rect::from_center_size(col(1).left_center() + vec2(14., 0.), Vec2::splat(28.));
        p.rect_filled(tile, 6, v.faint_bg_color);
        p.text(
            tile.center(),
            Align2::CENTER_CENTER,
            file.name().chars().next().unwrap_or('?'),
            FontId::proportional(14.),
            fg,
        );
        cell(ui, col(2), file.name(), 14., fg);
        cell(ui, col(3), file.version().unwrap_or("—"), 14., fg);
        cell(ui, col(4), file.catalog.unwrap_or("—"), 13., muted);
        if let Some(side) = file.side() {
            let label = side_name(text, side);
            let galley = p.layout_no_wrap(label.to_owned(), FontId::proportional(12.), fg);
            let badge = Rect::from_min_size(
                col(5).left_center() - vec2(0., 11.),
                vec2(galley.size().x + 14., 22.),
            );
            p.rect_filled(badge, 4, v.faint_bg_color);
            p.galley(badge.center() - galley.size() * 0.5, galley, fg);
        } else {
            cell(ui, col(5), "—", 13., muted);
        }
        cell(ui, col(6), &format_size(file.bytes), 13., muted);
        divider(ui, row);
        if let Some(enabled) = file.enabled {
            return switch(
                ui,
                col(7),
                enabled,
                can_edit && file.editable_mod.is_some(),
                text,
            );
        }
        cell(ui, col(7), "—", 13., muted);
        false
    }
}

struct Columns([f32; 9]);

impl Columns {
    fn new(header: Rect) -> Self {
        let mut edges = [header.left(); 9];
        let widths = [32., 36., header.width() - 618., 180., 100., 120., 90., 60.];
        for (i, width) in widths.into_iter().enumerate() {
            edges[i + 1] = edges[i] + width;
        }
        Self(edges)
    }
    fn at(&self, i: usize, row: Rect) -> Rect {
        Rect::from_x_y_ranges(self.0[i]..=self.0[i + 1], row.y_range())
    }
}

fn divider(ui: &Ui, r: Rect) {
    let color = if ui.visuals().dark_mode {
        Color32::from_white_alpha(15)
    } else {
        Color32::from_black_alpha(15)
    };
    ui.painter()
        .hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0_f32, color));
}

fn cell(ui: &Ui, r: Rect, label: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        FontId::proportional(size),
        color,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 8.);
    let galley = ui.painter().layout_job(job);
    if galley.elided {
        ui.interact(
            r,
            ui.id().with(("full", r.left().to_bits())),
            Sense::hover(),
        )
        .on_hover_text(label);
    }
    ui.painter().galley(
        r.left_center() - vec2(0., galley.size().y * 0.5),
        galley,
        color,
    );
}

fn switch(ui: &Ui, r: Rect, on: bool, editable: bool, text: &Text) -> bool {
    let track = Rect::from_center_size(r.left_center() + vec2(17., 0.), vec2(34., 18.));
    let response = ui.interact(
        track,
        ui.id().with("switch"),
        if editable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let action = if on { text.disable } else { text.enable };
    let status = if on { text.on } else { text.off };
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, editable, on, action));
    let fill = if on {
        crate::design::ACCENT
    } else {
        Color32::from_gray(90)
    };
    ui.painter().rect_filled(track, 9, fill);
    if editable && (response.has_focus() || response.hovered()) {
        ui.painter().rect_stroke(
            track.expand(2.),
            11,
            Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
            StrokeKind::Outside,
        );
    }
    ui.painter().circle_filled(
        track.center() + vec2(if on { 8. } else { -8. }, 0.),
        6.5,
        Color32::WHITE,
    );
    response
        .on_hover_text(if editable { action } else { status })
        .clicked()
        && editable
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;

    #[test]
    fn file_grid_aligns_in_both_languages() {
        let project = Project {
            name: "Test".into(),
            source: Default::default(),
            minecraft: None,
            loader: None,
            files: (0..200)
                .map(|i| ProjectFile {
                    path: format!("mods/Test{i:03}.jar"),
                    bytes: 1024,
                    mods: vec![],
                    editable_mod: None,
                    enabled: Some(true),
                    index: None,
                    catalog: Some("Modrinth"),
                })
                .collect(),
            diagnostics: None,
            prism_game: None,
            snapshot: None,
        };
        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for width in [490., 930., 1600.] {
                let ctx = Context::default();
                crate::design::apply_theme(&ctx, false);
                let mut workspace = Workspace::default();
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        workspace.show(ui, text, &project, false, true);
                    });
                });
                let positions = |label: &str| {
                    output
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.text() == label => Some(t.pos),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                };
                let names = positions("Test000.jar");
                assert_eq!(names[0].x, positions(text.name)[0].x);
                assert_eq!(positions("Test001.jar")[0].y - names[0].y, 44.);
                let sources = positions("Modrinth");
                assert!((2..20).contains(&sources.len()));
                assert!(
                    sources
                        .iter()
                        .all(|pos| pos.x == positions(text.source)[0].x)
                );
                assert_eq!(
                    positions(text.side)[0].x - positions(text.source)[0].x,
                    100.
                );
                assert_eq!(positions(text.on)[0].x - positions(text.version)[0].x, 490.);
                assert_eq!(positions(text.mods)[0].y, positions(text.shaders)[0].y);
            }
        }
    }
}
