use super::{ItemPickerWidget, ProjectFile, RecipeView, Registry, Source};
use crate::ui::mc_theme::mc_button;
use crate::{
    astages::*,
    dump_registries::Registries,
    locale::{StageText as L, Text},
    recipe_dump::Dump,
};
use RestrictionKind::*;
use eframe::egui::*;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

type Loaded = Result<(StageProject, Option<Registries>), String>;
#[derive(Default)]
pub struct StageView {
    pub gate: Option<Gate>,
    select_on_load: Option<String>,
    pub open: bool,
    root: PathBuf,
    loading: Option<Receiver<Loaded>>,
    failed: bool,
    error: String,
    regs: Option<Registries>,
    doc: StageProject,
    saved: StageProject,
    stage: usize,
    rule: usize,
    filter: Option<RestrictionKind>,
    search: String,
    query: String,
    choices: Choices,
    preview: bool,
    replace: bool,
    confirm: bool,
    just_saved: bool,
    #[cfg(test)]
    buttons: [Option<Rect>; 3],
}
pub fn stage_selector(ui: &mut Ui, l: &L, ids: &[String], stage: &mut String) {
    ui.horizontal_wrapped(|ui| {
        if !ids.is_empty() {
            ComboBox::from_id_salt("stage_choice")
                .selected_text(l.existing)
                .width(150.)
                .show_ui(ui, |ui| {
                    for id in ids {
                        ui.selectable_value(stage, id.clone(), id);
                    }
                });
        }
        ui.add(
            TextEdit::singleline(stage)
                .hint_text(l.stage_id)
                .desired_width(175.),
        );
    });
}
#[derive(Default)]
pub struct Gate {
    root: PathBuf,
    ids: Vec<String>,
    stage: String,
    recipe_id: String,
    ty: String,
    items: Vec<String>,
    item: Option<String>,
    hidden: String,
    error: String,
    done: Option<bool>,
}
impl Gate {
    pub fn new(recipe: &crate::recipe_dump::Recipe, game: &std::path::Path) -> Self {
        let mut items = recipe
            .slots
            .iter()
            .filter(|s| s.output() && !s.fluid() && s.kind != "item_tag")
            .flat_map(|s| &s.entries)
            .filter(|id| crate::recipes::valid_id(id))
            .cloned()
            .collect::<Vec<_>>();
        items.sort();
        items.dedup();
        let mut gate = Self {
            root: game.into(),
            recipe_id: recipe.id.clone(),
            ty: recipe_type(recipe).into(),
            items,
            ..Default::default()
        };
        match stage_ids(game) {
            Ok(ids) => {
                gate.stage = ids.first().cloned().unwrap_or_default();
                gate.ids = ids
            }
            Err(e) => gate.error = e.to_string(),
        }
        gate
    }
    fn show(&mut self, ui: &mut Ui, t: &Text, dirty: bool, writable: bool) -> GateResult {
        let l = &t.stages();
        let mut result = GateResult::Keep;
        if let Some(added) = self.done {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    Color32::LIGHT_GREEN,
                    format!(
                        "{} · {}",
                        if added { t.config_saved } else { l.already },
                        self.stage
                    ),
                );
                if ui.add(mc_button(l.title)).clicked() {
                    result = GateResult::Open
                }
                if crate::design::small_icon_button(ui, true, crate::design::paint_clear).clicked()
                {
                    result = GateResult::Close
                }
            });
            return result;
        }
        let modal = crate::ui::mc_theme::dialog(Id::new("astages_gate")).show(ui.ctx(), |ui| {
            ui.set_width(420.);
            let mut can_save = false;
            ui.heading(l.gate);
            ui.label(&self.recipe_id);
            if dirty {
                ui.colored_label(Color32::LIGHT_YELLOW, l.dirty);
                if ui.add(mc_button(l.title)).clicked() {
                    result = GateResult::Open
                }
            } else {
                stage_selector(ui, l, &self.ids, &mut self.stage);
                ui.columns(2, |cols| {
                    let w = cols[0].available_width();
                    if cols[0]
                        .add(
                            mc_button(l.recipe_only)
                                .selected(self.item.is_none())
                                .fit(w),
                        )
                        .clicked()
                    {
                        self.item = None;
                    }
                    if cols[1]
                        .add_enabled(
                            !self.items.is_empty(),
                            mc_button(l.whole_item).selected(self.item.is_some()).fit(w),
                        )
                        .clicked()
                    {
                        self.item = self.items.first().cloned();
                    }
                });
                if let Some(item) = &mut self.item {
                    ComboBox::from_id_salt("output")
                        .selected_text(item.as_str())
                        .width(390.)
                        .truncate()
                        .show_ui(ui, |ui| {
                            for id in &self.items {
                                ui.selectable_value(item, id.clone(), id);
                            }
                        });
                    field(ui, &mut self.hidden, l.msg[0]);
                } else {
                    field(ui, &mut self.ty, "RecipeType")
                }
                let valid = valid_stage(&self.stage)
                    && (self.item.is_some() || crate::recipes::valid_id(&self.ty));
                if !valid && !self.stage.is_empty() {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        if !valid_stage(&self.stage) {
                            l.errors[0]
                        } else {
                            l.errors[3]
                        },
                    );
                }
                can_save = valid && writable;
            }
            if !self.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &self.error);
            }
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                if ui.add_enabled(can_save, primary(l.save).action()).clicked() {
                    let target = match &self.item {
                        Some(item) => QuickTarget::Item {
                            item,
                            hidden_name: Some(&self.hidden),
                        },
                        None => QuickTarget::Recipe {
                            recipe_type: &self.ty,
                            recipe_id: &self.recipe_id,
                        },
                    };
                    match restrict(&self.root, &self.stage, target) {
                        Ok((_, added)) => {
                            self.done = Some(added);
                            result = GateResult::Saved
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
                if ui.add(mc_button(t.cancel).action()).clicked() {
                    result = GateResult::Close;
                }
            });
        });
        if modal.should_close() {
            GateResult::Close
        } else {
            result
        }
    }
}
enum GateResult {
    Keep,
    Close,
    Saved,
    Open,
}
impl StageView {
    pub fn gate_ui(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        root: &std::path::Path,
        writable: bool,
    ) -> bool {
        let Some(gate) = &mut self.gate else {
            return false;
        };
        if gate.root != root {
            self.gate = None;
            return false;
        }
        let dirty = self.root == root && self.doc != self.saved;
        match gate.show(ui, t, dirty, writable) {
            GateResult::Keep => {}
            GateResult::Close => self.gate = None,
            GateResult::Saved => {
                self.select_on_load = Some(gate.stage.clone());
                self.root.clear();
            }
            GateResult::Open => {
                self.gate = None;
                self.open = true;
                return true;
            }
        }
        false
    }
}
fn field(ui: &mut Ui, value: &mut String, label: &str) {
    ui.label(label);
    ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY));
}
fn list(ui: &mut Ui, items: &mut Vec<String>, label: &str) {
    let mut s = items.join(",");
    field(ui, &mut s, label);
    if s != items.join(",") {
        *items = if s.is_empty() {
            vec![]
        } else {
            s.split(',').map(|s| s.trim().into()).collect()
        }
    }
}
fn primary(label: &str) -> crate::ui::mc_theme::McButton<'_> {
    mc_button(label).emerald()
}
fn panel(ui: &mut Ui, rect: Rect, id: &str, draw: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.shrink_clip_rect(rect);
    child.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
    crate::config_editor::panel_frame(&child).show(&mut child, |ui| {
        ui.set_min_size(ui.available_size());
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, draw);
    });
}
impl StageView {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        view: &mut RecipeView,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        writable: bool,
    ) -> bool {
        let l = &t.stages();
        if self.root != assets.game {
            let (tx, rx) = mpsc::channel();
            let root = assets.game.clone();
            *self = Self {
                open: true,
                root: root.clone(),
                select_on_load: self.select_on_load.take(),
                loading: Some(rx),
                ..Default::default()
            };
            std::thread::spawn(move || {
                let _ = tx.send(
                    StageProject::load(&root)
                        .map(|p| (p, crate::dump_registries::load(&root).unwrap_or_default()))
                        .map_err(|e| e.to_string()),
                );
            });
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(60));
                    ui.label(l.loading);
                    return false;
                }
                result => {
                    self.loading = None;
                    match result.unwrap_or_else(|e| Err(e.to_string())) {
                        Ok((doc, regs)) => {
                            self.stage = doc
                                .stages
                                .iter()
                                .position(|s| Some(&s.id) == self.select_on_load.as_ref())
                                .unwrap_or_default();
                            self.saved = doc.clone();
                            self.doc = doc;
                            self.regs = regs;
                        }
                        Err(e) => {
                            self.failed = true;
                            self.error = e
                        }
                    }
                }
            }
        }
        if self.failed {
            ui.label(&self.error);
            return crate::ui::mc_theme::back(ui, t, true);
        }
        view.poll(ui.ctx());
        if view.browser.data.is_none()
            && view.browser.pending.is_none()
            && view.browser.error.is_none()
        {
            view.load_dump(self.root.clone())
        }
        view.browser.poll(ui.ctx());
        let dump = view.browser.data.clone();
        let js = generate_astages_script(&self.doc);
        let dirty = self.saved != self.doc || view.pack_language.dirty;
        let (back, save) =
            crate::config_editor::tool_header(ui, t, l.title, dirty, writable && js.is_ok());
        ui.horizontal_wrapped(|ui| {
            crate::ui::mc_theme::choice(ui, &mut self.preview, false, l.editor);
            let preview = crate::ui::mc_theme::choice(ui, &mut self.preview, true, l.preview);
            #[cfg(test)]
            {
                self.buttons[2] = Some(preview.rect);
            }
            let _ = preview;
        });
        let Some(lang) = view.pack_language.show(ui, t, &self.root, |code| {
            self.doc
                .texts()
                .filter(|(_, _, v)| !v.has_locale(code))
                .count()
        }) else {
            return back;
        };
        if dirty {
            self.just_saved = false;
        } else if self.just_saved {
            ui.weak(t.config_saved);
        }
        if save {
            match self.doc.save_with(&self.root, &lang) {
                Ok(()) => {
                    self.saved = self.doc.clone();
                    view.pack_language.dirty = false;
                    self.just_saved = true;
                    self.error.clear()
                }
                Err(e) => self.error = e.to_string(),
            }
        }
        if !writable {
            ui.weak(l.readonly);
        }
        if !crate::recipe_export::installed(files, "astages") {
            Frame::new()
                .fill(Color32::from_rgb(69, 58, 32))
                .inner_margin(6)
                .corner_radius(5)
                .show(ui, |ui| {
                    ui.colored_label(Color32::from_rgb(255, 215, 135), l.missing);
                });
        }
        if !self.error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &self.error);
        }
        if let Err(e) = &js {
            ui.colored_label(
                Color32::LIGHT_RED,
                l.errors[match e {
                    Error::Stage => 0,
                    Error::Duplicate => 1,
                    Error::Id => 2,
                    Error::Target => 3,
                }],
            );
        }
        if self.preview {
            if let Ok(code) = js {
                ScrollArea::both().show(ui, |ui| {
                    ui.add(
                        Label::new(RichText::new(code).monospace())
                            .extend()
                            .selectable(true),
                    );
                });
            }
            return back;
        }
        ui.add_space(6.);
        let body = ui.available_rect_before_wrap();
        if self.doc.stages.is_empty() {
            let (mut list, _, add) = crate::config_editor::list_layout(ui, t, true, l.stage);
            self.stages(&mut list, l, add);
            return back;
        }
        let left = (body.width() * 0.23).clamp(260., 320.);
        let right = ((body.width() - left) * 0.55).min(610.);
        panel(
            ui,
            body.with_max_x(body.left() + left),
            "stage_list",
            |ui| self.stages(ui, l, false),
        );
        if !self.doc.stages.is_empty() {
            panel(
                ui,
                body.with_min_x(body.left() + left + 8.)
                    .with_max_x(body.right() - right - 8.),
                "rules",
                |ui| self.rules(ui, l),
            );
            panel(ui, body.with_min_x(body.right() - right), "details", |ui| {
                let Some(r) = self.doc.stages[self.stage].restrictions.get_mut(self.rule) else {
                    ui.weak(l.choose);
                    return;
                };
                ui.push_id((self.stage, self.rule, r.kind as usize), |ui| {
                    ui.heading(l.kinds[r.kind as usize]);
                    field(ui, &mut r.id, "ID");
                    if r.kind == Armor {
                        ui.weak(l.armor);
                    }
                    if r.kind == Recipe {
                        field(ui, &mut r.recipe_type, "RecipeType");
                    }
                    list(
                        ui,
                        &mut r.targets,
                        if r.kind.multi() { l.targets } else { l.target },
                    );
                    if r.kind == Ore {
                        field(ui, &mut r.replacement, l.replace);
                        ui.horizontal(|ui| {
                            crate::ui::mc_theme::choice(ui, &mut self.replace, false, l.target);
                            crate::ui::mc_theme::choice(ui, &mut self.replace, true, l.replace);
                        });
                    }
                    if matches!(r.kind, Item | Armor | Ore) {
                        if let Some(registry) = registry {
                            let result = ItemPickerWidget {
                                id: if r.kind == Ore {
                                    "stage_blocks"
                                } else {
                                    "stage_items"
                                },
                                registry,
                                files,
                                textures: &view.textures,
                                height: 240.,
                                tags: false,
                                enabled: true,
                                selected: None,
                            }
                            .show(ui, t);
                            if result.page_changed {
                                view.icons = None
                            }
                            if let Some(e) = result.picked {
                                if r.kind == Ore && self.replace {
                                    r.replacement = e.id.clone()
                                } else {
                                    pick(r, &e.id)
                                }
                            }
                            view.load_icons(
                                ui.ctx(),
                                assets,
                                result
                                    .visible
                                    .iter()
                                    .map(|e| (e.id.clone(), e.source.to_string()))
                                    .collect(),
                            );
                        }
                    } else {
                        catalog(
                            ui,
                            l,
                            r,
                            &mut self.query,
                            &mut self.choices,
                            dump.as_deref(),
                            self.regs.as_ref(),
                            files,
                        )
                    }
                    options(ui, l, r, &lang);
                });
                if ui.add(mc_button(l.remove).red()).clicked() {
                    self.doc.stages[self.stage].restrictions.remove(self.rule);
                    self.rule = self.rule.saturating_sub(1);
                }
            });
        }
        ui.advance_cursor_after_rect(body);
        back
    }
    fn stages(&mut self, ui: &mut Ui, l: &L, create: bool) {
        let query = crate::config_editor::search(ui, l.search);
        let add = ui.add(primary(l.stage));
        #[cfg(test)]
        {
            self.buttons[0] = Some(add.rect);
        }
        if add.clicked() || create {
            let id = (1..)
                .map(|n| format!("stage_{n}"))
                .find(|id| !self.doc.stages.iter().any(|s| s.id == *id))
                .unwrap();
            self.stage = self.doc.stages.len();
            self.rule = 0;
            self.confirm = false;
            self.doc.stages.push(StageDef {
                id,
                ..Default::default()
            });
        }
        for (i, s) in self.doc.stages.iter().enumerate() {
            if !s.id.to_lowercase().contains(&query) {
                continue;
            }
            if ui
                .add(
                    mc_button(&format!("{}  ({})", s.id, s.restrictions.len()))
                        .selected(i == self.stage),
                )
                .clicked()
            {
                self.stage = i;
                self.rule = 0;
                self.confirm = false;
                self.query.clear()
            }
        }
        if let Some(s) = self.doc.stages.get_mut(self.stage) {
            ui.separator();
            field(ui, &mut s.id, "ID");
            field(ui, &mut s.note, l.note);
            for (label, end) in [(l.copy, ""), (l.silent, " false false false")] {
                let command = format!("astages add @s {}{end}", s.id);
                if ui.add(mc_button(label)).on_hover_text(&command).clicked() {
                    ui.ctx().copy_text(command)
                }
            }
            if ui.add(mc_button(l.remove).red()).clicked() {
                self.confirm = !self.confirm;
            }
            if self.confirm && ui.add(mc_button(l.confirm).red()).clicked() {
                self.doc.stages.remove(self.stage);
                self.stage = self.stage.saturating_sub(1);
                self.rule = 0;
                self.confirm = false
            }
        }
    }
    fn rules(&mut self, ui: &mut Ui, l: &L) {
        ui.heading(l.rules);
        ui.horizontal_wrapped(|ui| {
            for k in KINDS {
                let button = ui.add(mc_button(&format!("+ {}", l.kinds[k as usize])).emerald());
                #[cfg(test)]
                if k == Item {
                    self.buttons[1] = Some(button.rect)
                }
                if button.clicked() {
                    self.doc.add(self.stage, k);
                    self.rule = self.doc.stages[self.stage].restrictions.len() - 1;
                    self.search.clear();
                    self.query.clear();
                    self.filter = None;
                    self.replace = false
                }
            }
        });
        ui.separator();
        ComboBox::from_id_salt("type")
            .selected_text(self.filter.map_or(l.all, |k| l.kinds[k as usize]))
            .show_ui(ui, |ui| {
                crate::ui::mc_theme::choice(ui, &mut self.filter, None, l.all);
                for k in KINDS {
                    crate::ui::mc_theme::choice(ui, &mut self.filter, Some(k), l.kinds[k as usize]);
                }
            });
        ui.add(
            TextEdit::singleline(&mut self.search)
                .hint_text(l.search)
                .desired_width(f32::INFINITY),
        );
        for (i, r) in self.doc.stages[self.stage].restrictions.iter().enumerate() {
            let label = format!(
                "{} · {}\n{}",
                l.kinds[r.kind as usize],
                r.id,
                r.targets.join(", ")
            );
            if self.filter.is_some_and(|k| k != r.kind)
                || !label.to_lowercase().contains(&self.search.to_lowercase())
            {
                continue;
            }
            let button = mc_button(&label)
                .selected(i == self.rule)
                .min_size(vec2(ui.available_width(), 42.));
            if ui.add(button).clicked() {
                self.rule = i;
                self.query.clear();
                self.replace = false
            }
        }
    }
}
fn pick(r: &mut StageRestriction, id: &str) {
    if !r.kind.multi() {
        r.targets.clear()
    }
    if !r.targets.iter().any(|s| s == id) {
        r.targets.push(id.into())
    }
}
#[derive(Default)]
struct Choices {
    key: Option<(RestrictionKind, String, usize)>,
    rows: Vec<(String, String)>,
}
fn catalog(
    ui: &mut Ui,
    l: &L,
    r: &mut StageRestriction,
    query: &mut String,
    cache: &mut Choices,
    dump: Option<&Dump>,
    regs: Option<&Registries>,
    files: &[ProjectFile],
) {
    ui.add(
        TextEdit::singleline(query)
            .hint_text(l.search)
            .desired_width(f32::INFINITY),
    );
    let kind = r.kind;
    let key = (
        kind,
        query.clone(),
        dump.map_or(0, |d| std::ptr::from_ref(d) as usize),
    );
    if cache.key.as_ref() != Some(&key) || matches!(kind, Mod | ModRecipe) {
        let mut entries: Vec<(&str, &str)> = match kind {
            Tag => dump
                .into_iter()
                .flat_map(|d| d.tags.keys())
                .map(|id| (id.as_str(), ""))
                .collect(),
            Mod | ModRecipe => files
                .iter()
                .filter(|f| f.enabled == Some(true) && f.path.starts_with("mods/"))
                .flat_map(|f| &f.mods)
                .map(|m| (m.id.as_str(), ""))
                .collect(),
            Recipe => dump
                .into_iter()
                .flat_map(|d| &d.categories)
                .flat_map(|c| &c.recipes)
                .filter(|v| {
                    matches!(v.source, crate::recipe_dump::Source::RecipeManager)
                        && crate::recipe_dump::exact_id(&v.id)
                })
                .map(|v| (v.id.as_str(), recipe_type(v)))
                .collect(),
            Dimension | Structure => regs
                .into_iter()
                .flat_map(|d| {
                    if kind == Dimension {
                        &d.dimensions
                    } else {
                        &d.structures
                    }
                })
                .map(|s| (s.as_str(), ""))
                .collect(),
            Mob => regs
                .into_iter()
                .flat_map(|d| &d.entities)
                .map(|e| (e.id.as_str(), e.name.as_str()))
                .collect(),
            _ => vec![],
        };
        let q = query.to_lowercase();
        entries.retain(|(id, name)| id.contains(&q) || name.to_lowercase().contains(&q));
        entries.sort_unstable();
        entries.dedup();
        cache.rows = entries
            .into_iter()
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .collect();
        cache.key = Some(key);
    }
    let entries = &cache.rows;
    ScrollArea::vertical()
        .id_salt("choices")
        .max_height(145.)
        .show_rows(ui, 20., entries.len(), |ui, range| {
            for (id, name) in &entries[range] {
                let (id, name) = (id.as_str(), name.as_str());
                let compatible = kind != Recipe
                    || r.targets.is_empty()
                    || r.recipe_type.is_empty()
                    || r.recipe_type == name;
                if ui
                    .add_enabled(compatible, Button::new(id).truncate())
                    .on_hover_text(format!("{id} {name}"))
                    .clicked()
                {
                    if kind == Recipe {
                        r.recipe_type = name.into()
                    }
                    pick(r, id)
                }
            }
        });
}
fn options(ui: &mut Ui, l: &L, r: &mut StageRestriction, lang: &crate::pack_lang::Settings) {
    let kind = r.kind;
    if matches!(kind, Tag | Mod | ModRecipe) {
        list(
            ui,
            &mut r.ignore_items,
            if kind == ModRecipe {
                l.exceptrecipes
            } else {
                l.except
            },
        )
    }
    if kind == Mod {
        list(ui, &mut r.ignore_tags, l.excepttags)
    }
    let flags = r.flags();
    for &i in kind.flags() {
        ui.checkbox(flags[i].1, l.flags[i]);
    }
    let mut messages = r.messages();
    let mut message = |ui: &mut Ui, i: usize| {
        let value = &mut *messages[i].1;
        let mut s = value.clone().unwrap_or_default();
        ui.label(l.msg[i]);
        lang.edit(ui, &mut s, false);
        *value = (!s.is_empty()).then_some(s);
    };
    if kind.item_like() {
        message(ui, 0);
        ui.collapsing(l.messages, |ui| {
            for i in 1..6 {
                message(ui, i)
            }
        });
    } else if kind == Dimension {
        message(ui, 6)
    }
}

#[cfg(test)]
#[test]
fn astages_gate_modal() {
    use crate::locale::Language;
    for lang in [Language::Russian, Language::English] {
        for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
            let t = lang.text();
            let l = t.stages();
            let ctx = Context::default();
            crate::design::apply_theme(&ctx, false);
            let tmp = tempfile::tempdir().unwrap();
            let game = tmp.path();
            StageProject {
                stages: vec![StageDef {
                    id: "iron".into(),
                    ..Default::default()
                }],
            }
            .save(game)
            .unwrap();
            let recipe=serde_json::from_value(serde_json::json!({"source":"recipe_manager","id":"demo:gear","category_id":"emi:crafting","raw_json":{"type":"minecraft:crafting_shaped"},"slots":[{"x":0,"y":0,"width":16,"height":16,"role":"output","kind":"item","entries":["demo:gear"]}]})).unwrap();
            let mut stages = StageView::default();
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let frame = |stages: &mut StageView, events| {
                ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            stages.gate_ui(ui, t, game, true);
                        });
                    },
                )
            };
            let click = |stages: &mut StageView, label: &str| {
                for _ in 0..4 {
                    frame(stages, vec![]);
                }
                let out = frame(stages, vec![]);
                let position = |label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(x) if x.galley.text() == label => {
                                Some(x.pos + x.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label}"))
                };
                if label == l.save {
                    for (left, right) in [(l.recipe_only, l.whole_item), (l.save, t.cancel)] {
                        let (a, b) = (position(left), position(right));
                        assert!(a.x < b.x && (a.y - b.y).abs() < 1.);
                    }
                    assert!(position(l.save).y > position(l.recipe_only).y);
                }
                let pos = position(label);
                assert!(screen.contains(pos));
                for pressed in [true, false] {
                    frame(
                        stages,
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
            for item in [false, true] {
                stages.gate = Some(Gate::new(&recipe, game));
                if item {
                    click(&mut stages, l.whole_item);
                }
                click(&mut stages, l.save);
                assert_eq!(stages.gate.as_ref().unwrap().done, Some(true));
            }
            click(&mut stages, l.title);
            assert!(stages.open);
            let doc = StageProject::load(game).unwrap();
            let rules = &doc.stages[0].restrictions;
            assert_eq!(rules[0].recipe_type, "minecraft:crafting");
            assert_eq!(rules[1].kind, Item);
        }
    }
}
#[cfg(test)]
#[test]
fn astages_editor_and_preview() {
    use crate::locale::Language;
    for lang in [Language::Russian, Language::English] {
        for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
            let ctx = Context::default();
            let tmp = tempfile::tempdir().unwrap();
            let assets = Source {
                game: tmp.path().into(),
                client: None,
                asset_sources: Default::default(),
            };
            let mut view = RecipeView::default();
            view.browser.error = Some(String::new());
            let mut editor = StageView {
                root: assets.game.clone(),
                ..Default::default()
            };
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let mut frame = |editor: &mut StageView, events| {
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        SidePanel::left("nav").exact_width(206.).show(ctx, |_| {});
                        CentralPanel::default().show(ctx, |ui| {
                            let bounds = ui.available_rect_before_wrap();
                            editor.show(
                                ui,
                                lang.text(),
                                &mut view,
                                Some(&Registry::default()),
                                &[],
                                &assets,
                                true,
                            );
                            assert!(
                                bounds.expand(1.).contains_rect(ui.min_rect()),
                                "{:?} {:?}",
                                bounds,
                                ui.min_rect()
                            );
                        });
                    },
                );
                assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,Shape::Text(x) if x.galley.text()==lang.text().pack_language()[0])));
            };
            for i in 0..3 {
                frame(&mut editor, vec![]);
                let rect = editor.buttons[i].unwrap();
                assert!(screen.contains_rect(rect));
                let pos = rect.center();
                for pressed in [true, false] {
                    frame(
                        &mut editor,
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
                match i {
                    0 => assert_eq!(editor.doc.stages.len(), 1),
                    1 => {
                        assert_eq!(editor.doc.stages[0].restrictions.len(), 1);
                        editor.doc.stages[0].restrictions[0]
                            .targets
                            .push("demo:a".into());
                    }
                    _ => assert!(editor.preview),
                }
            }
            frame(&mut editor, vec![]);
        }
    }
}
