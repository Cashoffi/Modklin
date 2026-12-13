use crate::{
    design, gameplay,
    item_properties::{self, PropEntry, PropRarity},
    locale::Text,
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::item_pick_row,
    registry::{self, Entry, Kind as ResourceKind, Registry},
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
pub struct ItemPropertiesView {
    loaded_root: Option<PathBuf>,
    loading: Option<Receiver<io::Result<Vec<PropEntry>>>>,
    saving: Option<Receiver<io::Result<Option<String>>>>,
    entries: Vec<PropEntry>,
    selected_id: Option<String>,
    item_query: String,
    num_drafts: HashMap<Id, String>,
    dirty: bool,
    saved_notice: bool,
    error: Option<String>,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl ItemPropertiesView {
    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.loading = None;
    }

    fn poll(&mut self) -> Option<Action> {
        let mut action = None;
        if let Some(receiver) = &self.loading {
            match receiver.try_recv() {
                Ok(Ok(entries)) => {
                    self.loading = None;
                    self.entries = entries;
                    self.num_drafts.clear();
                    self.dirty = false;
                    self.saved_notice = false;
                    self.error = None;
                    if self.selected_id.is_none() {
                        self.selected_id = self.entries.first().map(|e| e.id.clone());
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
                    self.entries.retain(PropEntry::has_changes);
                    if let Some(sel) = &self.selected_id
                        && !self.entries.iter().any(|e| &e.id == sel)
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
        action
    }

    fn poll_icons(&mut self, ctx: &Context) {
        if let Some(receiver) = &self.icons
            && let Ok(images) = receiver.try_recv()
        {
            self.icons = None;
            if self.textures.len() + images.len() > 768 {
                self.textures.clear();
            }
            for (id, icon) in images {
                let texture = icon.map(|icon| {
                    ctx.load_texture(
                        format!("modklin prop {id}"),
                        ColorImage::from_rgba_unmultiplied([icon.width, icon.height], &icon.rgba),
                        TextureOptions::NEAREST,
                    )
                });
                self.textures.insert(id, texture);
            }
        }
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
            let _ = sender.send(item_properties::load(&path));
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
        self.poll_icons(ctx);
        let mut action = self.poll();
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
        let modal_id = Id::new("item_properties_dialog");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - 32.);
                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.gp_item_props).size(16.));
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
                        let left_w = (avail * 0.22).clamp(220., 380.);
                        let right_w = (avail * 0.25).clamp(250., 460.);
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
                            .id_salt("item_props_narrow")
                            .max_height(body_height)
                            .show(ui, |ui| {
                                self.show_saved_list(ui, t, registry, &mut visible_items, 140.);
                                ui.separator();
                                self.show_editor(ui, t, registry, &mut visible_items, 280.);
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
                    ui.weak(t.ip_saved);
                }
                if !has_kubejs {
                    ui.colored_label(ui.visuals().warn_fg_color, t.ip_no_kubejs);
                }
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
                        let ctx = ctx.clone();
                        let (sender, receiver) = mpsc::channel();
                        self.saving = Some(receiver);
                        self.saved_notice = false;
                        self.error = None;
                        std::thread::spawn(move || {
                            let res = item_properties::save(&root_path, &entries);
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
        let mut clicked = None;
        ScrollArea::vertical()
            .id_salt("item_props_saved")
            .max_height(max_height)
            .show_rows(ui, 36., self.entries.len(), |ui, range| {
                for idx in range {
                    let id = &self.entries[idx].id;
                    visible_items.push(id.clone());
                    let title = registry
                        .and_then(|reg| find_resource(reg, id))
                        .map_or(id.as_str(), |e| e.display_name(t.russian));
                    let selected = self.selected_id.as_ref() == Some(id);
                    let icon = self.textures.get(id).and_then(Option::as_ref);
                    if saved_row(ui, id, title, icon, selected).clicked() {
                        clicked = Some(id.clone());
                    }
                }
            });
        if let Some(id) = clicked {
            self.selected_id = Some(id);
            self.num_drafts.clear();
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
                    RichText::new(t.ip_empty_editor)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        };
        let Some(idx) = self.entries.iter().position(|e| e.id == selected_id) else {
            ui.add(
                Label::new(
                    RichText::new(t.ip_empty_editor)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        };

        visible_items.push(selected_id.clone());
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
                    slot_icon(ui, tex);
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
            let removed = self.entries.remove(idx);
            self.selected_id = None;
            self.num_drafts.clear();
            if removed.has_changes() {
                self.dirty = true;
                self.saved_notice = false;
            }
            return;
        }
        ui.add_space(6.);

        let entry = &mut self.entries[idx];
        let drafts = &mut self.num_drafts;
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt(("item_props_body", &selected_id))
            .max_height((max_height - 50.).max(100.))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    ui.vertical(|ui| {
                        ui.weak(t.cc_stack_size);
                        if let Some(val) = opt_int_field(
                            ui,
                            drafts,
                            Id::new(("ip_stack", &selected_id)),
                            entry.stack_size,
                            1..=64,
                            130.,
                            t.ip_as_in_game,
                        ) {
                            entry.stack_size = val;
                            changed = true;
                        }
                    });
                    ui.vertical(|ui| {
                        ui.weak(t.ip_durability);
                        if let Some(val) = opt_int_field(
                            ui,
                            drafts,
                            Id::new(("ip_dur", &selected_id)),
                            entry.max_damage,
                            1..=100_000,
                            130.,
                            t.ip_as_in_game,
                        ) {
                            entry.max_damage = val;
                            changed = true;
                        }
                    });
                    ui.vertical(|ui| {
                        ui.weak(t.cc_rarity);
                        ComboBox::from_id_salt(("ip_rarity", &selected_id))
                            .selected_text(rarity_label(t, entry.rarity))
                            .show_ui(ui, |ui| {
                                for r in PropRarity::ALL {
                                    if ui
                                        .selectable_value(&mut entry.rarity, r, rarity_label(t, r))
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                    });
                    ui.vertical(|ui| {
                        ui.weak(t.ip_burn_time);
                        if let Some(val) = opt_int_field(
                            ui,
                            drafts,
                            Id::new(("ip_burn", &selected_id)),
                            entry.burn_time,
                            1..=200_000,
                            130.,
                            t.ip_as_in_game,
                        ) {
                            entry.burn_time = val;
                            changed = true;
                        }
                    });
                });

                ui.add_space(8.);
                if ui
                    .checkbox(&mut entry.fire_resistant, t.ip_fire_resistant)
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(&mut entry.food_enabled, t.ip_food_toggle)
                    .changed()
                {
                    changed = true;
                }
                if entry.food_enabled {
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.;
                        ui.vertical(|ui| {
                            ui.weak(t.cc_nutrition);
                            if let Some(val) = opt_int_field(
                                ui,
                                drafts,
                                Id::new(("ip_nutr", &selected_id)),
                                Some(entry.nutrition),
                                0..=20,
                                130.,
                                t.ip_as_in_game,
                            ) {
                                entry.nutrition = val.unwrap_or(0);
                                changed = true;
                            }
                        });
                        ui.vertical(|ui| {
                            ui.weak(t.cc_saturation);
                            if let Some(val) = opt_float_field(
                                ui,
                                drafts,
                                Id::new(("ip_sat", &selected_id)),
                                Some(entry.saturation),
                                0.0..=2.0,
                                130.,
                                t.ip_as_in_game,
                            ) {
                                entry.saturation = val.unwrap_or(0.0);
                                changed = true;
                            }
                        });
                    });
                }

                if entry.is_block {
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.;
                        ui.vertical(|ui| {
                            ui.weak(t.cc_hardness);
                            if let Some(val) = opt_float_field(
                                ui,
                                drafts,
                                Id::new(("ip_hard", &selected_id)),
                                entry.hardness,
                                0.0..=100.0,
                                130.,
                                t.ip_as_in_game,
                            ) {
                                entry.hardness = val;
                                changed = true;
                            }
                        });
                        ui.vertical(|ui| {
                            ui.weak(t.cc_light);
                            if let Some(val) = opt_int_field(
                                ui,
                                drafts,
                                Id::new(("ip_light", &selected_id)),
                                entry.light_level,
                                0..=15,
                                130.,
                                t.ip_as_in_game,
                            ) {
                                entry.light_level = val;
                                changed = true;
                            }
                        });
                    });
                }

                ui.add_space(10.);
                ui.add(
                    Label::new(
                        RichText::new(t.ip_other_mods_note)
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
            });

        if changed {
            self.dirty = true;
            self.saved_notice = false;
        }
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
                .hint_text(t.ip_search_item)
                .desired_width(ui.available_width()),
        );
        ui.add(
            Label::new(
                RichText::new(t.ip_pick_hint)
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
                let allowed = matches!(entry.kind, ResourceKind::Item | ResourceKind::Block);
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
        let mut picked = None;
        ScrollArea::vertical()
            .id_salt(("item_props_picker", &needle))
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
                        picked = Some((entry.id.clone(), entry.kind == ResourceKind::Block));
                    }
                }
            });
        if let Some((id, is_block)) = picked {
            if !self.entries.iter().any(|e| e.id == id) {
                self.entries.push(PropEntry::new(id.clone(), is_block));
            }
            self.selected_id = Some(id);
            self.num_drafts.clear();
        }
    }
}

fn slot_icon(ui: &mut Ui, tex: Option<&TextureHandle>) {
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
    }
}

fn saved_row(
    ui: &mut Ui,
    id: &str,
    title: &str,
    icon: Option<&TextureHandle>,
    selected: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    let painter = ui.painter_at(rect);
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 6, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if selected || response.has_focus() {
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0., 5.), vec2(2., 26.)),
            1,
            design::ACCENT,
        );
    }
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 18., rect.center().y), vec2(24., 24.));
    if let Some(icon) = icon {
        painter.image(
            icon.id(),
            icon_rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(icon_rect, 4, ui.visuals().extreme_bg_color);
    }
    let mut job = text::LayoutJob::simple_singleline(
        title.to_owned(),
        FontId::proportional(13.5),
        ui.visuals().text_color(),
    );
    job.wrap.max_width = (rect.width() - 42.).max(0.);
    job.wrap.max_rows = 1;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    painter.galley(
        pos2(rect.left() + 36., rect.center().y - 8.),
        galley,
        ui.visuals().text_color(),
    );
    response.on_hover_text(format!("{title}\n{id}"))
}

fn rarity_label(t: &Text, r: PropRarity) -> &'static str {
    match r {
        PropRarity::Unchanged => t.ip_rarity_unchanged,
        PropRarity::Common => t.cc_rarity_common,
        PropRarity::Uncommon => t.cc_rarity_uncommon,
        PropRarity::Rare => t.cc_rarity_rare,
        PropRarity::Epic => t.cc_rarity_epic,
    }
}

fn opt_int_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: Option<i64>,
    bounds: std::ops::RangeInclusive<i64>,
    width: f32,
    placeholder: &str,
) -> Option<Option<i64>> {
    let min = *bounds.start();
    let max = *bounds.end();
    let mut text = drafts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| value.map_or_else(String::new, |v| v.to_string()));
    let resp = ui.add_sized(
        vec2(width, 28.),
        TextEdit::singleline(&mut text)
            .id(key)
            .hint_text(placeholder)
            .horizontal_align(Align::Center)
            .vertical_align(Align::Center)
            .char_limit(7),
    );
    let mut updated = None;
    if resp.changed() {
        let filtered: String = text.chars().filter(char::is_ascii_digit).collect();
        drafts.insert(key, filtered.clone());
        if filtered.is_empty() {
            updated = Some(None);
        } else if let Ok(parsed) = filtered.parse::<i64>() {
            updated = Some(Some(parsed.clamp(min, max)));
        }
    } else if resp.lost_focus() {
        if let Some(draft) = drafts.remove(&key) {
            if draft.is_empty() {
                if value.is_some() {
                    updated = Some(None);
                }
            } else if let Ok(parsed) = draft.parse::<i64>() {
                let clamped = parsed.clamp(min, max);
                if value != Some(clamped) {
                    updated = Some(Some(clamped));
                }
            }
        }
    } else if !resp.has_focus() {
        drafts.remove(&key);
    }
    updated
}

fn opt_float_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: Option<f64>,
    bounds: std::ops::RangeInclusive<f64>,
    width: f32,
    placeholder: &str,
) -> Option<Option<f64>> {
    let min = *bounds.start();
    let max = *bounds.end();
    let mut text = drafts.get(&key).cloned().unwrap_or_else(|| {
        value.map_or_else(String::new, |v| {
            if (v - v.round()).abs() < 1e-6 {
                format!("{v:.0}")
            } else {
                format!("{v:.1}")
            }
        })
    });
    let resp = ui.add_sized(
        vec2(width, 28.),
        TextEdit::singleline(&mut text)
            .id(key)
            .hint_text(placeholder)
            .horizontal_align(Align::Center)
            .vertical_align(Align::Center)
            .char_limit(7),
    );
    let clean = |raw: &str| -> String {
        let mut dot_seen = false;
        raw.chars()
            .filter_map(|c| match c {
                '0'..='9' => Some(c),
                '.' | ',' if !dot_seen => {
                    dot_seen = true;
                    Some('.')
                }
                _ => None,
            })
            .collect()
    };
    let mut updated = None;
    if resp.changed() {
        let filtered = clean(&text);
        drafts.insert(key, filtered.clone());
        if filtered.is_empty() {
            updated = Some(None);
        } else if let Ok(parsed) = filtered.parse::<f64>() {
            updated = Some(Some(parsed.clamp(min, max)));
        }
    } else if resp.lost_focus() {
        if let Some(draft) = drafts.remove(&key) {
            if draft.is_empty() {
                if value.is_some() {
                    updated = Some(None);
                }
            } else if let Ok(parsed) = draft.parse::<f64>() {
                let clamped = parsed.clamp(min, max);
                if value.is_none_or(|v| (v - clamped).abs() > 1e-6) {
                    updated = Some(Some(clamped));
                }
            }
        }
    } else if !resp.has_focus() {
        drafts.remove(&key);
    }
    updated
}

fn find_resource<'a>(registry: &'a Registry, id: &str) -> Option<&'a Entry> {
    [ResourceKind::Item, ResourceKind::Block]
        .into_iter()
        .find_map(|kind| {
            let index = registry
                .entries
                .binary_search_by(|entry| (entry.kind, entry.id.as_str()).cmp(&(kind, id)))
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
    fn item_properties_modal_picks_edits_and_saves_in_both_languages() -> io::Result<()> {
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
                let mut view = ItemPropertiesView::default();
                let frame = |view: &mut ItemPropertiesView, events| {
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
                let click = |view: &mut ItemPropertiesView, point: Pos2| {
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

                if cfg!(windows) && size.x >= 1000. {
                    view.entries[0].fire_resistant = true;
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
                    let script_path = root.join("minecraft").join(item_properties::SCRIPT_REL);
                    assert!(script_path.exists());
                    fs::remove_file(script_path)?;
                }
            }
        }
        Ok(())
    }
}
