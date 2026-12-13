use crate::{
    advancements::{self, AdvDoc, AdvScan, CriterionEdit, CriterionKind, FrameType},
    design,
    locale::Text,
    loot_tables::{self, SaveMode},
    patchouli,
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::item_pick_row,
    registry::{self, Kind as ResourceKind, Registry},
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum PickerTarget {
    NodeIcon,
    CriterionItem(usize),
}

#[derive(Default)]
pub struct AdvancementsView {
    loaded_root: Option<PathBuf>,
    scanning: Option<Receiver<AdvScan>>,
    scan: AdvScan,
    tab_query: String,
    new_tab_name: String,
    active_tab: Option<String>,
    selected_id: Option<String>,
    modified: HashSet<String>,
    removed: HashSet<String>,
    picker_target: Option<PickerTarget>,
    item_query: String,
    xp_draft: String,
    show_json: bool,
    pan: Vec2,
    zoom: f32,
    status: Option<(String, bool)>,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl AdvancementsView {
    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.scanning = None;
        self.modified.clear();
        self.removed.clear();
        self.status = None;
    }

    fn poll(&mut self, ctx: &Context) {
        if let Some(rx) = &self.scanning {
            match rx.try_recv() {
                Ok(scan) => {
                    self.scanning = None;
                    self.scan = scan;
                    if self.active_tab.is_none()
                        || !self
                            .active_tab
                            .as_ref()
                            .is_some_and(|t| self.scan.docs.contains_key(t))
                    {
                        self.active_tab = self.scan.tabs.first().cloned();
                    }
                }
                Err(TryRecvError::Disconnected) => self.scanning = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.icons {
            match rx.try_recv() {
                Ok(icons) => {
                    self.icons = None;
                    for (id, icon) in icons {
                        let tex = icon.map(|img| {
                            ctx.load_texture(
                                format!("adv_icon:{id}"),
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

    fn ensure_loaded(
        &mut self,
        ctx: &Context,
        root: &PathBuf,
        project: &Project,
        assets: &Source,
        russian: bool,
    ) {
        if self.loaded_root.as_ref() == Some(root) {
            return;
        }
        self.loaded_root = Some(root.clone());
        self.modified.clear();
        self.removed.clear();
        self.selected_id = None;
        self.picker_target = None;
        self.pan = Vec2::ZERO;
        self.zoom = 1.0;
        self.status = None;

        let jar_paths: Vec<String> = project
            .files
            .iter()
            .filter(|f| f.enabled == Some(true))
            .map(|f| f.path.clone())
            .collect();
        let assets = assets.clone();
        let root_path = root.clone();
        let mode = loot_tables::save_mode(project);
        let ctx_bg = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.scanning = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(advancements::scan_sources(
                &assets, &jar_paths, &root_path, mode, russian,
            ));
            ctx_bg.request_repaint();
        });
    }

    fn load_icons(&mut self, ctx: &Context, assets: &Source, visible: Vec<(String, String)>) {
        if self.icons.is_some() {
            return;
        }
        let mut seen = HashSet::new();
        let requests: Vec<_> = visible
            .into_iter()
            .filter(|(id, _)| !self.textures.contains_key(id) && seen.insert(id.clone()))
            .take(50)
            .collect();
        if requests.is_empty() {
            return;
        }
        let assets = assets.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.icons = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(assets.icons(requests));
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
        self.poll(ctx);
        let mut action = None;
        if registry.is_none() && !busy_registry {
            action = action.or(Some(Action::EnsureRegistry));
        }
        let root = project
            .prism_game
            .as_ref()
            .unwrap_or(&project.source)
            .clone();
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
        self.ensure_loaded(ctx, &root, project, &assets, t.russian);

        let mode = loot_tables::save_mode(project);
        let mc_version = project.minecraft.as_deref().unwrap_or("1.21.1");

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("advancements_modal");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let mut visible_items = Vec::new();
        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((width - 32.).max(320.));

                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.adv_title).size(16.));
                    if self.scanning.is_some() {
                        ui.spinner();
                    }
                });
                ui.separator();

                let footer_reserve = if mode == SaveMode::Datapack {
                    104.
                } else {
                    76.
                };
                let body_height = (height - footer_reserve - 44.).max(200.);

                ui.scope(|ui| {
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    let wide = ui.available_width() >= 900.;
                    if wide {
                        let avail = ui.available_width();
                        let left_w = (avail * 0.19).clamp(210., 290.);
                        let right_w = (avail * 0.27).clamp(280., 420.);
                        let center_w = (avail - left_w - right_w - 24.).max(300.);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(left_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(left_w);
                                    self.show_tabs_sidebar(ui, t, &mut visible_items, body_height);
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(center_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(center_w);
                                    self.show_tree_canvas(ui, &mut visible_items, body_height);
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(right_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(right_w);
                                    self.show_inspector(
                                        ui,
                                        t,
                                        project,
                                        registry,
                                        mc_version,
                                        &mut visible_items,
                                        body_height,
                                    );
                                },
                            );
                        });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("adv_narrow_scroll")
                            .max_height(body_height)
                            .show(ui, |ui| {
                                self.show_tabs_sidebar(ui, t, &mut visible_items, 180.);
                                ui.add_space(8.);
                                ui.separator();
                                self.show_tree_canvas(ui, &mut visible_items, 260.);
                                ui.add_space(8.);
                                ui.separator();
                                self.show_inspector(
                                    ui,
                                    t,
                                    project,
                                    registry,
                                    mc_version,
                                    &mut visible_items,
                                    320.,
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

                let dir = advancements::output_rel_dir(mode);
                ui.weak(RichText::new(format!("{} {dir}.", t.adv_files_dir)).size(11.5));
                if let Some((msg, is_err)) = &self.status {
                    if *is_err {
                        ui.colored_label(ui.visuals().error_fg_color, msg);
                    } else {
                        ui.weak(msg);
                    }
                }

                let change_count = self.modified.len() + self.removed.len();
                let save_label = if change_count > 0 {
                    format!("{} ({change_count})", t.lt_save)
                } else {
                    t.lt_save.to_string()
                };

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let dirty = change_count > 0;
                    let save_btn = if dirty {
                        Button::new(RichText::new(&save_label).color(Color32::from_gray(20)))
                            .fill(design::ACCENT)
                    } else {
                        Button::new(&save_label)
                    };
                    if ui.add_enabled(dirty, save_btn).clicked() {
                        let docs_to_save: Vec<AdvDoc> = self
                            .modified
                            .iter()
                            .filter_map(|id| self.scan.docs.get(id).cloned())
                            .collect();
                        match advancements::save_changes(
                            &root,
                            mode,
                            mc_version,
                            &docs_to_save,
                            &self.removed,
                        ) {
                            Ok(()) => {
                                self.modified.clear();
                                self.removed.clear();
                                self.status = Some((t.adv_saved.to_string(), false));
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

    fn show_tabs_sidebar(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        visible_items: &mut Vec<(String, String)>,
        max_height: f32,
    ) {
        ui.add(
            TextEdit::singleline(&mut self.tab_query)
                .hint_text(t.adv_search_tab)
                .desired_width(ui.available_width()),
        );
        ui.add_space(6.);

        let q = self.tab_query.trim().to_lowercase();
        let tabs: Vec<String> = self
            .scan
            .tabs
            .iter()
            .filter(|id| {
                if q.is_empty() {
                    return true;
                }
                let title = self
                    .scan
                    .docs
                    .get(*id)
                    .map(|d| d.title.to_lowercase())
                    .unwrap_or_default();
                title.contains(&q) || id.to_lowercase().contains(&q)
            })
            .cloned()
            .collect();

        let list_h = (max_height - 70.).max(80.);
        ScrollArea::vertical()
            .id_salt("adv_tabs_scroll")
            .max_height(list_h)
            .show(ui, |ui| {
                for tab_id in tabs {
                    let Some(doc) = self.scan.docs.get(&tab_id) else {
                        continue;
                    };
                    visible_items.push((doc.icon_id.clone(), "minecraft".into()));
                    let active = self.active_tab.as_ref() == Some(&tab_id);
                    let label = if doc.title.is_empty() {
                        tab_id.as_str()
                    } else {
                        doc.title.as_str()
                    };
                    let resp = Frame::new()
                        .fill(if active {
                            ui.visuals().faint_bg_color
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let tex = self.textures.get(&doc.icon_id).and_then(Option::as_ref);
                                mini_icon(ui, tex, 20.);
                                ui.add(Label::new(RichText::new(label).size(12.5)).truncate());
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        self.active_tab = Some(tab_id);
                        self.selected_id = None;
                        self.picker_target = None;
                        self.pan = Vec2::ZERO;
                        self.zoom = 1.0;
                    }
                }
            });

        ui.add_space(6.);
        ui.horizontal(|ui| {
            let edit_w = (ui.available_width() - 32.).max(60.);
            ui.add(
                TextEdit::singleline(&mut self.new_tab_name)
                    .hint_text(t.adv_new_tab)
                    .desired_width(edit_w),
            );
            let can_create = !self.new_tab_name.trim().is_empty();
            if ui.add_enabled(can_create, Button::new("+")).clicked() {
                self.create_tab();
            }
        });
    }

    fn create_tab(&mut self) {
        let title = self.new_tab_name.trim().to_string();
        if title.is_empty() {
            return;
        }
        let slug = patchouli::sanitize_id(&title);
        let mut id = format!("modklin:{slug}/root");
        let mut n = 2usize;
        while self.scan.docs.contains_key(&id) {
            id = format!("modklin:{slug}_{n}/root");
            n += 1;
        }
        let doc = AdvDoc {
            id: id.clone(),
            source_label: "Modklin".into(),
            title,
            description: String::new(),
            icon_id: "minecraft:book".into(),
            frame: FrameType::Task,
            background: Some("minecraft:textures/gui/advancements/backgrounds/stone.png".into()),
            show_toast: true,
            announce_to_chat: true,
            hidden: false,
            parent: String::new(),
            criteria: vec![CriterionEdit {
                key: "tick".into(),
                kind: CriterionKind::Tick,
                item_id: String::new(),
                entity_id: String::new(),
                dimension: "minecraft:overworld".into(),
                raw_json: r#"{"trigger":"minecraft:tick"}"#.into(),
                show_raw: false,
            }],
            reward_xp: 0,
            reward_loot: String::new(),
            reward_recipes: String::new(),
            reward_function: String::new(),
            disabled: false,
            is_custom: true,
            is_override: false,
            extra: Default::default(),
        };
        self.scan.docs.insert(id.clone(), doc);
        self.scan.tabs.push(id.clone());
        self.active_tab = Some(id.clone());
        self.selected_id = Some(id.clone());
        self.modified.insert(id);
        self.new_tab_name.clear();
    }

    fn show_tree_canvas(
        &mut self,
        ui: &mut Ui,
        visible_items: &mut Vec<(String, String)>,
        max_height: f32,
    ) {
        let Some(root_id) = self.active_tab.clone() else {
            return;
        };
        let layout = compute_tree_layout(&self.scan.docs, &root_id);
        if layout.nodes.is_empty() {
            return;
        }

        if self.zoom <= 0. {
            self.zoom = 1.0;
        }
        let avail_w = ui.available_width().max(120.);
        let (rect, canvas_resp) =
            ui.allocate_exact_size(vec2(avail_w, max_height), Sense::click_and_drag());

        // Mouse-drag panning (left drag on canvas, or middle/right drag anywhere over canvas)
        if canvas_resp.dragged_by(PointerButton::Primary)
            || canvas_resp.dragged_by(PointerButton::Middle)
            || canvas_resp.dragged_by(PointerButton::Secondary)
        {
            self.pan += canvas_resp.drag_delta();
        }

        // Mouse-wheel zoom anchored at pointer position
        if ui.rect_contains_pointer(rect) {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = (1.0 + scroll * 0.0018).clamp(0.75, 1.35);
                let old_zoom = self.zoom;
                let new_zoom = (old_zoom * factor).clamp(0.35, 2.5);
                if (new_zoom - old_zoom).abs() > f32::EPSILON {
                    if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                        let rel = pointer - rect.min - self.pan;
                        self.pan -= rel * (new_zoom / old_zoom - 1.0);
                    }
                    self.zoom = new_zoom;
                }
            }
        }

        let z = self.zoom;
        let cell_x = 84. * z;
        let cell_y = 66. * z;
        let pad = 32. * z;
        let node_size = 44. * z;
        let half_node = node_size * 0.5;
        let icon_size = (30. * z).max(10.);

        let mut clicked_id = None;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8., ui.visuals().extreme_bg_color);

        let pan = self.pan;
        let node_pos = |col: usize, row: f32| -> Pos2 {
            rect.min
                + pan
                + vec2(
                    pad + col as f32 * cell_x + half_node,
                    pad + row * cell_y + half_node,
                )
        };

        // Draw connector lines
        for &(ref id, col, row) in &layout.nodes {
            if let Some(doc) = self.scan.docs.get(id)
                && !doc.parent.is_empty()
                && let Some(&(p_col, p_row)) = layout.pos_map.get(&doc.parent)
            {
                let p_center = node_pos(p_col, p_row);
                let c_center = node_pos(col, row);
                let highlighted = self.selected_id.as_ref() == Some(id)
                    || self.selected_id.as_ref() == Some(&doc.parent);
                let stroke = if highlighted {
                    Stroke::new((2_f32 * z).clamp(1_f32, 3_f32), design::ACCENT)
                } else {
                    Stroke::new((1.5_f32 * z).clamp(1_f32, 2.5_f32), Color32::from_gray(75))
                };
                let mid_x = (p_center.x + c_center.x) * 0.5;
                painter.line_segment(
                    [p_center + vec2(half_node, 0.), pos2(mid_x, p_center.y)],
                    stroke,
                );
                painter.line_segment([pos2(mid_x, p_center.y), pos2(mid_x, c_center.y)], stroke);
                painter.line_segment(
                    [pos2(mid_x, c_center.y), c_center - vec2(half_node, 0.)],
                    stroke,
                );
            }
        }

        // Draw nodes (clipped to canvas rect)
        let mut node_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Min)),
        );
        node_ui.set_clip_rect(rect);

        for &(ref id, col, row) in &layout.nodes {
            let Some(doc) = self.scan.docs.get(id) else {
                continue;
            };
            visible_items.push((doc.icon_id.clone(), "minecraft".into()));
            let center = node_pos(col, row);
            let node_rect = Rect::from_center_size(center, vec2(node_size, node_size));
            if !rect.intersects(node_rect) {
                continue;
            }
            let resp = node_ui.interact(
                node_rect,
                Id::new(("adv_node", id)),
                Sense::click_and_drag(),
            );
            if resp.dragged_by(PointerButton::Primary)
                || resp.dragged_by(PointerButton::Middle)
                || resp.dragged_by(PointerButton::Secondary)
            {
                self.pan += resp.drag_delta();
            }

            let selected = self.selected_id.as_ref() == Some(id);
            let bg = if doc.disabled {
                Color32::from_gray(26)
            } else {
                ui.visuals().faint_bg_color
            };
            let border = if selected {
                Stroke::new(2_f32, design::ACCENT)
            } else if doc.frame == FrameType::Challenge {
                Stroke::new(1.5_f32, Color32::from_rgb(175, 110, 235))
            } else if doc.frame == FrameType::Goal {
                Stroke::new(1.5_f32, Color32::from_rgb(225, 185, 80))
            } else if resp.hovered() {
                Stroke::new(1.5_f32, Color32::from_gray(140))
            } else {
                Stroke::new(1_f32, Color32::from_gray(68))
            };
            let rounding = match doc.frame {
                FrameType::Goal => half_node,
                _ => 8. * z,
            };
            painter.rect(node_rect, rounding, bg, border, StrokeKind::Inside);

            let icon_rect = Rect::from_center_size(center, vec2(icon_size, icon_size));
            if let Some(Some(tex)) = self.textures.get(&doc.icon_id) {
                let tint = if doc.disabled {
                    Color32::from_white_alpha(110)
                } else {
                    Color32::WHITE
                };
                painter.image(
                    tex.id(),
                    icon_rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    tint,
                );
            }

            if resp.clicked() {
                clicked_id = Some(id.clone());
            }
            resp.on_hover_ui(|ui| {
                let title = if doc.title.is_empty() { id } else { &doc.title };
                ui.strong(title);
                ui.weak(id);
            });
        }

        // Top-right zoom controls overlay
        let ctrl_rect =
            Rect::from_min_size(pos2(rect.right() - 122., rect.top() + 8.), vec2(114., 26.));
        let mut ctrl_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(ctrl_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        ctrl_ui.spacing_mut().item_spacing.x = 4.;
        if ctrl_ui.small_button("−").clicked() {
            self.zoom = (self.zoom / 1.2).clamp(0.35, 2.5);
        }
        let pct = format!("{}%", (self.zoom * 100.).round() as i32);
        if ctrl_ui.small_button(pct).clicked() {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
        if ctrl_ui.small_button("+").clicked() {
            self.zoom = (self.zoom * 1.2).clamp(0.35, 2.5);
        }

        if let Some(id) = clicked_id {
            self.selected_id = Some(id);
            self.picker_target = None;
            self.xp_draft.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_inspector(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        mc_version: &str,
        visible_items: &mut Vec<(String, String)>,
        max_height: f32,
    ) {
        let Some(selected_id) = self.selected_id.clone() else {
            ui.weak(t.adv_select_hint);
            return;
        };
        if !self.scan.docs.contains_key(&selected_id) {
            self.selected_id = None;
            return;
        }

        let mut add_child = false;
        let mut revert = false;
        let mut mark_modified = false;

        ScrollArea::vertical()
            .id_salt(("adv_insp", &selected_id))
            .max_height(max_height)
            .show(ui, |ui| {
                {
                    let doc = self.scan.docs.get_mut(&selected_id).unwrap();
                    ui.strong(RichText::new(&doc.id).size(12.5));
                    let sub = if doc.is_custom {
                        t.adv_custom_note.to_string()
                    } else {
                        format!("{}. {}", doc.source_label, t.adv_override_note)
                    };
                    ui.weak(RichText::new(sub).size(11.));
                    ui.add_space(8.);

                    ui.weak(RichText::new(t.pb_name).size(11.5));
                    if ui
                        .add(
                            TextEdit::singleline(&mut doc.title)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        mark_modified = true;
                    }
                    ui.add_space(6.);

                    ui.weak(RichText::new(t.pb_description).size(11.5));
                    if ui
                        .add(
                            TextEdit::multiline(&mut doc.description)
                                .desired_rows(3)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        mark_modified = true;
                    }
                    ui.add_space(6.);

                    ui.weak(RichText::new(t.pb_icon).size(11.5));
                    visible_items.push((doc.icon_id.clone(), "minecraft".into()));
                    let icon_name = registry
                        .and_then(|r| {
                            r.entries
                                .iter()
                                .find(|e| e.id == doc.icon_id && e.kind != ResourceKind::Tag)
                        })
                        .map(|e| e.display_name(t.russian))
                        .unwrap_or(doc.icon_id.as_str());
                    let tex = self.textures.get(&doc.icon_id).and_then(Option::as_ref);
                    let icon_slot = Frame::new()
                        .fill(ui.visuals().faint_bg_color)
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                mini_icon(ui, tex, 28.);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(icon_name).size(12.));
                                    ui.weak(RichText::new(t.adv_choose).size(11.));
                                });
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if icon_slot.clicked() {
                        self.picker_target = if self.picker_target == Some(PickerTarget::NodeIcon) {
                            None
                        } else {
                            Some(PickerTarget::NodeIcon)
                        };
                    }
                    ui.add_space(6.);

                    ui.weak(RichText::new(t.adv_frame).size(11.5));
                    ComboBox::from_id_salt(("adv_frame", &selected_id))
                        .width(ui.available_width())
                        .selected_text(frame_label(t, doc.frame))
                        .show_ui(ui, |ui| {
                            for f in FrameType::ALL {
                                if ui
                                    .selectable_value(&mut doc.frame, f, frame_label(t, f))
                                    .changed()
                                {
                                    mark_modified = true;
                                }
                            }
                        });
                    ui.add_space(6.);

                    for (label, flag) in [
                        (t.adv_show_toast, &mut doc.show_toast),
                        (t.adv_announce_chat, &mut doc.announce_to_chat),
                        (t.adv_hidden, &mut doc.hidden),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(label).size(12.));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.checkbox(flag, "").changed() {
                                    mark_modified = true;
                                }
                            });
                        });
                    }
                    ui.add_space(4.);

                    ui.weak(RichText::new(t.adv_parent).size(11.5));
                    if ui
                        .add(
                            TextEdit::singleline(&mut doc.parent)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        mark_modified = true;
                    }
                    ui.add_space(10.);

                    // Criteria
                    ui.horizontal(|ui| {
                        ui.strong(
                            RichText::new(format!("{}  {}", t.adv_criteria, doc.criteria.len()))
                                .size(12.5),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(t.adv_add_criterion).clicked() {
                                let n = doc.criteria.len() + 1;
                                doc.criteria.push(CriterionEdit {
                                    key: format!("req_{n}"),
                                    kind: CriterionKind::InventoryChanged,
                                    item_id: "minecraft:stone".into(),
                                    entity_id: "minecraft:zombie".into(),
                                    dimension: "minecraft:the_nether".into(),
                                    raw_json: "{}".into(),
                                    show_raw: false,
                                });
                                mark_modified = true;
                            }
                        });
                    });
                    ui.add_space(4.);

                    let mut remove_crit = None;
                    for (c_idx, crit) in doc.criteria.iter_mut().enumerate() {
                        Frame::new()
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(6)
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let combo_w = (ui.available_width() - 56.).max(100.);
                                    ComboBox::from_id_salt(("adv_crit_kind", &selected_id, c_idx))
                                        .width(combo_w)
                                        .selected_text(crit_label(t, crit.kind))
                                        .show_ui(ui, |ui| {
                                            for k in CriterionKind::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut crit.kind,
                                                        k,
                                                        crit_label(t, k),
                                                    )
                                                    .changed()
                                                {
                                                    mark_modified = true;
                                                }
                                            }
                                        });
                                    if ui.small_button("<>").clicked() {
                                        crit.show_raw = !crit.show_raw;
                                        if crit.show_raw {
                                            crit.raw_json =
                                                serde_json::to_string_pretty(&crit.to_json())
                                                    .unwrap_or_else(|_| "{}".into());
                                        }
                                    }
                                    if ui.small_button("×").clicked() {
                                        remove_crit = Some(c_idx);
                                    }
                                });

                                if crit.show_raw || crit.kind == CriterionKind::Custom {
                                    ui.add_space(4.);
                                    if ui
                                        .add(
                                            TextEdit::multiline(&mut crit.raw_json)
                                                .code_editor()
                                                .desired_rows(4)
                                                .desired_width(ui.available_width()),
                                        )
                                        .changed()
                                    {
                                        crit.kind = CriterionKind::Custom;
                                        mark_modified = true;
                                    }
                                } else {
                                    match crit.kind {
                                        CriterionKind::InventoryChanged
                                        | CriterionKind::ConsumeItem => {
                                            ui.add_space(4.);
                                            visible_items
                                                .push((crit.item_id.clone(), "minecraft".into()));
                                            let c_item_name = registry
                                                .and_then(|r| {
                                                    r.entries.iter().find(|e| {
                                                        e.id == crit.item_id
                                                            && e.kind != ResourceKind::Tag
                                                    })
                                                })
                                                .map(|e| e.display_name(t.russian))
                                                .unwrap_or(crit.item_id.as_str());
                                            let c_tex = self
                                                .textures
                                                .get(&crit.item_id)
                                                .and_then(Option::as_ref);
                                            let pick_btn = Frame::new()
                                                .fill(ui.visuals().extreme_bg_color)
                                                .corner_radius(6)
                                                .inner_margin(Margin::symmetric(6, 4))
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    ui.horizontal(|ui| {
                                                        mini_icon(ui, c_tex, 22.);
                                                        ui.vertical(|ui| {
                                                            ui.label(
                                                                RichText::new(c_item_name)
                                                                    .size(12.),
                                                            );
                                                            ui.weak(
                                                                RichText::new(t.adv_which_item)
                                                                    .size(10.5),
                                                            );
                                                        });
                                                    });
                                                })
                                                .response
                                                .interact(Sense::click());
                                            if pick_btn.clicked() {
                                                let target = PickerTarget::CriterionItem(c_idx);
                                                self.picker_target = if self.picker_target.as_ref()
                                                    == Some(&target)
                                                {
                                                    None
                                                } else {
                                                    Some(target)
                                                };
                                            }
                                        }
                                        CriterionKind::KillEntity => {
                                            ui.add_space(4.);
                                            if ui
                                                .add(
                                                    TextEdit::singleline(&mut crit.entity_id)
                                                        .desired_width(ui.available_width()),
                                                )
                                                .changed()
                                            {
                                                mark_modified = true;
                                            }
                                        }
                                        CriterionKind::ChangedDimension => {
                                            ui.add_space(4.);
                                            ComboBox::from_id_salt((
                                                "adv_dim",
                                                &selected_id,
                                                c_idx,
                                            ))
                                            .width(ui.available_width())
                                            .selected_text(&crit.dimension)
                                            .show_ui(
                                                ui,
                                                |ui| {
                                                    for d in [
                                                        "minecraft:overworld",
                                                        "minecraft:the_nether",
                                                        "minecraft:the_end",
                                                    ] {
                                                        if ui
                                                            .selectable_label(
                                                                crit.dimension == d,
                                                                d,
                                                            )
                                                            .clicked()
                                                        {
                                                            crit.dimension = d.to_string();
                                                            mark_modified = true;
                                                        }
                                                    }
                                                },
                                            );
                                        }
                                        CriterionKind::Impossible
                                        | CriterionKind::Tick
                                        | CriterionKind::Custom => {}
                                    }
                                }
                            });
                        ui.add_space(4.);
                    }
                    if let Some(c_idx) = remove_crit {
                        doc.criteria.remove(c_idx);
                        mark_modified = true;
                    }
                    ui.add_space(8.);

                    // Rewards
                    ui.strong(RichText::new(t.adv_rewards).size(12.5));
                    ui.add_space(4.);
                    ui.weak(RichText::new(t.adv_xp).size(11.));
                    if self.xp_draft.is_empty() {
                        self.xp_draft = doc.reward_xp.to_string();
                    }
                    let xp_resp =
                        ui.add(TextEdit::singleline(&mut self.xp_draft).desired_width(80.));
                    if xp_resp.changed()
                        && let Ok(parsed) = self.xp_draft.trim().parse::<i32>()
                    {
                        doc.reward_xp = parsed.max(0);
                        mark_modified = true;
                    }
                    ui.add_space(4.);

                    ui.weak(RichText::new(t.adv_loot_csv).size(11.));
                    if ui
                        .add(
                            TextEdit::singleline(&mut doc.reward_loot)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        mark_modified = true;
                    }
                    ui.add_space(4.);

                    ui.weak(RichText::new(t.adv_recipes_csv).size(11.));
                    if ui
                        .add(
                            TextEdit::singleline(&mut doc.reward_recipes)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        mark_modified = true;
                    }
                    ui.add_space(4.);

                    ui.weak(RichText::new(t.adv_function).size(11.));
                    if ui
                        .add(
                            TextEdit::singleline(&mut doc.reward_function)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        mark_modified = true;
                    }
                    ui.add_space(10.);

                    // Actions
                    ui.strong(RichText::new(t.adv_actions).size(12.5));
                    ui.add_space(4.);
                    if ui.button(t.adv_add_child).clicked() {
                        add_child = true;
                    }
                    let can_revert =
                        doc.is_custom || doc.is_override || self.modified.contains(&selected_id);
                    if can_revert && ui.button(format!("↩ {}", t.adv_revert)).clicked() {
                        revert = true;
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t.adv_disable).size(12.));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.checkbox(&mut doc.disabled, "").changed() {
                                mark_modified = true;
                            }
                        });
                    });
                    ui.add_space(6.);

                    let toggle_txt = if self.show_json {
                        format!("▼ {}", t.pb_full_json)
                    } else {
                        format!("▶ {}", t.pb_full_json)
                    };
                    if ui
                        .add(Button::new(toggle_txt).fill(Color32::TRANSPARENT))
                        .clicked()
                    {
                        self.show_json = !self.show_json;
                    }
                    if self.show_json {
                        let is_1_21 = loot_tables::loot_folder(Some(mc_version)) == "loot_table";
                        let mut preview =
                            serde_json::to_string_pretty(&doc.to_json(is_1_21)).unwrap_or_default();
                        ui.add(
                            TextEdit::multiline(&mut preview)
                                .code_editor()
                                .desired_rows(8)
                                .desired_width(ui.available_width()),
                        );
                    }
                }

                // Inline item picker when picking icon or criterion item
                if let Some(target) = self.picker_target.clone() {
                    ui.add_space(10.);
                    ui.separator();
                    ui.add_space(4.);
                    if let Some(reg) = registry {
                        ui.add(
                            TextEdit::singleline(&mut self.item_query)
                                .hint_text(t.ip_search_item)
                                .desired_width(ui.available_width()),
                        );
                        ui.add_space(4.);
                        let needle = crate::item_names::normalize(&self.item_query);
                        let mut ids = HashSet::new();
                        let matches: Vec<_> = reg
                            .entries
                            .iter()
                            .filter_map(|e| {
                                if !matches!(e.kind, ResourceKind::Item | ResourceKind::Block) {
                                    return None;
                                }
                                let score = e.search_score(&needle)?;
                                ids.insert(e.id.as_str()).then_some((score, e))
                            })
                            .take(40)
                            .collect();
                        let mut picked = None;
                        for (_, entry) in matches {
                            visible_items.push((entry.id.clone(), entry.source.to_string()));
                            let tex = self.textures.get(&entry.id).and_then(Option::as_ref);
                            if item_pick_row(ui, t, entry, &project.files, tex, false, 28., 40.)
                                .clicked()
                            {
                                picked = Some(entry.id.clone());
                            }
                        }
                        if let Some(id) = picked
                            && let Some(doc) = self.scan.docs.get_mut(&selected_id)
                        {
                            match target {
                                PickerTarget::NodeIcon => doc.icon_id = id,
                                PickerTarget::CriterionItem(c_idx) => {
                                    if let Some(crit) = doc.criteria.get_mut(c_idx) {
                                        crit.item_id = id;
                                    }
                                }
                            }
                            self.picker_target = None;
                            mark_modified = true;
                        }
                    } else {
                        ui.weak(t.registry_hint);
                    }
                }
            });

        if mark_modified {
            self.modified.insert(selected_id.clone());
            self.removed.remove(&selected_id);
        }
        if add_child {
            self.create_child(&selected_id, t);
        } else if revert {
            self.revert_doc(&selected_id);
        }
    }

    fn create_child(&mut self, parent_id: &str, t: &Text) {
        let mut n = 1usize;
        let mut id = format!("modklin:custom_{n}");
        while self.scan.docs.contains_key(&id) {
            n += 1;
            id = format!("modklin:custom_{n}");
        }
        let doc = AdvDoc {
            id: id.clone(),
            source_label: "Modklin".into(),
            title: t.adv_new_title.to_string(),
            description: String::new(),
            icon_id: "minecraft:book".into(),
            frame: FrameType::Task,
            background: None,
            show_toast: true,
            announce_to_chat: true,
            hidden: false,
            parent: parent_id.to_string(),
            criteria: vec![CriterionEdit {
                key: "manual".into(),
                kind: CriterionKind::Impossible,
                item_id: String::new(),
                entity_id: String::new(),
                dimension: "minecraft:overworld".into(),
                raw_json: r#"{"trigger":"minecraft:impossible"}"#.into(),
                show_raw: false,
            }],
            reward_xp: 0,
            reward_loot: String::new(),
            reward_recipes: String::new(),
            reward_function: String::new(),
            disabled: false,
            is_custom: true,
            is_override: false,
            extra: Default::default(),
        };
        self.scan.docs.insert(id.clone(), doc);
        self.selected_id = Some(id.clone());
        self.modified.insert(id);
        self.xp_draft.clear();
    }

    fn revert_doc(&mut self, id: &str) {
        self.modified.remove(id);
        if let Some(orig) = self.scan.originals.get(id).cloned() {
            self.scan.docs.insert(id.to_string(), orig);
            self.removed.insert(id.to_string());
        } else {
            self.scan.docs.remove(id);
            self.scan.tabs.retain(|t| t != id);
            self.removed.insert(id.to_string());
            self.selected_id = None;
        }
        self.xp_draft.clear();
    }
}

struct TreeLayout {
    nodes: Vec<(String, usize, f32)>,
    pos_map: HashMap<String, (usize, f32)>,
}

fn compute_tree_layout(docs: &HashMap<String, AdvDoc>, root_id: &str) -> TreeLayout {
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    for doc in docs.values() {
        if !doc.parent.is_empty() {
            children
                .entry(doc.parent.clone())
                .or_default()
                .push(doc.id.clone());
        }
    }
    for list in children.values_mut() {
        list.sort();
    }

    let mut nodes = Vec::new();
    let mut pos_map = HashMap::new();
    let mut next_row = 0_f32;
    let mut visited = HashSet::new();

    fn place(
        id: &str,
        col: usize,
        children: &HashMap<String, Vec<String>>,
        visited: &mut HashSet<String>,
        next_row: &mut f32,
        nodes: &mut Vec<(String, usize, f32)>,
        pos_map: &mut HashMap<String, (usize, f32)>,
    ) -> f32 {
        if !visited.insert(id.to_string()) {
            return *next_row;
        }
        let row = if let Some(kids) = children.get(id)
            && !kids.is_empty()
        {
            let mut sum = 0_f32;
            let mut count = 0_f32;
            for k in kids {
                sum += place(k, col + 1, children, visited, next_row, nodes, pos_map);
                count += 1_f32;
            }
            sum / count
        } else {
            let r = *next_row;
            *next_row += 1_f32;
            r
        };
        nodes.push((id.to_string(), col, row));
        pos_map.insert(id.to_string(), (col, row));
        row
    }

    if docs.contains_key(root_id) {
        place(
            root_id,
            0,
            &children,
            &mut visited,
            &mut next_row,
            &mut nodes,
            &mut pos_map,
        );
    }

    TreeLayout { nodes, pos_map }
}

fn mini_icon(ui: &mut Ui, tex: Option<&TextureHandle>, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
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

fn frame_label(t: &Text, f: FrameType) -> &str {
    match f {
        FrameType::Task => t.adv_frame_task,
        FrameType::Goal => t.adv_frame_goal,
        FrameType::Challenge => t.adv_frame_challenge,
    }
}

fn crit_label(t: &Text, k: CriterionKind) -> &str {
    match k {
        CriterionKind::InventoryChanged => t.adv_crit_inv,
        CriterionKind::ConsumeItem => t.adv_crit_consume,
        CriterionKind::KillEntity => t.adv_crit_kill,
        CriterionKind::ChangedDimension => t.adv_crit_dim,
        CriterionKind::Impossible => t.adv_crit_impossible,
        CriterionKind::Tick => t.adv_crit_tick,
        CriterionKind::Custom => t.adv_crit_custom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs::{self, File};
    use std::io::{self, Write};
    use std::time::Duration;
    use zip::write::SimpleFileOptions;

    #[test]
    fn advancements_modal_renders_edits_and_saves_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let jar = File::create(root.join("minecraft/mods/adv-test.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        let opts = SimpleFileOptions::default();
        zip.start_file("data/minecraft/advancement/story/root.json", opts)?;
        zip.write_all(
            br#"{
                "display": {
                    "icon": {"id": "minecraft:grass_block"},
                    "title": "Minecraft",
                    "description": "Start",
                    "background": "minecraft:textures/gui/advancements/backgrounds/stone.png"
                },
                "criteria": {"req": {"trigger": "minecraft:tick"}}
            }"#,
        )?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;
        let mut view = AdvancementsView::default();
        for language in [Language::Russian, Language::English] {
            let t = language.text();
            let ctx = Context::default();
            design::apply_theme(&ctx, false);
            let start = std::time::Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1380., 840.))),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = view.show(ctx, t, &project, None, false);
                    },
                );
                if view.scanning.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        assert!(view.scan.docs.contains_key("minecraft:story/root"));
        view.create_child("minecraft:story/root", Language::Russian.text());
        let save_root = project.prism_game.as_ref().unwrap_or(&project.source);
        let docs: Vec<AdvDoc> = view
            .modified
            .iter()
            .filter_map(|id| view.scan.docs.get(id).cloned())
            .collect();
        advancements::save_changes(
            save_root,
            SaveMode::Datapack,
            "1.21.1",
            &docs,
            &HashSet::new(),
        )?;
        assert!(
            save_root
                .join("datapacks/Modklin/data/modklin/advancement/custom_1.json")
                .is_file()
        );
        Ok(())
    }
}
