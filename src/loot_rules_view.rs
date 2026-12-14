use super::{Availability, ItemPickerWidget, ProjectFile, RecipeView, Registry, Source};
use crate::{
    design,
    dump_registries::{self, Registries},
    locale::{LootText, Text},
    loot_export::{Version, exporter},
    loot_rules::*,
};
use ItemFilterSpec as F;
use LootActionRule as A;
use LootCondition as C;
use LootEntrySpec as E;
use LootTarget as T;
use eframe::egui::*;
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

const CARD: Color32 = Color32::from_rgb(27, 30, 38);
const ACCENT: Color32 = Color32::from_rgb(99, 102, 241);
const LINE: Color32 = Color32::from_rgb(55, 59, 73);
fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, LINE))
        .corner_radius(8)
        .inner_margin(10)
}
fn accent(s: &str) -> Button<'_> {
    Button::new(RichText::new(s).color(Color32::WHITE))
        .fill(ACCENT)
        .min_size(vec2(0., 28.))
}
fn clear(ui: &mut Ui) -> bool {
    design::small_icon_button(ui, true, design::paint_clear).clicked()
}
fn field(ui: &mut Ui, s: &mut String, hint: &str) -> Response {
    ui.add(
        TextEdit::singleline(s)
            .hint_text(hint)
            .desired_width(ui.available_width().clamp(95., 240.)),
    )
}
fn choice(ui: &mut Ui, key: &str, current: usize, labels: &[&str]) -> usize {
    let mut idx = current;
    ComboBox::from_id_salt(key)
        .selected_text(labels[current])
        .show_ui(ui, |ui| {
            for (i, label) in labels.iter().enumerate() {
                ui.selectable_value(&mut idx, i, *label);
            }
        });
    idx
}
fn one() -> NumberRange {
    NumberRange { min: 1, max: 1 }
}
fn item(id: String) -> E {
    E::Item {
        id,
        count: one(),
        chance: None,
        looting_bonus: None,
        ore_fortune: false,
    }
}
fn target(kind: usize) -> T {
    match kind {
        0 => T::Entity {
            ids: vec![],
            tag: None,
        },
        1 => T::Block {
            ids: vec![],
            tag: None,
            regex: None,
        },
        _ => T::Table {
            ids: vec![],
            regex: None,
            mod_id: None,
            loot_types: vec![],
        },
    }
}
fn kind(t: &T) -> usize {
    match t {
        T::Entity { .. } => 0,
        T::Block { .. } => 1,
        T::Table { .. } => 2,
    }
}
fn insert(ids: &mut Vec<String>, id: String) {
    if !id.is_empty() && !ids.contains(&id) {
        ids.push(id)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Block,
    Condition(usize),
    Filter(usize),
    Entry(usize, Option<usize>),
}
fn fill_filter(filter: &mut F, id: String) {
    if let F::Not(f) = filter {
        fill_filter(f, id)
    } else {
        *filter = F::Id(id)
    }
}
fn pick(rule: &mut LootRule, slot: Option<Slot>, id: String) {
    match slot {
        None => rule.actions.push(A::AddEntry(item(id))),
        Some(Slot::Block) => {
            if let T::Block { ids, .. } = &mut rule.target {
                insert(ids, id)
            }
        }
        Some(Slot::Condition(i)) => {
            if let Some(LootConditionRule {
                condition: C::MainHand { filter } | C::Tool { filter },
                ..
            }) = rule.conditions.get_mut(i)
            {
                fill_filter(filter, id)
            }
        }
        Some(Slot::Filter(i)) => {
            if let Some(A::RemoveLoot { filter } | A::ReplaceLoot { filter, .. }) =
                rule.actions.get_mut(i)
            {
                fill_filter(filter, id)
            }
        }
        Some(Slot::Entry(i, j)) => {
            let dest = match rule.actions.get_mut(i) {
                Some(A::AddEntry(e) | A::ReplaceLoot { replacement: e, .. }) => Some(e),
                Some(A::AddWeightedPool { entries, .. }) => {
                    j.and_then(|idx| entries.get_mut(idx)).map(|e| &mut e.entry)
                }
                _ => None,
            };
            if let Some(e) = dest {
                if let E::Item { id: value, .. } = e {
                    *value = id
                } else {
                    *e = item(id)
                }
            }
        }
    }
}
type Loaded = (io::Result<LootPatchset>, Result<Option<Registries>, String>);
#[derive(Default)]
pub struct LootView {
    pub open: bool,
    root: PathBuf,
    loading: Option<Receiver<Loaded>>,
    saving: Option<Receiver<io::Result<()>>>,
    project: LootPatchset,
    regs: Option<Registries>,
    load_failed: bool,
    error: Option<String>,
    saved: bool,
    selected: Option<usize>,
    query: String,
    status: usize,
    slot: Option<Slot>,
    version: Option<Version>,
}
impl LootView {
    pub fn start(&mut self, game: &Path) {
        if self.root == game {
            return;
        }
        let (tx, rx) = mpsc::channel();
        *self = Self {
            open: self.open,
            root: game.into(),
            loading: Some(rx),
            ..Default::default()
        };
        let root = game.to_owned();
        std::thread::spawn(move || {
            let _ = tx.send((LootPatchset::load(&root), dump_registries::load(&root)));
        });
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.loading
            && let Ok((project, regs)) = rx.try_recv()
        {
            self.loading = None;
            match regs {
                Ok(data) => self.regs = data,
                Err(e) => self.error = Some(e),
            }
            match project {
                Ok(p) => {
                    self.selected = (!p.rules.is_empty()).then_some(0);
                    self.project = p
                }
                Err(e) => {
                    self.load_failed = true;
                    self.error = Some(e.to_string())
                }
            }
        }
        if let Some(rx) = &self.saving
            && let Ok(result) = rx.try_recv()
        {
            self.saving = None;
            self.saved = result.is_ok();
            self.error = result.err().map(|e| e.to_string());
        }
    }
    fn select(&mut self, i: Option<usize>) {
        self.selected = i;
        self.slot = None;
    }
    fn append(&mut self, mut rule: LootRule) {
        let mut n = self.project.rules.len() + 1;
        while self
            .project
            .rules
            .iter()
            .any(|r| r.id == format!("loot_{n}"))
        {
            n += 1
        }
        rule.id = format!("loot_{n}");
        self.select(Some(self.project.rules.len()));
        self.project.rules.push(rule);
        self.query.clear();
        self.status = 0;
    }
    fn list(&mut self, ui: &mut Ui, l: &LootText) {
        ui.set_width(ui.available_width());
        ui.add(
            TextEdit::singleline(&mut self.query)
                .desired_width(f32::INFINITY)
                .hint_text(l.find),
        );
        ui.horizontal_wrapped(|ui| {
            for (i, s) in l.statuses.iter().enumerate() {
                ui.selectable_value(&mut self.status, i, *s);
            }
        });
        ui.menu_button(l.new_rule, |ui| {
            for (i, label) in l.starters.iter().enumerate() {
                if ui.button(*label).clicked() {
                    self.append(LootRule {
                        id: String::new(),
                        name: label.to_string(),
                        enabled: true,
                        mode: LootMode::Modifier,
                        target: target(i),
                        conditions: vec![],
                        actions: vec![],
                    });
                    ui.close()
                }
            }
        });
        ui.add_space(6.);
        let query = self.query.to_lowercase();
        ScrollArea::vertical().id_salt("rules").show(ui, |ui| {
            let mut next = None;
            for (i, r) in self.project.rules.iter_mut().enumerate() {
                let subtitle = l.targets[kind(&r.target)];
                if (self.status != 0 && r.enabled != (self.status == 1))
                    || (!query.is_empty()
                        && !format!("{} {} {:?}", r.name, subtitle, r.target)
                            .to_lowercase()
                            .contains(&query))
                {
                    continue;
                }
                let selected = self.selected == Some(i);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
                let toggle = Rect::from_center_size(
                    pos2(rect.right() - 23., rect.center().y),
                    vec2(30., 16.),
                );
                let row = ui.interact(
                    rect.with_max_x(toggle.left() - 3.),
                    ui.id().with(("rule", i)),
                    Sense::click(),
                );
                if row.clicked() {
                    next = Some(i)
                }
                if ui
                    .interact(
                        toggle.expand(3.),
                        ui.id().with(("toggle", i)),
                        Sense::click(),
                    )
                    .clicked()
                {
                    r.enabled = !r.enabled
                }
                let p = ui.painter();
                p.rect(
                    rect,
                    7.,
                    if row.hovered() { LINE } else { CARD },
                    Stroke::new(1_f32, if selected { ACCENT } else { LINE }),
                    StrokeKind::Inside,
                );
                p.rect_filled(
                    toggle,
                    8.,
                    if r.enabled {
                        ACCENT
                    } else {
                        Color32::DARK_GRAY
                    },
                );
                p.circle_filled(
                    pos2(
                        if r.enabled {
                            toggle.right() - 8.
                        } else {
                            toggle.left() + 8.
                        },
                        toggle.center().y,
                    ),
                    5.,
                    Color32::WHITE,
                );
                let p = p.with_clip_rect(row.rect.intersect(ui.clip_rect()));
                p.text(
                    rect.min + vec2(9., 9.),
                    Align2::LEFT_TOP,
                    &r.name,
                    FontId::proportional(14.),
                    Color32::WHITE,
                );
                p.text(
                    rect.min + vec2(9., 32.),
                    Align2::LEFT_TOP,
                    format!("{} · {} {}", subtitle, l.actions, r.actions.len()),
                    FontId::proportional(11.),
                    Color32::LIGHT_GRAY,
                );
            }
            if let Some(i) = next {
                self.select(Some(i))
            }
        });
    }
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        view: &mut RecipeView,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        assets: &Source,
        mode: Availability,
    ) -> bool {
        view.poll(ui.ctx());
        self.poll();
        let l = &t.loot;
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            close = ui.button(t.recipe_tools).clicked();
            ui.heading(l.title);
            if self.loading.is_some() || self.saving.is_some() {
                ui.spinner();
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(60));
            } else if self.regs.is_none() {
                ui.weak(l.missing);
            }
            if let Some(e) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            if self.saved {
                ui.weak(t.config_saved);
            }
        });
        if self.loading.is_some() || self.load_failed {
            return close;
        }
        if self.saving.is_some() {
            ui.disable()
        }
        ui.visuals_mut().selection.bg_fill = ACCENT;
        ui.visuals_mut().widgets.active.bg_fill = ACCENT;
        ui.add_space(6.);
        let previous = self.saved.then(|| (self.project.clone(), self.version));
        let mut visible = vec![];
        let empty = Registry::default();
        let reg = registry.unwrap_or(&empty);
        let area = ui.available_rect_before_wrap();
        let left = (area.width() * 0.22).clamp(155., 300.);
        let right = (area.width() * 0.26).clamp(176., 385.);
        let child = |id, rect| {
            UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min))
        };
        let mut a = ui.new_child(child("loot_left", area.with_max_x(area.left() + left)));
        let mut b = ui.new_child(child(
            "loot_center",
            area.with_min_x(a.max_rect().right() + 10.)
                .with_max_x(area.right() - right - 10.),
        ));
        let mut c = ui.new_child(child("loot_right", area.with_min_x(area.right() - right)));
        self.list(&mut a, l);
        c.weak(l.hint);
        if mode.busy && registry.is_none() {
            c.spinner();
        }
        let result = ItemPickerWidget {
            id: "loot_items",
            registry: reg,
            files,
            textures: &view.textures,
            height: c.available_height(),
            tags: false,
            enabled: self.selected.is_some(),
            selected: None,
        }
        .show(&mut c, t);
        if result.page_changed {
            view.icons = None
        }
        visible.extend(
            result
                .visible
                .iter()
                .map(|e| (e.id.clone(), e.source.to_string())),
        );
        if let Some(e) = result.picked
            && let Some(i) = self.selected
        {
            pick(&mut self.project.rules[i], self.slot.take(), e.id.clone());
        }
        ScrollArea::vertical()
            .id_salt(("loot_form", self.selected))
            .auto_shrink([false, false])
            .show(&mut b, |ui| {
                ui.spacing_mut().item_spacing = vec2(6., 7.);
                if let Some(i) = self.selected {
                    let r = &mut self.project.rules[i];
                    let mut form = Form {
                        l,
                        regs: self.regs.as_ref(),
                        slot: &mut self.slot,
                        view,
                        visible: &mut visible,
                        reg,
                    };
                    let mut duplicate = false;
                    let mut delete = false;
                    ui.push_id(r.id.clone(), |ui| {
                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(l.target);
                                duplicate = ui.button(l.duplicate).clicked();
                                delete = ui.button(l.remove).clicked();
                            });
                            ui.add(
                                TextEdit::singleline(&mut r.name)
                                    .hint_text(l.name)
                                    .desired_width(f32::INFINITY),
                            );
                            form.target(ui, r);
                        });
                        form.conditions(ui, r);
                        form.actions(ui, r);
                    });
                    if duplicate {
                        let mut copy = self.project.rules[i].clone();
                        copy.name.push_str(" (2)");
                        self.append(copy)
                    } else if delete {
                        self.project.rules.remove(i);
                        self.select(self.project.rules.len().checked_sub(1).map(|n| i.min(n)))
                    }
                } else {
                    ui.weak(l.choose);
                }
                self.preview(ui, t, view.profile, mode.writable);
            });
        view.load_icons(ui.ctx(), assets, visible);
        if let Some((p, v)) = previous
            && (p != self.project || v != self.version)
        {
            self.saved = false
        }
        close
    }
    fn preview(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        profile: crate::mc_version_profile::VersionProfile,
        writable: bool,
    ) {
        let l = &t.loot;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(l.preview);
                for (v, name) in [
                    (None, l.auto),
                    (Some(Version::V3), "LootJS 3 (1.21+)"),
                    (Some(Version::V2), "LootJS 2 (1.20.1)"),
                ] {
                    ui.selectable_value(&mut self.version, v, name);
                }
            });
            let out = exporter(&profile, self.version).export(&self.project);
            if !out.warnings.is_empty() {
                Frame::new()
                    .inner_margin(6)
                    .corner_radius(5)
                    .fill(Color32::from_rgb(58, 48, 28))
                    .show(ui, |ui| {
                        for w in &out.warnings {
                            let name = self
                                .project
                                .rules
                                .iter()
                                .find(|r| r.id == w.rule_id)
                                .map_or(&w.rule_id, |r| &r.name);
                            ui.colored_label(
                                Color32::from_rgb(251, 201, 97),
                                format!("{} · {} · {}", l.skip, name, t.loot_warning(&w.message)),
                            );
                        }
                    });
            }
            Frame::new()
                .fill(Color32::from_rgb(17, 19, 25))
                .inner_margin(7)
                .corner_radius(5)
                .show(ui, |ui| {
                    ScrollArea::both()
                        .id_salt("loot_code")
                        .max_height(190.)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(RichText::new(&out.script).monospace())
                                    .extend()
                                    .selectable(true),
                            );
                        });
                });
            ui.horizontal_wrapped(|ui| {
                if ui.button(l.copy).clicked() {
                    ui.ctx().copy_text(out.script.clone())
                }
                if ui.add_enabled(writable, accent(l.save)).clicked() {
                    let root = self.root.clone();
                    let project = self.project.clone();
                    let (tx, rx) = mpsc::channel();
                    self.saving = Some(rx);
                    self.saved = false;
                    std::thread::spawn(move || {
                        let _ = tx.send(project.save(&root).and_then(|_| out.write_script(&root)));
                    });
                    ui.ctx().request_repaint();
                }
                if !writable {
                    ui.weak(l.readonly);
                }
            });
        });
    }
}
struct Form<'a> {
    l: &'a LootText,
    regs: Option<&'a Registries>,
    slot: &'a mut Option<Slot>,
    view: &'a RecipeView,
    visible: &'a mut Vec<(String, String)>,
    reg: &'a Registry,
}
fn chip(ui: &mut Ui, label: &str) -> bool {
    Frame::new()
        .fill(LINE)
        .corner_radius(6)
        .inner_margin(3)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(label);
                clear(ui)
            })
            .inner
        })
        .inner
}
fn chips(ui: &mut Ui, ids: &mut Vec<String>) {
    ids.retain(|id| !chip(ui, id))
}
fn optional_chip(ui: &mut Ui, x: &mut Option<String>, prefix: &str) {
    if let Some(v) = x
        && chip(ui, &format!("{prefix}{v}"))
    {
        *x = None
    }
}
fn range(ui: &mut Ui, label: &str, r: &mut NumberRange) {
    ui.label(label);
    ui.add(DragValue::new(&mut r.min).range(0..=i32::MAX));
    ui.label("..");
    ui.add(DragValue::new(&mut r.max).range(0..=i32::MAX));
}
fn optional_range(ui: &mut Ui, label: &str, r: &mut Option<NumberRange>) {
    let mut on = r.is_some();
    if ui.checkbox(&mut on, label).changed() {
        *r = on.then(one)
    }
    if let Some(r) = r {
        range(ui, "", r)
    }
}
fn percent(ui: &mut Ui, label: &str, x: &mut f64) {
    ui.label(label);
    let mut p = *x * 100.;
    if ui
        .add(
            DragValue::new(&mut p)
                .range(0.0..=100.0)
                .speed(0.1)
                .suffix(" %"),
        )
        .changed()
    {
        *x = p / 100.
    }
}
#[derive(Clone, Copy)]
enum Lookup {
    Entity,
    Block,
    Table(usize),
    Biome,
    Dimension,
    Structure,
}
impl Form<'_> {
    fn slot(&mut self, ui: &mut Ui, key: Slot, id: &str) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.), Sense::click());
        let active = *self.slot == Some(key);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, self.l.slot));
        if resp.clicked() {
            *self.slot = (!active).then_some(key)
        }
        resp.on_hover_text(if id.is_empty() { self.l.slot } else { id });
        let p = ui.painter();
        p.rect(
            rect,
            5.,
            Color32::from_rgb(16, 18, 24),
            Stroke::new(
                if active { 2_f32 } else { 1_f32 },
                if active { ACCENT } else { LINE },
            ),
            StrokeKind::Inside,
        );
        if let Some(Some(tex)) = self.view.textures.get(id) {
            p.image(
                tex.id(),
                rect.shrink(4.),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            design::paint_diamond(p, rect.shrink(10.), Color32::GRAY);
            if !id.is_empty() && ui.is_rect_visible(rect) && !self.view.textures.contains_key(id) {
                let src = self
                    .reg
                    .entries
                    .iter()
                    .find(|e| e.id == id)
                    .map(|e| e.source.to_string())
                    .unwrap_or_default();
                self.visible.push((id.into(), src));
            }
        }
    }
    fn search(&self, ui: &mut Ui, lookup: Lookup) -> Option<String> {
        let key = ui.id().with("lookup");
        let mut q = ui
            .data_mut(|d| d.get_temp::<String>(key))
            .unwrap_or_default();
        let mut submit = false;
        let mut focus = false;
        ui.horizontal_wrapped(|ui| {
            let hint = match lookup {
                Lookup::Block => self.l.pattern,
                Lookup::Table(_) => self.l.table,
                _ => self.l.query,
            };
            let resp = ui.add(
                TextEdit::singleline(&mut q)
                    .desired_width((ui.available_width() - 100.).max(95.))
                    .hint_text(hint),
            );
            focus = resp.has_focus()
                || resp.lost_focus()
                || (ui.data(|d| d.get_temp::<bool>(key.with("open")).unwrap_or_default())
                    && ui.input(|i| i.pointer.any_down() || i.pointer.any_released()));
            ui.data_mut(|d| d.insert_temp(key.with("open"), focus));
            submit = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            submit |= ui.button(self.l.add).clicked();
        });
        if focus
            && !submit
            && let Some(d) = self.regs
        {
            let needle = q.to_lowercase();
            let mut found = Vec::new();
            let mut offer = |id: &str, name: &str| {
                if found.len() < 6
                    && (id.contains(&needle) || name.to_lowercase().contains(&needle))
                {
                    found.push((id.to_string(), name.to_string()))
                }
                found.len() == 6
            };
            match lookup {
                Lookup::Entity => {
                    for k in d.entity_tags.keys() {
                        if needle.starts_with('#') && offer(&format!("#{k}"), "") {
                            break;
                        }
                    }
                    for e in &d.entities {
                        if offer(&e.id, &e.name) {
                            break;
                        }
                    }
                    for k in d.entity_tags.keys() {
                        if !needle.starts_with('#') && offer(&format!("#{k}"), "") {
                            break;
                        }
                    }
                }
                Lookup::Biome => {
                    for k in d.biome_tags.keys() {
                        if needle.starts_with('#') && offer(&format!("#{k}"), "") {
                            break;
                        }
                    }
                    for e in &d.biomes {
                        if offer(&e.id, &e.name) {
                            break;
                        }
                    }
                    for k in d.biome_tags.keys() {
                        if !needle.starts_with('#') && offer(&format!("#{k}"), "") {
                            break;
                        }
                    }
                }
                Lookup::Table(k) => {
                    for e in &d.loot_tables {
                        use dump_registries::LootKind::*;
                        let n = match e.kind {
                            Entity => 1,
                            Block => 2,
                            Chest => 3,
                            Gameplay => 4,
                            Archaeology => 5,
                            Other => 6,
                        };
                        if (k == 0 || k == n) && offer(&e.id, self.l.kinds[n]) {
                            break;
                        }
                    }
                }
                Lookup::Dimension | Lookup::Structure => {
                    for id in if matches!(lookup, Lookup::Dimension) {
                        &d.dimensions
                    } else {
                        &d.structures
                    } {
                        if offer(id, "") {
                            break;
                        }
                    }
                }
                Lookup::Block => (),
            }
            for (id, name) in found {
                if ui
                    .selectable_label(false, format!("{name}  {id}"))
                    .clicked()
                {
                    submit = true;
                    q = id
                }
            }
        }
        let value = (submit && !q.trim().is_empty()).then(|| q.trim().to_owned());
        if value.is_some() {
            q.clear()
        }
        ui.data_mut(|d| d.insert_temp(key, q));
        value
    }
    fn target(&mut self, ui: &mut Ui, r: &mut LootRule) {
        let l = self.l;
        let direct = r.mode == LootMode::DirectTable;
        if choice(ui, "mode", direct as usize, &l.modes) != direct as usize {
            r.mode = if direct {
                LootMode::Modifier
            } else {
                LootMode::DirectTable
            };
            if !direct && kind(&r.target) != 2 {
                r.target = target(2);
                *self.slot = None
            }
        }
        ui.horizontal_wrapped(|ui| {
            for (i, s) in l.targets.iter().enumerate() {
                if ui
                    .add_enabled(
                        i == 2 || r.mode == LootMode::Modifier,
                        Button::selectable(kind(&r.target) == i, *s),
                    )
                    .clicked()
                    && kind(&r.target) != i
                {
                    r.target = target(i);
                    *self.slot = None
                }
            }
        });
        ui.push_id(kind(&r.target), |ui| match &mut r.target {
            T::Entity { ids, tag } => {
                if let Some(v) = self.search(ui, Lookup::Entity) {
                    if let Some(t) = v.strip_prefix('#') {
                        *tag = Some(t.into())
                    } else {
                        insert(ids, v)
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    chips(ui, ids);
                    optional_chip(ui, tag, "#");
                });
            }
            T::Block { ids, tag, regex } => {
                self.slot(ui, Slot::Block, ids.last().map_or("", String::as_str));
                if let Some(v) = self.search(ui, Lookup::Block) {
                    if let Some(t) = v.strip_prefix('#') {
                        *tag = Some(t.into())
                    } else if v.starts_with('/') {
                        *regex = Some(v.trim_matches('/').into())
                    } else {
                        insert(ids, v)
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    chips(ui, ids);
                    optional_chip(ui, tag, "#");
                    optional_chip(ui, regex, "/");
                });
            }
            T::Table {
                ids,
                regex,
                mod_id,
                loot_types,
            } => {
                let key = ui.id().with("kind");
                let mut k = ui
                    .data_mut(|d| d.get_temp::<usize>(key))
                    .unwrap_or_default();
                ui.horizontal_wrapped(|ui| {
                    k = choice(ui, "kind", k, &l.kinds);
                    if r.mode == LootMode::Modifier {
                        ui.menu_button("LootType", |ui| {
                            use LootType::*;
                            for ty in [
                                Block,
                                BlockUse,
                                Chest,
                                Fishing,
                                Entity,
                                Equipment,
                                Archaeology,
                                Gift,
                                Vault,
                                PiglinBarter,
                                AdvancementReward,
                                AdvancementEntity,
                                AdvancementLocation,
                                Command,
                                Selector,
                                Shearing,
                                Generic,
                                Unknown,
                            ] {
                                if ui
                                    .selectable_label(loot_types.contains(&ty), format!("{ty:?}"))
                                    .clicked()
                                {
                                    if !loot_types.contains(&ty) {
                                        loot_types.push(ty)
                                    }
                                    ui.close()
                                }
                            }
                        });
                    }
                });
                ui.data_mut(|d| d.insert_temp(key, k));
                if let Some(v) = self.search(ui, Lookup::Table(k)) {
                    if let Some(m) = v.strip_prefix('@') {
                        *mod_id = Some(m.into())
                    } else if v.starts_with('/') {
                        *regex = Some(v.trim_matches('/').into())
                    } else {
                        insert(ids, v)
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    chips(ui, ids);
                    optional_chip(ui, regex, "/");
                    optional_chip(ui, mod_id, "@");
                    loot_types.retain(|ty| !chip(ui, &format!("{ty:?}")));
                });
            }
        });
    }
    fn filter(&mut self, ui: &mut Ui, f: &mut F, key: Slot) {
        let l = self.l;
        let mut neg = matches!(f, F::Not(_));
        if ui.checkbox(&mut neg, l.not).changed() {
            let old = std::mem::replace(f, F::Any);
            *f = if let F::Not(inner) = old {
                *inner
            } else {
                F::Not(Box::new(old))
            };
        }
        let f = if let F::Not(inner) = f {
            inner.as_mut()
        } else {
            f
        };
        let k = match f {
            F::Id(_) => 0,
            F::Tag(_) => 1,
            F::Mod(_) => 2,
            F::Any => 3,
            F::None => 4,
            F::HasEnchantment { .. } => 5,
            F::HasComponent(_) => 6,
            F::Not(_) => return,
        };
        let n = choice(ui, "filter", k, &l.filter);
        if n != k {
            *f = match n {
                0 => F::Id(String::new()),
                1 => F::Tag(String::new()),
                2 => F::Mod(String::new()),
                3 => F::Any,
                4 => F::None,
                5 => F::HasEnchantment {
                    id: String::new(),
                    min: None,
                    max: None,
                },
                _ => F::HasComponent(String::new()),
            };
            *self.slot = None
        }
        match f {
            F::Id(id) => {
                self.slot(ui, key, id);
                field(ui, id, "ID");
            }
            F::Tag(id) | F::Mod(id) | F::HasComponent(id) => {
                field(ui, id, "ID");
            }
            F::HasEnchantment { id, min, max } => {
                field(ui, id, "ID");
                for (label, x) in [(l.bounds[0], min), (l.bounds[1], max)] {
                    let mut on = x.is_some();
                    if ui.checkbox(&mut on, label).changed() {
                        *x = on.then_some(1)
                    }
                    if let Some(v) = x {
                        ui.add(DragValue::new(v));
                    }
                }
            }
            _ => (),
        }
    }
    fn conditions(&mut self, ui: &mut Ui, r: &mut LootRule) {
        let l = self.l;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(l.conditions);
                ui.menu_button(l.add_condition, |ui| {
                    for (i, s) in l.condition.iter().enumerate() {
                        if ui.button(*s).clicked() {
                            let condition = match i {
                                0 => C::RandomChance { probability: 0.5 },
                                1 => C::RandomChanceWithLooting {
                                    base: 0.1,
                                    per_level: 0.05,
                                    max_level: 3,
                                },
                                2 => C::KilledByPlayer,
                                3 => C::Biome {
                                    ids_or_tags: vec![],
                                },
                                4 => C::Dimension { ids: vec![] },
                                5 => C::Structure {
                                    ids_or_tags: vec![],
                                    exact: false,
                                },
                                6 => C::MainHand {
                                    filter: F::Id(String::new()),
                                },
                                7 => C::Tool {
                                    filter: F::Id(String::new()),
                                },
                                8 => C::Weather {
                                    raining: Some(true),
                                    thundering: None,
                                },
                                9 => C::Time {
                                    period: Some(24000),
                                    min: 0,
                                    max: 12000,
                                },
                                _ => C::DamageSourceTag {
                                    tag_id: String::new(),
                                },
                            };
                            r.conditions.push(LootConditionRule {
                                negate: false,
                                condition,
                            });
                            ui.close()
                        }
                    }
                });
            });
            let mut remove = None;
            for (i, c) in r.conditions.iter_mut().enumerate() {
                ui.separator();
                ui.push_id(("condition", i), |ui| {
                    let k = match c.condition {
                        C::RandomChance { .. } => 0,
                        C::RandomChanceWithLooting { .. } => 1,
                        C::KilledByPlayer => 2,
                        C::Biome { .. } => 3,
                        C::Dimension { .. } => 4,
                        C::Structure { .. } => 5,
                        C::MainHand { .. } => 6,
                        C::Tool { .. } => 7,
                        C::Weather { .. } => 8,
                        C::Time { .. } => 9,
                        C::DamageSourceTag { .. } => 10,
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(l.condition[k]);
                        ui.checkbox(&mut c.negate, l.not);
                        if clear(ui) {
                            remove = Some(i)
                        }
                    });
                    match &mut c.condition {
                        C::Biome { ids_or_tags: ids }
                        | C::Dimension { ids }
                        | C::Structure {
                            ids_or_tags: ids, ..
                        } => {
                            if let Some(v) = self.search(
                                ui,
                                match k {
                                    3 => Lookup::Biome,
                                    4 => Lookup::Dimension,
                                    _ => Lookup::Structure,
                                },
                            ) {
                                insert(ids, v)
                            }
                            ui.horizontal_wrapped(|ui| chips(ui, ids));
                            if let C::Structure { exact, .. } = &mut c.condition {
                                ui.checkbox(exact, l.exact);
                            }
                        }
                        other => {
                            ui.horizontal_wrapped(|ui| match other {
                                C::RandomChance { probability } => {
                                    percent(ui, l.chance, probability)
                                }
                                C::RandomChanceWithLooting {
                                    base,
                                    per_level,
                                    max_level,
                                } => {
                                    percent(ui, l.chance, base);
                                    percent(ui, l.level, per_level);
                                    ui.label(l.limit);
                                    ui.add(DragValue::new(max_level));
                                }
                                C::MainHand { filter } | C::Tool { filter } => {
                                    self.filter(ui, filter, Slot::Condition(i))
                                }
                                C::Weather {
                                    raining,
                                    thundering,
                                } => {
                                    for (label, x) in [(l.rain, raining), (l.storm, thundering)] {
                                        ui.label(label);
                                        let states = [None, Some(true), Some(false)];
                                        *x = states[choice(
                                            ui,
                                            label,
                                            states.iter().position(|v| v == x).unwrap(),
                                            &l.tri,
                                        )];
                                    }
                                }
                                C::Time { period, min, max } => {
                                    let mut on = period.is_some();
                                    if ui.checkbox(&mut on, l.period).changed() {
                                        *period = on.then_some(24000)
                                    }
                                    if let Some(v) = period {
                                        ui.add(DragValue::new(v));
                                    }
                                    ui.label(l.bounds[0]);
                                    ui.add(DragValue::new(min));
                                    ui.label(l.bounds[1]);
                                    ui.add(DragValue::new(max));
                                }
                                C::DamageSourceTag { tag_id } => {
                                    field(ui, tag_id, "ID");
                                }
                                _ => (),
                            });
                        }
                    }
                });
            }
            if let Some(i) = remove {
                r.conditions.remove(i);
                *self.slot = None;
            }
        });
    }
    fn entry(&mut self, ui: &mut Ui, e: &mut E, key: Slot) {
        let l = self.l;
        ui.horizontal_wrapped(|ui| {
            let k = match e {
                E::Item { .. } => 0,
                E::Tag { .. } => 1,
                E::TableReference { .. } => 2,
                E::Empty => 3,
            };
            let n = choice(ui, "entry", k, &l.entry);
            if k != n {
                *self.slot = None;
                *e = match n {
                    0 => item(String::new()),
                    1 => E::Tag {
                        tag_id: String::new(),
                        expanded: false,
                    },
                    2 => E::TableReference {
                        table_id: String::new(),
                    },
                    _ => E::Empty,
                }
            }
            match e {
                E::Item {
                    id,
                    count,
                    chance,
                    looting_bonus,
                    ore_fortune,
                } => {
                    self.slot(ui, key, id);
                    field(ui, id, "ID");
                    range(ui, l.count, count);
                    let mut p = chance.unwrap_or(1.);
                    percent(ui, l.chance, &mut p);
                    if p != chance.unwrap_or(1.) {
                        *chance = (p < 1.).then_some(p)
                    }
                    optional_range(ui, l.bonuses[0], looting_bonus);
                    ui.checkbox(ore_fortune, l.bonuses[1]);
                }
                E::Tag { tag_id, expanded } => {
                    field(ui, tag_id, "ID");
                    ui.checkbox(expanded, l.expanded);
                }
                E::TableReference { table_id } => {
                    field(ui, table_id, "ID");
                }
                E::Empty => (),
            }
        });
    }
    fn actions(&mut self, ui: &mut Ui, r: &mut LootRule) {
        let l = self.l;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(l.actions);
            ui.horizontal_wrapped(|ui| {
                for (i, s) in l.action.iter().enumerate() {
                    if i >= 5 && r.mode != LootMode::DirectTable {
                        continue;
                    }
                    if ui.button(format!("+ {s}")).clicked() {
                        *self.slot = None;
                        let action = match i {
                            0 => A::AddEntry(item(String::new())),
                            1 => A::AddWeightedPool {
                                rolls: one(),
                                bonus_rolls: None,
                                entries: vec![WeightedLootEntry {
                                    entry: item(String::new()),
                                    weight: 1,
                                }],
                            },
                            2 => A::RemoveLoot {
                                filter: F::Id(String::new()),
                            },
                            3 => A::ReplaceLoot {
                                filter: F::Id(String::new()),
                                replacement: item(String::new()),
                                preserve_count: true,
                            },
                            4 => A::DropExperience { amount: one() },
                            5 => A::ClearTable,
                            6 => A::RemoveTag {
                                tag_id: String::new(),
                            },
                            _ => A::RemoveReference {
                                table_id: String::new(),
                            },
                        };
                        r.actions.push(action);
                    }
                }
            });
            let mut remove = None;
            for (i, a) in r.actions.iter_mut().enumerate() {
                ui.separator();
                ui.push_id(("action", i), |ui| {
                    let k = match a {
                        A::AddEntry(_) => 0,
                        A::AddWeightedPool { .. } => 1,
                        A::RemoveLoot { .. } => 2,
                        A::ReplaceLoot { .. } => 3,
                        A::DropExperience { .. } => 4,
                        A::ClearTable => 5,
                        A::RemoveTag { .. } => 6,
                        A::RemoveReference { .. } => 7,
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(l.action[k]);
                        if clear(ui) {
                            remove = Some(i)
                        }
                    });
                    match a {
                        A::AddEntry(e) => self.entry(ui, e, Slot::Entry(i, None)),
                        A::AddWeightedPool {
                            rolls,
                            bonus_rolls,
                            entries,
                        } => {
                            ui.horizontal_wrapped(|ui| {
                                range(ui, l.rolls, rolls);
                                optional_range(ui, l.bonus, bonus_rolls);
                            });
                            let total = entries
                                .iter()
                                .map(|e| e.weight.max(0) as f64)
                                .sum::<f64>()
                                .max(1.);
                            let mut del = None;
                            for (j, e) in entries.iter_mut().enumerate() {
                                ui.push_id(j, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(l.weight);
                                        ui.add(DragValue::new(&mut e.weight).range(1..=i32::MAX));
                                        ui.weak(format!("{:.2} %", 100. * e.weight as f64 / total));
                                        if clear(ui) {
                                            del = Some(j)
                                        }
                                    });
                                    self.entry(ui, &mut e.entry, Slot::Entry(i, Some(j)));
                                });
                            }
                            if let Some(j) = del {
                                entries.remove(j);
                                *self.slot = None;
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(l.plus_entry).clicked() {
                                    *self.slot = None;
                                    entries.push(WeightedLootEntry {
                                        entry: item(String::new()),
                                        weight: 1,
                                    })
                                }
                                if ui.button(l.empty).clicked() {
                                    entries.push(WeightedLootEntry {
                                        entry: E::Empty,
                                        weight: 1,
                                    })
                                }
                            });
                        }
                        A::RemoveLoot { filter } | A::ReplaceLoot { filter, .. } => {
                            ui.horizontal_wrapped(|ui| self.filter(ui, filter, Slot::Filter(i)));
                            if let A::ReplaceLoot {
                                replacement,
                                preserve_count,
                                ..
                            } = a
                            {
                                self.entry(ui, replacement, Slot::Entry(i, None));
                                ui.checkbox(preserve_count, l.preserve);
                            }
                        }
                        A::DropExperience { amount } => {
                            ui.horizontal_wrapped(|ui| range(ui, l.count, amount));
                        }
                        A::RemoveTag { tag_id: id } | A::RemoveReference { table_id: id } => {
                            field(ui, id, "ID");
                        }
                        A::ClearTable => (),
                    }
                });
            }
            if let Some(i) = remove {
                r.actions.remove(i);
                *self.slot = None;
            }
        });
    }
}
