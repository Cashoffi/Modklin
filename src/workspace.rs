use crate::prism::{Action, Edit};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, *};

use crate::jar::Side;
use crate::locale::Text;
use crate::project::{Project, ProjectFile};

pub(crate) fn diagnostic_tabs(ui: &mut egui::Ui, text: &Text, tab: &mut usize) {
    let l = text.logs();
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(tab, 0, l.checks);
        ui.selectable_value(tab, 1, l.tab);
        ui.selectable_value(tab, 2, text.launch().tab);
    });
}

#[derive(Default)]
pub struct Workspace {
    crashes: crate::crash_view::View,
    diagnostics_tab: usize,
    launch: crate::launch_view::View,
    pub recheck: bool,
    pub show_file: bool,
    search: String,
    filter: FileFilter,
    sort: Sort,
    selected: Option<String>,
    checked: HashSet<String>,
    bar: crate::bulk::Bar,
    logos: HashMap<String, Option<TextureHandle>>,
    missing_mod_logo: Option<TextureHandle>,
    logo_job: Option<Receiver<(String, Option<crate::recipe_assets::Icon>)>>,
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
    pub fn refresh(&mut self, project: &Project, edited: bool) {
        self.logo_job = None;
        self.logos.clear();
        self.bar.cancel_confirmation();
        self.crashes.reset();
        self.launch = Default::default();
        if edited {
            self.checked.clear();
        } else {
            let paths: HashSet<_> = project.files.iter().map(|f| f.path.as_str()).collect();
            self.checked.retain(|p| paths.contains(p.as_str()));
        }
    }

    fn update_logos(&mut self, ctx: &Context, project: &Project) {
        self.missing_mod_logo.get_or_insert_with(|| {
            let icon = crate::app_icon();
            ctx.load_texture(
                "Modklin mod logo placeholder",
                ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                ),
                TextureOptions::LINEAR,
            )
        });
        if let Some(job) = &self.logo_job {
            loop {
                match job.try_recv() {
                    Ok((path, icon)) => {
                        self.logos.insert(
                            path.clone(),
                            icon.map(|icon| {
                                ctx.load_texture(
                                    path,
                                    ColorImage::from_rgba_unmultiplied(
                                        [icon.width, icon.height],
                                        &icon.rgba,
                                    ),
                                    TextureOptions::LINEAR,
                                )
                            }),
                        );
                    }
                    Err(mpsc::TryRecvError::Empty) => return,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
            }
            self.logo_job = None;
        }
        let root = project.prism_game.as_ref().unwrap_or(&project.source);
        if root
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mrpack"))
        {
            return;
        }
        let paths: Vec<_> = project
            .files
            .iter()
            .filter(|file| file.path.starts_with("mods/") && !self.logos.contains_key(&file.path))
            .map(|file| file.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        let root = root.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.logo_job = Some(receiver);
        std::thread::spawn(move || {
            for path in paths {
                let icon = crate::recipe_assets::mod_logo(&root, &path);
                if sender.send((path, icon)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        text: &Text,
        project: &Project,
        diagnostics: bool,
        can_edit: bool,
    ) -> Option<Edit> {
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
            diagnostic_tabs(ui, text, &mut self.diagnostics_tab);
            match self.diagnostics_tab {
                1 => return self.crashes.show(ui, text, project, can_edit),
                2 => {
                    self.launch.show(ui, text, project, can_edit);
                    return None;
                }
                _ => {}
            }
            match crate::report::show(ui, text, project, can_edit)? {
                crate::report::Command::Check => self.recheck = true,
                crate::report::Command::Open(path) => {
                    self.selected = Some(path.clone());
                    self.search = path;
                    self.filter = FileFilter::All;
                    self.show_file = true;
                }
                crate::report::Command::Disable(path) => {
                    return Some(Edit {
                        action: Action::SetEnabled(false),
                        paths: vec![path],
                    });
                }
            }
            return None;
        }

        self.update_logos(ui.ctx(), project);
        let anchor = ui.max_rect().center_bottom() - vec2(0., 4.);
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.checked.clear();
            self.bar.cancel_confirmation();
        }
        self.toolbar(ui, text);
        if project.prism_game.is_some() && cfg!(windows) {
            ui.weak(text.prism_edit_hint);
        }
        ui.add_space(6.0);

        if project.files.is_empty() {
            ui.weak(text.empty);
            return self
                .bar
                .show(ui.ctx(), anchor, text, project, &mut self.checked, can_edit);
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
            return self
                .bar
                .show(ui.ctx(), anchor, text, project, &mut self.checked, can_edit);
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
                let marked = files
                    .iter()
                    .filter(|f| self.checked.contains(&f.path))
                    .count();
                let all = marked == files.len();
                if checkbox(
                    ui,
                    columns.at(0, header),
                    text.select_all,
                    all,
                    marked > 0 && !all,
                )
                .on_hover_text(text.select_all)
                .clicked()
                {
                    for file in &files {
                        if all {
                            self.checked.remove(&file.path);
                        } else {
                            self.checked.insert(file.path.clone());
                        }
                    }
                }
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
                    .show_rows(
                        ui,
                        44.,
                        files.len() + if self.checked.is_empty() { 0 } else { 2 },
                        |ui, range| {
                            for index in range.take_while(|i| *i < files.len()) {
                                let file = files[index];
                                let (row, _) =
                                    ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
                                if ui
                                    .push_id(&file.path, |ui| {
                                        self.row(ui, text, file, &columns, row, can_edit)
                                    })
                                    .inner
                                {
                                    toggle = Some(Edit {
                                        action: Action::SetEnabled(file.enabled == Some(false)),
                                        paths: vec![file.path.clone()],
                                    });
                                }
                            }
                        },
                    );
            });
        toggle.or_else(|| {
            self.bar
                .show(ui.ctx(), anchor, text, project, &mut self.checked, can_edit)
        })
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
            let segment_width = widths.iter().sum::<f32>() + 8.;
            let search_width =
                (ui.available_width() - segment_width - 140. - 16.).clamp(150., 360.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                ui.spacing_mut().interact_size.y = 32.;
                ui.spacing_mut().button_padding = vec2(8., 4.);
                let search = ui.add_sized(
                    [search_width, 32.],
                    TextEdit::singleline(&mut self.search)
                        .hint_text(text.search)
                        .margin(Margin {
                            left: 32,
                            right: 10,
                            top: 0,
                            bottom: 0,
                        })
                        .vertical_align(Align::Center),
                );
                let center = search.rect.left_center() + vec2(14., -1.);
                let stroke = Stroke::new(1.4_f32, ui.visuals().weak_text_color());
                ui.painter().circle_stroke(center, 5., stroke);
                ui.painter()
                    .line_segment([center + vec2(3.5, 3.5), center + vec2(7.5, 7.5)], stroke);
                let fill = if ui.visuals().dark_mode {
                    Color32::from_gray(22)
                } else {
                    ui.visuals().extreme_bg_color
                };
                Frame::new()
                    .fill(fill)
                    .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                    .corner_radius(7)
                    .inner_margin(3)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.spacing_mut().interact_size.y = 24.;
                        ui.spacing_mut().button_padding.y = 1.;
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
                                    [width, 24.],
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
                    });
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
        let v = ui.visuals();
        let fg = v.text_color();
        let muted = v.weak_text_color();
        let p = ui.painter();
        if ui.rect_contains_pointer(row) {
            p.rect_filled(
                row,
                0,
                if v.dark_mode {
                    Color32::from_gray(34)
                } else {
                    Color32::from_gray(240)
                },
            );
        }
        let selected = self.checked.contains(&file.path);
        if checkbox(ui, col(0), file.name(), selected, false).clicked() {
            if selected {
                self.checked.remove(&file.path);
            } else {
                self.checked.insert(file.path.clone());
            }
        }
        let details = ui
            .interact(
                col(1).union(col(2)),
                ui.id().with("details"),
                Sense::click(),
            )
            .on_hover_text(&file.path);
        details.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, file.name()));
        if details.clicked() {
            self.selected = Some(file.path.clone());
        }
        let tile = Rect::from_center_size(col(1).left_center() + vec2(14., 0.), Vec2::splat(28.));
        p.rect_filled(tile, 6, v.faint_bg_color);
        let texture = self
            .logos
            .get(&file.path)
            .and_then(Option::as_ref)
            .or_else(|| {
                if file.path.starts_with("mods/") {
                    self.missing_mod_logo.as_ref()
                } else {
                    None
                }
            });
        if let Some(texture) = texture {
            let size = texture.size_vec2();
            let rect = Rect::from_center_size(tile.center(), size * (24. / size.x.max(size.y)));
            p.image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            p.text(
                tile.center(),
                Align2::CENTER_CENTER,
                file.name().chars().next().unwrap_or('?'),
                FontId::proportional(18.),
                fg,
            );
        }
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
            return switch(ui, col(7), enabled, can_edit && file.editable, text);
        }
        cell(ui, col(7), "—", 13., muted);
        false
    }
}

fn checkbox(ui: &Ui, cell: Rect, label: &str, checked: bool, partial: bool) -> Response {
    let response = ui.interact(cell, ui.id().with("check"), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, checked, label));
    let rect = Rect::from_center_size(cell.center(), Vec2::splat(15.));
    let p = ui.painter();
    let c = rect.center();
    if checked || partial {
        p.rect_filled(rect, 3, crate::design::ACCENT);
        let pen = Stroke::new(1.6_f32, Color32::from_gray(20));
        if partial {
            p.hline(rect.x_range().shrink(3.), c.y, pen);
        } else {
            p.add(Shape::line(
                vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(4., -3.)],
                pen,
            ));
        }
    } else {
        p.rect_stroke(
            rect,
            3,
            Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
            StrokeKind::Inside,
        );
    }
    if response.hovered() || response.has_focus() {
        p.rect_stroke(
            rect.expand(2.),
            5,
            Stroke::new(1.0_f32, ui.visuals().text_color()),
            StrokeKind::Outside,
        );
    }
    response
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

pub fn side_name(text: &Text, side: Side) -> &'static str {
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
                            .filter(|d| d.kind == crate::jar::Kind::Required)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;

    fn sample_project() -> Project {
        Project {
            name: "Test".into(),
            source: Default::default(),
            profile: Default::default(),
            minecraft: None,
            loader: None,
            files: (0..200)
                .map(|i| ProjectFile {
                    path: format!("mods/Test{i:03}.jar"),
                    bytes: 1024,
                    mods: vec![],
                    editable: false,
                    enabled: Some(true),
                    index: None,
                    catalog: Some("Modrinth"),
                })
                .collect(),
            diagnostics: None,
            prism_game: None,
            snapshot: None,
        }
    }

    #[test]
    fn fabric_details_and_diagnostics_in_both_languages() -> Result<(), Box<dyn std::error::Error>>
    {
        use std::io::Write;
        let dir = tempfile::tempdir()?;
        let mods = dir.path().join("mods");
        std::fs::create_dir(&mods)?;
        let mut jar = zip::ZipWriter::new(std::fs::File::create(mods.join("sample.jar"))?);
        jar.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
        jar.write_all(br#"{"id":"demo_id","name":"Example","version":"2.3","environment":"client","depends":{"library":">=1"}}"#)?;
        jar.finish()?;
        let project = crate::project::open(dir.path().into())?;
        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for light in [false, true] {
                let ctx = Context::default();
                crate::design::apply_theme(&ctx, light);
                let mut workspace = Workspace {
                    search: "demo_id".into(),
                    selected: Some(project.files[0].path.clone()),
                    ..Default::default()
                };
                for diagnostics in [false, true] {
                    let output = ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(940., 670.))),
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| {
                                workspace.show(ui, text, &project, diagnostics, false);
                            });
                        },
                    );
                    let has = |value: &str| {
                        output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text().contains(value)))
                    };
                    assert!(has(&format!("{} library >=1", text.requires)));
                    assert!(has(text.client));
                    if diagnostics {
                        assert!(has(text.possible_missing));
                    } else {
                        assert!(has("Example · demo_id"));
                        assert!(has("2.3"));
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn diagnostic_actions_target_the_reported_file() {
        let mut project = sample_project();
        project.prism_game = Some("test".into());
        project.files[1].editable = true;
        let path = project.files[1].path.clone();
        project.diagnostics = Some(crate::project::Diagnostics {
            unreadable: vec![(path.clone(), "Invalid ZIP".into())],
            ..Default::default()
        });
        for language in [Language::Russian, Language::English] {
            let text = language.text();
            let ctx = Context::default();
            let mut workspace = Workspace::default();
            workspace.checked.insert(project.files[0].path.clone());
            let mut edit = None;
            let mut frame = |events: Vec<Event>| {
                ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(490., 410.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            if let Some(action) = workspace.show(ui, text, &project, true, true) {
                                edit = Some(action)
                            }
                        });
                    },
                )
            };
            let output = frame(vec![]);
            for label in [text.recheck, text.open_file, text.disable] {
                let pos = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == label => {
                            Some(t.pos + t.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap();
                for pressed in [true, false] {
                    frame(vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]);
                }
            }
            assert!(workspace.recheck && workspace.show_file);
            assert_eq!(workspace.selected.as_ref(), Some(&path));
            let edit = edit.unwrap();
            assert_eq!(edit.paths, vec![path.clone()]);
            assert!(edit.action == Action::SetEnabled(false));
        }
    }

    #[test]
    fn header_selects_only_matches_including_rows_outside_viewport() {
        let ctx = Context::default();
        let project = sample_project();
        let text = Language::Russian.text();
        let mut workspace = Workspace::default();
        let frame = |workspace: &mut Workspace, events: Vec<Event>| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(930., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        assert!(workspace.show(ui, text, &project, false, true).is_none());
                    });
                },
            )
        };
        let output = frame(&mut workspace, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.rect.size() == Vec2::splat(15.) => Some(r.rect.center()),
                _ => None,
            })
            .unwrap();
        let click = |workspace: &mut Workspace| {
            for pressed in [true, false] {
                frame(
                    workspace,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        click(&mut workspace);
        assert_eq!(workspace.checked.len(), 200);
        workspace.search = "Test1".into();
        click(&mut workspace);
        assert_eq!(workspace.checked.len(), 100);
        assert!(
            workspace
                .checked
                .iter()
                .all(|p| p.starts_with("mods/Test0"))
        );
        workspace.search.clear();
        click(&mut workspace);
        assert_eq!(workspace.checked.len(), 200);
        click(&mut workspace);
        assert!(workspace.checked.is_empty());
        assert!(workspace.selected.is_none());
    }

    #[test]
    fn bulk_bar_actions_and_dismissal() {
        for language in [Language::Russian, Language::English] {
            let ctx = Context::default();
            crate::design::apply_theme(&ctx, false);
            let mut project = sample_project();
            project.prism_game = Some("test".into());
            for file in &mut project.files {
                file.editable = true;
            }
            let mut workspace = Workspace::default();
            workspace
                .checked
                .extend(project.files.iter().map(|f| f.path.clone()));
            let text = language.text();
            let frame = |ws: &mut Workspace, events: Vec<Event>| {
                let mut edit = None;
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(930., 500.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default()
                            .frame(Frame::new().inner_margin(20))
                            .show(ctx, |ui| {
                                edit = ws.show(ui, text, &project, false, true);
                            });
                    },
                );
                (output, edit)
            };
            let click = |ws: &mut Workspace, pos: Pos2| {
                let mut action = None;
                for pressed in [true, false] {
                    let (_, edit) = frame(
                        ws,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                    action = action.or(edit);
                }
                action
            };
            for _ in 0..15 {
                frame(&mut workspace, vec![]);
            }
            let (output, _) = frame(&mut workspace, vec![]);
            let rect = ctx
                .memory(|m| m.area_rect(Id::new("bulk_actions")))
                .unwrap();
            assert!(
                (rect.center().x - 465.).abs() <= 1. && (rect.bottom() - 476.).abs() <= 1.,
                "{rect:?}"
            );
            let pos = |label: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == label => {
                            Some(t.pos + t.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let edit = click(&mut workspace, pos(text.disable)).unwrap();
            assert!(edit.action == Action::SetEnabled(false));
            assert_eq!(edit.paths.len(), 200);
            assert!(click(&mut workspace, pos(text.delete)).is_none());
            for _ in 0..10 {
                frame(&mut workspace, vec![]);
            }
            let (dialog, _) = frame(&mut workspace, vec![]);
            let confirm = dialog
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == text.delete && t.pos.y < rect.top() => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .expect("confirmation dialog");
            let deletion = click(&mut workspace, confirm).expect("confirmed delete");
            assert!(deletion.action == Action::Delete);
            assert_eq!(deletion.paths.len(), 200);
            frame(
                &mut workspace,
                vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
            assert!(workspace.checked.is_empty());
            workspace.checked.insert(project.files[0].path.clone());
            for _ in 0..15 {
                frame(&mut workspace, vec![]);
            }
            click(&mut workspace, pos("×"));
            assert!(workspace.checked.is_empty());
        }
    }

    #[test]
    fn file_grid_aligns_in_both_languages() {
        let project = sample_project();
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
