use crate::{
    custom_content::{
        self, CustomEntry, CustomKind, HarvestLevel, MiningTool, PixelCanvas, Rarity, SoundKind,
    },
    design, gameplay,
    locale::Text,
    project::Project,
};
use eframe::egui::*;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub enum Action {
    Close,
    Saved,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum DrawTool {
    #[default]
    Pencil,
    Eraser,
    Fill,
    Eyedropper,
}

const PALETTE: [[u8; 4]; 13] = [
    [59, 130, 246, 255],
    [24, 24, 27, 255],
    [250, 250, 250, 255],
    [156, 163, 175, 255],
    [220, 38, 38, 255],
    [249, 115, 22, 255],
    [250, 204, 21, 255],
    [34, 197, 94, 255],
    [16, 185, 129, 255],
    [56, 189, 248, 255],
    [168, 85, 247, 255],
    [146, 94, 62, 255],
    [231, 222, 206, 255],
];

pub struct CustomContentView {
    loaded_root: Option<PathBuf>,
    loading: Option<Receiver<io::Result<Vec<CustomEntry>>>>,
    saving: Option<Receiver<io::Result<Option<String>>>>,
    entries: Vec<CustomEntry>,
    selected_idx: Option<usize>,
    tool: DrawTool,
    active_color: [u8; 4],
    undo_stack: Vec<PixelCanvas>,
    stroke_active: bool,
    num_drafts: HashMap<Id, String>,
    tex_cache: HashMap<String, TextureHandle>,
    dirty: bool,
    saved_notice: bool,
    error: Option<String>,
}

impl Default for CustomContentView {
    fn default() -> Self {
        Self {
            loaded_root: None,
            loading: None,
            saving: None,
            entries: Vec::new(),
            selected_idx: None,
            tool: DrawTool::Pencil,
            active_color: PALETTE[0],
            undo_stack: Vec::new(),
            stroke_active: false,
            num_drafts: HashMap::new(),
            tex_cache: HashMap::new(),
            dirty: false,
            saved_notice: false,
            error: None,
        }
    }
}

impl CustomContentView {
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
                    self.selected_idx = (!self.entries.is_empty()).then_some(0);
                    self.undo_stack.clear();
                    self.num_drafts.clear();
                    self.tex_cache.clear();
                    self.dirty = false;
                    self.saved_notice = false;
                    self.error = None;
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
            let _ = sender.send(custom_content::load(&path));
            ctx.request_repaint();
        });
    }

    fn add_entry(&mut self, kind: CustomKind, t: &Text) {
        let (base, name) = match kind {
            CustomKind::Item => ("new_item", t.cc_new_item_name),
            CustomKind::Food => ("new_food", t.cc_new_food_name),
            CustomKind::Block => ("new_block", t.cc_new_block_name),
        };
        let id = custom_content::next_free_id(&self.entries, base);
        self.entries
            .push(CustomEntry::new(kind, id, name.to_owned()));
        self.selected_idx = Some(self.entries.len() - 1);
        self.undo_stack.clear();
        self.num_drafts.clear();
        self.dirty = true;
        self.saved_notice = false;
    }

    fn refresh_texture(&mut self, ctx: &Context, idx: usize) {
        let Some(entry) = self.entries.get(idx) else {
            return;
        };
        if entry.texture.is_empty() {
            self.tex_cache.remove(&entry.id);
            return;
        }
        let rgba: Vec<u8> = entry
            .texture
            .pixels
            .iter()
            .flat_map(|px| px.iter().copied())
            .collect();
        let img =
            ColorImage::from_rgba_unmultiplied([entry.texture.size, entry.texture.size], &rgba);
        let handle = ctx.load_texture(
            format!("modklin custom {}", entry.id),
            img,
            TextureOptions::NEAREST,
        );
        self.tex_cache.insert(entry.id.clone(), handle);
    }

    pub fn show(&mut self, ctx: &Context, t: &Text, project: &Project) -> Option<Action> {
        let mut action = self.poll();
        let root = project
            .prism_game
            .as_ref()
            .or_else(|| project.snapshot.as_ref().map(|_| &project.source))
            .cloned();
        if let Some(root_path) = &root {
            self.ensure_loaded(ctx, root_path);
        }
        let writable = project.prism_game.is_some() && cfg!(windows);
        let has_kubejs = gameplay::has_mod(project, "kubejs");

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("custom_content_dialog");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - 32.);
                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.gp_custom_items).size(16.));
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
                ui.scope(|ui| {
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    let wide = ui.available_width() >= 860.;
                    if wide {
                        let avail = ui.available_width();
                        let left_w = (avail * 0.22).clamp(245., 380.);
                        let right_w = (avail * 0.30).clamp(280., 460.);
                        let center_w = (avail - left_w - right_w - 24.).max(300.);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(left_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(left_w);
                                    self.show_list(ui, t, body_height);
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(center_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(center_w);
                                    self.show_editor(ui, t, body_height);
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                vec2(right_w, body_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(right_w);
                                    self.show_texture_editor(ui, t, body_height);
                                },
                            );
                        });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("custom_content_narrow")
                            .max_height(body_height)
                            .show(ui, |ui| {
                                self.show_list(ui, t, 150.);
                                ui.separator();
                                self.show_editor(ui, t, 280.);
                                ui.separator();
                                self.show_texture_editor(ui, t, 320.);
                            });
                    }
                });

                ui.separator();
                if let Some(error) = &self.error {
                    let msg = if error.is_empty() {
                        t.lt_load_error.to_owned()
                    } else {
                        error.clone()
                    };
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                } else if self.saved_notice {
                    ui.weak(t.cc_saved);
                }
                if !has_kubejs {
                    ui.colored_label(ui.visuals().warn_fg_color, t.cc_no_kubejs);
                }
                ui.add_space(4.);
                let all_valid = self
                    .entries
                    .iter()
                    .all(|entry| custom_content::valid_item_id(&entry.id));
                let save_enabled = writable
                    && root.is_some()
                    && self.dirty
                    && all_valid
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
                            let res = custom_content::save(&root_path, &entries);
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

    fn show_list(&mut self, ui: &mut Ui, t: &Text, max_height: f32) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(t.cc_add_item).clicked() {
                self.add_entry(CustomKind::Item, t);
            }
            if ui.button(t.cc_add_food).clicked() {
                self.add_entry(CustomKind::Food, t);
            }
            if ui.button(t.cc_add_block).clicked() {
                self.add_entry(CustomKind::Block, t);
            }
        });
        ui.add_space(6.);
        if self.entries.is_empty() {
            ui.add(
                Label::new(
                    RichText::new(t.cc_empty_list)
                        .size(12.)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        }
        let ctx = ui.ctx().clone();
        for idx in 0..self.entries.len() {
            let id = self.entries[idx].id.clone();
            if !self.tex_cache.contains_key(&id) && !self.entries[idx].texture.is_empty() {
                self.refresh_texture(&ctx, idx);
            }
        }
        let mut clicked_idx = None;
        ScrollArea::vertical()
            .id_salt("custom_items_list")
            .max_height((max_height - 42.).max(80.))
            .show(ui, |ui| {
                for (idx, entry) in self.entries.iter().enumerate() {
                    let selected = self.selected_idx == Some(idx);
                    let badge = kind_label(t, entry.kind);
                    let tex = self.tex_cache.get(&entry.id);
                    if list_item_row(ui, &entry.name, &entry.id, badge, tex, selected).clicked() {
                        clicked_idx = Some(idx);
                    }
                }
            });
        if let Some(idx) = clicked_idx {
            self.selected_idx = Some(idx);
            self.undo_stack.clear();
            self.num_drafts.clear();
        }
    }

    fn show_editor(&mut self, ui: &mut Ui, t: &Text, max_height: f32) {
        let Some(idx) = self.selected_idx.filter(|&i| i < self.entries.len()) else {
            ui.add(
                Label::new(
                    RichText::new(t.cc_empty_editor)
                        .size(12.5)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
            return;
        };

        let mut remove_clicked = false;
        {
            let entry = &self.entries[idx];
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let title = if entry.name.trim().is_empty() {
                        entry.id.as_str()
                    } else {
                        entry.name.as_str()
                    };
                    ui.strong(RichText::new(title).size(15.));
                    ui.weak(format!("kubejs:{}", entry.id));
                });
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
        }
        if remove_clicked {
            let removed = self.entries.remove(idx);
            self.tex_cache.remove(&removed.id);
            self.selected_idx = if self.entries.is_empty() {
                None
            } else {
                Some(idx.min(self.entries.len() - 1))
            };
            self.undo_stack.clear();
            self.num_drafts.clear();
            self.dirty = true;
            self.saved_notice = false;
            return;
        }
        ui.add_space(6.);

        let entry = &mut self.entries[idx];
        let drafts = &mut self.num_drafts;
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt(("custom_editor_body", idx))
            .max_height((max_height - 52.).max(100.))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (kind, label) in [
                        (CustomKind::Item, t.cc_kind_item),
                        (CustomKind::Food, t.cc_kind_food),
                        (CustomKind::Block, t.cc_kind_block),
                    ] {
                        if ui.selectable_value(&mut entry.kind, kind, label).changed() {
                            changed = true;
                        }
                    }
                });
                ui.add_space(8.);

                let w = ui.available_width();
                ui.weak(t.cc_display_name);
                if ui
                    .add(TextEdit::singleline(&mut entry.name).desired_width(w))
                    .changed()
                {
                    changed = true;
                }
                ui.add_space(6.);

                ui.weak(t.cc_id);
                if ui
                    .add(TextEdit::singleline(&mut entry.id).desired_width(w))
                    .changed()
                {
                    changed = true;
                }
                if !custom_content::valid_item_id(&entry.id) {
                    ui.colored_label(ui.visuals().error_fg_color, "a-z, 0-9, _");
                }
                ui.add_space(8.);

                match entry.kind {
                    CustomKind::Item | CustomKind::Food => {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.;
                            ui.vertical(|ui| {
                                ui.weak(t.cc_stack_size);
                                if let Some(val) = int_field(
                                    ui,
                                    drafts,
                                    Id::new(("cc_stack", idx)),
                                    entry.stack_size,
                                    1..=64,
                                    110.,
                                ) {
                                    entry.stack_size = val;
                                    changed = true;
                                }
                            });
                            ui.vertical(|ui| {
                                ui.weak(t.cc_rarity);
                                ComboBox::from_id_salt(("cc_rarity", idx))
                                    .selected_text(rarity_label(t, entry.rarity))
                                    .show_ui(ui, |ui| {
                                        for r in Rarity::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut entry.rarity,
                                                    r,
                                                    rarity_label(t, r),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                            });
                            ui.vertical(|ui| {
                                ui.add_space(16.);
                                if ui.checkbox(&mut entry.glow, t.cc_glow).changed() {
                                    changed = true;
                                }
                            });
                        });
                        if entry.kind == CustomKind::Food {
                            ui.add_space(8.);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.;
                                ui.vertical(|ui| {
                                    ui.weak(t.cc_nutrition);
                                    if let Some(val) = int_field(
                                        ui,
                                        drafts,
                                        Id::new(("cc_nutr", idx)),
                                        entry.nutrition,
                                        0..=20,
                                        110.,
                                    ) {
                                        entry.nutrition = val;
                                        changed = true;
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.weak(t.cc_saturation);
                                    if let Some(val) = float_field(
                                        ui,
                                        drafts,
                                        Id::new(("cc_sat", idx)),
                                        entry.saturation,
                                        0.0..=2.0,
                                        110.,
                                    ) {
                                        entry.saturation = val;
                                        changed = true;
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.add_space(16.);
                                    if ui
                                        .checkbox(&mut entry.always_edible, t.cc_always_edible)
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                });
                            });
                        }
                    }
                    CustomKind::Block => {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.;
                            ui.vertical(|ui| {
                                ui.weak(t.cc_hardness);
                                if let Some(val) = float_field(
                                    ui,
                                    drafts,
                                    Id::new(("cc_hard", idx)),
                                    entry.hardness,
                                    0.0..=100.0,
                                    110.,
                                ) {
                                    entry.hardness = val;
                                    changed = true;
                                }
                            });
                            ui.vertical(|ui| {
                                ui.weak(t.cc_resistance);
                                if let Some(val) = float_field(
                                    ui,
                                    drafts,
                                    Id::new(("cc_res", idx)),
                                    entry.resistance,
                                    0.0..=1200.0,
                                    110.,
                                ) {
                                    entry.resistance = val;
                                    changed = true;
                                }
                            });
                            ui.vertical(|ui| {
                                ui.weak(t.cc_sound);
                                ComboBox::from_id_salt(("cc_sound", idx))
                                    .selected_text(sound_label(t, entry.sound))
                                    .show_ui(ui, |ui| {
                                        for s in SoundKind::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut entry.sound,
                                                    s,
                                                    sound_label(t, s),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                            });
                            ui.vertical(|ui| {
                                ui.weak(t.cc_tool);
                                ComboBox::from_id_salt(("cc_tool", idx))
                                    .selected_text(tool_label(t, entry.tool))
                                    .show_ui(ui, |ui| {
                                        for tool in MiningTool::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut entry.tool,
                                                    tool,
                                                    tool_label(t, tool),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                            });
                        });
                        ui.add_space(6.);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.;
                            ui.vertical(|ui| {
                                ui.weak(t.cc_tier);
                                ComboBox::from_id_salt(("cc_tier", idx))
                                    .selected_text(tier_label(t, entry.harvest_level))
                                    .show_ui(ui, |ui| {
                                        for tier in HarvestLevel::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut entry.harvest_level,
                                                    tier,
                                                    tier_label(t, tier),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                            });
                            ui.vertical(|ui| {
                                ui.weak(t.cc_light);
                                if let Some(val) = int_field(
                                    ui,
                                    drafts,
                                    Id::new(("cc_light", idx)),
                                    entry.light_level,
                                    0..=15,
                                    110.,
                                ) {
                                    entry.light_level = val;
                                    changed = true;
                                }
                            });
                        });
                    }
                }

                ui.add_space(12.);
                ui.add(
                    Label::new(
                        RichText::new(t.cc_recipe_note)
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

    fn show_texture_editor(&mut self, ui: &mut Ui, t: &Text, max_height: f32) {
        let Some(idx) = self.selected_idx.filter(|&i| i < self.entries.len()) else {
            return;
        };

        let mut tex_changed = false;
        let current_size = self.entries[idx].texture.size;
        ui.horizontal(|ui| {
            for (tool, paint_fn, tip) in [
                (
                    DrawTool::Pencil,
                    crate::design::paint_pencil as fn(&Painter, Rect, Color32),
                    t.cc_tool_pencil,
                ),
                (
                    DrawTool::Eraser,
                    crate::design::paint_eraser as fn(&Painter, Rect, Color32),
                    t.cc_tool_eraser,
                ),
                (
                    DrawTool::Fill,
                    crate::design::paint_bucket as fn(&Painter, Rect, Color32),
                    t.cc_tool_fill,
                ),
                (
                    DrawTool::Eyedropper,
                    crate::design::paint_pipette as fn(&Painter, Rect, Color32),
                    t.cc_tool_eyedropper,
                ),
            ] {
                if crate::design::icon_box(ui, vec2(26., 24.), true, self.tool == tool, paint_fn)
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.tool = tool;
                }
            }
            if crate::design::icon_box(
                ui,
                vec2(26., 24.),
                !self.undo_stack.is_empty(),
                false,
                crate::design::paint_undo,
            )
            .on_hover_text(t.cc_tool_undo)
            .clicked()
                && let Some(prev) = self.undo_stack.pop()
            {
                self.entries[idx].texture = prev;
                tex_changed = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for sz in [32usize, 16] {
                    if ui
                        .selectable_label(current_size == sz, format!("{sz}×{sz}"))
                        .clicked()
                        && current_size != sz
                    {
                        self.push_undo(idx);
                        self.entries[idx].texture.resize(sz);
                        tex_changed = true;
                    }
                }
            });
        });
        ui.add_space(6.);

        let side = ui
            .available_width()
            .min((max_height - 105.).max(140.))
            .min(400.);
        let (canvas_rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
        let painter = ui.painter_at(canvas_rect);
        let grid_n = self.entries[idx].texture.size;
        let cell = side / grid_n as f32;
        let light_sq = if ui.visuals().dark_mode {
            Color32::from_gray(44)
        } else {
            Color32::from_gray(232)
        };
        let dark_sq = if ui.visuals().dark_mode {
            Color32::from_gray(34)
        } else {
            Color32::from_gray(208)
        };
        for y in 0..grid_n {
            for x in 0..grid_n {
                let r = Rect::from_min_size(
                    pos2(
                        canvas_rect.left() + x as f32 * cell,
                        canvas_rect.top() + y as f32 * cell,
                    ),
                    vec2(cell + 0.3, cell + 0.3),
                );
                let checker = if (x + y) % 2 == 0 { light_sq } else { dark_sq };
                painter.rect_filled(r, 0, checker);
                let px = self.entries[idx].texture.get(x, y);
                if px[3] > 0 {
                    painter.rect_filled(
                        r,
                        0,
                        Color32::from_rgba_unmultiplied(px[0], px[1], px[2], px[3]),
                    );
                }
            }
        }
        painter.rect_stroke(
            canvas_rect,
            2,
            Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color),
            StrokeKind::Inside,
        );

        let primary_down = ui.input(|i| i.pointer.primary_down());
        let secondary_down = ui.input(|i| i.pointer.secondary_down());
        if (primary_down || secondary_down) && (resp.hovered() || resp.dragged()) {
            if let Some(pos) = resp.interact_pointer_pos() {
                let gx = ((pos.x - canvas_rect.left()) / cell).floor() as isize;
                let gy = ((pos.y - canvas_rect.top()) / cell).floor() as isize;
                if gx >= 0 && gy >= 0 && (gx as usize) < grid_n && (gy as usize) < grid_n {
                    let (gx, gy) = (gx as usize, gy as usize);
                    if !self.stroke_active {
                        if primary_down && self.tool == DrawTool::Eyedropper {
                            let sampled = self.entries[idx].texture.get(gx, gy);
                            if sampled[3] > 0 {
                                self.active_color = sampled;
                            }
                        } else {
                            self.push_undo(idx);
                        }
                        self.stroke_active = true;
                    }
                    if secondary_down || (primary_down && self.tool == DrawTool::Eraser) {
                        if self.entries[idx].texture.get(gx, gy) != [0, 0, 0, 0] {
                            self.entries[idx].texture.set(gx, gy, [0, 0, 0, 0]);
                            tex_changed = true;
                        }
                    } else if primary_down {
                        match self.tool {
                            DrawTool::Pencil => {
                                if self.entries[idx].texture.get(gx, gy) != self.active_color {
                                    self.entries[idx].texture.set(gx, gy, self.active_color);
                                    tex_changed = true;
                                }
                            }
                            DrawTool::Fill => {
                                self.entries[idx]
                                    .texture
                                    .flood_fill(gx, gy, self.active_color);
                                tex_changed = true;
                            }
                            DrawTool::Eyedropper | DrawTool::Eraser => {}
                        }
                    }
                }
            }
        } else {
            self.stroke_active = false;
        }

        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for color in PALETTE {
                let (rect, sw) = ui.allocate_exact_size(vec2(20., 20.), Sense::click());
                let c = Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]);
                ui.painter().rect_filled(rect, 4, c);
                if self.active_color == color {
                    ui.painter().rect_stroke(
                        rect.expand(1.5),
                        4,
                        Stroke::new(2.0_f32, design::ACCENT),
                        StrokeKind::Outside,
                    );
                }
                if sw.clicked() {
                    self.active_color = color;
                    if self.tool == DrawTool::Eraser {
                        self.tool = DrawTool::Pencil;
                    }
                }
            }
        });

        ui.add_space(6.);
        ui.horizontal(|ui| {
            if ui.button(t.cc_upload_png).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .pick_file()
            {
                match custom_content::load_png_file(&path, self.entries[idx].texture.size) {
                    Ok(canvas) => {
                        self.push_undo(idx);
                        self.entries[idx].texture = canvas;
                        tex_changed = true;
                    }
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
            if ui.button(t.cc_clear_tex).clicked() && !self.entries[idx].texture.is_empty() {
                self.push_undo(idx);
                self.entries[idx].texture.clear();
                tex_changed = true;
            }
        });

        if tex_changed {
            let ctx = ui.ctx().clone();
            self.refresh_texture(&ctx, idx);
            self.dirty = true;
            self.saved_notice = false;
        }
    }

    fn push_undo(&mut self, idx: usize) {
        if let Some(entry) = self.entries.get(idx) {
            if self.undo_stack.len() >= 32 {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(entry.texture.clone());
        }
    }
}

fn list_item_row(
    ui: &mut Ui,
    name: &str,
    id: &str,
    badge: &str,
    tex: Option<&TextureHandle>,
    selected: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    let painter = ui.painter_at(rect);
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 6, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if selected {
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0., 5.), vec2(2., 26.)),
            1,
            design::ACCENT,
        );
    }
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 20., rect.center().y), vec2(24., 24.));
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            icon_rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(icon_rect, 4, ui.visuals().extreme_bg_color);
    }
    let badge_w = 56.;
    let badge_rect = Rect::from_min_size(
        pos2(rect.right() - badge_w - 6., rect.center().y - 9.),
        vec2(badge_w, 18.),
    );
    painter.rect_filled(badge_rect, 4, ui.visuals().extreme_bg_color);
    painter.text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        badge,
        FontId::proportional(10.5),
        ui.visuals().weak_text_color(),
    );

    let title = if name.trim().is_empty() { id } else { name };
    let mut job = text::LayoutJob::simple_singleline(
        title.to_owned(),
        FontId::proportional(13.),
        ui.visuals().text_color(),
    );
    job.wrap.max_width = (rect.width() - 40. - badge_w - 14.).max(0.);
    job.wrap.max_rows = 1;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    painter.galley(
        pos2(rect.left() + 38., rect.center().y - 8.),
        galley,
        ui.visuals().text_color(),
    );
    response.on_hover_text(format!("kubejs:{id}"))
}

fn kind_label(t: &Text, kind: CustomKind) -> &'static str {
    match kind {
        CustomKind::Item => t.cc_kind_item,
        CustomKind::Food => t.cc_kind_food,
        CustomKind::Block => t.cc_kind_block,
    }
}

fn rarity_label(t: &Text, r: Rarity) -> &'static str {
    match r {
        Rarity::Common => t.cc_rarity_common,
        Rarity::Uncommon => t.cc_rarity_uncommon,
        Rarity::Rare => t.cc_rarity_rare,
        Rarity::Epic => t.cc_rarity_epic,
    }
}

fn sound_label(t: &Text, s: SoundKind) -> &'static str {
    match s {
        SoundKind::Stone => t.cc_sound_stone,
        SoundKind::Wood => t.cc_sound_wood,
        SoundKind::Gravel => t.cc_sound_gravel,
        SoundKind::Metal => t.cc_sound_metal,
        SoundKind::Glass => t.cc_sound_glass,
        SoundKind::Sand => t.cc_sound_sand,
    }
}

fn tool_label(t: &Text, tool: MiningTool) -> &'static str {
    match tool {
        MiningTool::Pickaxe => t.cc_tool_pickaxe,
        MiningTool::Axe => t.cc_tool_axe,
        MiningTool::Shovel => t.cc_tool_shovel,
        MiningTool::Hoe => t.cc_tool_hoe,
        MiningTool::None => t.cc_tool_none,
    }
}

fn tier_label(t: &Text, tier: HarvestLevel) -> &'static str {
    match tier {
        HarvestLevel::Any => t.cc_tier_any,
        HarvestLevel::Wood => t.cc_tier_wood,
        HarvestLevel::Stone => t.cc_tier_stone,
        HarvestLevel::Iron => t.cc_tier_iron,
        HarvestLevel::Diamond => t.cc_tier_diamond,
        HarvestLevel::Netherite => t.cc_tier_netherite,
    }
}

fn int_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: i64,
    bounds: std::ops::RangeInclusive<i64>,
    width: f32,
) -> Option<i64> {
    let min = *bounds.start();
    let max = *bounds.end();
    let mut text = drafts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| value.to_string());
    let resp = ui.add_sized(
        vec2(width, 28.),
        TextEdit::singleline(&mut text)
            .id(key)
            .horizontal_align(Align::Center)
            .vertical_align(Align::Center)
            .char_limit(6),
    );
    let mut updated = None;
    if resp.changed() {
        let filtered: String = text.chars().filter(char::is_ascii_digit).collect();
        drafts.insert(key, filtered.clone());
        if let Ok(parsed) = filtered.parse::<i64>() {
            updated = Some(parsed.clamp(min, max));
        }
    } else if resp.lost_focus() {
        if let Some(draft) = drafts.remove(&key)
            && let Ok(parsed) = draft.parse::<i64>()
        {
            let clamped = parsed.clamp(min, max);
            if clamped != value {
                updated = Some(clamped);
            }
        }
    } else if !resp.has_focus() {
        drafts.remove(&key);
    }
    updated
}

fn float_field(
    ui: &mut Ui,
    drafts: &mut HashMap<Id, String>,
    key: Id,
    value: f64,
    bounds: std::ops::RangeInclusive<f64>,
    width: f32,
) -> Option<f64> {
    let min = *bounds.start();
    let max = *bounds.end();
    let mut text = drafts.get(&key).cloned().unwrap_or_else(|| {
        if (value - value.round()).abs() < 1e-6 {
            format!("{value:.0}")
        } else {
            format!("{value:.1}")
        }
    });
    let resp = ui.add_sized(
        vec2(width, 28.),
        TextEdit::singleline(&mut text)
            .id(key)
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
        if let Ok(parsed) = filtered.parse::<f64>() {
            updated = Some(parsed.clamp(min, max));
        }
    } else if resp.lost_focus() {
        if let Some(draft) = drafts.remove(&key)
            && let Ok(parsed) = draft.parse::<f64>()
        {
            let clamped = parsed.clamp(min, max);
            if (clamped - value).abs() > 1e-6 {
                updated = Some(clamped);
            }
        }
    } else if !resp.has_focus() {
        drafts.remove(&key);
    }
    updated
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
    fn custom_content_modal_adds_and_saves_in_both_languages() -> io::Result<()> {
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
        zip.finish()?;

        let project = crate::project::open(root.into())?;

        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1200., 740.), true)] {
                let context = Context::default();
                design::apply_theme(&context, light);
                let mut view = CustomContentView::default();
                let frame = |view: &mut CustomContentView, events| {
                    context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            let _ = view.show(ctx, text, &project);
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
                let click = |view: &mut CustomContentView, point: Pos2| {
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

                let output = frame(&mut view, vec![]);
                let add_food = position(&output, text.cc_add_food).unwrap();
                click(&mut view, add_food);
                assert!(view.dirty);
                assert_eq!(view.entries.len(), 1);
                assert_eq!(view.entries[0].kind, CustomKind::Food);

                if cfg!(windows) && size.x >= 1000. {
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
                    let script_path = root.join("minecraft").join(custom_content::SCRIPT_REL);
                    assert!(script_path.exists());
                    fs::remove_file(script_path)?;
                }
            }
        }
        Ok(())
    }
}
