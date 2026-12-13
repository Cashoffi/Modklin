use crate::{
    design, gameplay,
    locale::Text,
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::item_pick_row,
    registry::{self, Entry, Kind as ResourceKind, Registry},
    tooltips::{self, NoteEntry},
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Icons = Vec<(String, Option<Icon>)>;

pub enum Action {
    Close,
    EnsureRegistry,
    Saved,
}

#[derive(Default)]
pub struct TooltipView {
    loaded_root: Option<PathBuf>,
    loading: Option<Receiver<io::Result<Vec<NoteEntry>>>>,
    saving: Option<Receiver<io::Result<Option<String>>>>,
    entries: Vec<NoteEntry>,
    selected_id: Option<String>,
    saved_query: String,
    item_query: String,
    dirty: bool,
    saved_notice: bool,
    error: Option<String>,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl TooltipView {
    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.loading = None;
    }

    fn poll(&mut self, ctx: &Context) -> Option<Action> {
        let mut action = None;
        if let Some(receiver) = &self.loading {
            match receiver.try_recv() {
                Ok(Ok(entries)) => {
                    self.loading = None;
                    self.entries = entries;
                    self.dirty = false;
                    self.saved_notice = false;
                    self.error = None;
                    if let Some(selected) = &self.selected_id
                        && !self.entries.iter().any(|entry| &entry.id == selected)
                    {
                        self.selected_id = self.entries.first().map(|entry| entry.id.clone());
                    } else if self.selected_id.is_none() {
                        self.selected_id = self.entries.first().map(|entry| entry.id.clone());
                    }
                }
                Ok(Err(error)) => {
                    self.loading = None;
                    self.error = Some(error.to_string());
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.error = Some(String::new());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.saving {
            match receiver.try_recv() {
                Ok(Ok(_saved_rel)) => {
                    self.saving = None;
                    self.dirty = false;
                    self.saved_notice = true;
                    self.error = None;
                    self.entries.retain(|entry| {
                        !entry.tooltip.trim().is_empty() || !entry.info.trim().is_empty()
                    });
                    if let Some(selected) = &self.selected_id
                        && !self.entries.iter().any(|entry| &entry.id == selected)
                    {
                        self.selected_id = None;
                    }
                    action = Some(Action::Saved);
                }
                Ok(Err(error)) => {
                    self.saving = None;
                    self.error = Some(error.to_string());
                }
                Err(TryRecvError::Disconnected) => {
                    self.saving = None;
                    self.error = Some(String::new());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.icons {
            match receiver.try_recv() {
                Ok(images) => {
                    self.icons = None;
                    if self.textures.len() + images.len() > 768 {
                        self.textures.clear();
                    }
                    for (id, icon) in images {
                        let texture = icon.map(|icon| {
                            ctx.load_texture(
                                format!("modklin tooltip {id}"),
                                ColorImage::from_rgba_unmultiplied(
                                    [icon.width, icon.height],
                                    &icon.rgba,
                                ),
                                TextureOptions::NEAREST,
                            )
                        });
                        self.textures.insert(id, texture);
                    }
                }
                Err(TryRecvError::Disconnected) => self.icons = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        action
    }

    fn ensure_loaded(&mut self, ctx: &Context, root: &PathBuf) {
        if self.loaded_root.as_ref() == Some(root) || self.loading.is_some() {
            return;
        }
        self.loaded_root = Some(root.clone());
        self.error = None;
        let path = root.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.loading = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(tooltips::load(&path));
            ctx.request_repaint();
        });
    }

    fn load_icons(&mut self, ctx: &Context, assets: &Source, visible: Vec<&Entry>) {
        if self.icons.is_some() {
            return;
        }
        let mut seen = HashSet::new();
        let requests: Vec<_> = visible
            .into_iter()
            .filter(|entry| {
                !self.textures.contains_key(&entry.id) && seen.insert(entry.id.as_str())
            })
            .take(40)
            .map(|entry| (entry.id.clone(), entry.source.to_string()))
            .collect();
        if requests.is_empty() {
            return;
        }
        let assets = assets.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.icons = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(assets.icons(requests));
            ctx.request_repaint();
        });
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
    ) -> Option<Action> {
        let mut action = self.poll(ctx);
        if registry.is_none() && !busy_registry {
            action = action.or(Some(Action::EnsureRegistry));
        }
        let root = project
            .prism_game
            .as_ref()
            .or_else(|| project.snapshot.as_ref().map(|_| &project.source))
            .cloned();
        if let Some(root_path) = &root {
            self.ensure_loaded(ctx, root_path);
        }

        let assets = Source {
            game: root.clone().unwrap_or_else(|| project.source.clone()),
            asset_sources: registry
                .map(|index| index.asset_sources.clone())
                .unwrap_or_default(),
            client: registry::client_jar(
                project
                    .prism_game
                    .as_ref()
                    .map(|_| project.source.as_path()),
                project.minecraft.as_deref(),
            ),
        };
        let writable = project.prism_game.is_some() && cfg!(windows);
        let has_kubejs = gameplay::has_mod(project, "kubejs");

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("tooltips_dialog");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - 32.);
                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.gp_tooltips).size(16.));
                    if self.loading.is_some() || self.saving.is_some() {
                        ui.spinner();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t.config_close).clicked() {
                            action = Some(Action::Close);
                        }
                    });
                });
                ui.separator();

                let body_height = (height - 104.).max(140.);
                let mut visible_items = Vec::new();
                ui.scope(|ui| {
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    let wide = ui.available_width() >= 820.;
                    if wide {
                        let avail = ui.available_width();
                        let left_w = (avail * 0.24).clamp(245., 440.);
                        let right_w = (avail * 0.26).clamp(260., 480.);
                        let center_w = (avail - left_w - right_w - 24.).max(300.);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(left_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(left_w);
                                    self.show_saved_list(
                                        ui,
                                        t,
                                        registry,
                                        &mut visible_items,
                                        body_height,
                                    );
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(center_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(center_w);
                                    self.show_editor(
                                        ui,
                                        t,
                                        registry,
                                        &mut visible_items,
                                        body_height,
                                    );
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(right_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(right_w);
                                    self.show_item_picker(
                                        ui,
                                        t,
                                        project,
                                        registry,
                                        busy_registry,
                                        &mut visible_items,
                                        body_height,
                                    );
                                },
                            );
                        });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("tooltips_dialog_narrow")
                            .max_height(body_height)
                            .show(ui, |ui| {
                                self.show_saved_list(ui, t, registry, &mut visible_items, 160.);
                                ui.separator();
                                self.show_editor(ui, t, registry, &mut visible_items, 260.);
                                ui.separator();
                                self.show_item_picker(
                                    ui,
                                    t,
                                    project,
                                    registry,
                                    busy_registry,
                                    &mut visible_items,
                                    220.,
                                );
                            });
                    }
                });

                if let Some(registry) = registry {
                    let wants = visible_items
                        .iter()
                        .filter_map(|id| find_resource(registry, id))
                        .collect();
                    self.load_icons(ctx, &assets, wants);
                }

                ui.separator();
                if let Some(error) = &self.error {
                    let msg = if error.is_empty() {
                        t.lt_load_error.to_owned()
                    } else {
                        error.clone()
                    };
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                } else if self.saved_notice {
                    ui.weak(t.tt_saved);
                }
                if !has_kubejs {
                    ui.colored_label(ui.visuals().warn_fg_color, t.tt_no_kubejs);
                }
                ui.add(
                    Label::new(
                        RichText::new(t.tt_save_dir_hint)
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                ui.add_space(4.);
                let save_enabled = writable
                    && root.is_some()
                    && self.dirty
                    && self.saving.is_none()
                    && self.loading.is_none();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save_btn = if save_enabled {
                        Button::new(RichText::new(t.lt_save).color(Color32::from_gray(20)))
                            .fill(design::ACCENT)
                    } else {
                        Button::new(t.lt_save)
                    };
                    if ui.add_enabled(save_enabled, save_btn).clicked()
                        && let Some(root_path) = root.clone()
                    {
                        let entries = self.entries.clone();
                        let mc = project.minecraft.clone();
                        let ctx = ctx.clone();
                        let (sender, receiver) = mpsc::channel();
                        self.saving = Some(receiver);
                        self.saved_notice = false;
                        self.error = None;
                        std::thread::spawn(move || {
                            let res = tooltips::save(&root_path, mc.as_deref(), &entries);
                            let _ = sender.send(res);
                            ctx.request_repaint();
                        });
                    }
                    if ui.button(t.config_close).clicked() {
                        action = Some(Action::Close);
                    }
                });
            });

        if response.should_close() {
            action = Some(Action::Close);
        }
        action
    }

    fn show_saved_list(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        ui.add(
            TextEdit::singleline(&mut self.saved_query)
                .hint_text(t.tt_search_saved)
                .desired_width(ui.available_width()),
        );
        ui.add_space(4.);
        if self.entries.is_empty() {
            ui.add(
                Label::new(
                    RichText::new(t.tt_empty_saved)
                        .size(12.)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        }
        let needle = crate::item_names::normalize(&self.saved_query);
        let filtered: Vec<(usize, String, Option<String>)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, note)| {
                let res = registry.and_then(|reg| find_resource(reg, &note.id));
                let display = res.map_or_else(
                    || note.id.clone(),
                    |entry| entry.display_name(t.russian).to_owned(),
                );
                let ok = needle.is_empty()
                    || res.is_some_and(|entry| entry.search_score(&needle).is_some())
                    || note.id.to_ascii_lowercase().contains(&needle)
                    || crate::item_names::normalize(&note.tooltip).contains(&needle)
                    || crate::item_names::normalize(&note.info).contains(&needle);
                let sub = (display != note.id).then(|| note.id.clone());
                ok.then_some((idx, display, sub))
            })
            .collect();
        if filtered.is_empty() {
            ui.weak(t.no_matches);
            return;
        }
        let mut clicked = None;
        ScrollArea::vertical()
            .id_salt(("tooltip_saved_list", &needle))
            .max_height((max_height - 36.).max(80.))
            .show_rows(ui, 38., filtered.len(), |ui, range| {
                for pos in range {
                    let (idx, title, subtitle) = &filtered[pos];
                    let id = &self.entries[*idx].id;
                    if !id.starts_with('#') {
                        visible_items.push(id.clone());
                    }
                    let selected = self.selected_id.as_ref() == Some(id);
                    let icon = self.textures.get(id).and_then(Option::as_ref);
                    if saved_note_row(ui, id, title, subtitle.as_deref(), icon, selected).clicked()
                    {
                        clicked = Some(id.clone());
                    }
                }
            });
        if let Some(id) = clicked {
            self.selected_id = Some(id);
        }
    }

    fn show_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        let Some(selected_id) = self.selected_id.clone() else {
            ui.add(
                Label::new(
                    RichText::new(t.tt_empty_editor)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        };
        let Some(entry_idx) = self.entries.iter().position(|e| e.id == selected_id) else {
            ui.add(
                Label::new(
                    RichText::new(t.tt_empty_editor)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        };

        let is_tag = selected_id.starts_with('#');
        if !is_tag {
            visible_items.push(selected_id.clone());
        }
        let display_name = registry
            .and_then(|reg| find_resource(reg, &selected_id))
            .map_or_else(
                || selected_id.clone(),
                |entry| entry.display_name(t.russian).to_owned(),
            );
        let tex = self.textures.get(&selected_id).and_then(Option::as_ref);

        let mut remove_clicked = false;
        ui.horizontal(|ui| {
            let info_w = (ui.available_width() - 34.).max(120.);
            ui.allocate_ui_with_layout(
                vec2(info_w, 38.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_max_width(info_w);
                    slot_icon(ui, tex, is_tag);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        ui.add(
                            Label::new(RichText::new(&display_name).strong().size(14.)).truncate(),
                        );
                        ui.add(
                            Label::new(
                                RichText::new(&selected_id)
                                    .size(11.5)
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .truncate(),
                        );
                    });
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button("×")
                    .on_hover_text(t.recipe_remove)
                    .clicked()
                {
                    remove_clicked = true;
                }
            });
        });
        if remove_clicked {
            let removed = self.entries.remove(entry_idx);
            self.selected_id = None;
            if !removed.tooltip.trim().is_empty() || !removed.info.trim().is_empty() {
                self.dirty = true;
                self.saved_notice = false;
            }
            return;
        }
        ui.add_space(6.);

        let note = &mut self.entries[entry_idx];
        ScrollArea::vertical()
            .id_salt(("tooltip_editor_body", &selected_id))
            .max_height((max_height - 50.).max(120.))
            .show(ui, |ui| {
                let w = ui.available_width();
                ui.weak(t.tt_tooltip_label);
                ui.add_space(3.);
                if ui
                    .add(
                        TextEdit::multiline(&mut note.tooltip)
                            .hint_text(t.tt_tooltip_hint)
                            .desired_rows(5)
                            .desired_width(w),
                    )
                    .changed()
                {
                    self.dirty = true;
                    self.saved_notice = false;
                }
                ui.add_space(10.);
                ui.weak(t.tt_info_label);
                ui.add_space(3.);
                if ui
                    .add(
                        TextEdit::multiline(&mut note.info)
                            .hint_text(t.tt_info_hint)
                            .desired_rows(8)
                            .desired_width(w),
                    )
                    .changed()
                {
                    self.dirty = true;
                    self.saved_notice = false;
                }
                ui.add_space(8.);
                ui.add(
                    Label::new(
                        RichText::new(t.tt_color_hint)
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn show_item_picker(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
        visible_items: &mut Vec<String>,
        max_height: f32,
    ) {
        let Some(registry) = registry else {
            if busy_registry {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(t.registry_local);
                });
            } else {
                ui.weak(t.registry_hint);
            }
            return;
        };
        ui.add(
            TextEdit::singleline(&mut self.item_query)
                .hint_text(t.recipe_search_name)
                .desired_width(ui.available_width()),
        );
        ui.add(
            Label::new(
                RichText::new(t.tt_pick_hint)
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );
        let needle = crate::item_names::normalize(&self.item_query);
        let mut ids = HashSet::new();
        let mut matches: Vec<_> = registry
            .entries
            .iter()
            .filter_map(|entry| {
                let allowed = matches!(entry.kind, ResourceKind::Item | ResourceKind::Block)
                    || entry.kind == ResourceKind::Tag
                        && entry.tag_registry.as_deref() == Some("item");
                if !allowed {
                    return None;
                }
                let score = entry.search_score(&needle)?;
                ids.insert(entry.id.as_str()).then_some((score, entry))
            })
            .collect();
        if !needle.is_empty() {
            matches.sort_unstable_by(|(a, left), (b, right)| {
                (a, !left.id.starts_with("minecraft:"), left.id.as_str()).cmp(&(
                    b,
                    !right.id.starts_with("minecraft:"),
                    right.id.as_str(),
                ))
            });
        }
        if matches.is_empty() {
            ui.weak(t.no_matches);
        }
        let mut picked_id = None;
        ScrollArea::vertical()
            .id_salt(("tooltip_item_picker", &needle))
            .max_height((max_height - 76.).max(80.))
            .show_rows(ui, 48., matches.len(), |ui, range| {
                for index in range {
                    let entry = matches[index].1;
                    visible_items.push(entry.id.clone());
                    let icon = self.textures.get(&entry.id).and_then(Option::as_ref);
                    let selected = self.selected_id.as_ref() == Some(&entry.id);
                    if item_pick_row(ui, t, entry, &project.files, icon, selected, 34., 48.)
                        .clicked()
                    {
                        picked_id = Some(entry.id.clone());
                    }
                }
            });
        if let Some(id) = picked_id {
            if !self.entries.iter().any(|entry| entry.id == id) {
                self.entries.push(NoteEntry {
                    id: id.clone(),
                    tooltip: String::new(),
                    info: String::new(),
                });
            }
            self.selected_id = Some(id);
        }
    }
}

fn slot_icon(ui: &mut Ui, tex: Option<&TextureHandle>, is_tag: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
    let painter = ui.painter_at(rect);
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(rect, 4, ui.visuals().extreme_bg_color);
        if is_tag {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "#",
                FontId::monospace(15.),
                ui.visuals().weak_text_color(),
            );
        }
    }
}

fn saved_note_row(
    ui: &mut Ui,
    id: &str,
    title: &str,
    subtitle: Option<&str>,
    icon: Option<&TextureHandle>,
    selected: bool,
) -> Response {
    let row_h = 36.;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            true,
            selected,
            format!("{title} · {id}"),
        )
    });
    let painter = ui.painter_at(rect);
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 6, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if selected || response.has_focus() {
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0., 5.), vec2(2., row_h - 10.)),
            1,
            design::ACCENT,
        );
    }
    let icon_size = 24.;
    let marker = Rect::from_center_size(
        pos2(rect.left() + 6. + icon_size * 0.5, rect.center().y),
        Vec2::splat(icon_size),
    );
    if let Some(icon) = icon {
        painter.image(
            icon.id(),
            marker,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(marker, 4, ui.visuals().extreme_bg_color);
        if id.starts_with('#') {
            painter.text(
                marker.center(),
                Align2::CENTER_CENTER,
                "#",
                FontId::monospace(13.),
                ui.visuals().weak_text_color(),
            );
        }
    }
    let left_pad = icon_size + 14.;
    let text_y = if subtitle.is_some() {
        rect.top() + 3.
    } else {
        rect.center().y - 8.
    };
    let mut job = text::LayoutJob::simple_singleline(
        title.to_owned(),
        FontId::proportional(13.5),
        ui.visuals().text_color(),
    );
    job.wrap.max_width = (rect.width() - left_pad - 6.).max(0.);
    job.wrap.max_rows = 1;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    painter.galley(
        pos2(rect.left() + left_pad, text_y),
        galley,
        ui.visuals().text_color(),
    );

    if let Some(sub) = subtitle {
        let mut sub_job = text::LayoutJob::simple_singleline(
            sub.to_owned(),
            FontId::proportional(10.5),
            ui.visuals().weak_text_color(),
        );
        sub_job.wrap.max_width = (rect.width() - left_pad - 6.).max(0.);
        sub_job.wrap.max_rows = 1;
        let sub_galley = ui.fonts_mut(|fonts| fonts.layout_job(sub_job));
        painter.galley(
            pos2(rect.left() + left_pad, rect.top() + 19.),
            sub_galley,
            ui.visuals().weak_text_color(),
        );
    }
    response.on_hover_text(format!("{title}\n{id}"))
}

fn find_resource<'a>(registry: &'a Registry, id: &str) -> Option<&'a Entry> {
    let bare = id.strip_prefix('#').unwrap_or(id);
    if id.starts_with('#') {
        let index = registry
            .entries
            .binary_search_by(|entry| (entry.kind, entry.id.as_str()).cmp(&(ResourceKind::Tag, id)))
            .ok()?;
        let _ = bare;
        return registry.entries.get(index);
    }
    [ResourceKind::Item, ResourceKind::Block]
        .into_iter()
        .find_map(|kind| {
            let index = registry
                .entries
                .binary_search_by(|entry| (entry.kind, entry.id.as_str()).cmp(&(kind, bare)))
                .ok()?;
            registry.entries.get(index)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs::{self, File};
    use std::io::Write;
    use std::time::Duration;
    use zip::write::SimpleFileOptions;

    #[test]
    fn tooltip_modal_adds_edits_and_saves_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let jar = File::create(root.join("minecraft/mods/kubejs-test.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        let opts = SimpleFileOptions::default();
        zip.start_file("META-INF/neoforge.mods.toml", opts)?;
        zip.write_all(
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"kubejs\"\ndisplayName=\"KubeJS\"\n",
        )?;
        zip.start_file("assets/minecraft/items/bow.json", opts)?;
        zip.write_all(b"{}")?;
        zip.start_file("assets/minecraft/lang/en_us.json", opts)?;
        zip.write_all(br#"{"item.minecraft.bow":"Bow"}"#)?;
        zip.start_file("assets/minecraft/lang/ru_ru.json", opts)?;
        zip.write_all(r#"{"item.minecraft.bow":"Лук"}"#.as_bytes())?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;
        let registry = registry::build(
            &root.join("minecraft"),
            None,
            None,
            &["mods/kubejs-test.jar".into()],
        );

        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1200., 740.), true)] {
                let context = Context::default();
                design::apply_theme(&context, light);
                let mut view = TooltipView::default();
                let frame = |view: &mut TooltipView, events| {
                    context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            let _ = view.show(ctx, text, &project, Some(&registry), false);
                        },
                    )
                };
                let position = |output: &FullOutput, label: &str| {
                    fn find(shape: &Shape, label: &str, clip: Rect) -> Option<Pos2> {
                        match shape {
                            Shape::Text(text) if text.galley.text() == label => {
                                let center = text.pos + text.galley.size() * 0.5;
                                clip.contains(center).then_some(center)
                            }
                            Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label, clip)),
                            _ => None,
                        }
                    }
                    output
                        .shapes
                        .iter()
                        .find_map(|clipped| find(&clipped.shape, label, clipped.clip_rect))
                };
                let click = |view: &mut TooltipView, point: Pos2| {
                    for pressed in [true, false] {
                        frame(
                            view,
                            vec![
                                Event::PointerMoved(point),
                                Event::PointerButton {
                                    pos: point,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                },
                            ],
                        );
                    }
                };

                let start = std::time::Instant::now();
                while start.elapsed() < Duration::from_secs(3) {
                    let _ = frame(&mut view, vec![]);
                    if view.loading.is_none() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }

                let mut output = frame(&mut view, vec![]);
                let bow_label = if language == Language::Russian {
                    "Лук"
                } else {
                    "Bow"
                };
                for _ in 0..8 {
                    if position(&output, bow_label).is_some() {
                        break;
                    }
                    let target = position(&output, text.tt_empty_saved)
                        .unwrap_or(pos2(size.x * 0.5, size.y * 0.5));
                    let _ = frame(
                        &mut view,
                        vec![
                            Event::PointerMoved(target),
                            Event::MouseWheel {
                                unit: MouseWheelUnit::Point,
                                delta: vec2(0., -100.),
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                    output = frame(&mut view, vec![]);
                }
                let pick = position(&output, bow_label).unwrap();
                click(&mut view, pick);
                assert_eq!(view.selected_id.as_deref(), Some("minecraft:bow"));

                let mut output = frame(&mut view, vec![]);
                for _ in 0..6 {
                    if position(&output, text.tt_tooltip_label).is_some() {
                        break;
                    }
                    let target = position(&output, text.tt_empty_saved)
                        .unwrap_or(pos2(size.x * 0.5, size.y * 0.5));
                    let _ = frame(
                        &mut view,
                        vec![
                            Event::PointerMoved(target),
                            Event::MouseWheel {
                                unit: MouseWheelUnit::Point,
                                delta: vec2(0., 80.),
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                    output = frame(&mut view, vec![]);
                }
                assert!(position(&output, text.tt_tooltip_label).is_some());
                assert!(position(&output, text.tt_info_label).is_some());

                if cfg!(windows) && size.x >= 1000. {
                    let entry = view
                        .entries
                        .iter_mut()
                        .find(|entry| entry.id == "minecraft:bow")
                        .unwrap();
                    entry.tooltip = "&aCustom bow tooltip".into();
                    entry.info = "Found in dungeons.".into();
                    view.dirty = true;
                    let output = frame(&mut view, vec![]);
                    let save_pos = position(&output, text.lt_save).unwrap();
                    click(&mut view, save_pos);
                    let start = std::time::Instant::now();
                    while start.elapsed() < Duration::from_secs(3) {
                        let _ = frame(&mut view, vec![]);
                        if view.saving.is_none() && !view.dirty {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    let script_path = root.join("minecraft").join(tooltips::SCRIPT_REL);
                    assert!(script_path.exists());
                    let loaded = tooltips::load(&root.join("minecraft"))?;
                    assert_eq!(loaded.len(), 1);
                    assert_eq!(loaded[0].tooltip, "&aCustom bow tooltip");
                    fs::remove_file(script_path)?;
                }
            }
        }
        Ok(())
    }
}
