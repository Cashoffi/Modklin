use crate::{
    design,
    locale::Text,
    loot_tables::{self, SaveMode},
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::item_pick_row,
    registry::{self, Kind as ResourceKind, Registry},
    starter_kit::{self, StarterItem, StarterKitConfig},
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Icons = Vec<(String, Option<Icon>)>;

pub enum Action {
    Close,
    EnsureRegistry,
    Saved,
}

#[derive(Default)]
pub struct StarterKitView {
    loaded_root: Option<PathBuf>,
    config: StarterKitConfig,
    item_query: String,
    count_drafts: HashMap<usize, String>,
    dirty: bool,
    status: Option<(String, bool)>,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl StarterKitView {
    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.count_drafts.clear();
        self.dirty = false;
        self.status = None;
    }

    fn ensure_loaded(&mut self, project: &Project, root: &PathBuf) {
        if self.loaded_root.as_ref() == Some(root) {
            return;
        }
        let mode = loot_tables::save_mode(project);
        match starter_kit::load(root, mode) {
            Ok(cfg) => {
                self.config = cfg;
                self.status = None;
            }
            Err(err) => {
                self.config = StarterKitConfig::default();
                self.status = Some((err.to_string(), true));
            }
        }
        self.count_drafts.clear();
        self.loaded_root = Some(root.clone());
        self.dirty = false;
    }

    fn poll_icons(&mut self, ctx: &Context) {
        if let Some(receiver) = &self.icons {
            match receiver.try_recv() {
                Ok(icons) => {
                    self.icons = None;
                    for (id, icon) in icons {
                        let tex = icon.map(|img| {
                            ctx.load_texture(
                                format!("sk_icon:{id}"),
                                ColorImage::from_rgba_unmultiplied(
                                    [img.width, img.height],
                                    &img.rgba,
                                ),
                                TextureOptions::NEAREST,
                            )
                        });
                        self.textures.insert(id, tex);
                    }
                }
                Err(TryRecvError::Disconnected) => self.icons = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn load_icons(&mut self, ctx: &Context, assets: &Source, visible: Vec<(String, String)>) {
        if self.icons.is_some() {
            return;
        }
        let mut seen = HashSet::new();
        let requests: Vec<_> = visible
            .into_iter()
            .filter(|(id, _)| !self.textures.contains_key(id) && seen.insert(id.clone()))
            .take(40)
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
        let root = project
            .prism_game
            .as_ref()
            .unwrap_or(&project.source)
            .clone();
        self.ensure_loaded(project, &root);

        let mut action = None;
        if registry.is_none() && !busy_registry {
            action = action.or(Some(Action::EnsureRegistry));
        }

        let assets = Source {
            game: root.clone(),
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
        let mode = loot_tables::save_mode(project);
        let mc_version = project.minecraft.as_deref().unwrap_or("1.21.1");

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("starter_kit_modal");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let mut visible_items = Vec::new();
        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((width - 32.).max(320.));

                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.sk_title).size(16.));
                });
                ui.separator();

                let footer_reserve = if mode == SaveMode::Datapack {
                    112.
                } else {
                    86.
                };
                let body_height = (height - footer_reserve - 44.).max(180.);

                ui.scope(|ui| {
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    let wide = ui.available_width() >= 860.;
                    if wide {
                        let avail = ui.available_width();
                        let left_w = (avail * 0.24).clamp(240., 410.);
                        let right_w = (avail * 0.25).clamp(250., 440.);
                        let center_w = (avail - left_w - right_w - 24.).max(300.);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(left_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(left_w);
                                    self.show_items_list(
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
                                    self.show_center_editor(ui, t, body_height);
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
                            .id_salt("sk_narrow_scroll")
                            .max_height(body_height)
                            .show(ui, |ui| {
                                self.show_items_list(ui, t, registry, &mut visible_items, 220.);
                                ui.add_space(10.);
                                ui.separator();
                                ui.add_space(6.);
                                self.show_center_editor(ui, t, 320.);
                                ui.add_space(10.);
                                ui.separator();
                                ui.add_space(6.);
                                self.show_item_picker(
                                    ui,
                                    t,
                                    project,
                                    registry,
                                    busy_registry,
                                    &mut visible_items,
                                    260.,
                                );
                            });
                    }
                });

                ui.add_space(8.);
                ui.separator();
                ui.add_space(6.);

                if mode == SaveMode::Datapack {
                    ui.colored_label(ui.visuals().warn_fg_color, t.lt_no_datapack_mod);
                    ui.add_space(4.);
                }

                let dir = starter_kit::output_rel_dir(mode);
                ui.add(
                    Label::new(
                        RichText::new(format!("{} {dir}.", t.sk_footer_note))
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                if let Some((msg, is_err)) = &self.status {
                    ui.add_space(2.);
                    if *is_err {
                        ui.colored_label(ui.visuals().error_fg_color, msg);
                    } else {
                        ui.weak(msg);
                    }
                }
                ui.add_space(6.);

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save_btn = if self.dirty {
                        Button::new(RichText::new(t.lt_save).color(Color32::from_gray(20)))
                            .fill(design::ACCENT)
                    } else {
                        Button::new(t.lt_save)
                    };
                    if ui.add_enabled(self.dirty, save_btn).clicked() {
                        match starter_kit::save(&root, mode, mc_version, &self.config) {
                            Ok(()) => {
                                self.dirty = false;
                                self.status = Some((t.sk_saved.to_string(), false));
                                action = Some(Action::Saved);
                            }
                            Err(err) => {
                                self.status = Some((err.to_string(), true));
                            }
                        }
                    }
                    if ui.button(t.config_close).clicked() {
                        action = Some(Action::Close);
                    }
                });
            });

        self.load_icons(ctx, &assets, visible_items);

        if response.should_close() {
            action = Some(Action::Close);
        }
        action
    }

    fn show_items_list(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        visible_items: &mut Vec<(String, String)>,
        max_height: f32,
    ) {
        ui.weak(RichText::new(t.sk_items_heading).size(11.).strong());
        ui.add_space(6.);
        if self.config.items.is_empty() {
            ui.add(
                Label::new(
                    RichText::new(t.sk_items_empty)
                        .size(12.)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        }

        let mut remove_idx = None;
        ScrollArea::vertical()
            .id_salt("sk_items_scroll")
            .max_height((max_height - 28.).max(80.))
            .show(ui, |ui| {
                for (idx, item) in self.config.items.iter_mut().enumerate() {
                    let entry = registry.and_then(|r| {
                        r.entries
                            .iter()
                            .find(|e| e.id == item.id && e.kind != ResourceKind::Tag)
                    });
                    let source = entry
                        .map(|e| e.source.to_string())
                        .unwrap_or_else(|| "minecraft".to_string());
                    visible_items.push((item.id.clone(), source));

                    let title = entry
                        .map(|e| e.display_name(t.russian))
                        .filter(|n| !n.is_empty())
                        .unwrap_or(item.id.as_str());

                    Frame::new()
                        .fill(ui.visuals().faint_bg_color)
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let tex = self.textures.get(&item.id).and_then(Option::as_ref);
                                slot_icon(ui, tex);
                                ui.add_space(4.);

                                let right_controls_w = 88.;
                                let text_w = (ui.available_width() - right_controls_w).max(60.);
                                ui.allocate_ui(vec2(text_w, 34.), |ui| {
                                    ui.vertical(|ui| {
                                        ui.add(
                                            Label::new(RichText::new(title).size(12.5)).truncate(),
                                        );
                                        ui.add(
                                            Label::new(
                                                RichText::new(&item.id)
                                                    .size(11.)
                                                    .color(ui.visuals().weak_text_color()),
                                            )
                                            .truncate(),
                                        );
                                    });
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("×").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                    let draft = self
                                        .count_drafts
                                        .entry(idx)
                                        .or_insert_with(|| item.count.to_string());
                                    let resp = ui.add(
                                        TextEdit::singleline(draft)
                                            .desired_width(42.)
                                            .horizontal_align(Align::Center),
                                    );
                                    if resp.changed() {
                                        if let Ok(parsed) = draft.trim().parse::<u32>() {
                                            let clamped = parsed.clamp(1, 6400);
                                            if item.count != clamped {
                                                item.count = clamped;
                                                self.dirty = true;
                                            }
                                        }
                                    } else if !resp.has_focus() {
                                        let expected = item.count.to_string();
                                        if *draft != expected {
                                            *draft = expected;
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(4.);
                }
            });

        if let Some(idx) = remove_idx {
            self.config.items.remove(idx);
            self.count_drafts.clear();
            self.dirty = true;
        }
    }

    fn show_center_editor(&mut self, ui: &mut Ui, t: &Text, max_height: f32) {
        ScrollArea::vertical()
            .id_salt("sk_center_scroll")
            .max_height(max_height)
            .show(ui, |ui| {
                ui.label(RichText::new(t.sk_chat_label).size(12.5));
                ui.add_space(4.);
                let chat_resp = ui.add(
                    TextEdit::multiline(&mut self.config.chat_messages)
                        .hint_text(t.sk_chat_hint_input)
                        .desired_rows(5)
                        .desired_width(ui.available_width()),
                );
                if chat_resp.changed() {
                    self.dirty = true;
                }
                ui.add_space(4.);
                ui.add(
                    Label::new(
                        RichText::new(t.sk_chat_note)
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );

                ui.add_space(16.);

                ui.label(RichText::new(t.sk_cmds_label).size(12.5));
                ui.add_space(4.);
                let cmd_resp = ui.add(
                    TextEdit::multiline(&mut self.config.commands)
                        .hint_text(t.sk_cmds_hint_input)
                        .desired_rows(5)
                        .desired_width(ui.available_width()),
                );
                if cmd_resp.changed() {
                    self.dirty = true;
                }
                ui.add_space(4.);
                ui.add(
                    Label::new(
                        RichText::new(t.sk_cmds_note)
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
        visible_items: &mut Vec<(String, String)>,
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
        ui.add_space(4.);
        ui.add(
            Label::new(
                RichText::new(t.sk_pick_hint)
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
            .id_salt(("sk_picker", &needle))
            .max_height((max_height - 68.).max(80.))
            .show_rows(ui, 48., matches.len(), |ui, range| {
                for index in range {
                    let entry = matches[index].1;
                    visible_items.push((entry.id.clone(), entry.source.to_string()));
                    let icon = self.textures.get(&entry.id).and_then(Option::as_ref);
                    if item_pick_row(ui, t, entry, &project.files, icon, false, 34., 48.).clicked()
                    {
                        picked = Some(entry.id.clone());
                    }
                }
            });

        if let Some(id) = picked {
            if let Some(existing) = self.config.items.iter_mut().find(|i| i.id == id) {
                existing.count = (existing.count + 1).min(6400);
            } else {
                self.config.items.push(StarterItem { id, count: 1 });
            }
            self.count_drafts.clear();
            self.dirty = true;
        }
    }
}

fn slot_icon(ui: &mut Ui, tex: Option<&TextureHandle>) {
    let (rect, _) = ui.allocate_exact_size(vec2(34., 34.), Sense::hover());
    let painter = ui.painter_at(rect);
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(rect, 4., ui.visuals().extreme_bg_color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs;
    use std::io;

    #[test]
    fn starter_kit_modal_renders_and_saves_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/kubejs"))?;
        let project = crate::project::open(root.into())?;

        let mut view = StarterKitView::default();
        for language in [Language::Russian, Language::English] {
            let t = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1380., 840.), true)] {
                let ctx = Context::default();
                design::apply_theme(&ctx, light);
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = view.show(ctx, t, &project, None, false);
                    },
                );
            }
        }

        view.config.items.push(StarterItem {
            id: "minecraft:bread".to_string(),
            count: 8,
        });
        view.config.chat_messages = "&aWelcome!".to_string();
        view.config.commands = "xp add @s 3 levels".to_string();
        let save_root = project.prism_game.as_ref().unwrap_or(&project.source);
        starter_kit::save(
            save_root,
            SaveMode::KubeJs,
            project.minecraft.as_deref().unwrap_or("1.21.1"),
            &view.config,
        )?;
        assert!(
            save_root
                .join("kubejs/data/modklin/function/starter_kit.mcfunction")
                .is_file()
        );
        assert!(
            save_root
                .join("kubejs/data/modklin/advancement/starter_kit.json")
                .is_file()
        );
        Ok(())
    }
}
