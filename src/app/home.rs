use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Color32, CornerRadius, Margin, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2, vec2,
};
use serde::{Deserialize, Serialize};

use crate::{design, locale::Text, project::Project};

pub const RECENT_KEY: &str = "recent_projects";
const RECENT_LIMIT: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    #[default]
    Recent,
    Name,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct RecentProject {
    pub source: PathBuf,
    pub name: String,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
    pub file_count: usize,
    #[serde(default)]
    pub last_opened_unix: Option<u64>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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
            last_opened_unix: Some(now_unix()),
        },
    );
    recent.truncate(RECENT_LIMIT);
}

pub enum Action {
    Open(PathBuf),
    Reveal(PathBuf),
    Forget(usize),
}

fn format_opened(t: &Text, ts: Option<u64>) -> Option<String> {
    let ts = ts?;
    let now = now_unix();
    let diff = now.saturating_sub(ts);
    let rel = if diff < 120 {
        if t.russian {
            "только что".to_string()
        } else {
            "just now".to_string()
        }
    } else if diff < 3600 {
        let mins = diff / 60;
        if t.russian {
            format!("{mins} мин. назад")
        } else {
            format!("{mins}m ago")
        }
    } else if diff < 86400 {
        let hrs = diff / 3600;
        if t.russian {
            format!("{hrs} ч. назад")
        } else {
            format!("{hrs}h ago")
        }
    } else {
        let days = diff / 86400;
        if t.russian {
            if days == 1 {
                "вчера".to_string()
            } else {
                format!("{days} дн. назад")
            }
        } else if days == 1 {
            "yesterday".to_string()
        } else {
            format!("{days}d ago")
        }
    };
    Some(format!("{}: {rel}", t.home_opened_prefix))
}

fn format_files_count(t: &Text, count: usize) -> String {
    if !t.russian {
        return if count == 1 {
            "1 file".to_string()
        } else {
            format!("{count} files")
        };
    }
    let m100 = count % 100;
    let m10 = count % 10;
    let noun = if (11..=14).contains(&m100) {
        "файлов"
    } else {
        match m10 {
            1 => "файл",
            2..=4 => "файла",
            _ => "файлов",
        }
    };
    format!("{count} {noun}")
}

type Textures = std::collections::HashMap<PathBuf, egui::TextureHandle>;
#[derive(Default)]
pub struct ProjectIcons {
    textures: Textures,
    pending: Option<std::sync::mpsc::Receiver<Textures>>,
    loaded: bool,
    focused: bool,
}
impl ProjectIcons {
    pub fn invalidate(&mut self) {
        self.loaded = false;
    }
    fn update(&mut self, ctx: &egui::Context, recent: &[RecentProject]) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused {
            self.invalidate();
        }
        self.focused = focused;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(textures) => self.textures = textures,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
            self.pending = None;
        }
        if self.loaded {
            return;
        }
        self.loaded = true;
        let paths: Vec<_> = recent.iter().map(|p| p.source.clone()).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut textures = Textures::default();
            for path in paths {
                if let Some(icon) = crate::prism::instance_icon(&path) {
                    let size = [icon.width() as usize, icon.height() as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, icon.as_raw());
                    textures.insert(
                        path,
                        ctx.load_texture("prism_icon", image, egui::TextureOptions::LINEAR),
                    );
                }
            }
            let _ = tx.send(textures);
            ctx.request_repaint();
        });
    }
}
fn paint_pack_emblem(ui: &mut egui::Ui, entry: &RecentProject, icons: &ProjectIcons) {
    let (rect, _) = ui.allocate_exact_size(vec2(42., 42.), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    if let Some(texture) = icons.textures.get(&entry.source) {
        let size = texture.size_vec2();
        let dest = Rect::from_center_size(rect.center(), size * (rect.width() / size.max_elem()));
        painter.image(
            texture.id(),
            dest,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::WHITE,
        );
        return;
    }
    let lower = entry.name.to_ascii_lowercase();
    let is_create = lower.contains("create");
    let is_tech = lower.contains("tech") || lower.contains("mek") || lower.contains("indus");

    let bg = if is_create {
        Color32::from_rgb(38, 48, 86)
    } else if is_tech {
        Color32::from_rgb(36, 44, 56)
    } else {
        Color32::from_rgb(34, 54, 42)
    };
    let border = if is_create {
        crate::design::ACCENT
    } else if is_tech {
        Color32::from_rgb(90, 130, 180)
    } else {
        Color32::from_rgb(88, 156, 98)
    };
    painter.rect(
        rect,
        CornerRadius::same(8),
        bg,
        Stroke::new(1.2_f32, border),
        StrokeKind::Inside,
    );

    let c = rect.center();
    if is_create || is_tech {
        let color = if is_create {
            Color32::from_rgb(230, 175, 95)
        } else {
            Color32::from_rgb(155, 195, 240)
        };
        painter.circle_stroke(c, 9., Stroke::new(2.2_f32, color));
        painter.circle_filled(c, 3.2, color);
        for i in 0..8 {
            let a = (i as f32) * std::f32::consts::FRAC_PI_4;
            let p1 = Pos2::new(c.x + 9. * a.cos(), c.y + 9. * a.sin());
            let p2 = Pos2::new(c.x + 13. * a.cos(), c.y + 13. * a.sin());
            painter.line_segment([p1, p2], Stroke::new(2.4_f32, color));
        }
    } else {
        // Stylized grass block icon
        let block = Rect::from_center_size(c, Vec2::splat(22.));
        painter.rect_filled(block, 3, Color32::from_rgb(122, 86, 56));
        let top = Rect::from_min_size(block.min, vec2(22., 8.));
        painter.rect_filled(
            top,
            CornerRadius {
                nw: 3,
                ne: 3,
                ..Default::default()
            },
            Color32::from_rgb(94, 174, 88),
        );
    }
}

fn badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(4)
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.).color(fg));
        });
}

pub fn project_header(
    ui: &mut egui::Ui,
    t: &Text,
    query: &mut String,
    sort: &mut SortOrder,
    can_open: bool,
) -> bool {
    let title = RichText::new(t.projects)
        .size(26.)
        .strong()
        .color(ui.visuals().strong_text_color());
    if ui.available_width() < 720. {
        ui.label(title);
        return project_controls(ui, t, query, sort, can_open);
    }
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 34.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(title);
            project_controls(ui, t, query, sort, can_open)
        },
    )
    .inner
}

fn project_controls(
    ui: &mut egui::Ui,
    t: &Text,
    query: &mut String,
    sort: &mut SortOrder,
    can_open: bool,
) -> bool {
    use crate::ui::mc_theme::{BUTTON_HEIGHT, mc_button};
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), BUTTON_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().interact_size.y = BUTTON_HEIGHT;
            let add = ui.add_enabled(can_open, mc_button(t.home_add_pack).emerald());
            let label = match sort {
                SortOrder::Recent => t.home_sort_recent,
                SortOrder::Name => t.home_sort_name,
            };
            let _combo = egui::ComboBox::from_id_salt("home_sort_combo")
                .width(160.)
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(sort, SortOrder::Recent, t.home_sort_recent);
                    ui.selectable_value(sort, SortOrder::Name, t.home_sort_name);
                })
                .response;
            let width = (ui.available_width() - 16. - ui.spacing().item_spacing.x).clamp(64., 210.);
            let _search = ui.add(
                egui::TextEdit::singleline(query)
                    .desired_width(width - 16.)
                    .min_size(vec2(width, BUTTON_HEIGHT))
                    .margin(Margin::symmetric(8, 3))
                    .vertical_align(egui::Align::Center)
                    .hint_text(t.home_search_projects),
            );
            let (icon, _) = ui.allocate_exact_size(vec2(16., 16.), egui::Sense::hover());
            design::paint_search(ui.painter(), icon, ui.visuals().weak_text_color());
            #[cfg(test)]
            {
                assert!(
                    _search.rect.right() < _combo.rect.left()
                        && _combo.rect.right() < add.rect.left()
                );
                for r in [_search.rect, _combo.rect] {
                    assert!(
                        (r.height() - add.rect.height()).abs() <= 1.,
                        "{r:?} vs {:?}",
                        add.rect
                    );
                }
                for r in [_search.rect, _combo.rect, icon] {
                    assert!(
                        (r.center().y - add.rect.center().y).abs() < 1.,
                        "{r:?} vs {:?}",
                        add.rect
                    );
                }
            }
            add.clicked()
        },
    )
    .inner
}

#[test]
fn projects_header_controls_align_in_both_languages() {
    for language in [
        crate::locale::Language::Russian,
        crate::locale::Language::English,
    ] {
        let ctx = egui::Context::default();
        crate::design::apply_theme(&ctx, false);
        for width in [580., 1040., 1700.] {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(width);
                    project_header(
                        ui,
                        language.text(),
                        &mut String::new(),
                        &mut SortOrder::Recent,
                        true,
                    );
                });
            });
        }
    }
}

pub fn show_recent(
    ui: &mut egui::Ui,
    text: &Text,
    recent: &[RecentProject],
    icons: &mut ProjectIcons,
    query: &str,
    sort: SortOrder,
    can_open: bool,
) -> Option<Action> {
    ui.label(
        RichText::new(text.recent)
            .size(16.)
            .strong()
            .color(ui.visuals().strong_text_color()),
    );
    ui.add_space(8.0);
    if recent.is_empty() {
        ui.weak(text.no_recent);
        return None;
    }

    let q = query.trim().to_lowercase();
    icons.update(ui.ctx(), recent);
    let mut indexed: Vec<(usize, &RecentProject)> = recent
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if q.is_empty() {
                return true;
            }
            e.name.to_lowercase().contains(&q)
                || e.source.to_string_lossy().to_lowercase().contains(&q)
                || e.minecraft
                    .as_deref()
                    .is_some_and(|v| v.to_lowercase().contains(&q))
                || e.loader
                    .as_deref()
                    .is_some_and(|l| l.to_lowercase().contains(&q))
        })
        .collect();
    if sort == SortOrder::Name {
        indexed.sort_by(|(_, a), (_, b)| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    }
    if indexed.is_empty() {
        ui.weak(text.no_matches);
        return None;
    }

    let mut action = None;
    let dark = ui.visuals().dark_mode;
    let card_fill = if dark {
        design::BG_CARD
    } else {
        ui.visuals().faint_bg_color
    };
    let card_stroke = if dark {
        Stroke::new(1.0_f32, design::BORDER_DARK)
    } else {
        Stroke::new(1.0_f32, Color32::from_gray(215))
    };

    egui::ScrollArea::vertical()
        .id_salt("home_recent_scroll")
        .show(ui, |ui| {
            for (index, entry) in indexed {
                egui::Frame::new()
                    .fill(card_fill)
                    .stroke(card_stroke)
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            paint_pack_emblem(ui, entry, icons);
                            ui.add_space(8.);

                            let actions_w = 228.;
                            let info_w = (ui.available_width() - actions_w).max(120.);
                            ui.allocate_ui_with_layout(
                                vec2(info_w, 46.),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.label(
                                        RichText::new(&entry.name)
                                            .size(14.5)
                                            .strong()
                                            .color(ui.visuals().strong_text_color()),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(entry.source.display().to_string())
                                                .size(11.5)
                                                .color(ui.visuals().weak_text_color()),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(entry.source.display().to_string());
                                    ui.add_space(2.);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.;
                                        if let Some(version) = &entry.minecraft {
                                            badge(
                                                ui,
                                                version,
                                                if dark {
                                                    Color32::from_rgb(56, 44, 96)
                                                } else {
                                                    Color32::from_rgb(232, 224, 255)
                                                },
                                                if dark {
                                                    Color32::from_rgb(196, 181, 253)
                                                } else {
                                                    Color32::from_rgb(76, 56, 160)
                                                },
                                            );
                                        }
                                        if let Some(loader) = &entry.loader {
                                            badge(
                                                ui,
                                                loader,
                                                if dark {
                                                    Color32::from_rgb(35, 55, 86)
                                                } else {
                                                    Color32::from_rgb(220, 236, 255)
                                                },
                                                if dark {
                                                    Color32::from_rgb(147, 197, 253)
                                                } else {
                                                    Color32::from_rgb(30, 80, 155)
                                                },
                                            );
                                        }
                                        badge(
                                            ui,
                                            &format_files_count(text, entry.file_count),
                                            if dark {
                                                Color32::from_rgb(42, 47, 58)
                                            } else {
                                                Color32::from_gray(225)
                                            },
                                            ui.visuals().weak_text_color(),
                                        );
                                        if let Some(opened) =
                                            format_opened(text, entry.last_opened_unix)
                                        {
                                            ui.label(
                                                RichText::new(opened)
                                                    .size(11.)
                                                    .color(ui.visuals().weak_text_color()),
                                            );
                                        }
                                    });
                                },
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let trash_resp = design::icon_box(
                                        ui,
                                        vec2(30., 30.),
                                        true,
                                        false,
                                        design::paint_trash,
                                    );
                                    if trash_resp.on_hover_text(text.home_remove_recent).clicked() {
                                        action = Some(Action::Forget(index));
                                    }
                                    let folder_resp = design::icon_box(
                                        ui,
                                        vec2(30., 30.),
                                        true,
                                        false,
                                        design::paint_folder,
                                    );
                                    if folder_resp.on_hover_text(text.home_open_explorer).clicked()
                                    {
                                        action = Some(Action::Reveal(entry.source.clone()));
                                    }
                                    let open_btn =
                                        crate::ui::mc_theme::mc_button(text.home_open_pack_btn)
                                            .emerald()
                                            .min_size(egui::vec2(130., 32.));
                                    if ui.add_enabled(can_open, open_btn).clicked() {
                                        action = Some(Action::Open(entry.source.clone()));
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(8.0);
            }
        });
    action
}

#[test]
fn recent_prism_icon_and_locked_navigation_in_both_languages() {
    use crate::locale::Language;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("instance.cfg"), "iconKey=default").unwrap();
    let recent = [RecentProject {
        source: dir.path().to_owned(),
        name: "Test".into(),
        minecraft: None,
        loader: None,
        file_count: 0,
        last_opened_unix: None,
    }];
    for language in [Language::Russian, Language::English] {
        let t = language.text();
        let ctx = egui::Context::default();
        crate::design::apply_theme(&ctx, false);
        let mut icons = ProjectIcons::default();
        icons.invalidate();
        icons.update(&ctx, &recent);
        icons.textures = icons
            .pending
            .take()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let texture = icons.textures[dir.path()].id();
        let mut center = 0.;
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                center = ui.next_widget_position().y + crate::ui::mc_theme::ROW_HEIGHT / 2.;
                design::navigation_locked(
                    ui,
                    crate::Page::Diagnostics,
                    t.diagnostics,
                    t.nav_no_pack,
                );
                show_recent(ui, t, &recent, &mut icons, "", SortOrder::Recent, true);
            });
        });
        // The diagnostics sign uses a pixel mesh aligned to the navigation row.
        assert!(output.shapes.iter().any(|shape| {
            let egui::Shape::Mesh(mesh) = &shape.shape else {
                return false;
            };
            let bounds = mesh.calc_bounds();
            mesh.texture_id == egui::TextureId::default()
                && bounds.width() == 14.
                && bounds.height() == 12.
                && (bounds.center().y - center).abs() <= 0.5
        }));
        assert!(
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id==texture))
        );
    }
}
