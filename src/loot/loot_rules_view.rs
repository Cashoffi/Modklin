use crate::ui::mc_theme::mc_button;
use crate::{
    item_names,
    loot_tables::{self, EntryKind, ParsedTable},
    registry::Kind,
};
use std::collections::BTreeMap;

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
const ACCENT: Color32 = crate::design::ACCENT;
const LINE: Color32 = Color32::from_rgb(55, 59, 73);
fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, LINE))
        .corner_radius(8)
        .inner_margin(10)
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
fn segments(ui: &mut Ui, value: &mut bool, labels: &[&str; 2]) -> bool {
    let before = *value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        for (i, label) in labels.iter().enumerate() {
            crate::ui::mc_theme::choice(ui, value, i == 1, *label);
        }
    });
    before != *value
}
fn mode_choice(ui: &mut Ui, direct: bool, l: &LootText) -> bool {
    let mut value = direct;
    ComboBox::from_id_salt("mode")
        .selected_text(l.modes[direct as usize])
        .show_ui(ui, |ui| {
            for (i, mode) in l.modes.iter().enumerate() {
                ui.selectable_value(&mut value, i == 1, *mode)
                    .on_hover_text(l.mode_hints[i]);
            }
        })
        .response
        .on_hover_text(l.mode_hints[direct as usize]);
    value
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
    Native,
    Pool(usize),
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
        Some(Slot::Native) => (),
        Some(Slot::Pool(i)) => {
            if let Some(A::AddWeightedPool { entries, .. }) = rule.actions.get_mut(i) {
                entries.push(WeightedLootEntry {
                    entry: item(id),
                    weight: 1,
                })
            }
        }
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
fn resource<'a>(reg: &'a Registry, k: Kind, id: &str) -> Option<&'a crate::registry::Entry> {
    reg.entries
        .binary_search_by(|e| (e.kind, e.id.as_str()).cmp(&(k, id)))
        .ok()
        .map(|i| &reg.entries[i])
}
struct Goal {
    id: String,
    tab: usize,
    related: Option<String>,
    bridge: String,
}
impl Goal {
    fn name<'a>(&'a self, reg: &'a Registry, ru: bool) -> &'a str {
        resource(reg, Kind::LootTable, &self.id)
            .and_then(|e| e.names.display(ru))
            .or_else(|| {
                self.related
                    .as_deref()
                    .and_then(|id| resource(reg, Kind::Block, id)?.names.display(ru))
            })
            .or_else(|| (!self.bridge.is_empty()).then_some(self.bridge.as_str()))
            .unwrap_or_else(|| self.id.rsplit([':', '/']).next().unwrap_or(&self.id))
    }
    fn target(&self, direct: bool) -> T {
        if !direct && let Some(id) = &self.related {
            if self.tab == 0 {
                return T::Entity {
                    ids: vec![id.clone()],
                    tag: None,
                };
            }
            return T::Block {
                ids: vec![id.clone()],
                tag: None,
                regex: None,
            };
        }
        T::Table {
            ids: vec![self.id.clone()],
            regex: None,
            mod_id: None,
            loot_types: vec![],
        }
    }
}
fn catalog(
    reg: &Registry,
    regs: Option<&Registries>,
    local: &BTreeMap<String, String>,
) -> Vec<Goal> {
    use dump_registries::LootKind::*;
    let mut ids = BTreeMap::new();
    let mut names = BTreeMap::new();
    if let Some(data) = regs {
        for e in &data.entities {
            names.insert(e.id.as_str(), e.name.as_str());
        }
        for t in &data.loot_tables {
            ids.insert(
                t.id.clone(),
                match t.kind {
                    Entity => 0,
                    Block => 1,
                    Chest => 2,
                    _ => 3,
                },
            );
        }
    }
    if ids.is_empty() {
        for id in reg
            .entries
            .iter()
            .filter(|e| e.kind == Kind::LootTable)
            .map(|e| &e.id)
            .chain(local.keys())
        {
            ids.insert(id.clone(), loot_tables::classify(id) as usize);
        }
    }
    let mut rows: Vec<_> = ids
        .into_iter()
        .map(|(id, tab)| {
            let related = id.split_once(':').and_then(|(ns, path)| {
                let suffix = path.strip_prefix(*["entities/", "blocks/"].get(tab)?)?;
                // Variant tables (e.g. entities/sheep/black) have no unambiguous entity ID.
                if tab == 0
                    && suffix.contains('/')
                    && !names.contains_key(format!("{ns}:{suffix}").as_str())
                {
                    return None;
                }
                Some(format!("{ns}:{suffix}"))
            });
            let bridge = if tab == 0 {
                related
                    .as_deref()
                    .and_then(|s| names.get(s))
                    .copied()
                    .unwrap_or_default()
                    .into()
            } else {
                String::new()
            };
            Goal {
                id,
                tab,
                related,
                bridge,
            }
        })
        .collect();
    rows.sort_by_key(|g| g.tab);
    rows
}
fn exact_table(t: &T) -> Option<String> {
    let (ids, prefix) = match t {
        T::Entity { ids, tag: None } => (ids, "entities/"),
        T::Block {
            ids,
            tag: None,
            regex: None,
        } => (ids, "blocks/"),
        T::Table {
            ids,
            regex: None,
            mod_id: None,
            loot_types,
        } if loot_types.is_empty() => (ids, ""),
        _ => return None,
    };
    let [id] = ids.as_slice() else { return None };
    let (ns, path) = id.split_once(':')?;
    Some(format!("{ns}:{prefix}{path}"))
}
#[derive(Default)]
struct Native {
    id: String,
    rx: Option<Receiver<Option<ParsedTable>>>,
    table: Option<ParsedTable>,
}
impl Native {
    fn request(
        &mut self,
        goal: &Goal,
        root: &Path,
        assets: &Source,
        local: Option<&String>,
        reg: &Registry,
        ctx: &Context,
    ) {
        if self.id != goal.id {
            let (tx, rx) = mpsc::channel();
            let id = goal.id.clone();
            *self = Self {
                id: id.clone(),
                rx: Some(rx),
                table: None,
            };
            let local = local.cloned();
            let source = resource(reg, Kind::LootTable, &id).map(|e| e.source.clone());
            let root = root.to_owned();
            let assets = assets.clone();
            std::thread::spawn(move || {
                let parsed = loot_tables::load_table(
                    Some(&root),
                    &assets,
                    &id,
                    local.as_deref(),
                    source.as_deref(),
                )
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .and_then(|v| loot_tables::parse_table(&v));
                let _ = tx.send(parsed);
            });
        }
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(table) => {
                    self.table = table;
                    self.rx = None
                }
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(40)),
            }
        }
    }
}
fn row(ui: &mut Ui, title: &str, sub: &str, selected: bool, count: usize) -> bool {
    let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
    let p = ui.painter();
    if selected || res.hovered() {
        p.rect_filled(
            rect,
            6.,
            if selected {
                ACCENT.gamma_multiply(0.42)
            } else {
                LINE
            },
        );
    }
    let mut clip = rect.shrink(8.);
    if count > 0 {
        let center = rect.right_center() - vec2(18., 0.);
        p.circle_filled(center, 11., ACCENT);
        p.text(
            center,
            Align2::CENTER_CENTER,
            count,
            FontId::proportional(12.),
            Color32::WHITE,
        );
        clip.max.x -= 25.;
    }
    let p = p.with_clip_rect(clip.intersect(ui.clip_rect()));
    p.text(
        clip.min,
        Align2::LEFT_TOP,
        title,
        FontId::proportional(14.),
        Color32::WHITE,
    );
    p.text(
        clip.left_bottom(),
        Align2::LEFT_BOTTOM,
        sub,
        FontId::proportional(11.),
        Color32::LIGHT_GRAY,
    );
    res.on_hover_text(format!("{title}\n{sub}")).clicked()
}
type Loaded = (
    io::Result<LootPatchset>,
    Result<Option<Registries>, String>,
    BTreeMap<String, String>,
);
#[derive(Default)]
pub struct LootView {
    pub open: bool,
    root: PathBuf,
    loading: Option<Receiver<Loaded>>,
    saving: Option<Receiver<io::Result<()>>>,
    project: LootPatchset,
    baseline: LootPatchset,
    regs: Option<Registries>,
    load_failed: bool,
    error: Option<String>,
    saved: bool,
    selected: Option<usize>,
    query: String,
    status: usize,
    goal: Option<usize>,
    direct: bool,
    catalog: Vec<Goal>,
    index: BTreeMap<String, usize>,
    local: BTreeMap<String, String>,
    native: Native,
    reg_key: Option<(usize, usize)>,
    footer_height: f32,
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
            let _ = tx.send((
                LootPatchset::load(&root),
                dump_registries::load(&root),
                loot_tables::local_overrides(&root),
            ));
        });
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.loading
            && let Ok((project, regs, local)) = rx.try_recv()
        {
            self.loading = None;
            self.local = local;
            match regs {
                Ok(data) => self.regs = data,
                Err(e) => self.error = Some(e),
            }
            match project {
                Ok(p) => {
                    self.baseline = p.clone();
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
            if self.saved {
                self.baseline = self.project.clone();
            }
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
    }
    fn focus(&mut self, goal: Option<usize>, rule: Option<usize>) {
        self.goal = goal;
        self.select(rule);
        self.direct = false;
    }
    fn list(&mut self, ui: &mut Ui, t: &Text, reg: &Registry) {
        let l = &t.loot;
        let mut edits: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut general = vec![];
        for (i, r) in self.project.rules.iter().enumerate() {
            if let Some(id) = exact_table(&r.target).filter(|id| self.index.contains_key(id)) {
                edits.entry(id).or_default().push(i);
            } else {
                general.push(i)
            }
        }
        let count = edits.len() + general.len();
        ui.add(
            TextEdit::singleline(&mut self.query)
                .desired_width(f32::INFINITY)
                .hint_text(l.find),
        );
        ui.horizontal_wrapped(|ui| {
            for (i, label) in l.tabs.iter().enumerate() {
                let label = if i == 4 {
                    format!("{label} ({count})")
                } else {
                    label.to_string()
                };
                if crate::ui::mc_theme::choice(ui, &mut self.status, i, label).changed() {
                    self.focus(None, None);
                    self.query.clear();
                }
            }
        });
        if self.status == 5 {
            ui.menu_button(l.new_rule, |ui| {
                for (i, label) in l.starters.iter().enumerate() {
                    if ui.add(mc_button(*label)).clicked() {
                        self.goal = None;
                        self.append(LootRule {
                            id: String::new(),
                            name: label.to_string(),
                            enabled: true,
                            mode: LootMode::Modifier,
                            target: target(i),
                            conditions: vec![],
                            native_count: 0,
                            actions: vec![],
                        });
                        ui.close();
                    }
                }
            });
        }
        let q = item_names::normalize(&self.query);
        let mut rows = vec![];
        for (i, g) in self.catalog.iter().enumerate() {
            if self.status != g.tab && !(self.status == 4 && edits.contains_key(&g.id)) {
                continue;
            }
            if !q.is_empty()
                && !g.id.contains(&q)
                && !item_names::normalize(&g.bridge).contains(&q)
                && ![true, false]
                    .iter()
                    .any(|ru| item_names::normalize(g.name(reg, *ru)).contains(&q))
                && !g.related.as_ref().is_some_and(|id| id.contains(&q))
            {
                continue;
            }
            rows.push((Some(i), edits.get(&g.id).map(|v| v[0])));
        }
        if self.status >= 4 {
            for i in general {
                let r = &self.project.rules[i];
                if q.is_empty()
                    || item_names::normalize(&format!("{} {:?}", r.name, r.target)).contains(&q)
                {
                    rows.push((None, Some(i)))
                }
            }
        }
        if self.goal.is_none()
            && self.selected.is_none()
            && let Some(&(g, r)) = rows.first()
        {
            self.focus(g, r)
        }
        if rows.is_empty() {
            ui.weak(if self.status == 5 {
                l.choose
            } else {
                l.no_rows
            });
        }
        ScrollArea::vertical()
            .id_salt(("goals", self.status, &q))
            .auto_shrink([false, false])
            .show_rows(ui, 48., rows.len(), |ui, range| {
                for &(g, r) in &rows[range] {
                    let clicked = if let Some(i) = g {
                        let goal = &self.catalog[i];
                        let (ns, path) = goal.id.split_once(':').unwrap_or(("", &goal.id));
                        let active = edits
                            .get(&goal.id)
                            .into_iter()
                            .flatten()
                            .filter(|&&j| self.project.rules[j].enabled)
                            .count();
                        row(
                            ui,
                            goal.name(reg, t.russian),
                            &format!("{path}, {ns}"),
                            self.goal == g,
                            active,
                        )
                    } else {
                        let rule = &self.project.rules[r.unwrap()];
                        row(
                            ui,
                            &rule.name,
                            l.targets[kind(&rule.target)],
                            self.goal.is_none() && self.selected == r,
                            rule.enabled as usize,
                        )
                    };
                    if clicked {
                        self.focus(g, r)
                    }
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
        let title = if view.profile.ct() {
            l.title.replace("LootJS", "CraftTweaker")
        } else {
            l.title.into()
        };
        let (close, save) = crate::config_editor::editor_header(
            ui,
            t,
            &title,
            self.project != self.baseline,
            mode.writable && !self.load_failed && self.loading.is_none() && self.saving.is_none(),
            l.save,
        );
        ui.horizontal_wrapped(|ui| {
            if view.profile.capabilities.supports_loot_scripts
                && !view.profile.ct()
                && !view.profile.disabled()
                && !crate::recipe_export::installed(files, "lootjs")
            {
                ui.colored_label(ui.visuals().warn_fg_color, l.missing_lootjs);
            }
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
        ui.add_space(6.);
        let previous = self.saved.then(|| (self.project.clone(), self.version));
        let mut visible = vec![];
        let empty = Registry::default();
        let reg = registry.unwrap_or(&empty);
        let area = ui.available_rect_before_wrap();
        let left = (area.width() * 0.22).clamp(260., 300.);
        let right = (area.width() * 0.26).clamp(176., 385.);
        let mut a =
            crate::config_editor::pane(ui, "loot_left", area.with_max_x(area.left() + left));
        let mut b = crate::config_editor::pane(
            ui,
            "loot_center",
            area.with_min_x(area.left() + left + 10.)
                .with_max_x(area.right() - right - 10.),
        );
        let mut c =
            crate::config_editor::pane(ui, "loot_right", area.with_min_x(area.right() - right));
        let key = (reg.entries.as_ptr() as usize, reg.entries.len());
        if self.reg_key != Some(key) {
            self.reg_key = Some(key);
            let old = self.goal.map(|i| self.catalog[i].id.clone());
            self.catalog = catalog(reg, self.regs.as_ref(), &self.local);
            self.index = self
                .catalog
                .iter()
                .enumerate()
                .map(|(i, g)| (g.id.clone(), i))
                .collect();
            self.native = Native::default();
            if let Some(id) = old {
                self.goal = self.index.get(&id).copied();
            }
            if self.goal.is_none() && self.selected.is_none() {
                self.status = self.catalog.first().map_or(5, |g| g.tab);
            }
        }
        self.list(&mut a, t, reg);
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
            enabled: self.selected.is_some() || self.goal.is_some(),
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
        let picked = result.picked.map(|e| e.id.clone());
        let max_footer = b.available_height() * 0.43;
        let footer = self.footer_height.max(90.).min(max_footer);
        let body_height = (b.available_height() - footer - b.spacing().item_spacing.y).max(0.);
        ScrollArea::vertical()
            .id_salt((
                "loot_form",
                self.goal,
                self.selected.filter(|_| self.goal.is_none()),
            ))
            .auto_shrink([false, false])
            .max_height(body_height)
            .show(&mut b, |ui| {
                ui.spacing_mut().item_spacing = vec2(6., 6.);
                if let Some(idx) = self.goal {
                    let goal = &self.catalog[idx];
                    self.native.request(
                        goal,
                        &self.root,
                        assets,
                        self.local.get(&goal.id),
                        reg,
                        ui.ctx(),
                    );
                    let matches: Vec<_> = self
                        .project
                        .rules
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| exact_table(&r.target).as_ref() == Some(&goal.id))
                        .map(|(i, _)| i)
                        .collect();
                    if self.selected.is_none() && !matches.is_empty() {
                        self.selected = matches.first().copied();
                    }
                    let mut reset = false;
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.heading(goal.name(reg, t.russian));
                        ui.horizontal_wrapped(|ui| {
                            for id in std::iter::once(&goal.id).chain(goal.related.iter()) {
                                if ui.button(RichText::new(id).monospace()).clicked() {
                                    ui.ctx().copy_text(id.clone())
                                }
                            }
                        });
                        if matches.len() > 1 {
                            ui.horizontal_wrapped(|ui| {
                                for &i in &matches {
                                    if ui
                                        .selectable_value(
                                            &mut self.selected,
                                            Some(i),
                                            &self.project.rules[i].name,
                                        )
                                        .changed()
                                    {
                                        self.slot = None;
                                    }
                                }
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            if let Some(i) = self.selected {
                                let r = &mut self.project.rules[i];
                                ui.checkbox(&mut r.enabled, l.statuses[1]);
                                self.direct = r.mode == LootMode::DirectTable;
                            }
                            let next = mode_choice(ui, self.direct, l);
                            if self.direct != next {
                                self.direct = next;
                                if let Some(i) = self.selected {
                                    let r = &mut self.project.rules[i];
                                    r.target = goal.target(next);
                                    r.mode = if next {
                                        LootMode::DirectTable
                                    } else {
                                        LootMode::Modifier
                                    };
                                }
                            }
                            if !matches.is_empty() {
                                reset = ui.add(mc_button(l.reset)).clicked();
                            }
                        });
                    });
                    if reset {
                        for i in matches.into_iter().rev() {
                            self.project.rules.remove(i);
                        }
                        self.select(None);
                        return;
                    }
                }
                let mut draft = self.goal.map(|i| {
                    let goal = &self.catalog[i];
                    LootRule {
                        id: String::new(),
                        name: goal.name(reg, t.russian).into(),
                        enabled: true,
                        mode: if self.direct {
                            LootMode::DirectTable
                        } else {
                            LootMode::Modifier
                        },
                        target: goal.target(self.direct),
                        conditions: vec![],
                        native_count: 0,
                        actions: vec![],
                    }
                });
                let mut duplicate = false;
                let mut delete = false;
                if let Some(r) = self
                    .selected
                    .map(|i| &mut self.project.rules[i])
                    .or(draft.as_mut())
                {
                    if let Some(id) = picked {
                        let slot = self.slot;
                        pick(r, slot, id);
                        if !matches!(slot, Some(Slot::Pool(_))) {
                            self.slot = None
                        }
                    }
                    let had_edits = !r.actions.is_empty() || !r.conditions.is_empty();
                    let mut form = Form {
                        target_kind: kind(&r.target),
                        l,
                        regs: self.regs.as_ref(),
                        slot: &mut self.slot,
                        view,
                        visible: &mut visible,
                        reg,
                        russian: t.russian,
                    };
                    if self.goal.is_some() {
                        form.native(ui, r, &self.native);
                    } else {
                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(l.target);
                                ui.checkbox(&mut r.enabled, l.statuses[1]);
                                duplicate = ui.add(mc_button(l.duplicate)).clicked();
                                delete = ui.add(mc_button(l.remove).red()).clicked();
                            });
                            ui.add(
                                TextEdit::singleline(&mut r.name)
                                    .hint_text(l.name)
                                    .desired_width(f32::INFINITY),
                            );
                            form.target(ui, r);
                            form.target_kind = kind(&r.target);
                        });
                    }
                    form.conditions(ui, r);
                    form.actions(ui, r, self.goal.and(self.native.table.as_ref()));
                    delete |= self.goal.is_some()
                        && had_edits
                        && r.actions.is_empty()
                        && r.conditions.is_empty();
                } else {
                    ui.weak(if self.status == 5 {
                        l.choose
                    } else {
                        l.no_rows
                    });
                }
                if let Some(i) = self.selected {
                    if duplicate {
                        let mut copy = self.project.rules[i].clone();
                        copy.name.push_str(" (2)");
                        self.append(copy)
                    } else if delete {
                        self.project.rules.remove(i);
                        self.select(None);
                    }
                } else if let Some(r) = draft
                    && (!r.actions.is_empty() || !r.conditions.is_empty())
                {
                    let slot = self.slot;
                    self.append(r);
                    self.slot = slot;
                }
            });
        let bottom = ScrollArea::vertical()
            .id_salt("loot_footer")
            .max_height(max_footer)
            .auto_shrink([false, true])
            .show(&mut b, |ui| {
                self.preview(ui, t, view.profile, mode.writable, save);
            });
        let measured = bottom.content_size.y.min(max_footer);
        if (measured - self.footer_height).abs() > 0.5 {
            self.footer_height = measured;
            ui.ctx().request_repaint();
        }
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
        save: bool,
    ) {
        let l = &t.loot;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(l.preview);
                if profile.ct() {
                    ui.monospace("loot.zs");
                    if profile.capabilities.requires_loottweaker {
                        ui.weak(t.loot_warning("Requires LootTweaker"));
                    }
                    return;
                }
                if profile.disabled() || profile.legacy_js() {
                    return;
                }
                for (v, name) in [
                    (None, l.auto),
                    (Some(Version::V3), "LootJS 3 (1.21+)"),
                    (Some(Version::V2), "LootJS 2 (1.20.1)"),
                ] {
                    crate::ui::mc_theme::choice(ui, &mut self.version, v, name);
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
            CollapsingHeader::new(l.code)
                .default_open(true)
                .show(ui, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgb(17, 19, 25))
                        .inner_margin(7)
                        .corner_radius(5)
                        .show(ui, |ui| {
                            ScrollArea::both()
                                .id_salt("loot_code")
                                .max_height(110.)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.add(
                                        Label::new(RichText::new(&out.script).monospace())
                                            .extend()
                                            .selectable(true),
                                    );
                                });
                        });
                });
            ui.horizontal_wrapped(|ui| {
                if ui.add(mc_button(l.copy)).clicked() {
                    ui.ctx().copy_text(out.script.clone())
                }
                if save {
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
    target_kind: usize,
    russian: bool,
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
    if !label.is_empty() {
        ui.label(label);
    }
    ui.add(DragValue::new(&mut r.min).range(0..=i32::MAX));
    ui.label("..");
    ui.add(DragValue::new(&mut r.max).range(0..=i32::MAX));
}
fn optional_range(ui: &mut Ui, label: &str, r: &mut Option<NumberRange>, hint: &str) {
    let mut on = r.is_some();
    if ui.checkbox(&mut on, label).on_hover_text(hint).changed() {
        *r = on.then(one)
    }
    if let Some(r) = r {
        range(ui, "", r)
    }
}
fn percent(ui: &mut Ui, label: &str, x: &mut f64) {
    if !label.is_empty() {
        ui.label(label);
    }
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
    fn native_item(
        &mut self,
        ui: &mut Ui,
        r: &mut LootRule,
        id: &str,
        original: NumberRange,
        base: f64,
        shared: bool,
    ) {
        let l = self.l;
        let span = r.native_range(id);
        let removed = span.len() == 1 && matches!(r.actions[span.start], A::RemoveLoot { .. });
        let modified = !span.is_empty() && !removed;
        let mut count = original.clone();
        let mut probability = base;
        let mut replacement = None;
        match &r.actions[span.clone()] {
            [
                A::RemoveLoot { .. },
                A::AddEntry(E::Item {
                    count: c, chance, ..
                }),
            ] => {
                count = c.clone();
                probability = chance.unwrap_or(1.);
            }
            [
                A::ReplaceLoot {
                    replacement:
                        E::Item {
                            id,
                            count: c,
                            chance,
                            ..
                        },
                    preserve_count,
                    ..
                },
            ] => {
                count = c.clone();
                probability = chance.unwrap_or(1.);
                replacement = Some((id.clone(), *preserve_count));
            }
            _ => (),
        }
        let mut reset = false;
        let mut remove = false;
        let mut swap = false;
        let mut changed = false;
        Frame::new()
            .inner_margin(4)
            .corner_radius(6)
            .stroke(Stroke::new(
                1_f32,
                if modified {
                    ACCENT
                } else {
                    Color32::TRANSPARENT
                },
            ))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some((new_id, preserve)) = &mut replacement {
                    changed |=
                        self.replacement_pair(ui, span.start, &mut id.to_owned(), new_id, true);
                    changed |= ui
                        .checkbox(preserve, l.preserve)
                        .on_hover_text(l.preserve_hint)
                        .changed();
                }
                ui.horizontal_wrapped(|ui| {
                    if replacement.is_none() {
                        self.slot(ui, Slot::Native, id);
                        let name = resource(self.reg, Kind::Item, id)
                            .map_or(id, |e| e.display_name(self.russian));
                        let label = RichText::new(name);
                        ui.label(if removed {
                            label.weak().strikethrough()
                        } else {
                            label
                        })
                        .on_hover_text(id);
                        if removed {
                            ui.weak(l.removed);
                        }
                    }
                    if !removed {
                        ui.horizontal(|ui| {
                            ui.label(l.count);
                            let min = ui
                                .add(DragValue::new(&mut count.min).range(0..=i32::MAX))
                                .changed();
                            ui.label("–");
                            let max = ui
                                .add(DragValue::new(&mut count.max).range(0..=i32::MAX))
                                .changed();
                            if min || max {
                                if min {
                                    count.max = count.max.max(count.min)
                                } else {
                                    count.min = count.min.min(count.max)
                                }
                                if let Some((_, preserve)) = &mut replacement {
                                    *preserve = false
                                }
                                changed = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            let old = probability;
                            percent(ui, l.chance, &mut probability);
                            changed |= old != probability;
                        });
                    }
                    remove = ui
                        .add(if removed {
                            mc_button(l.undo)
                        } else {
                            mc_button(l.exclude).red()
                        })
                        .clicked();
                    if !removed && replacement.is_none() && r.mode == LootMode::Modifier {
                        swap = ui.add(mc_button(l.swap)).clicked();
                    }
                    if modified {
                        ui.colored_label(Color32::LIGHT_BLUE, l.modified);
                        reset = ui.add(mc_button(l.row_reset)).clicked();
                    }
                });
                if shared {
                    ui.weak(l.shared_id);
                }
            });
        if !(reset || remove || swap || changed) {
            return;
        }
        let filter = F::Id(id.into());
        let actions = if reset || (remove && removed) {
            vec![]
        } else if remove {
            vec![A::RemoveLoot { filter }]
        } else {
            if swap {
                replacement = Some((String::new(), !modified));
                if !modified {
                    probability = 1.;
                }
            }
            let entry = |id: String| E::Item {
                id,
                count: count.clone(),
                chance: (probability < 1.).then_some(probability),
                looting_bonus: None,
                ore_fortune: false,
            };
            if let Some((new_id, preserve_count)) = replacement {
                vec![A::ReplaceLoot {
                    filter,
                    replacement: entry(new_id),
                    preserve_count,
                }]
            } else if count == original && (probability - base).abs() < 1e-10 {
                vec![]
            } else {
                vec![A::RemoveLoot { filter }, A::AddEntry(entry(id.into()))]
            }
        };
        if swap {
            *self.slot = Some(Slot::Entry(span.start, None));
        } else if span.len() != actions.len() || remove || reset {
            *self.slot = None;
        }
        r.set_native(span, actions);
    }
    fn native(&mut self, ui: &mut Ui, r: &mut LootRule, data: &Native) {
        let l = self.l;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            CollapsingHeader::new(l.native)
                .default_open(true)
                .show(ui, |ui| {
                    if data.rx.is_some() {
                        ui.spinner();
                        return;
                    }
                    let Some(table) = &data.table else {
                        ui.weak(l.unknown);
                        return;
                    };
                    if table.pools.is_empty() {
                        ui.weak(l.entry[3]);
                    }
                    let mut occurrences = BTreeMap::new();
                    for entry in table.pools.iter().flat_map(|p| &p.entries) {
                        if let EntryKind::Item(id) = &entry.kind {
                            *occurrences.entry(id.as_str()).or_insert(0usize) += 1;
                        }
                    }
                    for (i, pool) in table.pools.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("#{}", i + 1));
                            ui.weak(format!(
                                "{} {}–{}   {} {:.1} %",
                                l.rolls, pool.rolls_min, pool.rolls_max, l.chance, pool.chance_pct
                            ));
                        });
                        let total = pool.entries.iter().map(|e| e.weight as f64).sum::<f64>();
                        for (j, e) in pool.entries.iter().enumerate() {
                            let share = e.weight as f64 / total;
                            if let EntryKind::Item(id) = &e.kind {
                                let original = NumberRange {
                                    min: e.count_min.clamp(0, i32::MAX as i64) as i32,
                                    max: e.count_max.clamp(0, i32::MAX as i64) as i32,
                                };
                                ui.push_id((&data.id, i, j), |ui| {
                                    self.native_item(
                                        ui,
                                        r,
                                        id,
                                        original,
                                        share * pool.chance_pct / 100.,
                                        occurrences[id.as_str()] > 1,
                                    )
                                });
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    match &e.kind {
                                        EntryKind::Empty => ui.weak(l.entry[3]),
                                        EntryKind::Tag(tag) => ui.label(format!("#{tag}")),
                                        EntryKind::Other(s) => ui.weak(s),
                                        _ => unreachable!(),
                                    };
                                    ui.weak(format!("{} {}–{}", l.count, e.count_min, e.count_max));
                                    ui.colored_label(
                                        Color32::LIGHT_BLUE,
                                        format!("{:.1} %", share * 100.),
                                    )
                                    .on_hover_text(l.share);
                                });
                            }
                        }
                        ui.separator();
                    }
                });
        });
    }

    fn item_field(&mut self, ui: &mut Ui, key: Slot, id: &mut String, width: f32) -> bool {
        let width = width.min(ui.max_rect().width()).max(120.);
        ui.allocate_ui_with_layout(
            vec2(width, 36.),
            Layout::left_to_right(Align::Center),
            |ui| {
                self.slot(ui, key, id);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    if !id.is_empty() {
                        let name = resource(self.reg, Kind::Item, id)
                            .or_else(|| resource(self.reg, Kind::Block, id))
                            .and_then(|e| e.names.display(self.russian))
                            .unwrap_or_else(|| {
                                id.split_once(':').map_or(id.as_str(), |(_, path)| path)
                            });
                        ui.add(Label::new(RichText::new(name).size(15.).strong()).truncate())
                            .on_hover_text(name);
                    }
                    let filled = !id.is_empty();
                    let mut edit = TextEdit::singleline(id)
                        .id_salt("item_id")
                        .hint_text(self.l.item_hint)
                        .desired_width(ui.available_width());
                    if filled {
                        edit = edit
                            .font(TextStyle::Small)
                            .text_color(ui.visuals().weak_text_color())
                            .frame(false);
                    }
                    ui.add(edit).on_hover_text(self.l.item_hint).changed()
                })
                .inner
            },
        )
        .inner
    }
    fn replacement_pair(
        &mut self,
        ui: &mut Ui,
        i: usize,
        from: &mut String,
        to: &mut String,
        readonly: bool,
    ) -> bool {
        let l = self.l;
        let width = ui.available_width();
        let stacked = width < 530.;
        let col = if stacked { width } else { (width - 40.) / 2. };
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (j, id) in [from, to].into_iter().enumerate() {
                if j == 1 && !stacked {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                    design::paint_chevron(ui.painter(), rect, true, Color32::LIGHT_GRAY);
                }
                ui.allocate_ui_with_layout(vec2(col, 58.), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    ui.strong(l.replace_labels[j]);
                    if j == 0 && readonly {
                        ui.horizontal(|ui| {
                            self.slot(ui, Slot::Native, id);
                            ui.vertical(|ui| {
                                ui.strong(
                                    resource(self.reg, Kind::Item, id)
                                        .map_or(id.as_str(), |e| e.display_name(self.russian)),
                                );
                                ui.small(id.as_str());
                            });
                        });
                    } else {
                        let key = if j == 0 {
                            Slot::Filter(i)
                        } else {
                            Slot::Entry(i, None)
                        };
                        changed |= self.item_field(ui, key, id, col);
                    }
                });
            }
        });
        changed
    }
    fn slot(&mut self, ui: &mut Ui, key: Slot, id: &str) {
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::splat(32.),
            if key == Slot::Native {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let active = *self.slot == Some(key);
        if key != Slot::Native {
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, self.l.slot));
        }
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
                if active {
                    ACCENT
                } else {
                    Color32::from_gray(100)
                },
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
                let src = resource(self.reg, Kind::Item, id)
                    .or_else(|| resource(self.reg, Kind::Block, id))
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
            submit |= ui.add(mc_button(self.l.add).emerald()).clicked();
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
        if mode_choice(ui, direct, l) != direct {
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
                        mc_button(*s).selected(kind(&r.target) == i),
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
    fn filter(&mut self, ui: &mut Ui, f: &mut F, key: Slot, remove: bool) {
        let l = self.l;
        let mut neg = matches!(f, F::Not(_));
        if segments(
            ui,
            &mut neg,
            if remove {
                &l.remove_modes
            } else {
                &l.match_modes
            },
        ) {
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
                self.item_field(ui, key, id, 320.);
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
                        if ui.add(mc_button(*s)).clicked() {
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
                            if i == 6 || i == 7 {
                                *self.slot = Some(Slot::Condition(r.conditions.len()));
                            }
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
                ui.push_id(("condition", i), |ui| {
                    Frame::new()
                        .fill(LINE)
                        .corner_radius(8)
                        .inner_margin(5)
                        .show(ui, |ui| {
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
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 9.;
                                segments(ui, &mut c.negate, &l.when);
                                ui.label(l.condition[k]);
                                if let C::RandomChance { probability } = &mut c.condition {
                                    percent(ui, "", probability);
                                }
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
                                C::RandomChance { .. } | C::KilledByPlayer => (),
                                other => {
                                    ui.horizontal_wrapped(|ui| match other {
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
                                            self.filter(ui, filter, Slot::Condition(i), false)
                                        }
                                        C::Weather {
                                            raining,
                                            thundering,
                                        } => {
                                            for (label, x) in
                                                [(l.rain, raining), (l.storm, thundering)]
                                            {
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
                E::Item { id, .. } => {
                    self.item_field(ui, key, id, 320.);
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
        if let E::Item {
            count,
            chance,
            looting_bonus,
            ore_fortune,
            ..
        } = e
        {
            ui.horizontal_wrapped(|ui| {
                ui.horizontal(|ui| range(ui, l.count, count));
                let mut p = chance.unwrap_or(1.);
                ui.horizontal(|ui| percent(ui, l.chance, &mut p));
                if p != chance.unwrap_or(1.) {
                    *chance = (p < 1.).then_some(p)
                }
                if self.target_kind != 1 {
                    optional_range(ui, l.bonuses[0], looting_bonus, l.bonus_hints[0]);
                }
                if self.target_kind != 0 {
                    ui.checkbox(ore_fortune, l.bonuses[1])
                        .on_hover_text(l.bonus_hints[1]);
                }
            });
        }
    }
    fn action(&mut self, ui: &mut Ui, i: usize, a: &mut A) {
        let l = self.l;
        match a {
            A::AddEntry(e) => self.entry(ui, e, Slot::Entry(i, None)),
            A::AddWeightedPool {
                rolls,
                bonus_rolls,
                entries,
            } => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(l.rolls).on_hover_text(l.rolls_hint);
                    range(ui, "", rolls);
                    optional_range(ui, l.bonus, bonus_rolls, l.extra_rolls_hint);
                });
                let total = entries
                    .iter()
                    .map(|e| e.weight.max(0) as f64)
                    .sum::<f64>()
                    .max(1.);
                let mut del = None;
                for (j, e) in entries.iter_mut().enumerate() {
                    ui.push_id(j, |ui| {
                        let simple = ui
                            .horizontal_wrapped(|ui| {
                                let simple = match &mut e.entry {
                                    E::Item {
                                        id,
                                        count,
                                        chance: None,
                                        looting_bonus: None,
                                        ore_fortune: false,
                                    } if !id.is_empty() => {
                                        self.item_field(ui, Slot::Entry(i, Some(j)), id, 210.);
                                        range(ui, l.count, count);
                                        true
                                    }
                                    E::Empty => {
                                        ui.weak(l.entry[3]);
                                        true
                                    }
                                    _ => false,
                                };
                                ui.label(l.weight).on_hover_text(l.weight_hint);
                                ui.add(DragValue::new(&mut e.weight).range(1..=i32::MAX));
                                ui.colored_label(
                                    Color32::LIGHT_BLUE,
                                    format!("{:.2} %", 100. * e.weight as f64 / total),
                                );
                                if clear(ui) {
                                    del = Some(j)
                                }
                                if simple {
                                    ui.menu_button(l.advanced, |ui| {
                                        ui.set_max_width(360.);
                                        self.entry(ui, &mut e.entry, Slot::Entry(i, Some(j)));
                                    });
                                }
                                simple
                            })
                            .inner;
                        if !simple {
                            self.entry(ui, &mut e.entry, Slot::Entry(i, Some(j)));
                        }
                    });
                }
                if let Some(j) = del {
                    entries.remove(j);
                    *self.slot = None;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add(mc_button(l.plus_entry)).clicked() {
                        *self.slot = Some(Slot::Entry(i, Some(entries.len())));
                        entries.push(WeightedLootEntry {
                            entry: item(String::new()),
                            weight: 1,
                        })
                    }
                    if ui.add(mc_button(l.empty)).clicked() {
                        entries.push(WeightedLootEntry {
                            entry: E::Empty,
                            weight: 1,
                        })
                    }
                });
            }
            A::RemoveLoot { filter } => {
                ui.horizontal_wrapped(|ui| self.filter(ui, filter, Slot::Filter(i), true));
            }
            A::ReplaceLoot {
                filter,
                replacement,
                preserve_count,
            } => {
                if let (F::Id(from), E::Item { id: to, .. }) = (&mut *filter, &mut *replacement) {
                    self.replacement_pair(ui, i, from, to, false);
                    ui.checkbox(preserve_count, l.preserve)
                        .on_hover_text(l.preserve_hint);
                    ui.collapsing(l.advanced, |ui| {
                        ui.horizontal_wrapped(|ui| self.filter(ui, filter, Slot::Filter(i), false));
                        self.entry(ui, replacement, Slot::Entry(i, None));
                    });
                } else {
                    ui.strong(l.replace_labels[0]);
                    ui.horizontal_wrapped(|ui| self.filter(ui, filter, Slot::Filter(i), false));
                    ui.strong(l.replace_labels[1]);
                    self.entry(ui, replacement, Slot::Entry(i, None));
                    ui.checkbox(preserve_count, l.preserve)
                        .on_hover_text(l.preserve_hint);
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
    }
    fn actions(&mut self, ui: &mut Ui, r: &mut LootRule, table: Option<&ParsedTable>) {
        let l = self.l;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(l.actions);
            ui.horizontal_wrapped(|ui| {
                for (i, s) in l.action.iter().enumerate() {
                    if (i >= 5 && r.mode != LootMode::DirectTable)
                        || (matches!(i, 3 | 4) && r.mode == LootMode::DirectTable)
                    {
                        continue;
                    }
                    let button = if matches!(i, 2 | 3) {
                        ui.add(mc_button(l.filter_buttons[i - 2]))
                            .on_hover_text(l.filter_hint)
                    } else {
                        ui.add(mc_button(&format!("+ {s}")).emerald())
                    };
                    if button.clicked() {
                        let action = match i {
                            0 => A::AddEntry(item(String::new())),
                            1 => A::AddWeightedPool {
                                rolls: one(),
                                bonus_rolls: None,
                                entries: vec![],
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
                        let idx = r.actions.len();
                        *self.slot = match i {
                            0 => Some(Slot::Entry(idx, None)),
                            1 => Some(Slot::Pool(idx)),
                            2 | 3 => Some(Slot::Filter(idx)),
                            _ => None,
                        };
                        r.actions.push(action);
                    }
                }
            });
            let mut remove = None;
            let mut hidden = std::collections::BTreeSet::new();
            if r.native_count > 0
                && let Some(table) = table
            {
                for e in table.pools.iter().flat_map(|p| &p.entries) {
                    if let EntryKind::Item(id) = &e.kind {
                        hidden.extend(r.native_range(id));
                    }
                }
            }
            for (i, a) in r.actions.iter_mut().enumerate() {
                if hidden.contains(&i) {
                    continue;
                }
                ui.separator();
                ui.push_id(("action", i), |ui| {
                    let active = *self.slot == Some(Slot::Pool(i));
                    let panel = ui
                        .scope_builder(UiBuilder::new().sense(Sense::click()), |ui| {
                            card()
                                .fill(Color32::from_rgb(34, 37, 46))
                                .stroke(Stroke::new(
                                    if active { 2_f32 } else { 1_f32 },
                                    if active { ACCENT } else { LINE },
                                ))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing = vec2(8., 9.);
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
                                        if k == 1 {
                                            if ui
                                                .add(
                                                    Label::new(RichText::new(l.action[k]).strong())
                                                        .sense(Sense::click()),
                                                )
                                                .clicked()
                                            {
                                                *self.slot = (!active).then_some(Slot::Pool(i));
                                            }
                                            if active {
                                                Frame::new()
                                                    .fill(ACCENT.gamma_multiply(0.25))
                                                    .corner_radius(6)
                                                    .inner_margin(Margin::symmetric(7, 3))
                                                    .show(ui, |ui| {
                                                        ui.small(l.active_pool);
                                                    });
                                            }
                                        } else {
                                            ui.strong(l.action[k]);
                                        }
                                        if clear(ui) {
                                            remove = Some(i)
                                        }
                                    });
                                    self.action(ui, i, a);
                                })
                        })
                        .response;
                    if matches!(a, A::AddWeightedPool { .. }) && panel.clicked() {
                        *self.slot = Some(Slot::Pool(i));
                    }
                });
            }
            if let Some(i) = remove {
                if i < r.native_count {
                    r.native_count -= 1;
                }
                r.actions.remove(i);
                *self.slot = None;
            }
        });
    }
}
