use super::{RecipeView, Source};
use crate::ui::mc_theme::mc_button;
use crate::{
    locale::{Text, UnifierText},
    unifier::*,
};
use eframe::egui::*;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};
#[derive(Default)]
pub struct UnifierView {
    pub open: bool,
    root: PathBuf,
    loading: Option<Receiver<Result<Scan, String>>>,
    scan: Option<Scan>,
    saved: Config,
    error: String,
    confirm: bool,
    just_saved: bool,
    preview: bool,
    client: bool,
    category: usize,
    query: String,
    heights: std::collections::HashMap<GroupKey, f32>,
    geometry: Option<(f32, f32, bool)>,
}
impl UnifierView {
    fn start(&mut self, ctx: &Context, assets: &Source, view: &RecipeView) {
        let game = assets.game.clone();
        let profile = view.profile;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        self.error.clear();
        self.confirm = false;
        self.just_saved = false;
        std::thread::spawn(move || {
            let _ = tx.send(Scan::load(&game, profile));
            ctx.request_repaint();
        });
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        view: &mut RecipeView,
        assets: &Source,
        writable: bool,
    ) -> bool {
        if self.root != assets.game
            || self
                .scan
                .as_ref()
                .is_some_and(|s| s.profile != view.profile)
        {
            *self = Self {
                open: true,
                root: assets.game.clone(),
                ..Default::default()
            };
            self.start(ui.ctx(), assets, view);
        }
        if let Some(rx) = &self.loading {
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Disconnected) => Some(Err("Modklin Bridge".into())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(r) = result {
                self.loading = None;
                match r {
                    Ok(scan) => {
                        self.heights.clear();
                        self.saved = scan.config.clone();
                        self.scan = Some(scan)
                    }
                    Err(e) => {
                        self.scan = None;
                        self.error = e
                    }
                }
            }
        }
        let l = t.unifier();
        let common = t.stages();

        let mut reload = false;
        let dirty = self.scan.as_ref().is_some_and(|s| s.config != self.saved);
        let (back, save) = crate::config_editor::tool_header(
            ui,
            t,
            l.title,
            dirty,
            writable
                && self.loading.is_none()
                && self
                    .scan
                    .as_ref()
                    .is_some_and(|s| s.profile == view.profile),
        );
        if dirty {
            self.just_saved = false;
        }
        ui.horizontal_wrapped(|ui| {
            if self.just_saved {
                ui.weak(l.saved);
            }
            crate::ui::mc_theme::choice(ui, &mut self.preview, false, common.editor);
            crate::ui::mc_theme::choice(ui, &mut self.preview, true, common.preview);
            if ui
                .add_enabled(self.loading.is_none(), mc_button(l.rescan))
                .clicked()
            {
                self.confirm = dirty;
                reload = !dirty;
            }
            if let Some(scan) = &mut self.scan {
                let active =
                    !scan.config.groups.is_empty() && scan.config.groups.iter().all(|g| g.enabled);
                if ui
                    .add(mc_button(if active { l.disable } else { l.enable }).selected(active))
                    .clicked()
                {
                    for g in &mut scan.config.groups {
                        g.enabled = !active
                    }
                }
                if save {
                    match scan.save(&assets.game) {
                        Ok(()) => {
                            self.saved = scan.config.clone();
                            self.error.clear();
                            self.just_saved = true;
                            self.confirm = false
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
            }
        });
        if self.confirm {
            ui.horizontal_wrapped(|ui| {
                reload = ui.add(mc_button(l.discard).red()).clicked();
                if ui.add(mc_button(l.cancel)).clicked() {
                    self.confirm = false
                }
            });
        }
        if reload {
            self.start(ui.ctx(), assets, view)
        }
        if self.loading.is_some() {
            ui.spinner();
            return back;
        }
        if !self.error.is_empty() {
            ui.add(Label::new(&self.error).truncate())
                .on_hover_text(&self.error);
        }
        let Some(scan) = &mut self.scan else {
            let (mut list, mut editor, _) =
                crate::config_editor::list_layout(ui, t, false, l.rescan);
            list.add_enabled(
                false,
                TextEdit::singleline(&mut self.query).hint_text(l.search),
            );
            crate::config_editor::empty_card(&mut editor, 154., |ui| {
                ui.label(l.missing);
                if ui.add(mc_button(l.rescan).emerald()).clicked() {
                    self.start(ui.ctx(), assets, view);
                }
            });
            return back;
        };
        ui.separator();
        if scan.profile.ct()
            && !scan.profile.capabilities.supports_recipe_output_replacement
            && scan
                .config
                .groups
                .iter()
                .any(|g| g.enabled && g.replace_outputs)
        {
            ui.colored_label(ui.visuals().warn_fg_color, t.script_notes()[1]);
        }
        if scan.profile.version == crate::mc_version_profile::McVersion(1, 19, 2)
            && !scan.profile.ct()
            && scan
                .config
                .groups
                .iter()
                .any(|g| g.enabled && (g.replace_inputs || g.replace_outputs))
        {
            ui.weak(t.script_notes()[2]);
        }
        if self.preview {
            ui.horizontal(|ui| {
                if scan.profile.ct() {
                    self.client = false;
                    ui.monospace("unify.zs");
                    return;
                }
                crate::ui::mc_theme::choice(ui, &mut self.client, false, "server_scripts");
                crate::ui::mc_theme::choice(ui, &mut self.client, true, "client_scripts");
            });
            let scripts = scan.generate();
            let js = if self.client {
                scripts.client
            } else {
                scripts.server
            };
            if js.is_empty() {
                ui.weak(l.none);
            } else {
                ScrollArea::both().id_salt("unify_js").show(ui, |ui| {
                    ui.add(
                        Label::new(RichText::new(js).monospace())
                            .extend()
                            .selectable(true),
                    );
                    if self.client && !scripts.emi.is_empty() {
                        ui.monospace("emi/index/stacks/modklin_unify.json");
                        ui.monospace(scripts.emi);
                    }
                });
            }
            return back;
        }
        view.poll(ui.ctx());
        let mut visible = vec![];
        let (mut left, mut right, _) = crate::config_editor::list_layout(ui, t, false, l.rescan);
        left.scope(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text(l.search)
                    .desired_width(245.),
            );
            ComboBox::from_id_salt("material")
                .width(245.)
                .selected_text(l.categories[self.category])
                .show_ui(ui, |ui| {
                    for (i, label) in l.categories.iter().enumerate() {
                        crate::ui::mc_theme::choice(ui, &mut self.category, i, *label);
                    }
                });
            ui.separator();
            ui.strong(l.priority);
            if ui.add(mc_button(l.apply).emerald()).clicked() {
                scan.apply()
            }
            priority(ui, &mut scan.config.mod_priority, &l);
        });
        right.scope(|ui| {
            let query = self.query.trim().trim_start_matches('#').to_lowercase();
            ScrollArea::vertical()
                .id_salt("materials")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let geometry = (ui.available_width(), ui.pixels_per_point(), t.russian);
                    if self.geometry != Some(geometry) {
                        self.geometry = Some(geometry);
                        self.heights.clear();
                    }
                    let mut any = false;
                    for g in &mut scan.config.groups {
                        let key = g.key();
                        let members = &scan.groups[&key];
                        if self.category != 0 && category(&g.tag_id) != Some(self.category)
                            || !g.tag_id.contains(&query)
                                && !members.iter().any(|id| id.contains(&query))
                                && !(g.deepslate
                                    && (l.deepslate.to_lowercase().contains(&query)
                                        || "deepslate".contains(&query)))
                        {
                            continue;
                        }
                        any = true;
                        // Cards wrap and have different member counts. Reuse measured
                        // heights outside the viewport while preserving scroll extent.
                        let top = ui.cursor().top();
                        if let Some(&height) = self.heights.get(&key)
                            && (top + height < ui.clip_rect().top()
                                || top > ui.clip_rect().bottom())
                        {
                            ui.add_space(height);
                            continue;
                        }
                        ui.push_id(&key, |ui| {
                            Frame::new()
                                .fill(Color32::from_rgb(27, 30, 38))
                                .corner_radius(7)
                                .inner_margin(10)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut g.enabled, "");
                                        ui.strong(format!("{} · {}", l.items, members.len()));
                                        if g.deepslate {
                                            Frame::new()
                                                .fill(Color32::from_rgb(47, 51, 70))
                                                .inner_margin(3)
                                                .corner_radius(4)
                                                .show(ui, |ui| {
                                                    ui.small(l.deepslate);
                                                });
                                        }
                                        ui.add(
                                            Label::new(
                                                RichText::new(format!("#{}", g.tag_id)).strong(),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&g.tag_id);
                                    });
                                    for id in members {
                                        let item = &scan.items[id];
                                        ui.horizontal(|ui| {
                                            if ui.radio(g.canonical_item == *id, "").clicked() {
                                                g.choose(id)
                                            }
                                            let (rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(25.),
                                                Sense::hover(),
                                            );
                                            if ui.is_rect_visible(rect) {
                                                visible.push((id.clone(), String::new()));
                                                if let Some(Some(texture)) = view.textures.get(id) {
                                                    ui.painter().image(
                                                        texture.id(),
                                                        rect,
                                                        Rect::from_min_max(
                                                            pos2(0., 0.),
                                                            pos2(1., 1.),
                                                        ),
                                                        Color32::WHITE,
                                                    );
                                                }
                                            }
                                            Frame::new()
                                                .fill(Color32::from_rgb(47, 51, 70))
                                                .inner_margin(3)
                                                .corner_radius(4)
                                                .show(ui, |ui| {
                                                    ui.small(format!(
                                                        "{} / {}",
                                                        item.inputs, item.outputs
                                                    ))
                                                    .on_hover_text(l.counts);
                                                });
                                            if ui
                                                .add(
                                                    Label::new(id.as_str())
                                                        .truncate()
                                                        .sense(Sense::click()),
                                                )
                                                .on_hover_text(id)
                                                .clicked()
                                            {
                                                g.choose(id)
                                            }
                                        });
                                    }
                                    if members.iter().any(|id| scan.items[id].custom) {
                                        ui.colored_label(Color32::GOLD, l.custom);
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        ui.checkbox(&mut g.replace_inputs, l.inputs);
                                        ui.checkbox(&mut g.replace_outputs, l.outputs);
                                        ui.checkbox(&mut g.clean_tags, l.tags);
                                        ui.checkbox(&mut g.hide_duplicates, l.hide);
                                    });
                                });
                        });
                        ui.add_space(7.);
                        self.heights.insert(key, ui.cursor().top() - top);
                    }
                    if !any {
                        crate::config_editor::empty_card(ui, 120., |ui| {
                            ui.label(l.empty);
                            if ui.add(mc_button(l.rescan).emerald()).clicked() {
                                self.confirm = dirty;
                                reload = !dirty;
                            }
                        });
                    }
                });
        });
        if reload {
            self.start(ui.ctx(), assets, view);
        }
        view.load_icons(ui.ctx(), assets, visible);
        back
    }
}
fn priority(ui: &mut Ui, mods: &mut [String], l: &UnifierText) {
    ScrollArea::vertical()
        .id_salt("priority")
        .show_rows(ui, 24., mods.len(), |ui, range| {
            for i in range {
                ui.horizontal(|ui| {
                    for down in [false, true] {
                        let target = if down { i + 1 } else { i.wrapping_sub(1) };
                        let b = ui
                            .add_enabled(
                                target < mods.len(),
                                Button::new("").min_size(Vec2::splat(22.)),
                            )
                            .on_hover_text(if down { l.down } else { l.up });
                        crate::design::paint_chevron_down(
                            ui.painter(),
                            b.rect.shrink(4.),
                            down,
                            ui.style().interact(&b).fg_stroke.color,
                        );
                        if b.clicked() {
                            mods.swap(i, target)
                        }
                    }
                    ui.add(Label::new(&mods[i]).truncate())
                        .on_hover_text(&mods[i]);
                });
            }
        });
}

#[test]
fn unifier_editor_and_previews_fit() {
    use crate::locale::Language;
    for lang in [Language::Russian, Language::English] {
        for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
            let tmp = tempfile::tempdir().unwrap();
            let assets = Source {
                game: tmp.path().into(),
                client: None,
                asset_sources: Default::default(),
            };
            let _ = fixture(tmp.path(), Default::default());
            std::fs::write(
                tmp.path().join(".modklin/dump/tags.json"),
                r##"{
"#c:ores/lead":["immersiveengineering:ore_lead","immersiveengineering:deepslate_ore_lead","mekanism:lead_ore","mekanism:deepslate_lead_ore"],
"c:ingots/steel":["create:steel","thermal:steel"]
}"##,
            )
            .unwrap();
            let mut scan = Scan::load(tmp.path(), Default::default()).unwrap();
            scan.config.groups[0].enabled = true;
            scan.config
                .groups
                .iter_mut()
                .filter(|g| g.tag_id == "c:ores/lead")
                .for_each(|g| g.enabled = true);
            let mut editor = UnifierView {
                root: assets.game.clone(),
                scan: Some(scan),
                ..Default::default()
            };
            let mut view = RecipeView::default();
            let ctx = Context::default();
            for (preview, client) in [(false, false), (false, false), (true, false), (true, true)] {
                editor.preview = preview;
                editor.client = client;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        SidePanel::left("nav").exact_width(206.).show(ctx, |_| {});
                        CentralPanel::default().show(ctx, |ui| {
                            let bounds = ui.available_rect_before_wrap();
                            editor.show(ui, lang.text(), &mut view, &assets, true);
                            assert!(
                                bounds.expand(1.).contains_rect(ui.min_rect()),
                                "{bounds:?} {:?} {preview}",
                                ui.min_rect()
                            );
                        });
                    },
                );
            }
        }
    }
}
