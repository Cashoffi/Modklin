use super::{Availability, ItemPickerWidget, ProjectFile, RecipeView, Registry, Source};
use crate::ui::mc_theme::mc_button;
use crate::{
    design,
    dump_registries::Registries,
    item_names,
    locale::{Text, WorldgenText as Labels},
    project::Project,
    registry::Kind,
    worldgen_export::{
        self as pack, WorldgenBackendKind as Backend, WorldgenExportWarning as Warning,
    },
    worldgen_rules::*,
};
use MobSpawnAction as M;
use OreGenAction as O;
use eframe::egui::*;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};

const ACCENT: Color32 = crate::design::ACCENT;
const AMBER: Color32 = Color32::from_rgb(255, 205, 112);
const OVER: &str = "minecraft:is_overworld";
fn card() -> Frame {
    Frame::new()
        .fill(design::BG_CARD)
        .stroke(Stroke::new(1_f32, Color32::from_rgb(55, 59, 73)))
        .corner_radius(8)
        .inner_margin(9)
}
fn primary(label: &str) -> crate::ui::mc_theme::McButton<'_> {
    mc_button(label).emerald()
}
fn clear(ui: &mut Ui) -> bool {
    design::small_icon_button(ui, true, design::paint_clear).clicked()
}
fn field(ui: &mut Ui, s: &mut String, hint: &str) -> Response {
    ui.add(
        TextEdit::singleline(s)
            .desired_width((ui.available_width() - 20.).max(1.))
            .hint_text(hint),
    )
}
fn scope() -> BiomeSelector {
    BiomeSelector::Tag(format!("#{OVER}"))
}
fn child(ui: &mut Ui, id: &str, rect: Rect) -> Ui {
    let mut c = crate::config_editor::pane(ui, id, rect);
    c.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
    c
}

#[derive(Default)]
struct Browser {
    selected: String,
    query: String,
    filter: usize,
    manual: String,
}
#[derive(Default)]
pub struct WorldgenView {
    pub open: bool,
    root: PathBuf,
    loading: Option<Receiver<Result<(WorldgenPatchset, Catalog), String>>>,
    saving: Option<Receiver<Result<(), String>>>,
    error: Option<String>,
    failed: bool,
    saved: bool,
    catalog: Arc<Catalog>,
    rules: WorldgenPatchset,
    baseline: WorldgenPatchset,
    backend: Backend,
    ores: bool,
    mob: Browser,
    ore: Browser,
    slot: Option<(String, Option<usize>)>,
    file: String,
    expanded: bool,
    serial: usize,
    cache: Option<(
        WorldgenPatchset,
        Backend,
        super::VersionProfile,
        Arc<pack::WorldgenExportPlan>,
    )>,
    #[cfg(test)]
    pub picker_rect: Option<Rect>,
}
impl WorldgenView {
    pub fn start(&mut self, project: &Project) {
        let game = project.prism_game.as_ref().unwrap_or(&project.source);
        if self.root == *game || (project.prism_game.is_none() && project.snapshot.is_none()) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        *self = Self {
            open: self.open,
            root: game.clone(),
            loading: Some(rx),
            ..Default::default()
        };
        let game = game.clone();
        let scan = project_scan(project, game.clone());
        std::thread::spawn(move || {
            let result = WorldgenPatchset::load(&game)
                .and_then(|rules| scan().map(|catalog| (rules, catalog)));
            let _ = tx.send(result);
        });
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.loading {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return,
                Err(e) => Err(e.to_string()),
            };
            self.loading = None;
            match result {
                Ok((rules, c)) => {
                    self.baseline = rules.clone();
                    self.rules = rules;
                    self.ore.selected = c
                        .features
                        .iter()
                        .find(|(_, o)| matches!(o, FeatureOrigin::StandardOre(_)))
                        .map(|(k, _)| k.clone())
                        .unwrap_or_default();
                    if self.ore.selected.is_empty() {
                        self.ore.filter = 1;
                    }
                    self.catalog = Arc::new(c);
                    self.cache = None;
                }
                Err(e) => {
                    self.error = Some(e);
                    self.failed = true;
                }
            }
        }
        if let Some(rx) = &self.saving {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return,
                Err(e) => Err(e.to_string()),
            };
            self.saving = None;
            self.saved = result.is_ok();
            if self.saved {
                self.baseline = self.rules.clone();
            }
            self.error = result.err();
        }
    }
    fn next(&mut self) -> String {
        loop {
            self.serial += 1;
            let id = format!("modklin_rule_{}", self.serial);
            if !self.rules.mobs.iter().any(|r| r.id == id)
                && !self.rules.ores.iter().any(|r| r.id == id)
            {
                return id;
            }
        }
    }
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
        let l = &t.wg;

        let busy = self.loading.is_some() || self.saving.is_some();
        let profile = view.profile;
        if !self.cache.as_ref().is_some_and(|(rules, b, p, _)| {
            rules == &self.rules && *b == self.backend && *p == profile
        }) {
            self.saved = false;
            let plan = pack::export(&self.rules, &self.catalog, profile, self.backend);
            self.cache = Some((self.rules.clone(), self.backend, profile, Arc::new(plan)));
        }
        let plan = self.cache.as_ref().unwrap().3.clone();
        let valid = !plan
            .warnings
            .iter()
            .any(|w| matches!(w, Warning::InvalidRule(_) | Warning::UnsupportedProfile));
        let (close, save) = crate::config_editor::editor_header(
            ui,
            t,
            l.title,
            self.rules != self.baseline,
            valid && mode.writable && !mode.busy && !busy && !self.failed,
            t.loot.save,
        );
        ui.horizontal_wrapped(|ui| {
            if busy {
                ui.spinner();
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(50));
            } else if self.catalog.registries.is_none() {
                ui.weak(l.missing);
            }
        });
        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
        if self.ores
            && let Some(err) = &self.catalog.scan_error
        {
            ui.colored_label(AMBER, l.partial).on_hover_text(err);
        }
        if self.failed || self.loading.is_some() {
            return close;
        }
        if busy {
            ui.disable()
        }
        ui.horizontal_wrapped(|ui| {
            crate::ui::mc_theme::choice(ui, &mut self.ores, false, l.mobs);
            crate::ui::mc_theme::choice(ui, &mut self.ores, true, l.ores);
            ui.add_space(10.);
            ui.separator();
            ui.add_space(10.);
            ui.horizontal(|ui| {
                for (v, s) in [
                    (Backend::ForgeDatapack, l.backend_forge),
                    (Backend::NeoForgeDatapack, l.backend_neo),
                    (Backend::Auto, t.loot.auto),
                ] {
                    crate::ui::mc_theme::choice(ui, &mut self.backend, v, s);
                }
            });
        });
        ui.separator();
        if self.ores {
            ScrollArea::vertical()
                .id_salt("wg_external")
                .max_height(64.)
                .show(ui, |ui| {
                    for ext in &self.catalog.external {
                        if let FeatureOrigin::ExternalModConfig {
                            mod_id,
                            config_hints,
                        } = ext
                        {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(mod_id);
                                ui.weak(l.external);
                                for path in config_hints {
                                    if ui.small_button(path).on_hover_text(l.copy_path).clicked() {
                                        ui.ctx().copy_text(path.clone())
                                    }
                                }
                            });
                        }
                    }
                });
        }
        let area = ui.available_rect_before_wrap();
        let bottom =
            (area.bottom() - if self.expanded { 255. } else { 150. }).max(area.top() + 80.);
        let body = area.with_max_y(bottom - 7.);
        let right = if self.ores {
            (body.width() * 0.28).clamp(360., 440.)
        } else {
            0.
        };
        let column = body.with_max_x(body.left() + (body.width() * 0.30).clamp(280., 320.));
        let split = column.bottom() - 84.;
        let mut left = child(ui, "wg_left", column.with_max_y(split));
        let mut manual = child(ui, "wg_manual", column.with_min_y(split));
        manual.separator();
        manual.label(l.open_id);
        if self.ores {
            manual_id(&mut manual, l, &mut self.ore, l.feature_id);
        } else {
            manual_id(&mut manual, l, &mut self.mob, l.entity_id);
        }
        let mut center = child(
            ui,
            "wg_center",
            body.with_min_x(column.right() + 10.)
                .with_max_x(body.right() - right - if self.ores { 10. } else { 0. }),
        );
        let empty = Registry::default();
        let reg = registry.unwrap_or(&empty);
        let mut visible = vec![];
        if self.ores {
            let new = ore_list(&mut left, t, &mut self.ore, &self.catalog, &self.rules);
            if new {
                let id = self.next();
                let feature_id = format!("modklin:ore_{}", id.trim_start_matches("modklin_rule_"));
                self.ore.selected = feature_id.clone();
                self.ore.filter = 2;
                self.ore.query.clear();
                self.slot = Some((id.clone(), None));
                self.rules.ores.push(OreGenRule {
                    id,
                    name: feature_id.clone(),
                    enabled: true,
                    step: Default::default(),
                    biomes: scope(),
                    action: O::AddStandardOre {
                        feature_id,
                        ore: defaults(None),
                    },
                });
            }
            let selected = self.ore.selected.clone();
            let mut slots = Slots {
                reg,
                view,
                visible: &mut visible,
                active: &mut self.slot,
                ru: t.russian,
            };
            let action = ScrollArea::vertical()
                .id_salt(("wg_ore", &selected))
                .show(&mut center, |ui| {
                    ore_form(
                        ui,
                        l,
                        &selected,
                        &self.catalog,
                        &mut self.rules.ores,
                        &mut slots,
                    )
                })
                .inner;
            if let Some(action) = action {
                let id = self.next();
                self.slot = Some((id.clone(), None));
                self.rules.ores.push(OreGenRule {
                    id,
                    name: selected.clone(),
                    enabled: true,
                    step: Default::default(),
                    biomes: if matches!(action, O::RawFeatureOverride { .. }) {
                        BiomeSelector::All
                    } else {
                        scope()
                    },
                    action,
                });
            }
            let mut picker = child(ui, "wg_picker", body.with_min_x(body.right() - right));
            picker.weak(l.picker);
            let active = self
                .rules
                .ores
                .iter_mut()
                .find(|r| {
                    self.slot.as_ref().is_some_and(|(key, _)| key == &r.id)
                        && ore_ids(&r.action).contains(&selected)
                })
                .and_then(|r| match &mut r.action {
                    O::AddStandardOre { ore, .. } | O::OverrideStandardOre { ore, .. } => Some(ore),
                    _ => None,
                });
            if active.is_none() {
                picker.weak(l.choose);
            }
            let result = ItemPickerWidget {
                id: "worldgen_blocks",
                registry: reg,
                files,
                textures: &view.textures,
                height: picker.available_height(),
                tags: false,
                enabled: active.is_some(),
                selected: None,
            }
            .show(&mut picker, t);
            #[cfg(test)]
            {
                let bounds = picker.min_rect().union(picker.max_rect());
                assert!(
                    bounds.bottom() <= body.bottom() + 0.5 && bounds.right() <= body.right() + 0.5,
                    "{bounds:?} {body:?}"
                );
                self.picker_rect = Some(bounds);
            }
            if result.page_changed {
                view.icons = None
            }
            visible.extend(
                result
                    .visible
                    .iter()
                    .map(|e| (e.id.clone(), e.source.to_string())),
            );
            if let (Some(entry), Some(ore), Some((_, index))) = (result.picked, active, &self.slot)
            {
                if let Some(i) = index {
                    if let Some(target) = ore.replace_targets.get_mut(*i) {
                        *target = OreTargetSpec::Block(entry.id.clone())
                    }
                } else {
                    ore.block_id = entry.id.clone()
                }
            }
            view.load_icons(ui.ctx(), assets, visible);
        } else {
            let tag = mob_list(&mut left, t, &mut self.mob, &self.catalog, &self.rules, reg);
            let selected = self.mob.selected.clone();
            let action = ScrollArea::vertical()
                .id_salt(("wg_mob", &selected))
                .show(&mut center, |ui| {
                    mob_form(
                        ui,
                        l,
                        &selected,
                        entity_names(reg, &selected).and_then(|n| n.display(t.russian)),
                        self.catalog.registries.as_ref(),
                        &mut self.rules.mobs,
                    )
                })
                .inner;
            if let Some(action) = action.or_else(|| tag.then(|| remove_mob(&selected))) {
                let id = self.next();
                self.rules.mobs.push(MobSpawnRule {
                    id,
                    name: selected,
                    enabled: true,
                    biomes: scope(),
                    action,
                });
            }
        }
        let frame = crate::config_editor::panel_frame(ui).fill(Color32::from_rgb(18, 20, 23));
        let mut footer =
            crate::config_editor::framed_pane(ui, "wg_preview", area.with_min_y(bottom), frame);
        self.footer(&mut footer, t, plan, save);
        ui.advance_cursor_after_rect(area);
        close
    }
    fn footer(&mut self, ui: &mut Ui, t: &Text, plan: Arc<pack::WorldgenExportPlan>, save: bool) {
        let l = &t.wg;
        if !plan.files.contains_key(&self.file) {
            self.file = plan.files.keys().next().cloned().unwrap_or_default()
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add(mc_button(l.preview).selected(self.expanded))
                .clicked()
            {
                self.expanded = !self.expanded;
            }
            ui.weak(pack::output_root(&self.catalog));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if save {
                    let (tx, rx) = mpsc::channel();
                    self.saving = Some(rx);
                    self.saved = false;
                    self.error = None;
                    let (rules, c, game, plan) = (
                        self.rules.clone(),
                        self.catalog.clone(),
                        self.root.clone(),
                        plan.clone(),
                    );
                    std::thread::spawn(move || {
                        let _ = tx.send(
                            pack::sync(&game, &c, &plan)
                                .and_then(|_| rules.save(&game))
                                .map_err(|e| e.to_string()),
                        );
                    });
                }
                if self.saved {
                    ui.weak(t.config_saved);
                }
            });
        });
        ui.horizontal(|ui| {
            ComboBox::from_id_salt("wg_files")
                .width((ui.available_width() - 175.).max(60.))
                .truncate()
                .selected_text(&self.file)
                .show_ui(ui, |ui| {
                    for path in plan.files.keys() {
                        ui.selectable_value(&mut self.file, path.clone(), path);
                    }
                });
            if ui
                .add_enabled(!self.file.is_empty(), mc_button(l.copy))
                .clicked()
            {
                ui.ctx().copy_text(plan.files[&self.file].clone())
            }
        });
        if !plan.warnings.is_empty() {
            Frame::new()
                .fill(AMBER.gamma_multiply(0.10))
                .corner_radius(4)
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .max_height(35.)
                        .id_salt("wg_warnings")
                        .show(ui, |ui| {
                            for warning in &plan.warnings {
                                let (message, id) = match warning {
                                    Warning::ExternalModConfig {
                                        mod_id,
                                        config_hints,
                                    } => (
                                        l.external,
                                        format!("{} · {}", mod_id, config_hints.join(", ")),
                                    ),
                                    Warning::InvalidRule(id) => (l.invalid, id.clone()),
                                    Warning::UnknownId(id) => (l.unknown, id.clone()),
                                    Warning::DimensionUsesBiomeTags(id) => {
                                        (l.dimensions, id.clone())
                                    }
                                    Warning::GlobalOverride(id) => (l.global, id.clone()),
                                    Warning::ReplacePhaseOrder(id) => (l.phase, id.clone()),
                                    Warning::UnsupportedProfile => (l.unsupported, String::new()),
                                };
                                ui.colored_label(AMBER, format!("{message}  {id}"));
                            }
                        });
                });
        }
        if self.expanded
            && let Some(s) = plan.files.get(&self.file)
        {
            ScrollArea::both()
                .id_salt(("wg_json", &self.file))
                .show(ui, |ui| {
                    ui.monospace(s);
                });
        }
    }
}

fn mob_ids(a: &M) -> Vec<String> {
    match a {
        M::AddSpawn { entity_id, .. } | M::ReplaceSpawn { entity_id, .. } => {
            vec![entity_id.clone()]
        }
        M::RemoveSpawn {
            entity_ids,
            entity_tag,
        } => entity_ids
            .iter()
            .cloned()
            .chain(
                entity_tag
                    .iter()
                    .map(|s| format!("#{}", s.trim_start_matches('#'))),
            )
            .collect(),
    }
}
fn ore_ids(a: &O) -> &[String] {
    match a {
        O::RemoveFeature { feature_ids } => feature_ids,
        O::AddStandardOre { feature_id, .. } => std::slice::from_ref(feature_id),
        O::OverrideStandardOre {
            original_feature_id,
            ..
        } => std::slice::from_ref(original_feature_id),
        O::RawFeatureOverride {
            target_feature_id, ..
        } => std::slice::from_ref(target_feature_id),
    }
}
fn category(cat: &str) -> usize {
    match cat.to_ascii_lowercase().as_str() {
        "monster" => 1,
        "creature" | "ambient" => 2,
        "water_creature" | "water_ambient" | "underground_water_creature" | "axolotls" => 3,
        _ => 4,
    }
}
fn entity_names<'a>(reg: &'a Registry, id: &str) -> Option<&'a item_names::Names> {
    reg.entity_names.get(&id.replace([':', '/'], "."))
}
fn filters(ui: &mut Ui, t: &Text, b: &mut Browser, hint: &str, labels: &[&str], n: usize) {
    field(ui, &mut b.query, hint);
    let mut options = labels.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    options.push(format!("{} ({n})", t.wg.edits));
    let cols = if options.len() == 4 { 2 } else { 3 };
    for (row, chunk) in options.chunks(cols).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let width = (ui.available_width() - 6.) / cols as f32;
            for (col, label) in chunk.iter().enumerate() {
                let index = row * cols + col;
                if ui
                    .add(mc_button(label).selected(b.filter == index).fit(width))
                    .on_hover_text(if label == t.wg.features {
                        t.wg.features_help
                    } else {
                        label.as_str()
                    })
                    .clicked()
                {
                    b.filter = index;
                }
            }
        });
    }
}
fn manual_id(ui: &mut Ui, l: &Labels, b: &mut Browser, hint: &str) {
    ui.horizontal(|ui| {
        let input = ui.add(
            TextEdit::singleline(&mut b.manual)
                .hint_text(hint)
                .desired_width(ui.available_width() - 84.),
        );
        if ui.small_button(l.id).clicked()
            || input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        {
            b.selected = b.manual.trim().to_owned();
        }
    });
}
fn row(ui: &mut Ui, selected: &mut String, id: &str, name: &str, detail: &str, badge: &str) {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    if response.clicked() {
        *selected = id.into()
    }
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter();
    if selected == id || response.hovered() {
        p.rect_filled(
            r,
            6,
            if selected == id {
                ACCENT.gamma_multiply(0.35)
            } else {
                ui.visuals().widgets.hovered.bg_fill
            },
        );
    }
    let mut text = r.shrink(5.);
    if !badge.is_empty() {
        let g = p.layout_no_wrap(badge.to_owned(), FontId::proportional(11.), Color32::WHITE);
        let chip = Rect::from_center_size(
            pos2(r.right() - 13. - g.size().x / 2., r.center().y),
            g.size() + vec2(12., 6.),
        );
        p.rect_filled(chip, 7, ACCENT);
        p.galley(chip.min + vec2(6., 3.), g, Color32::WHITE);
        text.max.x = chip.left() - 3.;
    }
    let p = p.with_clip_rect(text);
    p.text(
        text.min,
        Align2::LEFT_TOP,
        name,
        FontId::proportional(14.),
        ui.visuals().text_color(),
    );
    p.text(
        text.left_bottom(),
        Align2::LEFT_BOTTOM,
        detail,
        FontId::proportional(11.),
        ui.visuals().weak_text_color(),
    );
    response.on_hover_text(id);
}
fn mob_list(
    ui: &mut Ui,
    t: &Text,
    b: &mut Browser,
    c: &Catalog,
    rules: &WorldgenPatchset,
    registry: &Registry,
) -> bool {
    let l = &t.wg;
    let mut edits = BTreeMap::<String, usize>::new();
    for id in rules.mobs.iter().flat_map(|r| mob_ids(&r.action)) {
        *edits.entry(id).or_default() += 1
    }
    let previous_filter = b.filter;
    filters(
        ui,
        t,
        b,
        l.mob_search,
        &[l.all, l.monster, l.peace, l.water, l.other],
        rules.mobs.len(),
    );
    let reg = c.registries.as_ref();
    let mut add = false;
    ui.collapsing(l.tag_group, |ui| {
        let tag = b
            .selected
            .strip_prefix('#')
            .or_else(|| (!b.manual.is_empty()).then_some(b.manual.trim_start_matches('#')))
            .or_else(|| reg.and_then(|r| r.entity_tags.keys().next().map(String::as_str)))
            .unwrap_or_default()
            .trim_start_matches('#');
        if ui
            .add_enabled(
                crate::recipes::valid_id(tag),
                mc_button(l.tag_add).emerald(),
            )
            .clicked()
        {
            b.selected = format!("#{tag}");
            add = true;
        }
        ScrollArea::vertical()
            .max_height(100.)
            .id_salt("wg_tags")
            .show(ui, |ui| {
                for tag in reg.into_iter().flat_map(|r| r.entity_tags.keys()) {
                    let id = format!("#{}", tag.trim_start_matches('#'));
                    if id.contains(&b.query) {
                        ui.selectable_value(&mut b.selected, id.clone(), id);
                    }
                }
            });
    });
    let needle = item_names::normalize(&b.query);
    let mut rows = Vec::new();
    for e in reg.into_iter().flat_map(|r| &r.entities) {
        let count = edits.remove(&e.id).unwrap_or_default();
        let group = category(&e.category);
        let visible = match b.filter {
            0 => group != 4,
            5 => count > 0,
            filter => filter == group,
        };
        if !visible {
            continue;
        }
        let names = entity_names(registry, &e.id);
        if e.id.contains(&needle)
            || names.is_some_and(|n| n.score(&needle).is_some())
            || item_names::normalize(&e.name).contains(&needle)
        {
            let name = names.and_then(|n| n.display(t.russian)).unwrap_or(&e.name);
            rows.push((&e.id, name, e.category.as_str(), count))
        }
    }
    for (id, n) in &edits {
        if (b.filter == 0 && reg.is_none() || b.filter == 5) && id.contains(&needle) {
            rows.push((id, id.as_str(), "", *n))
        }
    }
    if b.filter != previous_filter && !rows.iter().any(|(id, ..)| **id == b.selected) {
        b.selected.clear();
    }
    if b.selected.is_empty()
        && let Some(r) = rows.first()
    {
        b.selected = r.0.clone()
    }
    ScrollArea::vertical()
        .id_salt(("wg_entities", b.filter, &needle))
        .show_rows(ui, 46., rows.len(), |ui, range| {
            for i in range {
                let (id, name, cat, count) = rows[i];
                row(
                    ui,
                    &mut b.selected,
                    id,
                    name,
                    &format!("{cat}  {id}"),
                    &if count > 0 {
                        count.to_string()
                    } else {
                        String::new()
                    },
                );
            }
        });
    add
}
fn ore_list(ui: &mut Ui, t: &Text, b: &mut Browser, c: &Catalog, rules: &WorldgenPatchset) -> bool {
    let l = &t.wg;
    filters(
        ui,
        t,
        b,
        l.ore_search,
        &[l.standard, l.features, l.own],
        rules.ores.len(),
    );
    let new = ui.add(primary(l.new)).clicked();
    let mut entries = BTreeMap::new();
    for (id, o) in &c.features {
        entries.insert(
            id,
            (
                matches!(o, FeatureOrigin::StandardOre(_)),
                false,
                "",
                id.as_str(),
            ),
        );
    }
    for r in &rules.ores {
        for id in ore_ids(&r.action) {
            let e = entries.entry(id).or_insert((false, false, "", id.as_str()));
            e.2 = match r.action {
                O::RemoveFeature { .. } => l.removed,
                O::RawFeatureOverride { .. } => l.raw,
                O::OverrideStandardOre { .. } => l.changed,
                O::AddStandardOre { .. } => {
                    e.1 = true;
                    e.3 = &r.name;
                    l.own
                }
            };
        }
    }
    let needle = b.query.to_lowercase();
    let rows: Vec<_> = entries
        .into_iter()
        .filter(|(id, (standard, own, status, name))| {
            (match b.filter {
                0 => *standard && !own,
                1 => true,
                2 => *own,
                _ => !status.is_empty(),
            }) && (id.contains(&needle) || name.to_lowercase().contains(&needle))
        })
        .collect();
    if b.selected.is_empty()
        && let Some((id, _)) = rows.first()
    {
        b.selected = (*id).clone()
    }
    ScrollArea::vertical()
        .id_salt(("wg_features", b.filter, &needle))
        .show_rows(ui, 46., rows.len(), |ui, range| {
            for i in range {
                let (id, (standard, own, status, name)) = rows[i];
                let kind = if standard || own { l.ore } else { l.custom };
                row(
                    ui,
                    &mut b.selected,
                    id,
                    if name == id {
                        id.rsplit(['/', ':']).next().unwrap_or(id)
                    } else {
                        name
                    },
                    id,
                    if status.is_empty() { kind } else { status },
                );
            }
        });
    new
}

fn remove_mob(id: &str) -> M {
    if let Some(tag) = id.strip_prefix('#') {
        M::RemoveSpawn {
            entity_ids: vec![],
            entity_tag: Some(tag.into()),
        }
    } else {
        M::RemoveSpawn {
            entity_ids: vec![id.into()],
            entity_tag: None,
        }
    }
}
fn mob_form(
    ui: &mut Ui,
    l: &Labels,
    selected: &str,
    translated: Option<&str>,
    reg: Option<&Registries>,
    rules: &mut Vec<MobSpawnRule>,
) -> Option<M> {
    if selected.is_empty() {
        ui.weak(l.no_id);
        return None;
    }
    let mut add = None;
    let name = reg
        .and_then(|r| r.entities.iter().find(|e| e.id == selected))
        .map_or(selected, |e| &e.name);
    ui.heading(translated.unwrap_or(name));
    ui.horizontal_wrapped(|ui| {
        ui.weak(selected);
        if ui.add(mc_button(l.reset)).clicked() {
            rules.retain_mut(|r| {
                if let M::RemoveSpawn {
                    entity_ids,
                    entity_tag: None,
                } = &mut r.action
                {
                    entity_ids.retain(|id| id != selected);
                    return !entity_ids.is_empty();
                }
                !mob_ids(&r.action).iter().any(|id| id == selected)
            });
        }
    });
    ui.horizontal_wrapped(|ui| {
        if !selected.starts_with('#') {
            if ui.add(primary(l.add)).clicked() {
                add = Some(M::AddSpawn {
                    entity_id: selected.into(),
                    weight: 10,
                    min_count: 1,
                    max_count: 4,
                })
            }
            if ui.add(mc_button(l.replace)).clicked() {
                add = Some(M::ReplaceSpawn {
                    entity_id: selected.into(),
                    weight: 10,
                    min_count: 1,
                    max_count: 4,
                })
            }
        }
        if ui.add(mc_button(l.remove).red()).clicked() {
            add = Some(remove_mob(selected))
        }
    });
    rules.retain_mut(|r| {
        let ids = mob_ids(&r.action);
        if !ids.iter().any(|id| id == selected) {
            return true;
        }
        let mut keep = true;
        ui.push_id(&r.id, |ui| {
            card().show(ui, |ui| {
                ui.set_width((ui.available_width() - 8.).max(1.));
                let replace = matches!(r.action, M::ReplaceSpawn { .. });
                let label = match r.action {
                    M::AddSpawn { .. } => l.add,
                    M::ReplaceSpawn { .. } => l.replace,
                    _ => l.remove,
                };
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut r.enabled, label.trim_start_matches("+ "));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| keep = !clear(ui));
                });
                if ids.len() > 1 {
                    ui.weak(format!("{} · {}", l.shared, ids.join(", ")));
                }
                biomes(ui, l, &mut r.biomes, reg);
                if let M::AddSpawn {
                    weight,
                    min_count,
                    max_count,
                    ..
                }
                | M::ReplaceSpawn {
                    weight,
                    min_count,
                    max_count,
                    ..
                } = &mut r.action
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(l.weight).on_hover_text(l.tip);
                        ui.add(DragValue::new(weight).range(1..=i32::MAX))
                            .on_hover_text(l.tip);
                        ui.label(l.group);
                        ui.add(DragValue::new(min_count).range(1..=i32::MAX));
                        ui.label(l.to);
                        ui.add(DragValue::new(max_count).range(1..=i32::MAX));
                    });
                    if replace {
                        ui.weak(l.phase);
                    }
                }
            });
        });
        keep
    });
    add
}

fn biomes(ui: &mut Ui, l: &Labels, value: &mut BiomeSelector, reg: Option<&Registries>) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(l.biomes);
        if ui
            .add(mc_button(l.tag).selected(matches!(value, BiomeSelector::Tag(_))))
            .clicked()
            && !matches!(value, BiomeSelector::Tag(_))
        {
            *value = scope()
        }
        if ui
            .add(mc_button(l.ids).selected(matches!(value, BiomeSelector::Ids(_))))
            .clicked()
            && !matches!(value, BiomeSelector::Ids(_))
        {
            *value = BiomeSelector::Ids(vec![])
        }
        if ui
            .add(mc_button(l.all).selected(matches!(value, BiomeSelector::All)))
            .clicked()
        {
            *value = BiomeSelector::All
        }
    });
    match value {
        BiomeSelector::Tag(tag) => {
            ComboBox::from_id_salt("biome_tag")
                .width(ui.available_width())
                .truncate()
                .selected_text(l.tag)
                .show_ui(ui, |ui| {
                    let mut tags = std::collections::BTreeSet::new();
                    for id in [OVER, "minecraft:is_nether", "minecraft:is_end"]
                        .into_iter()
                        .chain(
                            reg.into_iter()
                                .flat_map(|r| r.biome_tags.keys().map(String::as_str)),
                        )
                    {
                        let id = format!("#{}", id.trim_start_matches('#'));
                        if tags.insert(id.clone()) {
                            ui.selectable_value(tag, id.clone(), id);
                        }
                    }
                });
            field(ui, tag, l.manual);
        }
        BiomeSelector::Ids(ids) => {
            ui.horizontal_wrapped(|ui| {
                ids.retain(|id| {
                    ui.label(id);
                    !clear(ui)
                });
            });
            let key = ui.id().with("biome_search");
            let mut query = ui
                .data_mut(|d| d.get_temp::<String>(key))
                .unwrap_or_default();
            let mut picked = None;
            ui.horizontal(|ui| {
                let response = ui.add(
                    TextEdit::singleline(&mut query)
                        .hint_text(l.manual)
                        .desired_width((ui.available_width() - 84.).max(40.)),
                );
                if ui.small_button(l.id).clicked()
                    || response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    picked = Some(query.trim().to_owned())
                }
            });
            if !query.is_empty() {
                let needle = query.to_lowercase();
                ScrollArea::vertical()
                    .id_salt("biome_hits")
                    .max_height(95.)
                    .show(ui, |ui| {
                        for b in reg
                            .into_iter()
                            .flat_map(|r| &r.biomes)
                            .filter(|b| {
                                b.id.contains(&needle) || b.name.to_lowercase().contains(&needle)
                            })
                            .take(80)
                        {
                            if ui
                                .selectable_label(false, format!("{} · {}", b.name, b.id))
                                .clicked()
                            {
                                picked = Some(b.id.clone())
                            }
                        }
                    });
            }
            if let Some(id) = picked
                && !id.is_empty()
                && !ids.contains(&id)
            {
                ids.push(id);
                query.clear()
            }
            ui.data_mut(|d| d.insert_temp(key, query));
        }
        BiomeSelector::Dimensions(d) => {
            ui.label(d.join(", "));
        }
        BiomeSelector::All => {}
    }
}

fn defaults(source: Option<&OreFeatureParams>) -> StandardOre {
    let mut ore = StandardOre {
        block_id: String::new(),
        replace_targets: vec![],
        vein_size: 8,
        discard_air_chance: 0.,
        count: OreCountSpec::Count(5),
        min_y: -64,
        max_y: 64,
        distribution: HeightDistribution::Uniform,
    };
    if let Some(p) = source {
        ore.vein_size = p.size;
        ore.discard_air_chance = p.discard_chance_on_air_exposure;
        if let Some(c) = &p.count {
            ore.count = c.clone()
        }
        if let Some(d) = &p.distribution {
            ore.distribution = d.clone()
        }
        for (v, dst) in [(&p.min_y, &mut ore.min_y), (&p.max_y, &mut ore.max_y)] {
            if let Some(n) = v
                .as_ref()
                .and_then(|v| v.get("absolute").unwrap_or(v).as_i64())
                .and_then(|n| i32::try_from(n).ok())
            {
                *dst = n
            }
        }
        for t in &p.targets {
            if ore.block_id.is_empty() {
                ore.block_id = t["state"]["Name"].as_str().unwrap_or_default().into()
            }
            if let Some(s) = t["target"]["tag"].as_str() {
                ore.replace_targets.push(OreTargetSpec::Tag(s.into()))
            } else if let Some(s) = t["target"]["block"].as_str() {
                ore.replace_targets.push(OreTargetSpec::Block(s.into()))
            }
        }
    }
    if ore.replace_targets.is_empty() {
        ore.replace_targets.push(OreTargetSpec::Tag(
            "minecraft:stone_ore_replaceables".into(),
        ))
    }
    ore
}
struct Slots<'a> {
    reg: &'a Registry,
    view: &'a RecipeView,
    visible: &'a mut Vec<(String, String)>,
    active: &'a mut Option<(String, Option<usize>)>,
    ru: bool,
}
impl Slots<'_> {
    fn block(&mut self, ui: &mut Ui, key: &str, index: Option<usize>, id: &mut String, l: &Labels) {
        let entry = self
            .reg
            .entries
            .binary_search_by(|e| (e.kind, e.id.as_str()).cmp(&(Kind::Block, id.as_str())))
            .ok()
            .map(|i| &self.reg.entries[i]);
        ui.horizontal(|ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(32., 32.), Sense::click());
            if response.clicked() {
                *self.active = Some((key.into(), index))
            }
            let active = self
                .active
                .as_ref()
                .is_some_and(|(k, i)| k == key && *i == index);
            let p = ui.painter();
            p.rect_filled(rect, 5, Color32::from_gray(18));
            p.rect_stroke(
                rect,
                5,
                Stroke::new(2_f32, if active { ACCENT } else { Color32::DARK_GRAY }),
                StrokeKind::Inside,
            );
            if let Some(Some(tex)) = self.view.textures.get(id) {
                p.image(
                    tex.id(),
                    rect.shrink(2.),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                design::paint_diamond(p, rect.shrink(8.), Color32::GRAY);
                if !id.is_empty() && ui.is_rect_visible(rect) {
                    self.visible.push((
                        id.clone(),
                        entry.map(|e| e.source.to_string()).unwrap_or_default(),
                    ))
                }
            }
            ui.vertical(|ui| {
                if let Some(name) = entry.and_then(|e| e.names.display(self.ru)) {
                    ui.label(name);
                }
                field(ui, id, l.manual);
            });
        });
    }
}
fn ore_form(
    ui: &mut Ui,
    l: &Labels,
    selected: &str,
    c: &Catalog,
    rules: &mut Vec<OreGenRule>,
    slots: &mut Slots,
) -> Option<O> {
    if selected.is_empty() {
        ui.weak(l.no_id);
        return None;
    }
    let mut add = None;
    let own = rules
        .iter()
        .any(|r| matches!(&r.action,O::AddStandardOre{feature_id,..} if feature_id==selected));
    ui.heading(selected);
    if !own {
        let origin = c.features.get(selected);
        match origin {
            Some(FeatureOrigin::StandardOre(p)) => {
                ui.colored_label(Color32::LIGHT_BLUE, l.standard_title);
                let anchor = |v: &Option<serde_json::Value>| {
                    v.as_ref()
                        .map(|v| v.get("absolute").unwrap_or(v).to_string())
                        .unwrap_or_else(|| "?".into())
                };
                let freq = match p.count {
                    Some(OreCountSpec::Count(n)) => format!("{} {n}", l.count),
                    Some(OreCountSpec::Rarity(n)) => format!("{} {n}", l.rarity),
                    None => "?".into(),
                };
                let dist = match p.distribution {
                    Some(HeightDistribution::Uniform) => l.uniform,
                    Some(HeightDistribution::Trapezoid) => l.trap,
                    None => "?",
                };
                ui.weak(format!(
                    "{} · {} {} · Y {} .. {} · {} · {}",
                    l.source,
                    l.vein,
                    p.size,
                    anchor(&p.min_y),
                    anchor(&p.max_y),
                    freq,
                    dist
                ));
            }
            _ => {
                let ty = if let Some(FeatureOrigin::CustomPlacedFeature {
                    feature_type: Some(s),
                }) = origin
                {
                    s.as_str()
                } else {
                    "?"
                };
                ui.colored_label(Color32::LIGHT_BLUE, format!("{} · {ty}", l.custom_title));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add(mc_button(l.disable)).clicked() {
                add = Some(O::RemoveFeature {
                    feature_ids: vec![selected.into()],
                })
            }
            if let Some(FeatureOrigin::StandardOre(p)) = origin {
                if ui.add(primary(l.override_label)).clicked() {
                    add = Some(O::OverrideStandardOre {
                        original_feature_id: selected.into(),
                        ore: defaults(Some(p)),
                    })
                }
            } else if ui.add(mc_button(l.raw)).clicked() {
                add = Some(O::RawFeatureOverride {
                    target_feature_id: selected.into(),
                    configured_json: None,
                    placed_json: None,
                })
            }
        });
    }
    rules.retain_mut(|r| {
        if !ore_ids(&r.action).iter().any(|id| id == selected) {
            return true;
        }
        let mut keep = true;
        ui.push_id(&r.id, |ui| {
            card().show(ui, |ui| {
                ui.set_width((ui.available_width() - 8.).max(1.));
                let label = match &r.action {
                    O::RemoveFeature { .. } => l.disable,
                    O::OverrideStandardOre { .. } => l.override_label,
                    O::AddStandardOre { .. } => l.ore,
                    O::RawFeatureOverride { .. } => l.raw,
                };
                ui.horizontal_wrapped(|ui| {
                    ui.strong(label);
                    ui.checkbox(&mut r.enabled, l.active);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| keep = !clear(ui));
                });
                if matches!(r.action, O::OverrideStandardOre { .. }) {
                    ui.weak(l.fallback);
                }
                match &mut r.action {
                    O::RawFeatureOverride {
                        configured_json,
                        placed_json,
                        ..
                    } => {
                        ui.weak(l.global);
                        for (label, s) in [(l.cfg, configured_json), (l.placed, placed_json)] {
                            ui.label(label);
                            let value = s.get_or_insert_with(String::new);
                            ScrollArea::vertical()
                                .id_salt(label)
                                .max_height(130.)
                                .show(ui, |ui| {
                                    ui.add(
                                        TextEdit::multiline(value)
                                            .code_editor()
                                            .desired_rows(4)
                                            .desired_width(ui.available_width()),
                                    );
                                });
                            if value.is_empty() {
                                *s = None
                            } else if !serde_json::from_str::<serde_json::Value>(value)
                                .is_ok_and(|v| v.is_object())
                            {
                                ui.colored_label(ui.visuals().error_fg_color, l.bad_json);
                            }
                        }
                        return;
                    }
                    O::AddStandardOre { ore, .. } | O::OverrideStandardOre { ore, .. } => {
                        ore_fields(ui, l, &r.id, ore, slots)
                    }
                    O::RemoveFeature { feature_ids } => {
                        if feature_ids.len() > 1 {
                            ui.weak(format!("{} · {}", l.shared, feature_ids.join(", ")));
                        }
                    }
                }
                ui.separator();
                ui.strong(l.step);
                use GenerationStep::*;
                ComboBox::from_id_salt("step")
                    .selected_text(format!("{:?}", r.step))
                    .show_ui(ui, |ui| {
                        for step in [
                            UndergroundOres,
                            UndergroundDecoration,
                            RawGeneration,
                            Lakes,
                            LocalModifications,
                            UndergroundStructures,
                            SurfaceStructures,
                            Strongholds,
                            FluidSprings,
                            VegetalDecoration,
                            TopLayerModification,
                        ] {
                            let label = format!("{step:?}");
                            ui.selectable_value(&mut r.step, step, label);
                        }
                    });
                biomes(ui, l, &mut r.biomes, c.registries.as_ref());
            });
        });
        keep
    });
    add
}
fn ore_fields(ui: &mut Ui, l: &Labels, key: &str, ore: &mut StandardOre, slots: &mut Slots) {
    ui.strong(l.block);
    slots.block(ui, key, None, &mut ore.block_id, l);
    ui.strong(l.targets);
    let mut remove = None;
    for (i, target) in ore.replace_targets.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            let label = match &*target {
                OreTargetSpec::Tag(tag) => format!("#{tag}"),
                OreTargetSpec::Block(id) => id.clone(),
            };
            ui.horizontal(|ui| {
                ComboBox::from_id_salt("target")
                    .width((ui.available_width() - 54.).max(40.))
                    .truncate()
                    .selected_text(&label)
                    .show_ui(ui, |ui| {
                        for s in [
                            "#minecraft:stone_ore_replaceables",
                            "#minecraft:deepslate_ore_replaceables",
                            "minecraft:netherrack",
                            "minecraft:end_stone",
                        ] {
                            if ui.selectable_label(label == s, s).clicked() {
                                *target = if let Some(tag) = s.strip_prefix('#') {
                                    OreTargetSpec::Tag(tag.into())
                                } else {
                                    OreTargetSpec::Block(s.into())
                                }
                            }
                        }
                    });
                if clear(ui) {
                    remove = Some(i)
                }
            });
            if let OreTargetSpec::Block(id) = target {
                slots.block(ui, key, Some(i), id, l)
            }
        });
    }
    if let Some(i) = remove {
        ore.replace_targets.remove(i);
        *slots.active = None
    }
    if ui.small_button(l.target_add).clicked() {
        *slots.active = Some((key.into(), Some(ore.replace_targets.len())));
        ore.replace_targets
            .push(OreTargetSpec::Block(String::new()));
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label(l.vein);
        ui.add(DragValue::new(&mut ore.vein_size).range(1..=64));
    });
    ui.horizontal_wrapped(|ui| {
        let mut rare = matches!(ore.count, OreCountSpec::Rarity(_));
        let mut n = match ore.count {
            OreCountSpec::Count(n) | OreCountSpec::Rarity(n) => n,
        };
        ComboBox::from_id_salt("count")
            .selected_text(if rare { l.rarity } else { l.count })
            .show_ui(ui, |ui| {
                crate::ui::mc_theme::choice(ui, &mut rare, false, l.count);
                crate::ui::mc_theme::choice(ui, &mut rare, true, l.rarity);
            });
        ui.add(DragValue::new(&mut n).range(1..=if rare { i32::MAX } else { 256 }));
        ore.count = if rare {
            OreCountSpec::Rarity(n)
        } else {
            OreCountSpec::Count(n)
        };
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(l.height);
        ui.add(DragValue::new(&mut ore.min_y));
        ui.label(l.to);
        ui.add(DragValue::new(&mut ore.max_y));
    });
    ui.separator();
    ui.strong(l.distribution);
    ui.horizontal_wrapped(|ui| {
        crate::ui::mc_theme::choice(
            ui,
            &mut ore.distribution,
            HeightDistribution::Uniform,
            l.uniform,
        );
        crate::ui::mc_theme::choice(
            ui,
            &mut ore.distribution,
            HeightDistribution::Trapezoid,
            l.trap,
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(l.air);
        let mut percent = ore.discard_air_chance * 100.;
        if ui
            .add(DragValue::new(&mut percent).range(0.0..=100.0).speed(0.1))
            .changed()
        {
            ore.discard_air_chance = percent / 100.;
        }
    });
}
