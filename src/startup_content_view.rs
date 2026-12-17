use super::{ItemPickerWidget, ProjectFile, RecipeView, Registry, ResourceKind, Source};
use crate::ui::mc_theme::mc_button;
use crate::{
    locale::{StartupText, Text},
    mc_version_profile::{McVersion, VersionProfile},
    pack_lang::{self, Panel},
    startup_content::*,
};
use eframe::egui::*;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
};
#[derive(Default)]
pub struct View {
    pub open: bool,
    root: PathBuf,
    data: Content,
    saved: Content,
    lang: Panel,
    page: usize,
    modify_preview: bool,
    rule_selection: [usize; 2],
    selected: [usize; 2],
    images: Images,
    error: String,
    failed: bool,
    done: bool,
}
#[derive(Default)]
struct Images {
    cache: HashMap<String, Result<(TextureHandle, u32, u32), String>>,
    pending: Option<Receiver<(String, Result<image::RgbaImage, String>)>>,
    replace: Option<String>,
}
impl Images {
    fn put(&mut self, ui: &Ui, path: String, img: Result<image::RgbaImage, String>) {
        if self.cache.len() >= 256 {
            self.cache.clear();
        }
        self.cache.insert(
            path.clone(),
            img.map(|img| {
                let (w, h) = img.dimensions();
                let small =
                    image::imageops::resize(&img, 64, 64, image::imageops::FilterType::Nearest);
                (
                    ui.ctx().load_texture(
                        path,
                        ColorImage::from_rgba_unmultiplied([64, 64], &small),
                        TextureOptions::NEAREST,
                    ),
                    w,
                    h,
                )
            }),
        );
    }
    fn show(&mut self, ui: &mut Ui, root: &Path, path: &str, size: f32, l: &StartupText) {
        if !safe_texture(path)
            || !ui.is_rect_visible(Rect::from_min_size(
                ui.next_widget_position(),
                Vec2::splat(size),
            ))
        {
            ui.allocate_space(Vec2::splat(size));
            return;
        }
        if let Some(rx) = &self.pending
            && let Ok((key, img)) = rx.try_recv()
        {
            self.pending = None;
            self.put(ui, key, img);
        }
        match self.cache.get(path) {
            Some(Ok((handle, w, h))) => {
                ui.image((handle.id(), Vec2::splat(size)));
                if size > 32. {
                    ui.label(format!("{w} × {h}"));
                    if w != h || w % 16 != 0 {
                        ui.colored_label(Color32::GOLD, l.warn);
                    }
                }
            }
            Some(Err(e)) => {
                if size > 32. {
                    ui.colored_label(Color32::GOLD, e);
                }
            }
            None if self.pending.is_none() => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.pending = Some(rx);
                let (root, path, ctx) = (root.to_owned(), path.to_owned(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let img = pack_lang::read(&root, &path)
                        .and_then(|b| png(&b.unwrap_or_default()))
                        .map_err(|e| e.to_string());
                    let _ = tx.send((path, img));
                    ctx.request_repaint();
                });
            }
            _ => {}
        }
    }
}
struct Form<'a> {
    root: &'a Path,
    images: &'a mut Images,
    l: &'a StartupText,
    can_import: bool,
    error: &'a mut String,
}
impl Form<'_> {
    fn image(&mut self, ui: &mut Ui, slot: &mut Option<String>, target: String, label: &str) {
        let l = self.l;
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            if let Some(path) = slot {
                self.images.show(ui, self.root, path, 64., l);
            }
            let replacing = self.images.replace.as_ref() == Some(&target);
            if ui
                .add_enabled(
                    self.can_import,
                    mc_button(if replacing { l.replace } else { l.pick }),
                )
                .on_hover_text(&target)
                .clicked()
            {
                if !replacing && self.root.join(&target).exists() {
                    self.images.replace = Some(target);
                    return;
                }
                self.images.replace = None;
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .pick_file()
                {
                    match import(self.root, &target, &file) {
                        Ok(img) => {
                            self.images.pending = None;
                            self.images.put(ui, target.clone(), Ok(img));
                            *slot = Some(target);
                            self.error.clear();
                        }
                        Err(e) => *self.error = e.to_string(),
                    }
                }
            }
            ui.weak(l.copy);
        });
    }
    fn item(&mut self, ui: &mut Ui, i: &mut CustomItemDef) {
        let l = self.l;
        choice(ui, l.kind, &mut i.kind, ItemKind::ALL, l.itemkind);
        self.image(
            ui,
            &mut i.texture_rel_path,
            texture(false, &i.id, 0),
            l.texture,
        );
        choice(ui, l.rarity, &mut i.rarity, Rarity::ALL, l.rarities);
        optional(ui, l.stack, &mut i.max_stack_size, 1, 1..=99);
        optional(ui, l.damage, &mut i.max_damage, 250, 1..=i32::MAX as u32);
        optional(ui, l.burn, &mut i.burn_time, 200, 0..=i32::MAX as u32);
        ui.horizontal(|ui| {
            ui.checkbox(&mut i.glow, l.glow);
            ui.checkbox(&mut i.fire_resistant, l.fire);
        });
        optional_text(ui, l.tab, &mut i.creative_tab, "minecraft:ingredients");
        if i.kind.tool() {
            ui.collapsing(l.tool, |ui| {
                let t = &mut i.tool;
                field(ui, l.tier, &mut t.tier);
                optional(ui, l.uses, &mut t.uses, 250, 1..=i32::MAX as u32);
                optional(ui, l.mining, &mut t.mining_speed, 6., 0.0..=10000.);
                optional(
                    ui,
                    l.base,
                    &mut t.attack_damage_baseline,
                    3.,
                    -10000.0..=10000.,
                );
                optional(
                    ui,
                    l.bonus,
                    &mut t.attack_damage_bonus,
                    2.,
                    -10000.0..=10000.,
                );
                optional(
                    ui,
                    l.speed,
                    &mut t.attack_speed_baseline,
                    -2.4,
                    -10000.0..=10000.,
                );
            });
        }
        ui.collapsing(l.food, |ui| {
            let f = &mut i.food;
            ui.checkbox(&mut f.enabled, l.enable);
            if !f.enabled {
                return;
            }
            num(ui, l.nutrition, &mut f.nutrition);
            num(ui, l.saturation, &mut f.saturation);
            ui.checkbox(&mut f.always_edible, l.always);
            ui.checkbox(&mut f.fast_to_eat, l.fast);
            f.effects.retain_mut(|e| {
                ui.separator();
                field(ui, l.effect, &mut e.effect_id);
                num(ui, l.duration, &mut e.duration_ticks);
                num(ui, l.amp, &mut e.amplifier);
                ui.add(Slider::new(&mut e.probability, 0.0..=1.).text(l.chance));
                !ui.add(mc_button(l.remove).red()).clicked()
            });
            if ui.add(mc_button(l.add).emerald()).clicked() {
                f.effects.push(FoodEffectDef {
                    effect_id: "minecraft:speed".into(),
                    duration_ticks: 200,
                    amplifier: 0,
                    probability: 1.,
                });
            }
        });
        ui.collapsing(l.tags, |ui| tag_list(ui, l, &mut i.tags));
    }
    fn block(&mut self, ui: &mut Ui, b: &mut CustomBlockDef) {
        let l = self.l;
        choice(ui, l.kind, &mut b.kind, BlockKind::ALL, l.blockkind);
        choice(
            ui,
            l.texture,
            &mut b.texture_mode,
            TextureMode::ALL,
            l.texturemode,
        );
        for k in b.slots() {
            self.image(
                ui,
                &mut b.textures[k],
                texture(true, &b.id, k),
                [l.all, l.top, l.bottom, l.side][k],
            );
        }
        ComboBox::from_label(l.sound)
            .selected_text(&b.sound_type)
            .show_ui(ui, |ui| {
                for s in SOUNDS {
                    ui.selectable_value(&mut b.sound_type, s.into(), s);
                }
            });
        num(ui, l.hard, &mut b.hardness);
        num(ui, l.resist, &mut b.resistance);
        ui.add(Slider::new(&mut b.light_level, 0..=15).text(l.light));
        choice(
            ui,
            l.render,
            &mut b.render_type,
            RenderType::ALL,
            l.rendertype,
        );
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut b.requires_tool, l.requires);
            ui.checkbox(&mut b.not_solid, l.solid);
            ui.checkbox(&mut b.no_collision, l.collision);
        });
        optional_text(ui, l.color, &mut b.map_color, "stone");
        optional_text(ui, l.tab, &mut b.creative_tab, "minecraft:building_blocks");
        ui.collapsing("BlockItem", |ui| {
            optional(ui, l.stack, &mut b.item_max_stack_size, 64, 1..=99);
            optional(ui, l.burn, &mut b.item_burn_time, 200, 0..=i32::MAX as u32);
        });
        ui.collapsing(l.block_tags, |ui| {
            ui.horizontal_wrapped(|ui| {
                for s in [
                    "mineable/pickaxe",
                    "mineable/axe",
                    "mineable/shovel",
                    "needs_stone_tool",
                    "needs_iron_tool",
                    "needs_diamond_tool",
                ] {
                    let tag = format!("minecraft:{s}");
                    if ui.button(s).clicked() && !b.block_tags.contains(&tag) {
                        b.block_tags.push(tag);
                    }
                }
            });
            tag_list(ui, l, &mut b.block_tags)
        });
        ui.collapsing(l.item_tags, |ui| tag_list(ui, l, &mut b.item_tags));
    }
}
fn tag_list(ui: &mut Ui, l: &StartupText, list: &mut Vec<String>) {
    list.retain_mut(|s| {
        ui.horizontal(|ui| {
            if ui.text_edit_singleline(s).changed() {
                *s = s.trim_start_matches('#').into();
            }
            !ui.add(mc_button(l.remove).red()).clicked()
        })
        .inner
    });
    if ui.add(mc_button(l.add).emerald()).clicked() {
        list.push(String::new());
    }
}
fn field(ui: &mut Ui, label: &str, s: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.text_edit_singleline(s);
    });
}
fn optional_text(ui: &mut Ui, label: &str, v: &mut Option<String>, hint: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        let mut s = v.clone().unwrap_or_default();
        if ui
            .add(TextEdit::singleline(&mut s).hint_text(hint))
            .changed()
        {
            *v = (!s.is_empty()).then_some(s);
        }
    });
}
fn num<T: emath::Numeric>(ui: &mut Ui, label: &str, v: &mut T) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(DragValue::new(v).speed(0.1));
    });
}
fn optional<T: emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    v: &mut Option<T>,
    default: T,
    range: std::ops::RangeInclusive<T>,
) {
    ui.horizontal(|ui| {
        let mut on = v.is_some();
        if ui.checkbox(&mut on, label).changed() {
            *v = on.then_some(default);
        }
        if let Some(n) = v {
            ui.add(DragValue::new(n).speed(0.1).range(range));
        }
    });
}
fn choice<T: Copy + PartialEq>(ui: &mut Ui, label: &str, v: &mut T, list: &[T], names: &[&str]) {
    let selected = list.iter().position(|x| x == v).unwrap_or_default();
    ComboBox::from_label(label)
        .selected_text(names[selected])
        .show_ui(ui, |ui| {
            for (&x, &name) in list.iter().zip(names) {
                crate::ui::mc_theme::choice(ui, v, x, name);
            }
        });
}

fn switch(ui: &mut Ui, l: &StartupText, label: &str, value: &mut Option<bool>) {
    ui.horizontal(|ui| {
        let mut active = value.is_some();
        if ui.checkbox(&mut active, label).changed() {
            *value = active.then_some(true);
        }
        if let Some(v) = value {
            crate::ui::mc_theme::choice(ui, v, true, l.on);
            crate::ui::mc_theme::choice(ui, v, false, l.off);
        }
    });
}

fn item_properties(ui: &mut Ui, l: &StartupText, r: &mut ItemModifyRule, p: VersionProfile) {
    optional(ui, l.stack, &mut r.max_stack_size, 64, 1..=99);
    optional(ui, l.damage, &mut r.max_damage, 250, 1..=i32::MAX as u32);
    let modern = p.version >= McVersion(26, 1, 0);
    if r.max_damage.is_some() && p.kube != Some(6) {
        ui.checkbox(&mut r.make_damageable, l.damageable);
    }
    optional(ui, l.burn, &mut r.burn_time, 200, 1..=i32::MAX as u32);
    ui.horizontal(|ui| {
        let mut on = r.rarity.is_some();
        if ui.checkbox(&mut on, l.rarity).changed() {
            r.rarity = on.then_some(ItemRarity::Common);
        }
        if let Some(v) = &mut r.rarity {
            choice(
                ui,
                "",
                v,
                &[
                    ItemRarity::Common,
                    ItemRarity::Uncommon,
                    ItemRarity::Rare,
                    ItemRarity::Epic,
                ],
                l.rarities,
            );
        }
    });
    switch(ui, l, l.fire, &mut r.fire_resistant);
    optional(ui, l.attack, &mut r.attack_damage, 6., -10000.0..=10000.);
    optional(
        ui,
        l.attack_speed,
        &mut r.attack_speed,
        -2.2,
        -10000.0..=10000.,
    );
    ui.weak(l.attack_hint);
    optional(ui, l.mining, &mut r.dig_speed, 6., 0.0..=10000.);
    if modern && r.dig_speed.is_some() {
        ui.colored_label(Color32::GOLD, l.tool_warning);
    }
    let mut food = r.food.is_some();
    if ui.checkbox(&mut food, l.food).changed() {
        r.food = food.then(ItemFoodModify::default);
    }
    if let Some(f) = &mut r.food {
        num(ui, l.nutrition, &mut f.nutrition);
        num(ui, l.saturation, &mut f.saturation);
        if modern {
            ui.checkbox(&mut f.make_consumable_26, l.consumable);
        } else {
            ui.checkbox(&mut f.always_edible, l.always);
        }
        if !modern || f.make_consumable_26 {
            ui.checkbox(&mut f.fast_to_eat, l.fast);
        }
    }
}

fn block_properties(ui: &mut Ui, l: &StartupText, r: &mut BlockModifyRule) {
    optional(ui, l.hard, &mut r.destroy_speed, 1.5, -1.0..=1e9);
    optional(ui, l.resist, &mut r.explosion_resistance, 6., 0.0..=1e9);
    optional(ui, l.light, &mut r.light_emission, 9, 0..=15);
    switch(ui, l, l.requires, &mut r.requires_tool);
    switch(ui, l, l.has_collision, &mut r.has_collision);
    optional(ui, l.friction, &mut r.friction, 0.6, 0.0..=10000.);
    optional(ui, l.movement, &mut r.speed_factor, 1., 0.0..=10000.);
    optional(ui, l.jump, &mut r.jump_factor, 1., 0.0..=10000.);
}

struct RuleEditor<'a> {
    view: &'a mut RecipeView,
    assets: &'a Source,
    files: &'a [ProjectFile],
    registry: Option<&'a Registry>,
    t: &'a Text,
    l: &'a StartupText,
    blocks: bool,
    selected: &'a mut usize,
}
impl RuleEditor<'_> {
    fn show<R: Default>(
        &mut self,
        ui: &mut Ui,
        rules: &mut Vec<R>,
        fields: impl Fn(&mut R) -> (&mut bool, &mut String, &mut Vec<String>),
        properties: impl Fn(&mut Ui, &mut R),
    ) {
        let l = self.l;
        let mut icons = vec![];
        self.view.poll(ui.ctx());
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(236.);
                ui.horizontal(|ui| {
                    if ui.add(mc_button(l.add).emerald()).clicked() {
                        let mut rule = R::default();
                        *fields(&mut rule).0 = true;
                        *self.selected = rules.len();
                        rules.push(rule);
                    }
                    if ui
                        .add_enabled(*self.selected < rules.len(), mc_button(l.remove).red())
                        .clicked()
                    {
                        rules.remove(*self.selected);
                        *self.selected = self.selected.saturating_sub(1);
                    }
                });
                ScrollArea::vertical().id_salt("rules").show(ui, |ui| {
                    for (idx, rule) in rules.iter_mut().enumerate() {
                        let (enabled, note, targets) = fields(rule);
                        ui.horizontal(|ui| {
                            ui.checkbox(enabled, "");
                            let id = targets.first().map(String::as_str).unwrap_or("");
                            if let Some(Some(handle)) = self.view.textures.get(id) {
                                ui.image((handle.id(), Vec2::splat(26.)));
                            } else {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(26.), Sense::hover());
                                if ui.is_rect_visible(rect)
                                    && self.registry.is_some()
                                    && resource(id)
                                    && !self.view.textures.contains_key(id)
                                {
                                    icons.push((id.to_owned(), String::new()));
                                }
                            }
                            let label = if !note.is_empty() {
                                note.clone()
                            } else if !id.is_empty() {
                                id.to_owned()
                            } else {
                                format!("{} {}", l.targets, idx + 1)
                            };
                            if ui
                                .add(
                                    mc_button(&label)
                                        .selected(*self.selected == idx)
                                        .fit(ui.available_width()),
                                )
                                .clicked()
                            {
                                *self.selected = idx;
                            }
                        });
                    }
                });
            });
            ui.separator();
            let Some(rule) = rules.get_mut(*self.selected) else {
                return;
            };
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ScrollArea::vertical()
                    .id_salt(("properties", *self.selected))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let (_, note, targets) = fields(rule);
                        field(ui, l.note, note);
                        ui.strong(l.targets);
                        ui.weak(if self.blocks {
                            l.block_hint
                        } else {
                            l.item_hint
                        });
                        targets.retain_mut(|id| {
                            ui.horizontal(|ui| {
                                ui.text_edit_singleline(id);
                                !ui.add(mc_button(l.remove).red()).clicked()
                            })
                            .inner
                        });
                        if ui.add(mc_button(l.add).emerald()).clicked() {
                            targets.push(String::new());
                        }
                        if let Some(registry) = self.registry {
                            let selected = targets.last().cloned();
                            let result = ItemPickerWidget {
                                id: if self.blocks {
                                    "startup_blocks"
                                } else {
                                    "startup_items"
                                },
                                registry,
                                files: self.files,
                                textures: &self.view.textures,
                                height: 230.,
                                tags: false,
                                enabled: true,
                                selected: selected.as_deref(),
                            }
                            .show(ui, self.t);
                            if result.page_changed {
                                self.view.icons = None;
                            }
                            if let Some(entry) = result.picked
                                && !targets.contains(&entry.id)
                            {
                                if let Some(blank) = targets.iter_mut().find(|s| s.is_empty()) {
                                    *blank = entry.id.clone();
                                } else {
                                    targets.push(entry.id.clone());
                                }
                            }
                            icons.extend(
                                result
                                    .visible
                                    .iter()
                                    .map(|e| (e.id.clone(), e.source.to_string())),
                            );
                        }
                        ui.separator();
                        properties(ui, rule);
                    });
            });
        });
        if let Some(reg) = self.registry {
            let mut missing: std::collections::HashMap<_, _> = icons
                .iter_mut()
                .filter(|(_, source)| source.is_empty())
                .map(|(id, source)| (id.as_str(), source))
                .collect();
            for e in &reg.entries {
                if missing.is_empty() {
                    break;
                }
                if matches!(e.kind, ResourceKind::Item | ResourceKind::Block)
                    && let Some(source) = missing.remove(e.id.as_str())
                {
                    *source = e.source.to_string();
                }
            }
        }
        self.view.load_icons(ui.ctx(), self.assets, icons);
    }
}
impl View {
    pub fn needs_registry(&self) -> bool {
        matches!(self.page, 3 | 4)
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        view: &mut RecipeView,
        assets: &Source,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        writable: bool,
    ) -> bool {
        let root = &assets.game;
        let p = view.profile;
        if self.root != *root {
            *self = Self {
                root: root.into(),
                open: true,
                ..Default::default()
            };
            match Content::load(root) {
                Ok(d) => {
                    self.saved = d.clone();
                    self.data = d
                }
                Err(e) => {
                    self.error = e.to_string();
                    self.failed = true;
                }
            }
        }
        let l = t.startup();
        let mut back = false;
        if p.ct()
            && (!self.data.items.is_empty()
                || !self.data.blocks.is_empty()
                || self.data.tab.enabled)
        {
            ui.colored_label(ui.visuals().warn_fg_color, t.script_notes()[0]);
        }
        let dirty = self.lang.dirty || self.data != self.saved;

        ui.horizontal_wrapped(|ui| {
            back = crate::ui::mc_theme::back(ui, t, true);
            ui.heading(l.title);
            if dirty {
                self.done = false;
                ui.colored_label(Color32::GOLD, t.config_unsaved);
            } else if self.done {
                ui.label(t.unifier().saved);
            }
        });
        if self.failed {
            ui.colored_label(Color32::GOLD, &self.error);
            if back {
                self.root.clear();
            }
            return back;
        }
        let Some(settings) = self.lang.show(ui, t, root, |code| {
            self.data
                .entries()
                .values()
                .filter(|v| !v.has_locale(code))
                .count()
        }) else {
            return back;
        };
        ui.horizontal_wrapped(|ui| {
            for (idx, name) in [l.items, l.blocks, l.tab, l.edit_items, l.edit_blocks, l.js]
                .into_iter()
                .enumerate()
            {
                crate::ui::mc_theme::choice(ui, &mut self.page, idx, name);
            }
            if ui
                .add_enabled(writable, mc_button(t.stages().save).emerald())
                .clicked()
            {
                match self.data.save(root, p, &settings) {
                    Ok(()) => {
                        self.saved = self.data.clone();
                        self.lang.dirty = false;
                        self.done = true;
                        self.error.clear();
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
        });
        ui.weak(if p.ct() { t.ct_properties() } else { l.restart });
        if !self.error.is_empty() {
            ui.colored_label(Color32::GOLD, &self.error);
        }
        let valid = if p.ct() {
            self.data.validate_modifications()
        } else {
            self.data.validate()
        };
        if let Err(e) = &valid {
            ui.colored_label(Color32::GOLD, format!("{} · {e}", l.invalid));
        }
        ui.separator();
        ui.push_id(self.page, |ui| {
            if self.page == 3 || self.page == 4 {
                let blocks = self.page == 4;
                let mut editor = RuleEditor {
                    view,
                    assets,
                    registry,
                    files,
                    t,
                    l: &l,
                    blocks,
                    selected: &mut self.rule_selection[usize::from(blocks)],
                };
                if blocks {
                    editor.show(
                        ui,
                        &mut self.data.block_modifications,
                        |r| (&mut r.enabled, &mut r.note, &mut r.targets),
                        |ui, r| block_properties(ui, &l, r),
                    );
                } else {
                    editor.show(
                        ui,
                        &mut self.data.item_modifications,
                        |r| (&mut r.enabled, &mut r.note, &mut r.targets),
                        |ui, r| item_properties(ui, &l, r, p),
                    );
                }
                return;
            }
            if self.page == 5 {
                ui.horizontal(|ui| {
                    if p.ct() {
                        ui.monospace("properties.zs");
                        return;
                    }
                    crate::ui::mc_theme::choice(
                        ui,
                        &mut self.modify_preview,
                        false,
                        "modklin-content.js",
                    );
                    crate::ui::mc_theme::choice(
                        ui,
                        &mut self.modify_preview,
                        true,
                        "modklin-modify.js",
                    );
                });
                let script = if p.ct() || self.modify_preview {
                    self.data.generate_modify(p)
                } else {
                    self.data.generate(p)
                };
                ScrollArea::both().show(ui, |ui| match script {
                    Ok(js) if js.is_empty() => {
                        ui.weak(l.empty_script);
                    }
                    Ok(js) => {
                        ui.add(
                            Label::new(RichText::new(js).monospace())
                                .extend()
                                .selectable(true),
                        );
                    }
                    Err(e) if valid.is_ok() => {
                        ui.colored_label(Color32::GOLD, format!("{} · {e}", l.invalid));
                    }
                    Err(_) => {}
                });
                return;
            }
            if self.page == 2 {
                let tab = &mut self.data.tab;
                ui.checkbox(&mut tab.enabled, l.enable);
                field(ui, "ID", &mut tab.id);
                ui.label(l.name);
                settings.edit(ui, &mut tab.title, false);
                field(ui, l.icon, &mut tab.icon_item);
                return;
            }
            let block = self.page == 1;
            let selected = &mut self.selected[self.page];
            let d = &mut self.data;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(236.);
                    let len = if block { d.blocks.len() } else { d.items.len() };
                    ui.horizontal(|ui| {
                        if ui.add(mc_button(l.add).emerald()).clicked() {
                            let prefix = if block { "block" } else { "item" };
                            let id = (1..)
                                .map(|n| format!("{prefix}_{n}"))
                                .find(|id| {
                                    !d.items.iter().any(|i| i.id == *id)
                                        && !d.blocks.iter().any(|b| b.id == *id)
                                })
                                .unwrap();
                            if block {
                                d.blocks.push(CustomBlockDef {
                                    id,
                                    ..Default::default()
                                })
                            } else {
                                d.items.push(CustomItemDef {
                                    id,
                                    ..Default::default()
                                })
                            }
                            *selected = len;
                        }
                        if ui
                            .add_enabled(*selected < len, mc_button(l.remove).red())
                            .clicked()
                        {
                            if block {
                                d.blocks.remove(*selected);
                            } else {
                                d.items.remove(*selected);
                            }
                            *selected = selected.saturating_sub(1);
                        }
                    });
                    ScrollArea::vertical().id_salt("list").show(ui, |ui| {
                        for idx in 0..if block { d.blocks.len() } else { d.items.len() } {
                            let (id, path) = if block {
                                let b = &d.blocks[idx];
                                (&b.id, &b.textures[b.slots().start])
                            } else {
                                let i = &d.items[idx];
                                (&i.id, &i.texture_rel_path)
                            };
                            ui.horizontal(|ui| {
                                if let Some(path) = path {
                                    self.images.show(ui, root, path, 28., &l);
                                }
                                if ui
                                    .add(
                                        mc_button(id)
                                            .selected(*selected == idx)
                                            .fit(ui.available_width()),
                                    )
                                    .clicked()
                                {
                                    *selected = idx;
                                }
                            });
                        }
                    });
                });
                ui.separator();
                Frame::new()
                    .fill(Color32::from_rgb(27, 30, 38))
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ScrollArea::vertical()
                                .id_salt(("form", *selected))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    let (id, name) = if block {
                                        let Some(b) = d.blocks.get_mut(*selected) else {
                                            return;
                                        };
                                        (&mut b.id, &mut b.name)
                                    } else {
                                        let Some(i) = d.items.get_mut(*selected) else {
                                            return;
                                        };
                                        (&mut i.id, &mut i.name)
                                    };
                                    field(ui, "ID   modklin:", id);
                                    ui.label(l.name);
                                    settings.edit(ui, name, false);
                                    let mut form = Form {
                                        root,
                                        images: &mut self.images,
                                        l: &l,
                                        can_import: writable && d.validate_new().is_ok(),
                                        error: &mut self.error,
                                    };
                                    if block {
                                        form.block(ui, &mut d.blocks[*selected]);
                                    } else {
                                        form.item(ui, &mut d.items[*selected]);
                                    }
                                });
                        });
                    });
            });
        });
        back
    }
}
#[test]
fn startup_layout() {
    use crate::locale::Language;
    let dir = tempfile::tempdir().unwrap();
    for lang in [Language::Russian, Language::English] {
        for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
            for page in 0..8 {
                let assets = Source {
                    game: dir.path().into(),
                    client: None,
                    asset_sources: Default::default(),
                };
                let mut recipe = RecipeView::default();
                if page == 7 {
                    recipe.configure(
                        VersionProfile::detect(Some("1.12.2"), Some("Forge")),
                        false,
                        true,
                    );
                }
                let mut registry = Registry::default();
                for (id, kind) in [
                    ("minecraft:stone", ResourceKind::Block),
                    ("minecraft:iron_sword", ResourceKind::Item),
                ] {
                    registry.entries.push(crate::registry::Entry {
                        id: id.into(),
                        kind,
                        source: "minecraft".into(),
                        tag_registry: None,
                        names: Default::default(),
                    });
                    recipe.textures.insert(id.into(), None);
                }
                registry.picker_order = std::array::from_fn(|_| vec![0, 1]);
                let mut view = View {
                    root: dir.path().into(),
                    page: page.min(5),
                    modify_preview: page == 6,
                    ..Default::default()
                };
                view.data.item_modifications.push(ItemModifyRule {
                    enabled: true,
                    targets: vec![
                        if page == 7 {
                            "minecraft:iron_sword"
                        } else {
                            "@minecraft"
                        }
                        .into(),
                    ],
                    food: Some(Default::default()),
                    ..Default::default()
                });
                view.data.block_modifications.push(BlockModifyRule {
                    enabled: true,
                    targets: vec!["minecraft:stone".into()],
                    light_emission: Some(9),
                    ..Default::default()
                });
                view.data.items.push(CustomItemDef {
                    id: "copper".into(),
                    ..Default::default()
                });
                view.data.blocks.push(CustomBlockDef {
                    id: "cube".into(),
                    texture_mode: TextureMode::TopBottomSide,
                    ..Default::default()
                });
                let ctx = Context::default();
                for frame in 0..2 {
                    let output = ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            ..Default::default()
                        },
                        |ctx| {
                            SidePanel::left("nav").exact_width(206.).show(ctx, |_| {});
                            CentralPanel::default().show(ctx, |ui| {
                                let bounds = ui.available_rect_before_wrap();
                                view.show(
                                    ui,
                                    lang.text(),
                                    &mut recipe,
                                    &assets,
                                    Some(&registry),
                                    &[],
                                    true,
                                );
                                assert!(
                                    bounds.expand(1.).contains_rect(ui.min_rect()),
                                    "{page}: {bounds:?} {:?}",
                                    ui.min_rect()
                                );
                                assert!(view.error.is_empty());
                            });
                        },
                    );
                    if page == 7 && frame == 1 {
                        for text in [
                            "properties.zs",
                            "definition.lightLevel",
                            lang.text().script_notes()[0],
                        ] {
                            assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(x) if x.galley.text().contains(text))),"{text}")
                        }
                    }
                    if page == 6 && frame == 1 {
                        assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(x) if x.galley.text().contains("setLightEmission(9)"))));
                    }
                }
            }
        }
    }
}
