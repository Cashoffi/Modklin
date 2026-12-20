use super::*;
use crate::recipe_dump::{self, Dump, Material, Slot, Substance, Tags};
use crate::recipe_patch::{Grid as MechanicalGrid, MECHANICAL, is_large_shaped_grid};
use std::sync::Arc;

#[path = "occultism.rs"]
mod occultism;

type PageKey = (usize, usize);

fn slot_summary(slot: &Slot, display: &crate::recipe_ir::OutputDisplay) -> String {
    if slot.material() == Material::Item {
        return display.summary.clone();
    }
    let mut volume = format!("{} mB", display.count);
    if slot.output()
        && slot.chance != 1.
        && let Some(chance) = &display.badge
    {
        volume.push_str(&format!(" · {chance}"));
    }
    volume
}

/// Extracts per-recipe dynamic labels from `raw_json` and slot variant components
/// so cards never rely on text baked into a category's first-recipe JEI background.
fn dynamic_captions(raw: Option<&serde_json::Value>, slots: &[Slot]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |label: String, value: String| {
        let value = value.trim().to_owned();
        if !value.is_empty()
            && out.len() < 8
            && !out.iter().any(|(k, v)| k == &label && v == &value)
        {
            out.push((label, value));
        }
    };
    if let Some(obj) = raw.and_then(serde_json::Value::as_object) {
        const NAMED_KEYS: &[&str] = &[
            "structure",
            "biome",
            "entity",
            "dimension",
            "constellation",
            "focus_constellation",
            "required_constellation",
            "required_biome",
        ];
        for &key in NAMED_KEYS {
            let Some(val) = obj.get(key) else {
                continue;
            };
            let text = if let Some(s) = val.as_str() {
                Some(s.to_owned())
            } else if let Some(tag) = val["tag"].as_str() {
                Some(format!("#{}", tag.trim_start_matches('#')))
            } else if let Some(id) = val["id"].as_str() {
                Some(id.to_owned())
            } else {
                val["location"].as_str().map(str::to_owned)
            };
            if let Some(t) = text {
                push(key.replace('_', " "), t);
            }
        }
        for key in ["requirements", "max_requirements"] {
            if let Some(req) = obj.get(key).and_then(serde_json::Value::as_object) {
                let mut parts = Vec::new();
                for (k, v) in req {
                    if let Some(n) = v.as_f64() {
                        if key == "max_requirements" && n < 0. {
                            continue;
                        }
                        if (n - n.round()).abs() < 1e-6 {
                            parts.push(format!("{k} {}", n.round() as i64));
                        } else {
                            parts.push(format!("{k} {n}"));
                        }
                    } else if let Some(b) = v.as_bool() {
                        parts.push(format!("{k} {b}"));
                    }
                }
                if !parts.is_empty() {
                    push(key.replace('_', " "), parts.join(" · "));
                }
            }
        }
    }
    for slot in slots {
        let Some(variants) = slot
            .extra
            .get("variants")
            .and_then(serde_json::Value::as_array)
        else {
            continue;
        };
        for variant in variants {
            let Some(comps) = variant["components"].as_object() else {
                continue;
            };
            for (comp_key, comp_val) in comps {
                if let Some(text) = comp_val["text"].as_str().filter(|s| !s.trim().is_empty()) {
                    let short = comp_key.rsplit(':').next().unwrap_or(comp_key);
                    push(short.replace('_', " "), text.to_owned());
                }
            }
        }
    }
    out
}

// Keep display coordinates separate from the slot order and JSON patch targets.
fn card_positions(slots: &[Slot], width: i32) -> Vec<(i32, i32)> {
    let mut placed: Vec<(i32, i32)> = Vec::with_capacity(slots.len());
    let mut origins = Vec::with_capacity(slots.len());
    let mut next = std::collections::HashMap::new();
    for s in slots {
        // Keep the 16px icon footprint, but respect smaller JEI gauges.
        let collision = |(a, b): (i32, i32)| {
            placed.iter().zip(slots).position(|(&(x, y), other)| {
                a < x.saturating_add(other.width.min(16) as i32)
                    && x < a.saturating_add(s.width.min(16) as i32)
                    && b < y.saturating_add(other.height.min(16) as i32)
                    && y < b.saturating_add(s.height.min(16) as i32)
            })
        };
        let mut pos = (s.x, s.y);
        if let Some(index) = collision(pos) {
            let (left, top): (i32, i32) = origins[index];
            origins.push((left, top));
            let cols = ((width - left.clamp(0, width)) / 18).max(1);
            let cursor = next.entry((left, top)).or_insert(0);
            loop {
                *cursor += 1;
                let i = *cursor;
                pos = (
                    left.saturating_add(i % cols * 18),
                    top.saturating_add(i / cols * 18),
                );
                if collision(pos).is_none() || pos.1 == i32::MAX {
                    break;
                }
            }
        } else {
            origins.push(pos);
        }
        placed.push(pos);
    }
    placed
}

// Ars supplies a blank JEI drawable with recipe-specific captions at its edges.
// Decorations are passive, so slot hit boxes and patch indices stay unchanged.
fn apparatus_diagram(
    ui: &Ui,
    slots: &[Slot],
    cells: &[Rect],
    area: Rect,
    scale: f32,
    textures: &HashMap<String, Option<TextureHandle>>,
    visible: &mut Vec<String>,
) {
    let Some(center) = slots.iter().position(|s| s.role == "input") else {
        return;
    };
    let Some(output) = slots.iter().position(Slot::output) else {
        return;
    };
    let origin = cells[center].center();
    let radius = slots
        .iter()
        .enumerate()
        .find(|(i, s)| *i != center && s.role == "input")
        .map(|(i, _)| origin.distance(cells[i].center()))
        .unwrap_or(0.);
    if !(26. * scale..=40. * scale).contains(&radius)
        || slots.iter().enumerate().any(|(i, s)| {
            i != center
                && s.role == "input"
                && (origin.distance(cells[i].center()) - radius).abs() > 2. * scale
        })
    {
        return;
    }
    let painter = ui.painter().with_clip_rect(area);
    let gold = Color32::from_rgb(207, 163, 85);
    let violet = Color32::from_rgb(127, 96, 164);
    painter.circle_filled(origin, radius, Color32::from_black_alpha(30));
    painter.circle_stroke(origin, radius, Stroke::new(scale * 0.6, violet));
    for n in 0..16 {
        let dir = Vec2::angled(n as f32 * std::f32::consts::TAU / 16.);
        painter.circle_filled(origin + dir * radius, scale * 0.8, gold);
    }
    let target = cells[output].center();
    let dir = (target - origin).normalized();
    let start = origin + dir * scale * 15.;
    let end = target - dir * scale * 16.;
    if (end - start).dot(dir) > scale * 6.
        && !cells
            .iter()
            .any(|r| r.intersects(Rect::from_two_pos(start, end)))
    {
        painter.arrow(start, end - start, Stroke::new(1.3 * scale, gold));
    }
    for (i, s) in slots.iter().enumerate() {
        if s.role != "input" {
            continue;
        }
        let (id, side) = if i == center {
            ("ars_nouveau:enchanting_apparatus", 13.)
        } else {
            ("ars_nouveau:arcane_pedestal", 11.)
        };
        let rect = Rect::from_center_size(
            cells[i].center_bottom() + vec2(0., (side * 0.5 + 0.5) * scale),
            Vec2::splat(side * scale),
        );
        if !area.contains_rect(rect) || cells.iter().any(|r| rect.intersects(*r)) {
            continue;
        }
        visible.push(id.into());
        if let Some(Some(texture)) = textures.get(id) {
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}

// The same category PNG may contain the frames of a completely different
// recipe. Use the mod's JEI atlas for layouts that change their artwork.
const IE_GUI: &str = "assets/immersiveengineering/textures/gui/jei_elements.png";
type Sprite = ([i32; 4], [i32; 2]);

fn machine_sprites(category: &str, size: (u32, u32), slots: &[Slot]) -> Option<Vec<Sprite>> {
    let mut items = slots.iter().filter(|s| s.material() != Material::Energy);
    let first = items.next()?;
    if first.output()
        || slots.iter().any(|s| {
            s.material() != Material::Energy
                && (s.material() != Material::Item || (s.width, s.height) != (18, 18))
        })
    {
        return None;
    }
    let mut sprites = Vec::new();
    let frame = [0, 4, 18, 18];
    match (category, size) {
        ("immersiveengineering:arc_furnace" | "immersiveengineering:arc_recycling", (148, 54))
            if first.y == 0 && (8..=39).contains(&first.x) =>
        {
            let left = first.x - 8;
            sprites.push(([19, 4, 24, 18], [left + 40, 10]));
            sprites.push((frame, [first.x, 0]));
            for y in [18, 36] {
                for x in [left, left + 18] {
                    sprites.push((frame, [x, y]));
                }
            }
            sprites.push((frame, [left + 68, 36]));
            for s in items {
                if s.output() && s.x >= left + 68 && (0..=36).contains(&s.y) {
                    if (s.x, s.y) != (left + 68, 36) {
                        sprites.push((frame, [s.x, s.y]));
                    }
                } else if s.output() || !sprites.contains(&(frame, [s.x, s.y])) {
                    return None;
                }
            }
        }
        ("immersiveengineering:sawmill", (128, 64))
            if (first.x, first.y) == (2, 6)
                && slots.iter().any(|s| s.output() && (s.x, s.y) == (94, 6)) =>
        {
            sprites.push(([0, 0, 114, 26], [2, 2]));
            if !slots.iter().any(|s| s.output() && (s.x, s.y) == (46, 6)) {
                sprites.push(([0, 26, 29, 16], [36, 7]));
            }
            for s in items {
                if s.y >= 28 || (s.x, s.y) == (46, 6) {
                    sprites.push((frame, [s.x, s.y]));
                } else if (s.x, s.y) != (94, 6) {
                    return None;
                }
            }
        }
        _ => return None,
    }
    Some(sprites)
}

struct Background {
    texture: TextureHandle,
    size: [usize; 2],
    alpha: Vec<u8>,
    empty_center: bool,
    surface: Option<Color32>,
}

impl Background {
    fn new(ctx: &Context, name: String, icon: Icon) -> Self {
        let size = [icon.width, icon.height];
        let image = ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
        let alpha: Vec<_> = image.pixels.iter().map(|pixel| pixel.a()).collect();
        let margin = size[1] / 10 * size[0];
        let empty_center = alpha[margin..alpha.len() - margin].iter().all(|&a| a <= 16);
        let surface = sample_surface_color(&image.pixels, size[0], size[1]);
        let texture = ctx.load_texture(name, image, TextureOptions::NEAREST);
        Self {
            texture,
            size,
            alpha,
            empty_center,
            surface,
        }
    }

    fn needs_frame(&self, slot: &Slot, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 || slot.width == 0 || slot.height == 0 {
            return true;
        }
        // Sample logical pixel centers, independent of PNG resolution and UI zoom.
        let [w, h] = self.size;
        let sample = |x: u32, y: u32| {
            let x = i64::from(slot.x) + i64::from(x);
            let y = i64::from(slot.y) + i64::from(y);
            if !(0..i64::from(width)).contains(&x) || !(0..i64::from(height)).contains(&y) {
                return 0;
            }
            let px = (2 * x as usize + 1) * w / (2 * width as usize);
            let py = (2 * y as usize + 1) * h / (2 * height as usize);
            self.alpha[py * w + px]
        };
        let (cx, cy) = (slot.width / 2, slot.height / 2);
        // Keep hollow frames, but tolerate a stray pixel from an arrow.
        [
            sample(0, cy),
            sample(slot.width - 1, cy),
            sample(cx, 0),
            sample(cx, slot.height - 1),
            sample(cx, cy),
        ]
        .into_iter()
        .filter(|&alpha| alpha > 16)
        .count()
            < 2
    }
}

fn sample_surface_color(pixels: &[Color32], w: usize, h: usize) -> Option<Color32> {
    if w == 0 || h == 0 {
        return None;
    }
    let mut border = 0usize;
    let mut opaque = 0usize;
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    let mut visit = |x: usize, y: usize| {
        border += 1;
        let p = pixels[y * w + x];
        if p.a() > 16 {
            opaque += 1;
            *counts.entry([p.r(), p.g(), p.b()]).or_default() += 1;
        }
    };
    for x in 0..w {
        visit(x, 0);
        if h > 1 {
            visit(x, h - 1);
        }
    }
    for y in 1..h.saturating_sub(1) {
        visit(0, y);
        if w > 1 {
            visit(w - 1, y);
        }
    }
    if opaque * 2 < border {
        return None;
    }
    counts
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map(|([r, g, b], _)| Color32::from_rgb(r, g, b))
}

fn is_light_surface(color: Color32) -> bool {
    (u32::from(color.r()) * 299 + u32::from(color.g()) * 587 + u32::from(color.b()) * 114) / 1000
        >= 140
}

fn draw_light_jei_slot(ui: &Ui, rect: Rect, is_hovered: bool) {
    let painter = ui.painter();
    let fill = if is_hovered {
        Color32::from_rgb(160, 160, 160)
    } else {
        Color32::from_rgb(0x8B, 0x8B, 0x8B)
    };
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    draw_jei_bevel(
        painter,
        rect,
        Color32::from_rgb(0x37, 0x37, 0x37),
        Color32::WHITE,
    );
}

struct TemplateDraft {
    grid: Option<MechanicalGrid>,
    slots: Vec<Slot>,
    draft: Draft,
    saved_id: Option<String>,
}

struct Creation {
    query: String,
    uses: Option<bool>,
    category: usize,
    page: usize,
    offset: usize,
    pages: Vec<(usize, Vec<usize>)>,
    drafts: HashMap<PageKey, TemplateDraft>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum StatusFilter {
    #[default]
    All,
    Active,
    Modified,
    Removed,
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RecipeStatus {
    Normal,
    Removed,
    Modified,
    New,
}

const FILTER_DEBOUNCE_SECS: f64 = 0.18;

#[inline]
fn contains_lower(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() || haystack.contains(needle_lower) {
        return true;
    }
    haystack.to_lowercase().contains(needle_lower)
}

struct FilterOutput {
    seq: u64,
    keep_cat: Option<String>,
    pages: Vec<(usize, Vec<usize>)>,
    unlisted: Vec<String>,
}

#[derive(Default)]
pub(super) struct Browser {
    pub pending: Option<Receiver<Result<Dump, String>>>,
    filter_due: Option<f64>,
    filter_pending: Option<Receiver<FilterOutput>>,
    filter_seq: u64,
    pub error: Option<String>,
    pub data: Option<Arc<Dump>>,
    pub active: bool,
    pub editing: bool,
    pub(super) show_original: bool,
    pub(super) edit_base: Option<Vec<Slot>>,
    pub(super) picking_output: bool,
    // One guaranteed item with zero bonus is numerically identical to 100%.
    pub(super) bonus_slot: Option<usize>,
    pub(super) craft_mode: Option<Kind>,
    pub(super) original_json: Option<serde_json::Value>,
    pub grid: Option<MechanicalGrid>,
    pub patch_failed: bool,
    energy_inputs: HashMap<String, String>,
    pub energy_invalid: bool,
    param_inputs: std::collections::BTreeMap<String, String>,
    pub param_invalid: bool,
    creation: Option<Creation>,
    pub uses: Option<bool>,
    pub filter_kind: Material,
    pub(super) tab: Material,
    material_query: String,
    pub pick: Option<String>,
    pub pages: Vec<(usize, Vec<usize>)>,
    pub category: usize,
    pub page: usize,
    offset: usize,
    pub(super) slots: Vec<Slot>,
    pub(super) selected: Option<usize>,
    pub(super) current: Option<(usize, usize)>,
    backgrounds: HashMap<String, Option<Arc<Background>>>,
    loading: Option<Receiver<Icons>>,
    pub query: String,
    pub station_query: String,
    pub show_readonly: bool,
    pub status_filter: StatusFilter,
    pub unlisted: Vec<String>,
    pub hide_removed: bool,
}
fn card_draft(r: &recipe_dump::Recipe, slots: &[Slot], modern: bool) -> Draft {
    let mut draft = recipe_dump::draft(&r.category_id, slots, modern);
    if r.source == recipe_dump::Source::BridgeFurnace
        && let Some(xp) = r.raw_json.as_ref().and_then(|v| v["experience"].as_f64())
    {
        draft.experience = xp as f32;
    }
    draft
}
fn managed(r: &recipe_dump::Recipe) -> bool {
    matches!(
        r.source,
        recipe_dump::Source::RecipeManager | recipe_dump::Source::Legacy
    )
}
fn actionable(r: &recipe_dump::Recipe) -> bool {
    managed(r) || crate::bridge_v1::furnace_filter(r).is_some()
}
pub(super) fn readonly(c: &recipe_dump::Category) -> bool {
    !c.recipes.iter().any(actionable)
}
fn excluded(c: &recipe_dump::Category) -> bool {
    let (ns, path) = c.id.split_once(':').unwrap_or(("", &c.id));
    matches!(ns, "emiloot" | "emi_loot" | "jeresources" | "jer")
        || [path, c.title.as_str()].iter().any(|name| {
            let normalized = name
                .to_lowercase()
                .split(|ch: char| !ch.is_alphanumeric())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("_");
            matches!(
                normalized.as_str(),
                "info" | "information" | "tag" | "tags" | "tag_recipes" | "fuel" | "composting"
            ) || [
                "loot",
                "mob_drops",
                "block_drops",
                "gameplay_drops",
                "archaeology",
            ]
            .iter()
            .any(|part| normalized.contains(part))
        })
        || c.recipes
            .iter()
            .all(|r| r.source == recipe_dump::Source::Datamap)
}
impl Browser {
    pub fn can_create(&self) -> bool {
        self.data.as_ref().is_some_and(|d| d.bridge_v1())
            || self.current_recipe().is_none_or(managed)
    }
    pub fn category_id(&self) -> Option<&str> {
        let (ci, _) = self.pages.get(self.category)?;
        Some(&self.data.as_ref()?.categories[*ci].id)
    }
    pub fn creating(&self) -> bool {
        self.creation.is_some()
    }

    pub fn create(&mut self) {
        let key = self.current;
        let mut origin = Creation {
            query: std::mem::take(&mut self.query),
            uses: self.uses.take(),
            category: self.category,
            page: self.page,
            offset: self.offset,
            pages: std::mem::take(&mut self.pages),
            drafts: HashMap::new(),
        };
        let show = std::mem::take(&mut self.show_readonly);
        self.filter(None);
        self.show_readonly = show;
        if let Some((ci, ri)) = key
            && let Some(i) = self.pages.iter().position(|(idx, _)| *idx == ci)
        {
            self.category = i;
            self.page = self.pages[i].1.iter().position(|&n| n == ri).unwrap_or(0);
            self.offset = if origin.pages.len() == self.pages.len() {
                origin.offset
            } else {
                i
            };
        }
        // Seed only the selected legacy recipe. Clearing or switching templates still starts empty.
        if let Some(key) = key
            && let Some(r) = self.current_recipe()
            && self.data.as_ref().is_some_and(|d| d.bridge_v1())
            && (r.source == recipe_dump::Source::BridgeFurnace
                || recipe_dump::is_crafting_category(&r.category_id))
            && r.slots.iter().all(|s| s.entries.len() <= 1)
        {
            let slots = recipe_dump::normalize_crafting_slots(&r.category_id, r.slots.clone());
            let draft = card_draft(r, &slots, false);
            origin.drafts.insert(
                key,
                TemplateDraft {
                    grid: None,
                    slots,
                    draft,
                    saved_id: None,
                },
            );
        }
        self.creation = Some(origin);
        self.editing = true;
    }

    #[allow(dead_code)]
    pub fn search_templates(&mut self) {
        let current = self.current;
        self.filter(None);
        self.restore_template();
        self.current = current;
        self.editing = true;
    }

    fn restore_template(&mut self) {
        if self.query.trim().is_empty()
            && let Some(origin) = &self.creation
            && let Some((ci, recipes)) = origin.pages.get(origin.category)
            && let Some(ri) = recipes.get(origin.page)
            && let Some(category) = self.pages.iter().position(|(idx, _)| idx == ci)
            && let Some(page) = self.pages[category].1.iter().position(|idx| idx == ri)
        {
            self.category = category;
            self.offset = category;
            self.page = page;
        }
    }
    pub fn clear_template(&mut self) {
        self.current = None;
        self.pick = None;
        self.selected = None;
    }

    pub fn bind_original(&mut self, draft: &Draft) {
        self.picking_output = false;
        self.bonus_slot = None;
        self.edit_base = None;
        self.grid = None;
        self.original_json = if draft.kind == Kind::Custom {
            serde_json::from_str(&draft.custom).ok()
        } else {
            None
        };
        self.craft_mode = self
            .original_json
            .as_ref()
            .and_then(crate::recipe_patch::craft_mode);
        self.energy_inputs.clear();
        self.energy_invalid = false;
        self.param_inputs.clear();
        self.param_invalid = false;
        self.patch_failed = false;
        self.pick = None;
        self.selected = None;
    }
    pub fn resume(&mut self) {
        self.picking_output = false;
        self.bonus_slot = None;
        self.edit_base = None;
        self.grid = None;
        self.original_json = None;
        self.craft_mode = None;
        self.energy_inputs.clear();
        self.energy_invalid = false;
        self.param_inputs.clear();
        self.param_invalid = false;
        self.patch_failed = false;
        if let Some(origin) = self.creation.take() {
            self.query = origin.query;
            self.uses = origin.uses;
            self.category = origin.category;
            self.page = origin.page;
            self.offset = origin.offset;
            self.pages = origin.pages;
        }
        self.current = None;
        self.editing = false;
        self.active = self.data.is_some();
        self.pick = None;
    }
    pub fn start(&mut self, game: PathBuf) {
        let (tx, rx) = mpsc::channel();
        *self = Self {
            pending: Some(rx),
            hide_removed: self.hide_removed,
            show_readonly: self.show_readonly,
            ..Default::default()
        };
        std::thread::spawn(move || {
            let _ = tx.send(recipe_dump::load(&game));
        });
    }
    pub fn poll(&mut self, ctx: &Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80))
                }
                result => {
                    self.pending = None;
                    match result.unwrap_or_else(|e| Err(e.to_string())) {
                        Ok(dump) => {
                            self.data = Some(Arc::new(dump));
                            self.filter(None);
                        }
                        Err(error) => {
                            eprintln!("[Modklin] {error}");
                            self.error = Some(error);
                        }
                    }
                }
            }
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok((name, icon)) => {
                    self.loading = None;
                    self.backgrounds.insert(
                        name.clone(),
                        icon.map(|i| Arc::new(Background::new(ctx, name, i))),
                    );
                }
                Err(TryRecvError::Disconnected) => self.loading = None,
                _ => {}
            }
        }
    }
    pub(super) fn current_recipe(&self) -> Option<&recipe_dump::Recipe> {
        let (ci, pages) = self.pages.get(self.category)?;
        self.data
            .as_ref()?
            .categories
            .get(*ci)?
            .recipes
            .get(*pages.get(self.page)?)
    }
    pub fn target(&self, registry: Option<&Registry>) -> Option<String> {
        use recipe_dump::Source;
        let r = self.current_recipe()?;
        match r.source {
            Source::RecipeManager => return recipe_dump::exact_id(&r.id).then(|| r.id.clone()),
            Source::Legacy => {}
            _ => return None,
        }
        let raw = &r.id;
        if recipe_dump::exact_id(raw) {
            return Some(raw.clone());
        }
        Self::original(registry?, recipe_dump::source_id(raw)?).map(|r| r.id)
    }
    pub fn original(registry: &Registry, id: String) -> Option<RecipeRef> {
        let index = registry
            .entries
            .binary_search_by(|entry| {
                (entry.kind, entry.id.as_str()).cmp(&(ResourceKind::Recipe, id.as_str()))
            })
            .ok()?;
        Some(RecipeRef {
            id,
            source: registry.entries[index].source.clone(),
        })
    }
    pub fn filter(&mut self, item: Option<&str>) {
        self.navigate(item, true);
    }

    pub fn select_status(&mut self, status: StatusFilter) {
        self.status_filter = status;
        self.query.clear();
        self.station_query.clear();
        self.uses = None;
        self.page = 0;
        if status == StatusFilter::Removed {
            self.hide_removed = false;
        }
    }

    pub fn apply_status_filter(
        &mut self,
        my_recipes: &[CustomRecipeEntry],
        registry: Option<&Registry>,
    ) {
        self.cancel_filter();
        let Some(d) = self.data.clone() else { return };
        self.current = None;
        let keep_cat = self.category_id().map(str::to_owned);
        let (pages, unlisted) = compute_status_filter(
            &d,
            &self.query,
            self.uses,
            self.filter_kind,
            self.show_readonly,
            self.hide_removed,
            self.status_filter,
            my_recipes,
            registry,
        );
        self.apply_filter_output(&d, keep_cat, pages, unlisted);
    }

    pub fn cancel_filter(&mut self) {
        self.filter_due = None;
        self.filter_pending = None;
        self.filter_seq = self.filter_seq.wrapping_add(1);
    }

    pub fn schedule_filter(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        self.filter_due = Some(now + FILTER_DEBOUNCE_SECS);
        self.filter_pending = None;
        self.filter_seq = self.filter_seq.wrapping_add(1);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(FILTER_DEBOUNCE_SECS));
    }

    pub fn poll_filter(
        &mut self,
        ctx: &Context,
        my_recipes: &[CustomRecipeEntry],
        registry: Option<&Registry>,
    ) {
        if let Some(rx) = &self.filter_pending {
            match rx.try_recv() {
                Ok(out) => {
                    self.filter_pending = None;
                    if out.seq == self.filter_seq
                        && let Some(d) = self.data.clone()
                    {
                        self.current = None;
                        self.apply_filter_output(&d, out.keep_cat, out.pages, out.unlisted);
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(32));
                }
                Err(TryRecvError::Disconnected) => {
                    self.filter_pending = None;
                }
            }
        }
        let Some(due) = self.filter_due else { return };
        let now = ctx.input(|i| i.time);
        let remaining = due - now;
        if remaining > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining.min(0.1)));
            return;
        }
        self.filter_due = None;
        let Some(d) = self.data.clone() else { return };
        // Legacy dumps may need `registry` to map EMI IDs to RecipeManager IDs.
        if !d.bridge_v1() && !my_recipes.is_empty() && registry.is_some() {
            self.apply_status_filter(my_recipes, registry);
            return;
        }
        let seq = self.filter_seq;
        let keep_cat = self.category_id().map(str::to_owned);
        let query = self.query.clone();
        let uses = self.uses;
        let filter_kind = self.filter_kind;
        let show_readonly = self.show_readonly;
        let hide_removed = self.hide_removed;
        let status_filter = self.status_filter;
        let my_recipes = my_recipes.to_vec();
        let ctx_bg = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.filter_pending = Some(rx);
        std::thread::spawn(move || {
            let (pages, unlisted) = compute_status_filter(
                &d,
                &query,
                uses,
                filter_kind,
                show_readonly,
                hide_removed,
                status_filter,
                &my_recipes,
                None,
            );
            let _ = tx.send(FilterOutput {
                seq,
                keep_cat,
                pages,
                unlisted,
            });
            ctx_bg.request_repaint();
        });
    }

    fn apply_filter_output(
        &mut self,
        d: &Dump,
        keep_cat: Option<String>,
        pages: Vec<(usize, Vec<usize>)>,
        unlisted: Vec<String>,
    ) {
        self.pages = pages;
        self.unlisted = unlisted;
        if let Some(cid) = keep_cat
            && let Some(pos) = self
                .pages
                .iter()
                .position(|(ci, _)| d.categories[*ci].id == cid)
        {
            self.category = pos;
        } else {
            self.category = 0;
            self.page = 0;
        }
        if let Some((_, list)) = self.pages.get(self.category) {
            self.page = self.page.min(list.len().saturating_sub(1));
        } else {
            self.page = 0;
        }
        self.restore_template();
    }
    pub fn begin_navigation(&mut self, item: Option<&str>, uses: bool) {
        if self.data.is_none() {
            return;
        }
        self.cancel_filter();
        self.editing = false;
        self.grid = None;
        self.uses = item.map(|_| uses);
        self.query = item.map_or_else(|| self.query.clone(), str::to_owned);
        self.pick = None;
        self.active = true;
        self.category = 0;
        self.offset = 0;
        self.page = 0;
        self.current = None;
        self.pages.clear();
    }
    pub fn navigate(&mut self, item: Option<&str>, uses: bool) {
        self.begin_navigation(item, uses);
        let Some(d) = &self.data else { return };
        let q = self.query.trim().to_lowercase();
        for (i, c) in d.categories.iter().enumerate() {
            if !d.bridge_v1() && excluded(c) {
                continue;
            }
            let all = q.is_empty() || contains_lower(&c.title, &q) || contains_lower(&c.id, &q);
            let pages: Vec<_> = c
                .recipes
                .iter()
                .enumerate()
                .filter(|(_, r)| self.show_readonly || actionable(r))
                .filter(|(_, r)| {
                    if let Some(id) = item {
                        r.slots
                            .iter()
                            .any(|s| s.matches_resource(d, self.filter_kind, id, uses))
                    } else {
                        all || r.id.contains(&q)
                            || r.slots
                                .iter()
                                .any(|s| s.entries.iter().any(|id| id.contains(&q)))
                    }
                })
                .map(|(i, _)| i)
                .collect();
            if !pages.is_empty() {
                self.pages.push((i, pages))
            }
        }
        self.pages
            .sort_by_key(|(i, _)| !d.categories[*i].id.starts_with("minecraft:"));
    }
    fn background(
        &mut self,
        ctx: &Context,
        game: &Path,
        name: &str,
        registry: Option<&Registry>,
    ) -> Option<Arc<Background>> {
        if let Some(tex) = self.backgrounds.get(name) {
            return tex.clone();
        }
        if self.loading.is_none() {
            let (tx, rx) = mpsc::channel();
            self.loading = Some(rx);
            let (game, name, ctx) = (game.to_owned(), name.to_owned(), ctx.clone());
            let sources = if name == IE_GUI || name == occultism::GLYPH {
                Some(registry?.asset_sources.clone())
            } else {
                None
            };
            std::thread::spawn(move || {
                let icon = if let Some(asset_sources) = sources {
                    let source = Source {
                        game,
                        client: None,
                        asset_sources,
                    };
                    if name == IE_GUI {
                        source.gui_atlas("immersiveengineering", &name, 128)
                    } else {
                        source.gui_atlas("occultism", &name, 16)
                    }
                } else {
                    recipe_dump::background(&game, &name)
                };
                let _ = tx.send((name, icon));
                ctx.request_repaint();
            });
        }
        None
    }
}
pub(super) fn cycle<'a>(ctx: &Context, id: &'a str, tags: &'a Tags) -> &'a str {
    let Some(items) = recipe_dump::members(tags, id).filter(|v| !v.is_empty()) else {
        return id;
    };
    let time = ctx.input(|i| i.time);
    if items.len() > 1 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(1. - time.fract()));
    }
    &items[time as usize % items.len()]
}
#[allow(clippy::too_many_arguments)]
fn compute_status_filter(
    d: &Dump,
    query: &str,
    uses: Option<bool>,
    filter_kind: Material,
    show_readonly: bool,
    hide_removed: bool,
    status_filter: StatusFilter,
    my_recipes: &[CustomRecipeEntry],
    registry: Option<&Registry>,
) -> (Vec<(usize, Vec<usize>)>, Vec<String>) {
    let q = query.trim().to_lowercase();
    let item_filter = if uses.is_some() && !q.is_empty() {
        Some(query.trim().to_owned())
    } else {
        None
    };
    let uses = uses.unwrap_or(true);
    let mut represented = HashSet::new();
    let mut unlisted = Vec::new();
    let mut pages = Vec::new();
    for (i, c) in d.categories.iter().enumerate() {
        if !d.bridge_v1() && excluded(c) {
            continue;
        }
        let all = q.is_empty() || contains_lower(&c.title, &q) || contains_lower(&c.id, &q);
        let cat_pages: Vec<_> = c
            .recipes
            .iter()
            .enumerate()
            .filter(|(_, r)| show_readonly || actionable(r))
            .filter(|(_, r)| {
                let (resolved, st) = if my_recipes.is_empty() {
                    (String::new(), RecipeStatus::Normal)
                } else {
                    display_status(r, registry, my_recipes)
                };
                if st != RecipeStatus::Normal {
                    represented.insert(resolved.clone());
                }
                let query_ok = if let Some(id) = &item_filter {
                    let matches = |s: &Slot| s.matches_resource(d, filter_kind, id, uses);
                    r.slots.iter().any(matches)
                        || (st == RecipeStatus::Modified
                            && replacement(&resolved, my_recipes).is_some_and(|(_, payload)| {
                                let mut slots =
                                    recipe_dump::normalize_crafting_slots(&c.id, r.slots.clone());
                                crate::recipe_patch::project_slots(
                                    &c.id,
                                    &payload.to_draft(),
                                    &mut slots,
                                );
                                slots.iter().any(matches)
                            }))
                } else {
                    all || r.id.contains(&q)
                        || r.slots
                            .iter()
                            .any(|s| s.entries.iter().any(|id| id.contains(&q)))
                };
                if !query_ok {
                    return false;
                }
                if status_filter != StatusFilter::Removed
                    && hide_removed
                    && st == RecipeStatus::Removed
                {
                    return false;
                }
                match status_filter {
                    StatusFilter::All => true,
                    StatusFilter::Active => st != RecipeStatus::Removed,
                    StatusFilter::Modified => st == RecipeStatus::Modified,
                    StatusFilter::Removed => st == RecipeStatus::Removed,
                    StatusFilter::New => st == RecipeStatus::New,
                }
            })
            .map(|(i, _)| i)
            .collect();
        if !cat_pages.is_empty() {
            pages.push((i, cat_pages));
        }
    }
    pages.sort_by_key(|(i, _)| !d.categories[*i].id.starts_with("minecraft:"));
    // A fresh dump can already reflect the script, so removed recipes
    // may no longer have a station. Keep their project entries reachable.
    if item_filter.is_none() {
        for entry in my_recipes.iter().filter(|e| e.enabled) {
            let id = patch_target(entry);
            let matches = match status_filter {
                StatusFilter::Removed => entry.kind == CustomRecipeKind::Remove,
                StatusFilter::New => {
                    entry.kind == CustomRecipeKind::Add
                        && !entry.payload.as_ref().is_some_and(|p| p.replaces)
                }
                StatusFilter::Modified => {
                    entry.kind == CustomRecipeKind::Add
                        && entry.payload.as_ref().is_some_and(|p| p.replaces)
                        && entry_status(id, my_recipes) == RecipeStatus::Modified
                }
                _ => false,
            };
            if matches
                && !represented.contains(id)
                && (q.is_empty() || contains_lower(id, &q) || contains_lower(&entry.title, &q))
            {
                unlisted.push(id.to_owned());
            }
        }
    }
    (pages, unlisted)
}

fn display_status(
    r: &recipe_dump::Recipe,
    registry: Option<&Registry>,
    entries: &[CustomRecipeEntry],
) -> (String, RecipeStatus) {
    use recipe_dump::Source;
    let id = match r.source {
        Source::Legacy => resolved_recipe_id(&r.id, registry),
        Source::RecipeManager => r.id.clone(),
        Source::BridgeFurnace => match crate::bridge_v1::furnace_filter(r) {
            Some(f) => f.summary(),
            None => return (r.id.clone(), RecipeStatus::Normal),
        },
        _ => return (r.id.clone(), RecipeStatus::Normal),
    };
    let status = entry_status(&id, entries);
    (id, status)
}
pub(super) fn resolved_recipe_id(raw: &str, registry: Option<&Registry>) -> String {
    let trimmed = raw.trim();
    if recipe_dump::exact_id(trimmed) {
        return trimmed.to_owned();
    }
    if let Some(source) = recipe_dump::source_id(trimmed) {
        if let Some(reg) = registry
            && let Some(orig) = Browser::original(reg, source.clone())
        {
            return orig.id;
        }
        return source;
    }
    trimmed.to_owned()
}
pub(super) fn patch_target(entry: &CustomRecipeEntry) -> &str {
    match entry.kind {
        CustomRecipeKind::Remove => entry
            .remove_filter
            .as_ref()
            .and_then(RemoveFilter::exact_id)
            .unwrap_or_else(|| {
                entry
                    .id
                    .strip_prefix("remove:id: ")
                    .or_else(|| entry.id.strip_prefix("remove:"))
                    .unwrap_or(&entry.id)
            }),
        CustomRecipeKind::Add => entry
            .payload
            .as_ref()
            .map(|p| p.id.trim())
            .filter(|id| !id.is_empty())
            .unwrap_or(&entry.id),
    }
}

pub(super) fn matches_removed_recipe(entry: &CustomRecipeEntry, recipe_id: &str) -> bool {
    if entry.kind != CustomRecipeKind::Remove {
        return false;
    }
    let norm = recipe_id.trim();
    if norm.is_empty() {
        return false;
    }
    if entry
        .remove_filter
        .as_ref()
        .and_then(|f| f.exact_id())
        .is_some_and(|id| id.trim() == norm)
    {
        return true;
    }
    let eid = entry.id.trim();
    let etitle = entry.title.trim();
    eid == norm
        || eid == format!("remove:{norm}")
        || eid == format!("remove:id: {norm}")
        || etitle == norm
        || etitle == format!("id: {norm}")
}
pub(super) fn matches_added_recipe(entry: &CustomRecipeEntry, recipe_id: &str) -> bool {
    if entry.kind != CustomRecipeKind::Add {
        return false;
    }
    let norm = recipe_id.trim();
    if norm.is_empty() {
        return false;
    }
    entry.id.trim() == norm
        || entry.payload.as_ref().is_some_and(|p| {
            p.id.trim() == norm
                || p.original_furnace
                    .as_ref()
                    .is_some_and(|f| f.summary() == norm)
        })
}
pub(super) fn matches_recipe_entry(entry: &CustomRecipeEntry, recipe_id: &str) -> bool {
    matches_removed_recipe(entry, recipe_id) || matches_added_recipe(entry, recipe_id)
}
pub(super) fn replacement<'a>(
    id: &str,
    entries: &'a [CustomRecipeEntry],
) -> Option<(&'a CustomRecipeEntry, &'a RecipePayload)> {
    entries
        .iter()
        .filter(|e| e.enabled && matches_added_recipe(e, id))
        .find_map(|e| Some((e, e.payload.as_ref().filter(|p| p.replaces)?)))
}
pub(super) fn entry_status(id: &str, my_recipes: &[CustomRecipeEntry]) -> RecipeStatus {
    if my_recipes
        .iter()
        .any(|e| e.enabled && matches_removed_recipe(e, id))
    {
        return RecipeStatus::Removed;
    }
    if let Some(add) = my_recipes
        .iter()
        .find(|e| e.enabled && matches_added_recipe(e, id))
    {
        if add.payload.as_ref().is_some_and(|p| p.replaces) {
            return RecipeStatus::Modified;
        }
        return RecipeStatus::New;
    }
    RecipeStatus::Normal
}

pub(super) fn category_title<'a>(c: &'a recipe_dump::Category, t: &Text) -> &'a str {
    if c.title != c.id {
        return &c.title;
    }
    match c.id.as_str() {
        "minecraft:crafting_shaped" => t.bridge_categories[0],
        "minecraft:crafting_shapeless" => t.bridge_categories[1],
        "minecraft:crafting_special" => t.bridge_categories[2],
        "minecraft:blasting" => t.bridge_categories[3],
        "minecraft:smoking" => t.bridge_categories[4],
        "minecraft:campfire_cooking" => t.bridge_categories[5],
        "minecraft:stonecutting" => t.bridge_categories[6],
        "minecraft:smithing" => t.bridge_categories[7],
        "minecraft:smithing_transform" => t.bridge_categories[8],
        "minecraft:smithing_trim" => t.bridge_categories[9],
        "minecraft:smelting" => t.recipe_smelting,
        _ => &c.title,
    }
}
pub(super) fn slot_icon_id<'a>(s: &'a recipe_dump::Slot, fallback: &'a str) -> &'a str {
    if let Some(variants) = s.extra.get("variants").and_then(|v| v.as_array()) {
        for v in variants {
            if let Some(data) = v
                .pointer("/components/minecraft:custom_data")
                .and_then(|d| d.as_object())
            {
                for key in ["GunId", "AttachmentId", "AmmoId"] {
                    if let Some(id) = data.get(key).and_then(|v| v.as_str())
                        && crate::recipes::valid_id(id)
                    {
                        return id;
                    }
                }
            }
        }
    }
    fallback
}

pub(super) fn category_icon_id(c: &recipe_dump::Category) -> &str {
    c.icon_item
        .as_ref()
        .or(c.workstations.first())
        .or_else(|| {
            c.recipes
                .first()?
                .slots
                .iter()
                .find(|s| s.output())?
                .entries
                .first()
        })
        .unwrap_or(&c.id)
}

fn paint(
    ui: &Ui,
    rect: Rect,
    id: &str,
    textures: &HashMap<String, Option<TextureHandle>>,
    visible: &mut Vec<String>,
) {
    visible.push(id.into());
    if let Some(Some(tex)) = textures.get(id) {
        ui.painter().image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            id.rsplit(':')
                .next()
                .unwrap_or(id)
                .chars()
                .take(3)
                .collect::<String>(),
            FontId::monospace(11.),
            EMI_INK,
        );
    }
}

fn recipe_action(ui: &Ui, resp: &Response) -> Option<bool> {
    let hot = resp.hovered() && !ui.ctx().wants_keyboard_input();
    if resp.secondary_clicked() || hot && ui.input(|i| i.key_pressed(Key::U)) {
        Some(true)
    } else if resp.clicked() || hot && ui.input(|i| i.key_pressed(Key::R)) {
        Some(false)
    } else {
        None
    }
}
fn substance_tip(ui: &mut Ui, t: &Text, id: &str, v: Option<&Substance>) {
    if let Some(v) = v {
        ui.strong(v.name(t.russian));
    }
    ui.label(id);
    if let Some(v) = v
        && !v.tags.is_empty()
    {
        ui.weak(v.tags.join(" "));
    }
}
fn paint_substance(
    ui: &Ui,
    rect: Rect,
    kind: Material,
    v: Option<&Substance>,
    tex: Option<&TextureHandle>,
) {
    let tint = v
        .and_then(|v| v.tint)
        .map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
    let p = ui.painter();
    if let Some(tex) = tex {
        let h = (tex.size()[0] as f32 / tex.size()[1] as f32).min(1.);
        p.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., h)),
            tint.unwrap_or(Color32::WHITE),
        );
    } else {
        let color = tint.unwrap_or(if kind == Material::Fluid {
            Color32::from_rgb(50, 132, 220)
        } else {
            Color32::from_rgb(57, 191, 143)
        });
        p.rect_filled(rect, 0., color);
        let unit = rect.size() / 8.;
        for (x, y, w) in [(1., 1., 3.), (5., 2., 2.), (2., 5., 2.), (4., 6., 3.)] {
            p.rect_filled(
                Rect::from_min_size(rect.min + unit * vec2(x, y), unit * vec2(w, 1.)),
                0.,
                Color32::from_white_alpha(100),
            );
        }
        mc::bevel(
            p,
            rect,
            Color32::from_white_alpha(110),
            Color32::from_black_alpha(95),
        );
    }
}
fn energy_label(amount: u64, unit: &str) -> String {
    let n = amount.to_string();
    let mut out = String::new();
    for (i, c) in n.chars().enumerate() {
        if i > 0 && (n.len() - i) % 3 == 0 {
            out.push(' ')
        }
        out.push(c)
    }
    format!("{out} {unit}")
}
fn format_ticks_seconds(ticks: u64) -> String {
    let secs = ticks as f64 / 20.0;
    let text = format!("{secs:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn recipe_settings<'a>(
    mut icon: impl FnMut(&mut Ui, Rect, &str),
    held: Option<&'a str>,
    ui: &mut Ui,
    t: &Text,
    category: &recipe_dump::Category,
    raw: &serde_json::Value,
    modern: bool,
    editable: bool,
    edited: &mut Option<serde_json::Value>,
) {
    use serde_json::json;
    let names = t.recipe_parameters;
    let fields = crate::recipe_patch::parameters(raw, modern);
    let mut draw = |ui: &mut Ui, field: &crate::recipe_patch::Parameter| {
        let name = field.key.replace('_', "").to_ascii_lowercase();
        let label = match name.as_str() {
            "techlevel" | "tier" => names[0],
            "heatrequirement" | "requiredheat" => names[1],
            "loops" => names[2],
            "mode" => names[14],
            "source" | "sourcecost" => names[19],
            "exp" => names[20],
            "cost" => names[21],
            "level" => t.enchantments[3],
            "summonnumber" => t.occultism[8],
            "spiritmaxage" => t.occultism[9],
            "consume" => names[13],
            _ if crate::recipe_patch::is_time_param(&name) => names[3],
            _ => field.key.as_str(),
        };
        let mut next = field.value.clone();
        ui.push_id((&field.parent, &field.key), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(label)
                    .on_hover_text(format!("{}/{}", field.parent, field.key));
                if let Some(mut n) = next.as_u64() {
                    // The armor serializer stores a zero-based target tier.
                    let offset =
                        u64::from(name == "tier" && raw["type"] == "ars_nouveau:armor_upgrade");
                    n = n.saturating_add(offset);
                    if editable && n <= i32::MAX as u64 {
                        let min = if offset != 0
                            || name == "level"
                            || name == "loops"
                            || name == "summonnumber"
                            || crate::recipe_patch::is_time_param(&name)
                        {
                            1
                        } else {
                            0
                        };
                        let before = n;
                        if name == "loops" && ui.add_enabled(n > 1, Button::new("−")).clicked() {
                            n -= 1;
                        }
                        ui.add(DragValue::new(&mut n).range(min..=i32::MAX as u64));
                        if name == "loops"
                            && ui
                                .add_enabled(n < i32::MAX as u64, Button::new("+"))
                                .clicked()
                        {
                            n += 1;
                        }
                        if crate::recipe_patch::is_time_param(&name) {
                            let secs = format_ticks_seconds(n);
                            ui.weak(format!("= {secs} {}", names[22]));
                        }
                        if n != before {
                            next = json!(n - offset);
                        }
                    } else {
                        ui.monospace(n.to_string());
                        if crate::recipe_patch::is_time_param(&name) {
                            let secs = format_ticks_seconds(n);
                            ui.weak(format!("= {secs} {}", names[22]));
                        }
                    }
                } else if let Some(mut flag) = next.as_bool() {
                    if ui
                        .add_enabled(editable, Checkbox::without_text(&mut flag))
                        .changed()
                    {
                        next = json!(flag);
                    }
                } else if let Some(value) = field.value.as_str() {
                    let choices = field.choices(raw);
                    let localized = |key: &str| match key {
                        "none" => Some(names[5]),
                        "heated" => Some(names[6]),
                        "superheated" => Some(names[7]),
                        "draconium" => Some(names[8]),
                        "wyvern" => Some(names[9]),
                        "draconic" => Some(names[10]),
                        "chaotic" => Some(names[11]),
                        "inscribe" if name == "mode" => Some(names[15]),
                        "press" if name == "mode" => Some(names[16]),
                        "cool" if name == "mode" => Some(names[17]),
                        "heat" if name == "mode" => Some(names[18]),
                        _ => None,
                    };
                    let text = if choices.contains(&value) || name == "mode" {
                        localized(value).unwrap_or(value)
                    } else {
                        value
                    };
                    if editable {
                        ComboBox::from_id_salt("setting")
                            .selected_text(text)
                            .show_ui(ui, |ui| {
                                if choices.is_empty() {
                                    // Restrict unknown enums to values observed for this serializer and path.
                                    let values = category
                                        .recipes
                                        .iter()
                                        .filter_map(|r| {
                                            let other = r.raw_json.as_ref()?;
                                            if other["type"] != raw["type"] {
                                                return None;
                                            }
                                            other.pointer(&field.parent)?.get(&field.key)?.as_str()
                                        })
                                        .collect::<std::collections::BTreeSet<_>>();
                                    for v in values {
                                        ui.selectable_value(
                                            &mut next,
                                            json!(v),
                                            if name == "mode" {
                                                localized(v).unwrap_or(v)
                                            } else {
                                                v
                                            },
                                        );
                                    }
                                } else {
                                    for &v in choices {
                                        ui.selectable_value(
                                            &mut next,
                                            json!(v),
                                            localized(v).unwrap_or(v),
                                        );
                                    }
                                }
                            });
                    } else {
                        ui.label(text).on_hover_text(value);
                    }
                }
            });
        });
        if next != field.value {
            field.set(edited.get_or_insert_with(|| raw.clone()), next);
        }
    };
    for field in fields.iter().filter(|f| f.parent.is_empty()) {
        draw(ui, field);
    }
    let mut action = None;
    if let Some(steps) = raw["sequence"].as_array() {
        use crate::recipe_patch::{StepEdit, simple_input, workpiece};
        let labels = t.recipe_steps;
        let part = workpiece(raw);
        let can_edit = editable && part.is_some();
        CollapsingHeader::new(format!("{} ({})", names[4], steps.len()))
            .id_salt(("steps", editable))
            .default_open(false)
            .show(ui, |ui| {
                if let Some(part) = part {
                    ui.label(format!("{} · {part}", labels[0]));
                    if can_edit {
                        ui.weak(labels[1]);
                    }
                }
                let mut slot = |ui: &mut Ui, id: &str, output: bool| {
                    let (rect, response) = ui.allocate_exact_size(Vec2::splat(44.), Sense::click());
                    response.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            if id.is_empty() { labels[2] } else { id },
                        )
                    });
                    let allowed = can_edit
                        && held
                            .is_some_and(|v| Some(v) != part && (!output || !v.starts_with('#')));
                    mc::mc_slot(
                        ui.painter(),
                        rect,
                        response.hovered(),
                        allowed && response.hovered(),
                    );
                    if id.is_empty() {
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "+",
                            FontId::proportional(22.),
                            EMI_INK,
                        );
                    } else {
                        icon(ui, rect.shrink(4.), id);
                    }
                    let response =
                        response.on_hover_text(if id.is_empty() { labels[2] } else { id });
                    (allowed && response.clicked(), response.secondary_clicked())
                };
                if can_edit && let Some(results) = raw["results"].as_array() {
                    let weights = crate::recipe_patch::AssemblyWeights::read(raw);
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(t.recipe_output);
                        if let Some(w) = &weights {
                            ui.label(format!(
                                "{} {:.2}%   ·   {} {:.2}%",
                                labels[8],
                                100. * w.share(0),
                                labels[9],
                                100. * (1. - w.share(0))
                            ));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (i, node) in results.iter().enumerate() {
                            let Some(key) = crate::recipe_patch::result_key(node) else {
                                continue;
                            };
                            let id = node[key].as_str().unwrap();
                            let mut clicked = (false, false);
                            if let Some(w) = &weights
                                && results.len() > 1
                            {
                                ui.allocate_ui_with_layout(
                                    vec2(68., 78.),
                                    Layout::top_down(Align::Center),
                                    |ui| {
                                        clicked = slot(ui, id, true);
                                        let mut percent = w.share(i) * 100.;
                                        let response = ui
                                            .add(
                                                DragValue::new(&mut percent)
                                                    .range(0.0..=100.0)
                                                    .speed(0.1)
                                                    .max_decimals(2)
                                                    .suffix("%"),
                                            )
                                            .on_hover_text(format!("{id}\n{}", labels[10]));
                                        if response.changed() {
                                            action = Some(StepEdit::Percent(i, percent));
                                        }
                                    },
                                );
                            } else {
                                clicked = slot(ui, id, true);
                            }
                            if clicked.1 && i > 0 && weights.is_some() {
                                action = Some(StepEdit::RemoveResult(i));
                            } else if clicked.0
                                && let Some(value) = held
                            {
                                action = Some(StepEdit::Result(i, value));
                            }
                        }
                        if weights.is_some() {
                            let item =
                                held.filter(|id| crate::recipes::valid_id(id) && Some(*id) != part);
                            let add = ui.add_sized(
                                Vec2::splat(44.),
                                Button::new(RichText::new("+").size(22.)),
                            );
                            add.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, t.recipe_add_output)
                            });
                            if add.on_hover_text(t.recipe_add_output).clicked() {
                                action = Some(StepEdit::AddResult(item));
                            }
                        }
                    });
                    if weights.is_some() {
                        ui.weak(labels[11]);
                    }
                }
                let mut input =
                    |ui: &mut Ui,
                     node: &serde_json::Value,
                     path: Option<(usize, usize, Option<usize>)>,
                     action: &mut Option<StepEdit<'a>>| {
                        let id = if node["item"] == "" {
                            String::new()
                        } else if let Some(id) = simple_input(node) {
                            id
                        } else {
                            return;
                        };
                        if !can_edit {
                            ui.monospace(id);
                        } else if slot(ui, &id, false).0
                            && let Some(value) = held
                        {
                            *action = Some(StepEdit::Replace(path, value));
                        }
                    };
                if part.is_some() {
                    ui.strong(labels[6]);
                    input(ui, &raw["ingredient"], None, &mut action);
                }
                for (i, step) in steps.iter().take(64).enumerate() {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!(
                            "{}. {}",
                            i + 1,
                            step["type"].as_str().unwrap_or("?")
                        ));
                        if can_edit {
                            for (label, enabled, edit) in [
                                (labels[3], i > 0, StepEdit::Up(i)),
                                (labels[4], i + 1 < steps.len(), StepEdit::Down(i)),
                                (labels[5], steps.len() < 64, StepEdit::Duplicate(i)),
                                (t.delete, steps.len() > 1, StepEdit::Remove(i)),
                            ] {
                                if ui.add_enabled(enabled, Button::new(label)).clicked() {
                                    action = Some(edit);
                                }
                            }
                        }
                    });
                    let path = format!("/sequence/{i}");
                    if part.is_some()
                        && let Some(inputs) = step["ingredients"].as_array()
                    {
                        for (j, node) in inputs.iter().enumerate().skip(1) {
                            if let Some(options) = node.as_array() {
                                ui.weak(labels[7]);
                                for (k, option) in options.iter().enumerate() {
                                    input(ui, option, Some((i, j, Some(k))), &mut action);
                                }
                            } else if let Some((id, mut amount)) =
                                crate::recipe_patch::fluid_amount(node)
                            {
                                ui.horizontal_wrapped(|ui| {
                                    ui.monospace(id);
                                    if ui
                                        .add_enabled(
                                            can_edit,
                                            DragValue::new(&mut amount)
                                                .range(1..=i32::MAX as u64)
                                                .suffix(" mB"),
                                        )
                                        .changed()
                                    {
                                        action = Some(StepEdit::Amount(i, j, amount));
                                    }
                                });
                            } else {
                                input(ui, node, Some((i, j, None)), &mut action);
                            }
                        }
                    }
                    for field in fields.iter().filter(|f| f.parent == path) {
                        draw(ui, field);
                    }
                }
            });
    }
    if fields.iter().any(|f| f.parent.starts_with("/ingredients/")) {
        ui.collapsing(names[12], |ui| {
            for field in fields
                .iter()
                .filter(|f| f.parent.starts_with("/ingredients/"))
            {
                let item = &raw.pointer(&field.parent).unwrap()["ingredient"];
                let title = item["item"]
                    .as_str()
                    .or_else(|| item["tag"].as_str())
                    .or_else(|| item.as_str())
                    .unwrap_or(&field.parent);
                ui.horizontal_wrapped(|ui| {
                    let index = field
                        .parent
                        .rsplit('/')
                        .next()
                        .and_then(|n| n.parse::<usize>().ok())
                        .unwrap_or(0);
                    ui.monospace(format!("{}. {}", index + 1, title));
                    draw(ui, field);
                });
            }
        });
    }
    if let Some(action) = action {
        crate::recipe_patch::edit_step(edited.get_or_insert_with(|| raw.clone()), action);
    }
}

impl RecipeView {
    pub(super) fn resource_picker(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        height: f32,
    ) -> Option<Vec<String>> {
        let d = self.browser.data.as_ref()?;
        let width = (ui.available_width() - 8.) / 3.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (kind, label) in [Material::Item, Material::Fluid, Material::Chemical]
                .into_iter()
                .zip(t.resource_tabs)
            {
                let label = kind.catalog(d).map_or_else(
                    || label.to_owned(),
                    |c| format!("{label} {}", c.entries.len()),
                );
                if ui
                    .add(
                        mc_button(&label)
                            .fit(width)
                            .selected(self.browser.tab == kind),
                    )
                    .clicked()
                {
                    self.browser.tab = kind;
                }
            }
        });
        let kind = self.browser.tab;
        let catalog = kind.catalog(d)?;
        ui.add(
            TextEdit::singleline(&mut self.browser.material_query)
                .hint_text(t.resource_search)
                .desired_width(f32::INFINITY),
        );
        let q = self.browser.material_query.trim().to_lowercase();
        let editing = self.browser.editing;
        let domain = crate::recipe_patch::ResourceDomain::from_material(kind);
        let mut entries: Vec<(String, Option<&recipe_dump::Substance>)> = catalog
            .entries
            .iter()
            .filter(|(id, v)| v.matches(id, &q))
            .map(|(id, v)| (id.clone(), Some(v)))
            .collect();
        if editing || q.starts_with('#') {
            let tag_q = q.strip_prefix('#').unwrap_or(&q);
            for tag_id in catalog.tags.keys() {
                if tag_id.contains(tag_q) {
                    let prefixed = if tag_id.starts_with('#') {
                        tag_id.clone()
                    } else {
                        format!("#{tag_id}")
                    };
                    entries.push((prefixed, None));
                }
            }
        }
        let mut visible = vec![];
        let mut picked_brush: Option<String> = None;
        let cols = (((ui.available_width() + 6.) / 50.).floor() as usize).max(1);
        let side = ((ui.available_width() + 6.) / cols as f32 - 6.)
            .floor()
            .max(1.);
        ui.spacing_mut().item_spacing = Vec2::splat(6.);
        ScrollArea::vertical()
            .id_salt(("materials", kind as u8))
            .max_height((height - 86.).max(60.))
            .show_rows(ui, side, entries.len().div_ceil(cols), |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        for (id, v) in entries.iter().skip(row * cols).take(cols) {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(side), Sense::click());
                            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, id));
                            let selected = if editing {
                                self.held.as_deref() == Some(id.as_str())
                                    && self.held_domain == Some(domain)
                            } else {
                                self.browser.filter_kind == kind && self.browser.query == *id
                            };
                            mc::mc_slot(ui.painter(), rect, resp.hovered(), selected);
                            let lookup = id.strip_prefix('#').unwrap_or(id.as_str());
                            let icon_id = v.map_or_else(
                                || {
                                    recipe_dump::members(&catalog.tags, id)
                                        .and_then(|m| m.first())
                                        .map_or(lookup, String::as_str)
                                },
                                |_| lookup,
                            );
                            let icon_sub = v.or_else(|| catalog.entries.get(icon_id));
                            let key = kind.key(icon_id);
                            paint_substance(
                                ui,
                                rect.shrink(5.),
                                kind,
                                icon_sub,
                                self.textures.get(&key).and_then(Option::as_ref),
                            );
                            if id.starts_with('#') {
                                ui.painter().text(
                                    rect.right_top() + vec2(-3., 2.),
                                    Align2::RIGHT_TOP,
                                    "#",
                                    FontId::monospace(10.),
                                    mc::GOLD,
                                );
                            }
                            visible.push(key);
                            if editing {
                                if resp.clicked() {
                                    picked_brush = Some(id.clone());
                                    ui.ctx().request_repaint();
                                }
                            } else if let Some(uses) = recipe_action(ui, &resp) {
                                self.browser.filter_kind = kind;
                                self.pending_context = Some(if uses {
                                    ContextAction::Uses(id.clone())
                                } else {
                                    ContextAction::ShowRecipes(id.clone())
                                });
                            }
                            resp.on_hover_ui(|ui| {
                                if let Some(sub) = *v {
                                    substance_tip(ui, t, id, Some(sub));
                                } else {
                                    ui.strong(id);
                                    if let Some(members) = recipe_dump::members(&catalog.tags, id) {
                                        ui.label(members.join(", "));
                                    }
                                }
                            });
                        }
                    });
                }
            });
        if let Some(id) = picked_brush {
            self.set_brush(id, domain);
        }
        Some(visible)
    }
    pub(super) fn dump_card(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        registry: Option<&Registry>,
        visible: &mut Vec<String>,
    ) {
        let b = &mut self.browser;
        let d = b.data.clone().unwrap();
        if b.pages.is_empty() {
            ui.add_space(20.);
            ui.weak(t.recipe_no_matches);
            return;
        }
        b.category = b.category.min(b.pages.len().saturating_sub(1));
        let mut nav: Option<(String, bool, Material)> = None;
        let width = ui.available_width();
        b.category = b.category.min(b.pages.len().saturating_sub(1));
        let (ci, pages) = &b.pages[b.category];
        b.page = b.page.min(pages.len().saturating_sub(1));
        let page_count = pages.len();
        let key = (*ci, pages[b.page]);
        let c = &d.categories[key.0];
        let r = &c.recipes[key.1];
        let mechanical = b.editing
            && (is_large_shaped_grid(&c.id)
                || r.raw_json
                    .as_ref()
                    .and_then(|v| v["type"].as_str())
                    .is_some_and(is_large_shaped_grid)
                || b.original_json
                    .as_ref()
                    .and_then(|v| v["type"].as_str())
                    .is_some_and(is_large_shaped_grid));
        let (resolved_id, status) = display_status(r, registry, &self.my_recipes);
        let saved = (!b.editing && status == RecipeStatus::Modified)
            .then(|| replacement(&resolved_id, &self.my_recipes))
            .flatten();
        if b.current != Some(key) {
            b.show_original = false;
        }
        let dark = ui.visuals().dark_mode;

        let card_bg = if dark {
            crate::design::BG_CARD
        } else {
            ui.visuals().faint_bg_color
        };
        let card_border = if dark {
            Stroke::new(1.0_f32, crate::design::BORDER_DARK)
        } else {
            Stroke::new(1.0_f32, Color32::from_gray(210))
        };

        let mut next_page = b.page;
        let mut clear_requested = false;
        let mut slots_changed = false;
        let mut next_craft_kind: Option<Kind> = None;
        Frame::new()
            .fill(card_bg)
            .stroke(card_border)
            .inner_margin(Margin::same(7))
            .show(ui, |ui| {
                ui.set_width((width - 26.).max(160.));
                // Card Header: Station icon + Title + Mode/Status badge | Pagination or Clear button
                ui.horizontal_wrapped(|ui| {
                    let icon_id = category_icon_id(c);
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                    paint(ui, icon_rect, icon_id, &self.textures, visible);
                    ui.label(
                        RichText::new(category_title(c, t))
                            .size(14.5)
                            .strong()
                            .color(ui.visuals().strong_text_color()),
                    );
                    let badge = if b.creating() {
                        Some((
                            t.recipe_badge_new_recipe,
                            Color32::from_rgb(40, 92, 58),
                            Color32::from_rgb(190, 245, 205),
                        ))
                    } else if b.editing {
                        Some((
                            t.recipe_badge_editing,
                            Color32::from_rgb(56, 74, 130),
                            Color32::from_rgb(210, 226, 255),
                        ))
                    } else if status != RecipeStatus::Normal {
                        Some(match status {
                            RecipeStatus::Removed => (
                                t.recipe_status_removed,
                                Color32::from_rgb(138, 42, 46),
                                Color32::from_rgb(254, 215, 215),
                            ),
                            RecipeStatus::Modified => (
                                t.recipe_status_modified,
                                Color32::from_rgb(56, 74, 130),
                                Color32::from_rgb(210, 226, 255),
                            ),
                            RecipeStatus::New => (
                                t.recipe_status_new,
                                Color32::from_rgb(40, 92, 58),
                                Color32::from_rgb(190, 245, 205),
                            ),
                            RecipeStatus::Normal => {
                                ("", Color32::TRANSPARENT, Color32::TRANSPARENT)
                            }
                        })
                    } else {
                        None
                    };
                    if let Some((label, bg, fg)) = badge {
                        Frame::new()
                            .fill(bg)
                            .inner_margin(Margin::symmetric(7, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new(label).size(10.5).strong().color(fg));
                            });
                    }
                    if saved.is_some() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 1.;
                            for (original, label) in [
                                (false, t.recipe_view_custom),
                                (true, t.recipe_view_original),
                            ] {
                                if ui
                                    .add(mc_button(label).selected(b.show_original == original))
                                    .clicked()
                                    && b.show_original != original
                                {
                                    b.show_original = original;
                                    b.current = None;
                                }
                            }
                        });
                    }
                    if b.editing
                        && !mechanical
                        && (b.original_json.is_none() || b.craft_mode.is_some())
                        && (recipe_dump::is_crafting_category(&c.id)
                            || matches!(self.draft.kind, Kind::Shaped | Kind::Shapeless))
                    {
                        let shapeless = b.craft_mode.unwrap_or(self.draft.kind) == Kind::Shapeless;
                        let mode_label = if shapeless {
                            t.recipe_craft_shapeless
                        } else {
                            t.recipe_craft_shaped
                        };
                        if ui.add(mc_button(mode_label).selected(shapeless)).clicked() {
                            next_craft_kind = Some(if shapeless {
                                Kind::Shaped
                            } else {
                                Kind::Shapeless
                            });
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !b.editing {
                            let can_step = page_count > 1;
                            if crate::design::icon_box(
                                ui,
                                vec2(26., 24.),
                                can_step,
                                false,
                                |p, r, c| crate::design::paint_chevron(p, r, true, c),
                            )
                            .clicked()
                            {
                                next_page = (b.page + 1) % page_count;
                            }
                            ui.label(
                                RichText::new(format!("{} / {page_count}", b.page + 1))
                                    .size(12.)
                                    .color(ui.visuals().weak_text_color()),
                            );
                            if crate::design::icon_box(
                                ui,
                                vec2(26., 24.),
                                can_step,
                                false,
                                |p, r, c| crate::design::paint_chevron(p, r, false, c),
                            )
                            .clicked()
                            {
                                next_page = (b.page + page_count - 1) % page_count;
                            }
                        } else if b.creating() && ui.add(mc_button(t.recipe_clear)).clicked() {
                            clear_requested = true;
                        }
                    });
                });
                ui.add_space(8.);

                // Preserve machine coordinates and the original EMI background.
                let modern = self.profile.format == crate::mc_version_profile::Format::Components;
                if b.current != Some(key) {
                    if let Some(creation) = &mut b.creation {
                        if let Some(old) = b.current {
                            creation.drafts.insert(
                                old,
                                TemplateDraft {
                                    grid: b.grid.take(),
                                    slots: std::mem::take(&mut b.slots),
                                    draft: std::mem::take(&mut self.draft),
                                    saved_id: self.editing_entry_id.take(),
                                },
                            );
                        }
                        if let Some(saved) = creation.drafts.remove(&key) {
                            b.grid = saved.grid;
                            b.slots = saved.slots;
                            self.draft = saved.draft;
                            self.editing_entry_id = saved.saved_id;
                        } else {
                            b.grid = None;
                            b.slots = recipe_dump::empty_slots(&c.id, &r.slots);
                            self.draft = recipe_dump::new_draft(&c.id, &b.slots, modern);
                            if let Some(raw) = occultism::template(r) {
                                b.slots = r.slots.clone();
                                self.draft = occultism::new_ritual(r, raw, modern);
                            } else if managed(r)
                                && let Some(raw) = r
                                    .raw_json
                                    .as_ref()
                                    .and_then(crate::recipe_patch::new_assembly)
                            {
                                self.draft.kind = Kind::Custom;
                                self.draft.custom = serde_json::to_string_pretty(&raw).unwrap();
                            }
                            self.editing_entry_id = None;
                        }
                    } else {
                        b.slots = recipe_dump::normalize_crafting_slots(&c.id, r.slots.clone());
                        if !b.editing {
                            b.grid = None;
                            if let Some((_, payload)) = saved.filter(|_| !b.show_original) {
                                b.grid = crate::recipe_patch::project_slots(
                                    &c.id,
                                    &payload.to_draft(),
                                    &mut b.slots,
                                );
                            }
                        }
                        if !(b.editing && self.draft.replaces) {
                            self.draft = card_draft(r, &b.slots, modern);
                            self.editing_entry_id = None;
                        }
                    }
                    b.current = Some(key);
                    b.picking_output = false;
                    b.bonus_slot = None;
                    b.selected = None;
                    b.pick = None;
                    self.show_json = false;
                    self.template_origin = None;
                }

                if mechanical && b.grid.is_none() {
                    let initial = if b.creating() {
                        Some(MechanicalGrid::empty(5, 5))
                    } else {
                        b.original_json.as_ref().and_then(MechanicalGrid::parse)
                    };
                    if let Some((grid, slots)) = initial {
                        b.grid = Some(grid);
                        b.slots = slots;
                        self.draft.kind = Kind::Custom;
                        slots_changed = true;
                    } else {
                        b.patch_failed = true;
                    }
                }
                if b.editing
                    && let Some(grid) = &mut b.grid
                {
                    let (mut w, mut h) = (grid.width, grid.height);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(t.recipe_width);
                        ui.add(DragValue::new(&mut w).range(1..=9));
                        ui.label(t.recipe_height);
                        ui.add(DragValue::new(&mut h).range(1..=9));
                        for n in [3, 5, 7] {
                            if ui.small_button(format!("{n}×{n}")).clicked() {
                                w = n;
                                h = n;
                            }
                        }
                    });
                    if (w, h) != (grid.width, grid.height) {
                        grid.resize(&mut b.slots, w, h);
                        b.selected = None;
                        b.pick = None;
                        slots_changed = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        slots_changed |= ui.checkbox(&mut grid.mirrored, t.recipe_mirror).changed();
                        ui.label(t.recipe_count);
                        slots_changed |= ui
                            .add(
                                DragValue::new(&mut b.slots.last_mut().unwrap().count)
                                    .range(1..=99),
                            )
                            .changed();
                    });
                }
                // Keep the exact ID and copy action directly above the machine.
                let caption = if b.creating() {
                    &c.id
                } else if b.editing && !self.draft.id.is_empty() {
                    &self.draft.id
                } else if r.source == recipe_dump::Source::BridgeFurnace {
                    &r.id
                } else {
                    &resolved_id
                };
                let strip_bg = if status == RecipeStatus::Removed && !b.creating() {
                    Color32::from_rgb(48, 22, 26)
                } else if dark {
                    mc::BG_DEEP
                } else {
                    Color32::from_gray(236)
                };
                let strip_border = if status == RecipeStatus::Removed && !b.creating() {
                    Stroke::new(1.0_f32, Color32::from_rgb(128, 52, 60))
                } else {
                    card_border
                };
                Frame::new()
                    .fill(strip_bg)
                    .stroke(strip_border)
                    .inner_margin(Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let mut rt = RichText::new(caption).monospace().size(11.5);
                            if status == RecipeStatus::Removed && !b.creating() {
                                rt = rt.strikethrough().color(Color32::from_rgb(245, 165, 165));
                            } else {
                                rt = rt.color(ui.visuals().weak_text_color());
                            }
                            let text_w = (ui.available_width() - 32.).max(60.);
                            ui.allocate_ui(vec2(text_w, 18.), |ui| {
                                ui.add(Label::new(rt).truncate()).on_hover_text(caption);
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if crate::design::small_icon_button(
                                    ui,
                                    true,
                                    crate::design::paint_copy,
                                )
                                .on_hover_text(t.recipe_copy)
                                .clicked()
                                {
                                    ui.ctx().copy_text(caption.clone());
                                }
                            });
                        });
                    });
                let assembly = b.editing
                    && self.draft.kind == Kind::Custom
                    && managed(r)
                    && r.raw_json.as_ref().is_some_and(|raw| {
                        crate::recipe_patch::workpiece(raw).is_some()
                            && (b.original_json.is_some()
                                || (b.creating()
                                    && crate::recipe_patch::result_key(&raw["results"][0])
                                        .is_some()))
                    });
                let new_ritual = b.creating()
                    && occultism::template(r).is_some()
                    && self.draft.kind == Kind::Custom;
                let editable = assembly
                    || new_ritual
                    || (b.editing && b.original_json.is_some() && self.draft.kind == Kind::Custom);
                let mut active_json = if editable {
                    serde_json::from_str::<serde_json::Value>(&self.draft.custom).ok()
                } else {
                    saved.filter(|_| !b.show_original).and_then(|(_, payload)| {
                        serde_json::from_str(&payload.to_draft().custom).ok()
                    })
                };
                let modern_stacks =
                    self.profile.format == crate::mc_version_profile::Format::Components;
                let creating_stack = b.creating()
                    && modern_stacks
                    && !assembly
                    && !new_ritual
                    && b.original_json.is_none();
                if creating_stack {
                    active_json = if self.draft.kind == Kind::Custom {
                        serde_json::from_str(&self.draft.custom).ok()
                    } else {
                        self.draft
                            .template_json(self.profile)
                            .and_then(|s| serde_json::from_str(&s).ok())
                    };
                }
                let mut assembly_changed = false;
                let bindings = if (assembly || !b.editing)
                    && let (Some(template), Some(current)) = (r.raw_json.as_ref(), &active_json)
                    && crate::recipe_patch::workpiece(template).is_some()
                {
                    let creating = b.creating();
                    b.slots.clone_from(&r.slots);
                    crate::recipe_patch::assembly_slots(
                        template,
                        current,
                        &mut b.slots,
                        &d.tags,
                        creating,
                    )
                } else {
                    vec![]
                };
                let active_raw=active_json.as_ref().or(r.raw_json.as_ref());
                let mut captions = dynamic_captions(active_raw,&b.slots);
                if !b.slots.iter().any(Slot::output)&&let Some(modifier)=active_raw.and_then(|v|v["modifier"].as_str()){
                    captions.push((t.param_labels[13].into(),modifier.into()));
                }
                let mut used_universal_bg = false;
                let inner_frame = Frame::new()
                    .fill(EMI_SURFACE)
                    .stroke(Stroke::new(1.5_f32, Color32::from_gray(24)))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        *ui.visuals_mut() = crate::design::visuals(false);
                        ui.set_width(ui.available_width());
                        if b.slots.is_empty() && !b.creating() {
                            ui.vertical(|ui| {
                                ui.colored_label(
                                    Color32::from_rgb(70, 56, 36),
                                    t.recipe_layout_info[0],
                                );
                                ui.label(
                                    RichText::new(t.recipe_layout_info[1])
                                        .size(11.5)
                                        .color(EMI_INK),
                                );
                                if let Some(station) = r
                                    .station_type
                                    .as_deref()
                                    .filter(|s| !s.is_empty() && *s != c.id)
                                {
                                    ui.label(
                                        RichText::new(format!(
                                            "{}: {station}",
                                            t.recipe_layout_info[5]
                                        ))
                                        .monospace()
                                        .size(11.)
                                        .color(EMI_INK),
                                    );
                                }
                                for (k, v) in &captions {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!("{k}:"))
                                                .strong()
                                                .size(11.5)
                                                .color(EMI_INK),
                                        );
                                        ui.label(
                                            RichText::new(v)
                                                .monospace()
                                                .size(11.5)
                                                .color(Color32::from_rgb(40, 40, 40)),
                                        );
                                    });
                                }
                                if r.source == recipe_dump::Source::RecipeManager
                                    && let Some(raw) = active_json.as_ref().or(r.raw_json.as_ref())
                                {
                                    let candidates = crate::recipe_patch::possible_inputs(raw);
                                    if !candidates.is_empty() {
                                        ui.add_space(4.);
                                        ui.separator();
                                        ui.colored_label(
                                            Color32::from_rgb(70, 56, 36),
                                            t.possible_inputs[0],
                                        );
                                        ui.label(
                                            RichText::new(t.possible_inputs[1])
                                                .size(10.5)
                                                .color(Color32::from_rgb(75, 70, 60)),
                                        );
                                        for cand in &candidates {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new(format!("{}:", cand.field_path))
                                                        .strong()
                                                        .size(11.)
                                                        .color(EMI_INK),
                                                );
                                                let value_text = if cand.options.len() > 1 {
                                                    format!(
                                                        "{} ({})",
                                                        cand.options.join(" | "),
                                                        t.possible_inputs[2]
                                                    )
                                                } else {
                                                    cand.options.join("")
                                                };
                                                ui.label(
                                                    RichText::new(value_text)
                                                        .monospace()
                                                        .size(11.)
                                                        .color(Color32::from_rgb(40, 40, 40)),
                                                );
                                            });
                                        }
                                    }
                                }
                            });
                            return;
                        }
                        let mut size = if let Some(g) = b.grid {
                            vec2((g.width * 18 + 44) as f32, (g.height * 18) as f32)
                        } else {
                            vec2(
                                c.width.max(r.width).clamp(1, 4096) as f32,
                                c.height.max(r.height as u32).clamp(1, 4096) as f32,
                            )
                        };
                        let occult = b.grid.is_none()
                            && c.width == 168
                            && occultism::supported(&c.id, &b.slots);
                        let ritual = occult && c.id == "occultism:ritual";
                        if ritual {
                            size.x = occultism::RITUAL_WIDTH;
                        }
                        let positions = if ritual {
                            occultism::positions(&b.slots)
                        } else {
                            card_positions(&b.slots, size.x as i32)
                        };
                        let mut moved = false;
                        for (s, &(x, y)) in b.slots.iter().zip(&positions) {
                            moved |= (s.x, s.y) != (x, y);
                            let tall_tank = s.material() != Material::Item
                                && (s.width > 18 || s.height > 18)
                                && c.background_png.is_some()
                                && x >= 0
                                && y >= 0
                                && (x as u32) < c.width
                                && (y as u32) < c.height;
                            if !tall_tank {
                                size.x = size
                                    .x
                                    .max(x.saturating_add_unsigned(s.width).min(4096) as f32);
                                size.y = size
                                    .y
                                    .max(y.saturating_add_unsigned(s.height).min(4096) as f32);
                            }
                        }
                        let ppp = ui.ctx().pixels_per_point();
                        let fit = ui.available_width() / size.x;
                        let max_scale = if ui.ctx().content_rect().height() < 600. {
                            2.
                        } else if width >= 640. {
                            4.
                        } else {
                            3.
                        };
                        let scale = ((fit.min(max_scale) * ppp).floor() / ppp)
                            .max(1. / ppp)
                            .min(fit);
                        let sprites = if !moved
                            && b.grid.is_none()
                            && !r.grid_fallback
                            && c.id.starts_with("immersiveengineering:")
                        {
                            machine_sprites(&c.id, (c.width, c.height), &b.slots)
                        } else {
                            None
                        };
                        let atlas = sprites
                            .as_ref()
                            .and_then(|_| b.background(ui.ctx(), &d.game, IE_GUI, registry));
                        let bg = c
                            .background_png
                            .as_deref()
                            .filter(|_| {
                                sprites.is_none()
                                    && b.grid.is_none()
                                    && (!r.grid_fallback || occult)
                            })
                            .and_then(|name| b.background(ui.ctx(), &d.game, name, registry));
                        let (area, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), size.y * scale),
                            Sense::hover(),
                        );
                        let origin = ((area.center() - size * scale * 0.5).to_vec2() * ppp)
                            .round()
                            .to_pos2()
                            / ppp;
                        if let Some(sprites) = &sprites {
                            for &([u, v, w, h], [x, y]) in sprites {
                                let rect = Rect::from_min_size(
                                    origin + vec2(x as f32, y as f32) * scale,
                                    vec2(w as f32, h as f32) * scale,
                                );
                                if let Some(tex) = &atlas {
                                    ui.painter().image(
                                        tex.texture.id(),
                                        rect,
                                        Rect::from_min_size(
                                            pos2(u as f32 / 128., v as f32 / 128.),
                                            rect.size() / (scale * 128.),
                                        ),
                                        Color32::WHITE,
                                    );
                                } else if w == 24 {
                                    draw_jei_arrow(ui.painter(), rect);
                                } else if w == 114 {
                                    draw_jei_arrow(
                                        ui.painter(),
                                        Rect::from_min_size(
                                            origin + vec2(65., 6.) * scale,
                                            vec2(22., 16.) * scale,
                                        ),
                                    );
                                }
                            }
                        }
                        // A shared image containing only edge captions can describe another recipe.
                        let implicit = r
                            .raw_json
                            .as_ref()
                            .and_then(|raw| crate::recipe_patch::implicit_target(raw, &b.slots));
                        if occult {
                            let glyph = if ritual && registry.is_some() {
                                b.background(ui.ctx(), &d.game, occultism::GLYPH, registry)
                            } else {
                                None
                            };
                            occultism::draw(
                                ui,
                                t,
                                c,
                                active_json
                                    .as_ref()
                                    .or(r.raw_json.as_ref())
                                    .unwrap_or(&serde_json::Value::Null),
                                origin,
                                scale,
                                bg.as_deref(),
                                glyph.as_deref(),
                                registry,
                                &self.textures,
                                visible,
                            );
                        } else if let Some(tex) = &bg
                            && !(tex.empty_center
                                && r.raw_json.as_ref().is_some_and(|raw| {
                                    raw["sourceCost"].is_number()
                                        || (raw["source"].is_number()
                                            && raw["pedestalItems"].is_array())
                                        || (raw["exp"].is_number() && raw["inputs"].is_array())
                                }))
                        {
                            // The crusher capture includes a percentage from just one recipe.
                            let shown = if c.id == "immersiveengineering:crusher"
                                && (c.width, c.height) == (140, 54)
                            {
                                96.
                            } else {
                                c.width as f32
                            };
                            ui.painter().image(
                                tex.texture.id(),
                                Rect::from_min_size(origin, vec2(shown, c.height as f32) * scale),
                                Rect::from_min_max(
                                    Pos2::ZERO,
                                    pos2(shown / c.width.max(1) as f32, 1.),
                                ),
                                Color32::WHITE,
                            );
                            // These captures contain captions for one example only.
                            // Leave the actual ingredients and per-recipe energy visible.
                            if let Some(surface) = tex.surface {
                                match (c.id.as_str(), c.width, c.height) {
                                    ("advanced_ae:reaction", 168, 75) => {
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(
                                                origin + vec2(0., 66.) * scale,
                                                vec2(168., 9.) * scale,
                                            ),
                                            0.,
                                            surface,
                                        );
                                    }
                                    ("actuallyadditions:coffee_machine", 126, 92) => {
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(origin, vec2(89., 26.) * scale),
                                            0.,
                                            surface,
                                        );
                                        // Text overhangs the left rail of the ingredient grid.
                                        ui.painter().image(
                                            tex.texture.id(),
                                            Rect::from_min_size(
                                                origin + vec2(89., 14.) * scale,
                                                vec2(10., 12.) * scale,
                                            ),
                                            Rect::from_min_max(
                                                pos2(89. / 126., 32. / 92.),
                                                pos2(99. / 126., 44. / 92.),
                                            ),
                                            Color32::WHITE,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if b.editing
                            && self.draft.kind != Kind::Custom
                            && let Some(output) = b.slots.iter_mut().find(|s| s.output())
                        {
                            output.count = self.draft.count as u64;
                        }
                        let bounds = |s: &Slot| (s.x, s.y, s.width, s.height);
                        let bg_rect = bg
                            .is_some()
                            .then(|| Rect::from_min_size(origin, vec2(c.width as f32, c.height as f32) * scale));
                        let rect_for = |s: &Slot, (x, y): (i32, i32)| {
                            let mut rect = Rect::from_min_size(
                                origin + vec2(x as f32, y as f32) * scale,
                                vec2(s.width as f32, s.height as f32) * scale,
                            );
                            if let Some(bg_r) = bg_rect
                                && s.material() != Material::Item
                                && (s.width > 18 || s.height > 18)
                                && rect.min.x >= bg_r.min.x
                                && rect.min.y >= bg_r.min.y
                                && rect.min.x < bg_r.max.x
                                && rect.min.y < bg_r.max.y
                            {
                                rect.max.x = rect.max.x.min(bg_r.max.x);
                                rect.max.y = rect.max.y.min(bg_r.max.y);
                            }
                            rect
                        };
                        let apparatus = bg.as_ref().is_none_or(|image| image.empty_center)
                            && b.grid.is_none()
                            && !r.grid_fallback
                            && category_icon_id(c) == "ars_nouveau:enchanting_apparatus"
                            && r.raw_json
                                .as_ref()
                                .is_some_and(|v| v["pedestalItems"].is_array());
                        if apparatus {
                            let cells: Vec<_> = b
                                .slots
                                .iter()
                                .zip(&positions)
                                .map(|(s, &p)| rect_for(s, p))
                                .collect();
                            apparatus_diagram(
                                ui,
                                &b.slots,
                                &cells,
                                area,
                                scale,
                                &self.textures,
                                visible,
                            );
                        }
                        // A missing JEI image still gets a compact machine panel.
                        // Keep the original coordinates for editing and hit testing.
                        let generic_machine=bg.is_none()&&sprites.is_none()&&!occult&&!apparatus&&b.grid.is_none()
                            && !c.id.starts_with("minecraft:") && b.slots.iter().any(Slot::output)
                            && b.slots.iter().any(|s|s.role=="input")
                            && b.slots.iter().all(|s|s.width==18&&s.height==18);
                        if generic_machine{
                            let bounds=b.slots.iter().zip(&positions).fold(Rect::NOTHING,|bounds,(s,&xy)|bounds.union(rect_for(s,xy)));
                            let panel=bounds.expand(5.*scale).intersect(area.expand(6.));
                            ui.painter().rect_filled(panel,0.,Color32::from_gray(198));
                            draw_jei_bevel(ui.painter(),panel,Color32::WHITE,Color32::from_gray(85));
                        }
                        if !apparatus
                            && !occult
                            && sprites.is_none()
                            && bg.is_none()
                            && b.grid.is_none()
                            && !c.id.starts_with("minecraft:")
                            && b.slots.iter().all(|s| s.role == "input" || s.output())
                        {
                            let mut right = None;
                            let mut left = None;
                            for (s, &(x, _)) in b.slots.iter().zip(&positions) {
                                if s.output() {
                                    left = Some(left.map_or(x, |v: i32| v.min(x)));
                                } else {
                                    let end = x.saturating_add_unsigned(s.width);
                                    right = Some(right.map_or(end, |v: i32| v.max(end)));
                                }
                            }
                            if let (Some(a), Some(b)) = (right, left)
                                && b.saturating_sub(a) >= 28
                            {
                                let center = origin
                                    + vec2(a as f32 * 0.5 + b as f32 * 0.5, size.y * 0.5) * scale;
                                draw_jei_arrow(
                                    ui.painter(),
                                    Rect::from_center_size(center, vec2(24., 18.) * scale),
                                );
                            }
                        }
                        let needs_frame = |s: &Slot| {
                            bg.as_ref()
                                .is_none_or(|image| image.needs_frame(s, c.width, c.height))
                        };
                        let is_crafting = recipe_dump::is_crafting_category(&c.id);
                        // Never fall back to recipes[0].slots — that leaks the first recipe's geometry onto others.
                        let reference = c.frame_slots.as_slice();
                        used_universal_bg = bg.is_none()
                            && atlas.is_none()
                            && !occult
                            && !apparatus
                            && b.grid.is_none()
                            && !b.slots.is_empty();
                        let dynamic = !occult
                            && bg.is_some()
                            && (moved
                                || (!is_crafting
                                    && !c.id.starts_with("immersiveengineering:")
                                    && (matches!(c.id.as_str(), MECHANICAL | "create:splashing")
                                        || b.slots
                                            .iter()
                                            .filter(|s| s.material() != Material::Energy)
                                            .any(|s| {
                                                !reference
                                                    .iter()
                                                    .filter(|r| r.material() != Material::Energy)
                                                    .any(|r| bounds(r) == bounds(s))
                                            }))));
                        let current_bounds: Vec<_> = b
                            .slots
                            .iter()
                            .zip(&positions)
                            .filter(|(s, _)| s.material() != Material::Energy)
                            .map(|(s, &xy)| (xy.0, xy.1, s.width, s.height))
                            .collect();
                        let erase_color = bg
                            .as_ref()
                            .and_then(|image| image.surface)
                            .unwrap_or(EMI_SURFACE);
                        let unchanged_slot = |s: &Slot, xy: (i32, i32)| {
                            !moved
                                && reference.iter().any(|old| {
                                    old.material() != Material::Energy
                                        && bounds(old) == (xy.0, xy.1, s.width, s.height)
                                })
                        };
                        if dynamic {
                            for old in reference {
                                if old.width == 18
                                    && old.height == 18
                                    && !needs_frame(old)
                                    && (moved || !current_bounds.contains(&bounds(old)))
                                {
                                    ui.painter().rect_filled(
                                        rect_for(old, (old.x, old.y)),
                                        0.,
                                        erase_color,
                                    );
                                }
                            }
                        }
                        if bg.is_some()
                            && c.id == "avaritia:compressor"
                            && let Some(cost) = active_json
                                .as_ref()
                                .or(r.raw_json.as_ref())
                                .and_then(|v| v["cost"].as_u64())
                        {
                            let band = Rect::from_min_max(
                                origin + vec2(0., 28.) * scale,
                                origin + vec2(size.x, size.y) * scale,
                            );
                            ui.painter().rect_filled(band, 0., erase_color);
                            ui.painter().text(
                                band.center(),
                                Align2::CENTER_CENTER,
                                format!("{}: {cost}", t.recipe_parameters[21]),
                                FontId::proportional((9.5 * scale).max(11.)),
                                Color32::from_rgb(0x40, 0x40, 0x40),
                            );
                        }
                        let paint_state_id = ui.id().with("recipe_grid_paint_mode");
                        let mut paint_mode = ui
                            .ctx()
                            .data(|d| d.get_temp::<Option<bool>>(paint_state_id).flatten());
                        let (
                            pointer_pos,
                            primary_pressed,
                            primary_down,
                            secondary_pressed,
                            secondary_down,
                            middle_clicked,
                        ) = ui.input(|i| {
                            (
                                i.pointer.latest_pos().or_else(|| i.pointer.interact_pos()),
                                i.pointer.button_pressed(PointerButton::Primary),
                                i.pointer.button_down(PointerButton::Primary),
                                i.pointer.button_pressed(PointerButton::Secondary),
                                i.pointer.button_down(PointerButton::Secondary),
                                i.pointer.button_clicked(PointerButton::Middle),
                            )
                        });
                        if b.editing
                            && (primary_pressed || secondary_pressed)
                            && let Some(pos) = pointer_pos
                            && b.slots.iter().zip(&positions).any(|(s, &xy)| {
                                s.role != "catalyst" && rect_for(s, xy).contains(pos)
                            })
                        {
                            paint_mode = Some(primary_pressed);
                        }
                        if !b.editing
                            || (!primary_down && paint_mode == Some(true))
                            || (!secondary_down && paint_mode == Some(false))
                        {
                            paint_mode = None;
                        }
                        let mut changed = false;
                        let creating = b.creating();
                        let slot_base = b
                            .edit_base
                            .as_deref()
                            .unwrap_or(&r.slots);
                        let slot_targets = crate::recipe_patch::resolve_slot_targets(
                            b.original_json.as_ref().or(if creating {
                                None
                            } else {
                                r.raw_json.as_ref()
                            }),
                            slot_base,
                            &b.slots,
                            &d.tags,
                            creating,
                            b.grid.is_some(),
                            &bindings,
                            c.id == "occultism:ritual",
                            implicit,
                        );
                        let brush_val = self.held.as_ref().map(|id| {
                            crate::recipe_patch::BrushValue::new(
                                id.clone(),
                                self.held_domain.unwrap_or_else(|| {
                                    crate::recipe_patch::ResourceDomain::from_material(b.tab)
                                }),
                            )
                        });
                        let mut remaining_outputs = b
                            .slots
                            .iter()
                            .filter(|s| s.output() && !s.entries.is_empty())
                            .count();
                        let keep_output = b.editing
                            && b.grid.is_none()
                            && b.original_json.as_ref().is_some_and(|raw| {
                                crate::recipe_patch::output_array(
                                    raw,
                                    b.edit_base.as_deref().unwrap_or(&r.slots),
                                )
                                .is_some()
                            });
                        let mut ordinals = [0usize; 2];
                        for (i, s) in b.slots.iter_mut().enumerate() {
                            let side = usize::from(s.output());
                            let ordinal = ordinals[side];
                            if s.role == "input" || s.output() {
                                ordinals[side] += 1;
                            }
                            let example = implicit.is_some() && (implicit == Some(i) || s.output());
                            let preview = active_json
                                .as_ref()
                                .or(r.raw_json.as_ref())
                                .and_then(|v| crate::enchantments::ars(v, s.output()))
                                .filter(|_| example && !creating);
                            let rect = rect_for(s, positions[i]);
                            if !rect.is_positive() {
                                continue;
                            }
                            if ritual && occultism::bowl(s) {
                                if let Some(id) = s.entries.first() {
                                    let bowl = Rect::from_center_size(
                                        rect.center(),
                                        Vec2::splat(15. * scale),
                                    );
                                    paint(ui, bowl, id, &self.textures, visible);
                                }
                                continue;
                            }
                            let resp = ui.interact(rect, ui.id().with(("dump", i)), Sense::click());
                            resp.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    s.entries.first().map_or_else(
                                        || match bindings.get(i) {
                                            Some(Some(
                                                crate::recipe_patch::AssemblySlot::Start,
                                            )) => t.recipe_steps[6],
                                            Some(Some(
                                                crate::recipe_patch::AssemblySlot::Step(..),
                                            )) => t.recipe_ingredient,
                                            Some(Some(
                                                crate::recipe_patch::AssemblySlot::Output(_),
                                            )) => t.recipe_output,
                                            _ => s.role.as_str(),
                                        },
                                        String::as_str,
                                    ),
                                )
                            });
                            if s.material().catalog(&d).is_some() {
                                mc::mc_slot(
                                    ui.painter(),
                                    rect,
                                    resp.hovered(),
                                    b.selected == Some(i),
                                );
                            } else if occult {
                                let color = if s.output() {
                                    Color32::from_rgb(208, 177, 106)
                                } else {
                                    Color32::from_rgb(132, 119, 155)
                                };
                                ui.painter().rect_filled(
                                    rect.shrink(0.5),
                                    2.,
                                    Color32::from_rgb(134, 132, 145),
                                );
                                ui.painter().rect_stroke(
                                    rect.shrink(0.5),
                                    2.,
                                    Stroke::new(1.5_f32, color),
                                    StrokeKind::Inside,
                                );
                            } else if atlas.is_none()
                                && (needs_frame(s) || (dynamic && !unchanged_slot(s, positions[i])))
                            {
                                if generic_machine || bg.as_ref().and_then(|image|image.surface).is_some_and(is_light_surface)
                                {
                                    draw_light_jei_slot(ui, rect, resp.hovered())
                                } else {
                                    draw_jei_slot(ui, rect, resp.hovered(), s.output())
                                }
                            }
                            let slot_contains = pointer_pos.is_some_and(|p| rect.contains(p));
                            let target = &slot_targets[i];
                            let slot_block = if b.editing {
                                match &brush_val {
                                    Some(brush) => target.can_apply(brush).err(),
                                    None => target.editability().err(),
                                }
                            } else {
                                None
                            };
                            if b.editing
                                && (resp.clicked() || (middle_clicked && slot_contains))
                                && let Some(mat) = target.domain.to_material()
                            {
                                b.tab = mat;
                            }
                            if assembly && let Some(Some(binding)) = bindings.get(i) {
                                if resp.middle_clicked() {
                                    self.held = s.entries.first().cloned();
                                    self.held_domain = Some(target.domain);
                                }
                                if resp.clicked()
                                    && let Some(brush) = brush_val.as_ref()
                                    && target.can_apply(brush).is_ok()
                                    && let Some(raw) = active_json.as_mut()
                                    && crate::recipe_patch::edit_step(
                                        raw,
                                        binding.edit(&brush.id),
                                    )
                                    .is_some()
                                {
                                    assembly_changed = true;
                                }
                            }
                            if b.editing && !assembly {
                                if (resp.middle_clicked() || (middle_clicked && slot_contains))
                                    && let Some(id) = s.entries.first()
                                {
                                    self.held = Some(id.clone());
                                    self.held_domain = Some(target.domain);
                                }
                                if resp.clicked()
                                    || (paint_mode == Some(true) && primary_down && slot_contains)
                                {
                                    b.selected = Some(i);
                                    if let Some(brush) = brush_val.as_ref()
                                        && target.can_apply(brush).is_ok()
                                    {
                                        let id = &brush.id;
                                        let kind = s.replacement_kind(id);
                                        if s.entries.first().map(String::as_str)
                                            != Some(id.as_str())
                                            || s.kind != kind
                                        {
                                            s.kind = kind.into();
                                            s.entries = vec![id.clone()];
                                            changed = true;
                                        }
                                    }
                                }
                                if target.role.is_editable()
                                    && target.json_path.is_some()
                                    && target.domain != crate::recipe_patch::ResourceDomain::Unknown
                                {
                                    if resp.secondary_clicked()
                                        || (paint_mode == Some(false)
                                            && secondary_down
                                            && slot_contains)
                                    {
                                        b.selected = Some(i);
                                        if !s.entries.is_empty()
                                            && (!s.output()
                                                || !keep_output
                                                || remaining_outputs > 1)
                                        {
                                            if s.output() {
                                                remaining_outputs -= 1;
                                            }
                                            s.entries.clear();
                                            changed = true;
                                        }
                                    }
                                    if b.selected == Some(i)
                                        && let Some(id) = b.pick.take()
                                        && (!s.output() || !id.starts_with('#'))
                                    {
                                        s.kind = s.replacement_kind(&id).into();
                                        s.entries = vec![id];
                                        changed = true;
                                    }
                                }
                            }
                            if b.editing
                                && slot_block.is_some()
                                && (resp.hovered()
                                    || (paint_mode.is_some() && slot_contains)
                                    || b.selected == Some(i))
                            {
                                let warn_color = match slot_block {
                                    Some(crate::recipe_patch::BrushBlockReason::DomainMismatch {
                                        ..
                                    })
                                    | Some(crate::recipe_patch::BrushBlockReason::TagInOutput) => {
                                        Color32::from_rgb(220, 90, 90)
                                    }
                                    _ => Color32::from_rgb(225, 175, 70),
                                };
                                ui.painter()
                                    .rect_filled(rect, 0., warn_color.gamma_multiply(0.28));
                                ui.painter().rect_stroke(
                                    rect,
                                    0.,
                                    Stroke::new(2_f32, warn_color),
                                    StrokeKind::Inside,
                                );
                            } else if resp.hovered()
                                || (b.editing && paint_mode.is_some() && slot_contains)
                                || b.selected == Some(i)
                            {
                                ui.painter()
                                    .rect_filled(rect, 0., Color32::from_white_alpha(65));
                            }
                            if b.selected == Some(i) && slot_block.is_none() {
                                ui.painter().rect_stroke(
                                    rect,
                                    0.,
                                    Stroke::new(2_f32, mc::GOLD),
                                    StrokeKind::Inside,
                                );
                            }
                            if creating && s.entries.is_empty() {
                                let role = if s.output() {
                                    t.recipe_output
                                } else {
                                    t.recipe_ingredient
                                };
                                let tip = slot_block.as_ref().map_or_else(
                                    || role.to_owned(),
                                    |reason| format!("{role}\n{}", reason.message(t)),
                                );
                                resp.clone().on_hover_text(tip);
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    "+",
                                    FontId::proportional(14.),
                                    EMI_INK,
                                );
                            }
                            if let Some(id) = s.entries.first() {
                                let icon = if let Some((_, level)) = &preview {
                                    if *level == 0 {
                                        "minecraft:book"
                                    } else {
                                        "minecraft:enchanted_book"
                                    }
                                } else if s.entries.len() > 1 {
                                    ui.ctx()
                                        .request_repaint_after(std::time::Duration::from_secs(1));
                                    &s.entries[ui.input(|i| i.time as usize) % s.entries.len()]
                                } else {
                                    cycle(
                                        ui.ctx(),
                                        id,
                                        s.material().catalog(&d).map_or(&d.tags, |c| &c.tags),
                                    )
                                };
                                let kind = s.material();
                                if !b.editing
                                    && let Some(uses) = recipe_action(ui, &resp)
                                {
                                    nav = Some((icon.to_owned(), uses, kind));
                                }
                                let key = if kind == recipe_dump::Material::Item {
                                    kind.key(slot_icon_id(s, icon))
                                } else {
                                    kind.key(icon)
                                };
                                if let Some(catalog) = kind.catalog(&d) {
                                    let v = catalog.entries.get(icon);
                                    paint_substance(
                                        ui,
                                        rect.shrink(3.),
                                        kind,
                                        v,
                                        self.textures.get(&key).and_then(Option::as_ref),
                                    );
                                    visible.push(key.clone());
                                } else {
                                    paint(
                                        ui,
                                        Rect::from_center_size(
                                            rect.center(),
                                            Vec2::splat(
                                                rect.width().min(rect.height()).min(16. * scale),
                                            ),
                                        ),
                                        &key,
                                        &self.textures,
                                        visible,
                                    );
                                }
                                let badge =
                                    |pos: Pos2,
                                     align: Align2,
                                     font: FontId,
                                     text: &str,
                                     pill: bool| {
                                        if pill {
                                            let galley = ui.fonts_mut(|f| {
                                                f.layout_no_wrap(
                                                    text.to_owned(),
                                                    font.clone(),
                                                    Color32::WHITE,
                                                )
                                            });
                                            let tr = align.anchor_size(pos, galley.size());
                                            ui.painter().rect_filled(
                                                tr.expand2(vec2(3., 1.)),
                                                3.,
                                                Color32::from_black_alpha(150),
                                            );
                                        }
                                        ui.painter().text(
                                            pos + vec2(1.5, 1.5),
                                            align,
                                            text,
                                            font.clone(),
                                            Color32::from_black_alpha(230),
                                        );
                                        ui.painter().text(
                                            pos + vec2(0.5, 0.),
                                            align,
                                            text,
                                            font.clone(),
                                            Color32::WHITE,
                                        );
                                        ui.painter().text(pos, align, text, font, Color32::WHITE);
                                    };
                                if id.starts_with('#') {
                                    badge(
                                        rect.left_top() + vec2(4., 3.),
                                        Align2::LEFT_TOP,
                                        FontId::monospace(12.),
                                        "#",
                                        false,
                                    )
                                }
                                let display =
                                    crate::recipe_ir::OutputDisplay::new(s.count, s.chance);
                                if kind != Material::Item {
                                    let volume = format!("{} mB", display.count);
                                    let font = FontId::monospace(
                                        ((rect.width() - 4.) / (volume.len() as f32 * 0.62))
                                            .clamp(1., 13.),
                                    );
                                    ui.painter().rect_filled(
                                        Rect::from_min_max(
                                            pos2(rect.left() + 1., rect.bottom() - font.size - 4.),
                                            rect.max - vec2(1., 1.),
                                        ),
                                        0.,
                                        Color32::from_black_alpha(195),
                                    );
                                    ui.painter().text(
                                        rect.center_bottom() - vec2(0., 2.),
                                        Align2::CENTER_BOTTOM,
                                        volume,
                                        font,
                                        Color32::WHITE,
                                    );
                                } else if display.count > 1 || s.chance > 1. {
                                    let slot_side = rect.width().min(rect.height());
                                    let count_size = (slot_side * 0.33).clamp(14., 18.5);
                                    let inset = if s.width > 20 || s.height > 20 {
                                        6.
                                    } else {
                                        4.5
                                    };
                                    badge(
                                        rect.right_bottom() - vec2(inset, inset),
                                        Align2::RIGHT_BOTTOM,
                                        FontId::proportional(count_size),
                                        &display.count.to_string(),
                                        true,
                                    )
                                }
                                if s.output()
                                    && s.chance != 1.
                                    && let Some(percent) = &display.badge
                                {
                                    let beside = matches!(
                                        c.id.as_str(),
                                        "immersiveengineering:arc_furnace"
                                            | "immersiveengineering:crusher"
                                    ) && rect.right() + 28. * scale
                                        <= origin.x + size.x * scale
                                        && scale >= 2.;
                                    badge(
                                        if beside {
                                            rect.right_center() + vec2(2. * scale, 0.)
                                        } else {
                                            rect.right_top() + vec2(-4., 3.)
                                        },
                                        if beside {
                                            Align2::LEFT_CENTER
                                        } else {
                                            Align2::RIGHT_TOP
                                        },
                                        FontId::monospace(12_f32.min(
                                            (rect.width() - 6.).max(1.)
                                                / (percent.len() as f32 * 0.62),
                                        )),
                                        percent,
                                        false,
                                    )
                                }
                                resp.on_hover_ui(|ui| {
                                    if let Some(reason) = &slot_block {
                                        ui.colored_label(
                                            match reason {
                                                crate::recipe_patch::BrushBlockReason::DomainMismatch { .. }
                                                | crate::recipe_patch::BrushBlockReason::TagInOutput => {
                                                    Color32::from_rgb(235, 110, 110)
                                                }
                                                _ => Color32::from_rgb(235, 190, 90),
                                            },
                                            reason.message(t),
                                        );
                                        ui.separator();
                                    } else if b.editing
                                        && let Some(path) = &target.json_path
                                    {
                                        ui.weak(format!("{}: {path}", t.recipe_brush_guard[8]));
                                    }
                                    if let Some(catalog) = kind.catalog(&d) {
                                        substance_tip(ui, t, icon, catalog.entries.get(icon));
                                        ui.strong(slot_summary(s, &display));
                                        if id != icon {
                                            ui.label(id);
                                        }
                                        return;
                                    }
                                    let caption = if id.starts_with('#') {
                                        id.as_str()
                                    } else {
                                        icon
                                    };
                                    ui.strong(format!("{} {}", caption, slot_summary(s, &display)));
                                    if let Some(e) = registry.and_then(|reg| resource(reg, icon))
                                        && let Some(name) = e.names.display(t.russian)
                                    {
                                        ui.label(name);
                                    }
                                    crate::enchantments::tooltip(
                                        ui,
                                        t,
                                        &d,
                                        registry,
                                        s,
                                        icon,
                                        active_json.as_ref().or_else(|| {
                                            if creating { None } else { r.raw_json.as_ref() }
                                        }),
                                        example,
                                        ordinal,
                                    );
                                    if let Some(items) = recipe_dump::members(&d.tags, id) {
                                        ui.label(items.join(", "));
                                    } else if s.entries.len() > 1
                                        && !s.extra.contains_key("variants")
                                    {
                                        ui.label(s.entries.join(", "));
                                    }
                                });
                            }
                        }
                        if status == RecipeStatus::Removed && !b.creating() {
                            ui.painter().rect_filled(
                                area,
                                0.,
                                Color32::from_rgba_unmultiplied(85, 16, 22, 95),
                            );
                        }
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(paint_state_id, paint_mode));
                        slots_changed |= changed;
                    });
                let _ = inner_frame;
                if !b.slots.is_empty()
                    && (!captions.is_empty() || r.layout_match.is_some() || used_universal_bg)
                {
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(m) = r.layout_match.as_deref() {
                            let label = match m {
                                "signature" | "station_inputs" => Some(t.recipe_layout_info[2]),
                                "output_unique" => Some(t.recipe_layout_info[3]),
                                _ => None,
                            };
                            if let Some(text) = label {
                                ui.label(
                                    RichText::new(text)
                                        .size(11.)
                                        .color(ui.visuals().weak_text_color()),
                                );
                            }
                        } else if used_universal_bg {
                            ui.label(
                                RichText::new(t.recipe_layout_info[4])
                                    .size(11.)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        for (k, v) in &captions {
                            ui.label(
                                RichText::new(format!("{k}: {v}"))
                                    .monospace()
                                    .size(11.)
                                    .color(mc::GOLD),
                            );
                        }
                    });
                }

                if r.source == recipe_dump::Source::RecipeManager
                    && !b.creating()
                    && !b.slots.is_empty()
                    && !b.slots.iter().any(|s| s.role == "input")
                    && let Some(raw) = active_json.as_ref().or(r.raw_json.as_ref())
                {
                    let candidates = crate::recipe_patch::possible_inputs(raw);
                    if !candidates.is_empty() {
                        Frame::new()
                            .fill(Color32::from_rgb(38, 36, 32))
                            .stroke(Stroke::new(1_f32, Color32::from_rgb(108, 92, 62)))
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.colored_label(mc::GOLD, t.possible_inputs[0]);
                                ui.weak(RichText::new(t.possible_inputs[1]).size(11.));
                                for cand in &candidates {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.strong(format!("{}:", cand.field_path));
                                        let value_text = if cand.options.len() > 1 {
                                            format!(
                                                "{} ({})",
                                                cand.options.join(" | "),
                                                t.possible_inputs[2]
                                            )
                                        } else {
                                            cand.options.join("")
                                        };
                                        ui.monospace(value_text);
                                    });
                                }
                            });
                    }
                }
                if assembly_changed && let Some(raw) = &active_json {
                    self.draft.custom = serde_json::to_string_pretty(raw).unwrap();
                }
                let source = if editable {
                    active_json.as_ref()
                } else {
                    active_json.as_ref().or(r.raw_json.as_ref())
                };
                if recipe_dump::is_crafting_category(&c.id)
                    && let Some(result) = source.map(|raw| &raw["result"])
                    && let Some(tag) = result["tag"].as_str()
                    && recipe_dump::members(&d.tags, &format!("#{tag}")).is_none_or(Vec::is_empty)
                {
                    let count = result["count"].as_u64().unwrap_or(1);
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("{} · #{tag} × {count}", t.recipe_missing_result_tag),
                    );
                }
                let fields = source
                    .map(|raw| crate::recipe_patch::energy_fields(raw, &b.slots))
                    .unwrap_or_default();
                let mut edited = None;
                if let Some(raw) = source {
                    ui.push_id(&r.id, |ui| {
                        recipe_settings(
                            |ui, rect, id| {
                                paint(
                                    ui,
                                    rect,
                                    cycle(ui.ctx(), id, &d.tags),
                                    &self.textures,
                                    visible,
                                )
                            },
                            self.held.as_deref().filter(|_| b.tab == Material::Item),
                            ui,
                            t,
                            c,
                            raw,
                            self.profile.format == crate::mc_version_profile::Format::Components,
                            editable,
                            &mut edited,
                        )
                    });
                }
                if editable
                    && occultism::template(r).is_some()
                    && let Some(raw) = source
                {
                    ui.push_id((&r.id, "ritual"), |ui| {
                        occultism::editor(ui, t, c, registry, &d.game, raw, &mut edited)
                    });
                }
                if modern_stacks
                    && (editable || creating_stack)
                    && let Some(raw) = active_json.as_ref()
                {
                    ui.push_id((&r.id, "enchants"), |ui| {
                        crate::enchantments::editor(
                            ui,
                            t,
                            &d,
                            registry,
                            raw,
                            self.profile.loader == crate::mc_version_profile::ModLoader::NeoForge
                                && self.profile.version
                                    == crate::mc_version_profile::McVersion(1, 21, 1),
                            &mut edited,
                        )
                    });
                }
                b.energy_invalid = false;
                if !fields.is_empty()
                    && let Some(source) = source
                {
                    for field in fields {
                        let unit = if field.per_tick && !field.unit.contains('/') {
                            format!("{}{}", field.unit, t.energy_editor[1])
                        } else {
                            field.unit.clone()
                        };
                        let amount = field.text(source);
                        ui.push_id((&r.id, &field.path), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let (icon, _) =
                                    ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                                crate::design::paint_sprite(ui.painter(), icon, "forge_energy");
                                ui.strong(t.energy_editor[0]);
                                let (role_color, role_label) = match field.output {
                                    Some(true) => (mc::ACCENT, t.energy_roles[1]),
                                    Some(false) => (mc::GOLD, t.energy_roles[0]),
                                    None => (Color32::from_rgb(180, 190, 210), t.energy_roles[2]),
                                };
                                ui.colored_label(role_color, role_label);
                                if editable {
                                    let text = b
                                        .energy_inputs
                                        .entry(field.path.clone())
                                        .or_insert_with(|| amount.clone());
                                    let response = ui.add(
                                        TextEdit::singleline(text)
                                            .desired_width(112.)
                                            .font(TextStyle::Monospace),
                                    );
                                    if text != &amount
                                        && !field
                                            .set(edited.get_or_insert_with(|| source.clone()), text)
                                    {
                                        b.energy_invalid = true;
                                    } else if !response.has_focus() {
                                        b.energy_inputs.remove(&field.path);
                                    }
                                    ui.label(unit);
                                } else {
                                    ui.monospace(
                                        amount
                                            .parse::<u64>()
                                            .map(|n| energy_label(n, &unit))
                                            .unwrap_or_else(|_| format!("{amount} {unit}")),
                                    );
                                }
                                ui.weak(field.path.trim_start_matches('/'));
                            });
                        });
                    }
                    if b.energy_invalid {
                        ui.colored_label(ui.visuals().error_fg_color, t.energy_editor[2]);
                    }
                } else {
                    for slot in b.slots.iter().filter(|s| s.material() == Material::Energy) {
                        let mut unit = crate::recipe_patch::slot_energy_unit(slot)
                            .unwrap_or("FE")
                            .to_owned();
                        if crate::recipe_patch::slot_per_tick(slot) && !unit.contains('/') {
                            unit.push_str(t.energy_editor[1]);
                        }
                        ui.horizontal_wrapped(|ui| {
                            let (icon, _) =
                                ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                            crate::design::paint_sprite(ui.painter(), icon, "forge_energy");
                            ui.strong(t.energy_editor[0]);
                            ui.label(t.energy_roles[usize::from(slot.output())]);
                            ui.monospace(energy_label(slot.count, &unit));
                        });
                        if b.editing {
                            ui.weak(t.energy_editor[3]);
                        }
                    }
                }
                if let Some(source) = source {
                    crate::recipe_params_view::show(
                        ui,
                        t,
                        &r.id,
                        source,
                        editable,
                        &mut b.param_inputs,
                        &mut b.param_invalid,
                        self.profile.format==crate::mc_version_profile::Format::Components,
                        &mut edited,
                        &mut |ui,kind,id|{
let (rect,_)=ui.allocate_exact_size(Vec2::splat(20.),eframe::egui::Sense::hover());
if ui.is_rect_visible(rect){
if let Some(catalog)=kind.catalog(&d){
let key=kind.key(id);
paint_substance(ui,rect,kind,catalog.entries.get(id),self.textures.get(&key).and_then(Option::as_ref));
visible.push(key);
}else{paint(ui,rect,id,&self.textures,visible)}
}
},
                    );
                }
                if assembly && let Some(raw) = edited.as_ref().or(source) {
                    let first = &raw["results"][0];
                    self.draft.output = crate::recipe_patch::result_key(first)
                        .and_then(|k| first[k].as_str())
                        .filter(|v| !v.is_empty())
                        .map(str::to_owned);
                }
                if let Some(raw) = edited
                    && Some(&raw) != source
                {
                    if creating_stack {
                        self.draft.kind = Kind::Custom;
                    }
                    self.draft.custom = serde_json::to_string_pretty(&raw).unwrap();
                }
                if b.grid.is_some() {
                    ui.small(format!(
                        "{}: {}",
                        t.recipe_crafters,
                        b.slots
                            .iter()
                            .filter(|s| !s.output() && !s.entries.is_empty())
                            .count()
                    ));
                }
                ui.add_space(8.);

                if !b.creating()
                    && let Some(raw) = r.raw_json.as_ref()
                {
                    if let Some(kind) = raw["type"].as_str()
                        && kind != c.id
                        && !(recipe_dump::is_crafting_category(&c.id)
                            && crate::recipe_patch::craft_mode(raw).is_some())
                    {
                        ui.small(format!("{} {kind}", t.recipe_source_type))
                            .on_hover_text(t.recipe_source_effect);
                    }
                }
                if !b.creating() && b.target(registry).is_none() {
                    ui.add_space(4.);
                    let reason = if r.id.starts_with("modklin_bridge:jei/") {
                        t.recipe_jei_only
                    } else {
                        match r.source {
                            recipe_dump::Source::Datamap => t.recipe_datamap,
                            recipe_dump::Source::SyntheticEmi => t.recipe_synthetic,
                            _ => t.recipe_grouped,
                        }
                    };
                    if d.bridge_v1() && r.id.starts_with("modklin_bridge:jei/") {
                        ui.weak(reason);
                    } else {
                        ui.colored_label(ui.visuals().warn_fg_color, reason);
                    }
                } else if let Some(error) = &r.raw_json_error {
                    ui.weak(format!("raw_json: {error}"));
                }
            });

        if clear_requested {
            self.clear_create_grid();
            ui.ctx().request_repaint();
            return;
        }
        if let Some(kind) = next_craft_kind {
            if self.browser.original_json.is_some() {
                self.browser.craft_mode = Some(kind)
            } else {
                self.draft.kind = kind
            }
            slots_changed = true;
        }
        if slots_changed {
            self.sync_browser_slots();
        }
        self.browser.page = next_page;
        if let Some((id, uses, kind)) = nav {
            self.browser.filter_kind = kind;
            self.browser.begin_navigation(Some(&id), uses);
            self.browser.apply_status_filter(&self.my_recipes, registry);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn clear_create_grid(&mut self) {
        if let Some(key) = self.browser.current
            && let Some(creation) = &mut self.browser.creation
        {
            creation.drafts.remove(&key);
        }
        self.browser.clear_template();
        self.editing_entry_id = None;
        let kind = self.draft.kind;
        self.draft = Draft {
            kind,
            ticks: kind.default_ticks(),
            ..Draft::default()
        };
        self.held = None;
        self.choose_machine = true;
        self.template_origin = None;
        self.show_json = false;
        self.copied = false;
    }

    pub(super) fn discard_slot_edits(&mut self) {
        let b = &mut self.browser;
        let (Some(raw), Some(data), Some((ci, ri))) = (&b.original_json, &b.data, b.current) else {
            return;
        };
        let c = &data.categories[ci];
        b.slots = b.edit_base.clone().unwrap_or_else(|| {
            recipe_dump::normalize_crafting_slots(&c.id, c.recipes[ri].slots.clone())
        });
        self.draft.custom = serde_json::to_string_pretty(raw).unwrap();
        self.draft.output = b
            .slots
            .iter()
            .find(|s| s.output())
            .and_then(|s| s.entries.first())
            .cloned();
        b.craft_mode = crate::recipe_patch::craft_mode(raw);
        b.grid = None;
        b.energy_inputs.clear();
        b.energy_invalid = false;
        b.param_inputs.clear();
        b.param_invalid = false;
        b.patch_failed = false;
        b.picking_output = false;
        b.bonus_slot = None;
        b.selected = None;
        b.pick = None;
    }

    pub(super) fn sync_browser_slots(&mut self) {
        let Some(d) = self.browser.data.clone() else {
            return;
        };
        let Some((ci, ri)) = self.browser.current else {
            return;
        };
        let c = &d.categories[ci];
        let r = &c.recipes[ri];
        let b = &mut self.browser;
        if b.grid.is_none() && b.original_json.is_some() {
            let base_len = b.edit_base.as_ref().map_or(r.slots.len(), Vec::len);
            while b.slots.len() > base_len
                && b.slots
                    .last()
                    .is_some_and(|s| s.output() && s.entries.is_empty())
            {
                b.slots.pop();
            }
            b.selected = b.selected.filter(|&i| i < b.slots.len());
        }
        if let Some(grid) = b.grid {
            self.draft.output = b.slots.last().and_then(|s| s.entries.first()).cloned();
            self.draft.custom = grid
                .patch(
                    b.original_json
                        .as_ref()
                        .map(|v| crate::recipe_patch::with_draft_parameters(v, &self.draft.custom))
                        .as_deref(),
                    &b.slots,
                )
                .unwrap_or_default();
            b.patch_failed = false;
        } else if let Some(raw) = b.original_json.as_ref().or_else(|| {
            if b.creating() {
                occultism::template(r)
            } else {
                None
            }
        }) {
            let original = b
                .edit_base
                .clone()
                .unwrap_or_else(|| recipe_dump::normalize_crafting_slots(&c.id, r.slots.clone()));
            // The brush may hold an item ID. Never write it into a fluid field.
            let known_fluids = original.iter().zip(&b.slots).all(|(a, b)| {
                !a.fluid()
                    || a.entries == b.entries
                    || b.entries.first().is_some_and(|id| {
                        d.fluids.contains(id)
                            || (b.kind == "fluid_tag"
                                && id
                                    .strip_prefix('#')
                                    .is_some_and(|t| d.resources[0].tags.contains_key(t)))
                    })
            });
            if known_fluids
                && let Some(json) = crate::recipe_patch::patch_original(
                    &crate::recipe_patch::with_draft_parameters(raw, &self.draft.custom),
                    &original,
                    &b.slots,
                    b.craft_mode,
                    &d.tags,
                )
            {
                self.draft.custom = json;
                self.draft.output = b
                    .slots
                    .iter()
                    .find(|s| s.output() && !s.entries.is_empty())
                    .and_then(|s| s.entries.first())
                    .cloned();
                b.patch_failed = false;
            } else {
                b.patch_failed = true;
            }
        } else {
            let modern = self.profile.format == crate::mc_version_profile::Format::Components;
            let build = if b.creating() {
                recipe_dump::new_draft
            } else {
                recipe_dump::draft
            };
            let effective_cat =
                if self.draft.kind == Kind::Shapeless && recipe_dump::is_crafting_category(&c.id) {
                    "minecraft:crafting_shapeless"
                } else {
                    c.id.as_str()
                };
            let mut draft = build(effective_cat, &b.slots, modern);
            draft.id = self.draft.id.clone();
            draft.replaces = self.draft.replaces;
            draft.original_furnace = self.draft.original_furnace.clone();
            if (matches!(self.draft.kind, Kind::Shaped | Kind::Shapeless)
                && matches!(draft.kind, Kind::Shaped | Kind::Shapeless))
                || (draft.replaces && self.draft.kind != Kind::Custom)
            {
                draft.kind = self.draft.kind;
            }
            draft.ticks = self.draft.ticks;
            draft.experience = self.draft.experience;
            if modern
                && b.creating()
                && self.draft.kind == Kind::Custom
                && let Ok(old) = serde_json::from_str::<serde_json::Value>(&self.draft.custom)
                && (old["result"]["components"].is_object()
                    || crate::recipe_patch::craft_mode(&old).is_some())
            {
                if old["type"] == "minecraft:crafting_shapeless" {
                    draft.kind = Kind::Shapeless;
                }
                if let Some(mut raw) = draft
                    .template_json(self.profile)
                    .and_then(|s| serde_json::from_str(&s).ok())
                {
                    crate::enchantments::carry(&mut raw, &old);
                    draft.kind = Kind::Custom;
                    draft.custom = serde_json::to_string_pretty(&raw).unwrap();
                }
            }
            self.draft = draft;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs;

    #[test]
    fn parameter_round_trip_ru_en() {
        use crate::recipe_patch::{parameters, with_draft_parameters};
        use serde_json::json;
        for (raw, key, value) in [
            (
                json!({"type":"draconicevolution:fusion_crafting","techLevel":"chaotic","totalEnergy":64000000,
                "ingredients":[{"ingredient":{"item":"demo:a"},"consume":true}],"result":{"id":"demo:b"}}),
                "techLevel",
                json!("wyvern"),
            ),
            (
                json!({"type":"create:mixing","ingredients":[{"item":"demo:a"}],"results":[{"id":"demo:b","chance":2.5}]}),
                "heat_requirement",
                json!("superheated"),
            ),
            (
                json!({"type":"create:sequenced_assembly","ingredient":{"item":"demo:a"},
                "transitional_item":{"id":"demo:part"},
                "sequence":[{"type":"create:deploying","ingredients":[{"item":"demo:part"},{"tag":"demo:gears"}],"results":[{"id":"demo:part"}]}],
                "results":[{"id":"demo:b","chance":120}]}),
                "loops",
                json!(5),
            ),
            (
                json!({"type":"demo:machine","extra":{"components":{"a:b":42}},"boostable":false,"result":{"id":"demo:b"}}),
                "boostable",
                json!(true),
            ),
        ] {
            let category = bridge_catalog(
                json!([{"id":"example:machine","source":"recipe_manager","recipe_type":raw["type"],"raw_json":raw}]),
                json!([]),
            );
            for lang in [Language::Russian, Language::English] {
                for editable in [false, true] {
                    let mut edited = None;
                    let _ = Context::default().run(Default::default(), |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            recipe_settings(
                                |_, _, _| {},
                                Some("demo:gear"),
                                ui,
                                lang.text(),
                                &category.categories[0],
                                &raw,
                                true,
                                editable,
                                &mut edited,
                            );
                        });
                    });
                    assert!(edited.is_none());
                }
            }
            let mut current = raw.clone();
            for field in parameters(&raw, true) {
                if field.key == key {
                    assert!(field.set(&mut current, value.clone()));
                }
                if field.key == "consume" {
                    assert!(field.set(&mut current, json!(false)));
                }
            }
            assert_eq!(current[key], value);
            if key == "techLevel" {
                assert_eq!(current["ingredients"][0]["consume"], false);
            }
            let merged = with_draft_parameters(&raw, &current.to_string());
            assert_eq!(*merged, current);
            let custom = if key == "loops" {
                use crate::recipe_patch::{StepEdit, edit_step};
                edit_step(&mut current, StepEdit::Duplicate(0)).unwrap();
                edit_step(
                    &mut current,
                    StepEdit::Replace(Some((1, 1, None)), "demo:gear"),
                )
                .unwrap();
                current.to_string()
            } else {
                crate::recipe_patch::patch_original(&merged, &[], &[], None, &Tags::new()).unwrap()
            };
            let draft = Draft {
                kind: Kind::Custom,
                custom,
                id: "example:machine".into(),
                replaces: true,
                ..Default::default()
            };
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(
                    &draft.recipe_json(Some("1.21.1")).unwrap()
                )
                .unwrap(),
                current
            );
        }
    }

    #[test]
    fn assembly_brush_and_cycles_ru_en() {
        use serde_json::{Value, json};
        let raw = json!({"type":"create:sequenced_assembly","loops":5,"ingredient":{"tag":"demo:plates"},
            "transitional_item":{"id":"demo:part"},
            "sequence":[{"type":"create:deploying","ingredients":[{"item":"demo:part"},{"item":"demo:gear"}],"results":[{"id":"demo:part"}]}],
            "results":[{"id":"demo:old","chance":120},{"id":"demo:bonus","chance":30}]});
        let mut data = Arc::new(bridge_catalog(
            json!([{"id":"demo:make","source":"recipe_manager","recipe_type":raw["type"],"raw_json":raw,
            "slots":[{"kind":"item","role":"input","x":10,"y":70,"width":18,"height":18,"entries":["demo:plate"]},{"kind":"item","role":"output","x":110,"y":70,"width":18,"height":18,"entries":["demo:old"]},{"kind":"item","role":"input","x":50,"y":10,"width":18,"height":18,"entries":["demo:gear"]}]}]),
            json!([]),
        ));
        Arc::get_mut(&mut data)
            .unwrap()
            .tags
            .insert("demo:plates".into(), vec!["demo:plate".into()]);
        for lang in [Language::Russian, Language::English] {
            for creating in [true, false] {
                let mut v = RecipeView::default();
                v.browser.data = Some(data.clone());
                v.browser.filter(None);
                if creating {
                    v.browser.current = Some((0, 0));
                    v.browser.create();
                } else {
                    v.browser.current = Some((0, 0));
                    v.browser.editing = true;
                    v.draft = Draft {
                        kind: Kind::Custom,
                        custom: raw.to_string(),
                        replaces: true,
                        id: "demo:make".into(),
                        ..Default::default()
                    };
                    v.browser.bind_original(&v.draft);
                }
                let ctx = Context::default();
                ctx.enable_accesskit();
                let t = lang.text();
                let frame = |v: &mut RecipeView, events| {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1200.))),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .show(ctx, |ui| v.dump_card(ui, t, None, &mut vec![]));
                        },
                    )
                };
                frame(&mut v, vec![]);
                if creating {
                    assert!(v.draft.script().is_err());
                }
                for (id, label) in [
                    ("", "+"),
                    ("demo:new", "demo:old"),
                    ("#demo:wood", "#demo:plates"),
                    ("demo:new_gear", "demo:gear"),
                ] {
                    v.held = Some(id.into());
                    let label = if creating && !id.is_empty() {
                        match label {
                            "demo:old" => t.recipe_output,
                            "#demo:plates" => t.recipe_steps[6],
                            _ => t.recipe_ingredient,
                        }
                    } else {
                        label
                    };
                    let pos = crate::item_picker::item_position(&frame(&mut v, vec![]), label)
                        .unwrap_or_else(|| panic!("missing {label} creating={creating}"));
                    for pressed in [true, false] {
                        frame(
                            &mut v,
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
                }
                let current: Value =
                    serde_json::from_str(&v.draft.recipe_json(Some("1.21.1")).unwrap()).unwrap();
                assert_eq!(current["loops"], 6);
                assert_eq!(
                    current["ingredient"]["tag"], "demo:wood",
                    "creating={creating} {current}"
                );
                assert_eq!(
                    current["sequence"][0]["ingredients"][1]["item"],
                    "demo:new_gear"
                );
                assert_eq!(current["results"][0]["id"], "demo:new");
                if creating {
                    assert_eq!(current["results"], json!([{"id":"demo:new"}]));
                } else {
                    assert_eq!(current["results"][1], raw["results"][1]);
                    let header = frame(&mut v, vec![])
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(x)
                                if x.galley.text().starts_with(t.recipe_parameters[4]) =>
                            {
                                Some(x.pos + x.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .unwrap();
                    for pressed in [true, false] {
                        frame(
                            &mut v,
                            vec![
                                Event::PointerMoved(header),
                                Event::PointerButton {
                                    pos: header,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                },
                            ],
                        );
                    }
                    for _ in 0..12 {
                        frame(&mut v, vec![]);
                    }
                    let output = frame(&mut v, vec![]);
                    assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(x) if x.galley.text().contains("80.00%") && x.galley.text().contains("20.00%"))));
                    assert_eq!(
                        serde_json::from_str::<Value>(&v.draft.custom).unwrap(),
                        current
                    );
                    let output = frame(&mut v, vec![]);
                    let pos = output
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            Shape::Text(x)
                                if x.pos.x < 400.
                                    && x.galley.text().starts_with("80")
                                    && x.galley.text().ends_with('%') =>
                            {
                                Some(x.pos + x.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .max_by(|a, b| a.y.total_cmp(&b.y))
                        .expect("editable percentage underneath the first result");
                    let button = |pos, pressed| Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    frame(&mut v, vec![Event::PointerMoved(pos), button(pos, true)]);
                    frame(&mut v, vec![Event::PointerMoved(pos + vec2(12., 0.))]);
                    let end = pos + vec2(50., 0.);
                    frame(&mut v, vec![Event::PointerMoved(end)]);
                    frame(&mut v, vec![button(end, false)]);
                    frame(&mut v, vec![]);
                    let saved: Value =
                        serde_json::from_str(&v.draft.recipe_json(Some("1.21.1")).unwrap())
                            .unwrap();
                    let share = crate::recipe_patch::AssemblyWeights::read(&saved)
                        .unwrap()
                        .share(0);
                    assert!(share > 0.8, "{share} at {pos:?}");
                    let shown = v.browser.slots.iter().find(|s| s.output()).unwrap().chance;
                    assert!((shown - share).abs() < 1e-8);
                    v.held = Some("demo:extra".into());
                    for (label, button, len) in [
                        (t.recipe_add_output, PointerButton::Primary, 3),
                        ("demo:extra", PointerButton::Secondary, 2),
                    ] {
                        let pos = crate::item_picker::item_position(&frame(&mut v, vec![]), label)
                            .unwrap_or_else(|| panic!("missing {label}"));
                        for pressed in [true, false] {
                            frame(
                                &mut v,
                                vec![
                                    Event::PointerMoved(pos),
                                    Event::PointerButton {
                                        pos,
                                        button,
                                        pressed,
                                        modifiers: Modifiers::NONE,
                                    },
                                ],
                            );
                        }
                        let updated: Value =
                            serde_json::from_str(&v.draft.recipe_json(Some("1.21.1")).unwrap())
                                .unwrap();
                        assert_eq!(updated["results"].as_array().unwrap().len(), len);
                        assert!(
                            (crate::recipe_patch::AssemblyWeights::read(&updated)
                                .unwrap()
                                .share(0)
                                - share)
                                .abs()
                                < 1e-8
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn ie_secondary_chance_follows_recipe_not_category() {
        for (ty, second) in [
            ("immersiveengineering:arc_furnace", true),
            ("immersiveengineering:crusher", true),
            ("immersiveengineering:crusher", false),
        ] {
            let mut slots = serde_json::json!([{"role":"input","kind":"item","entries":["demo:ore"]},{"role":"output","kind":"item","entries":["demo:zinc"]}]);
            if second {
                slots.as_array_mut().unwrap().push(
                    serde_json::json!({"role":"output","kind":"item","entries":["demo:zinc"]}),
                );
            }
            let d = bridge_catalog(
                serde_json::json!([{"id":"demo:zinc","source":"recipe_manager","recipe_type":ty,"raw_json":{"type":ty,"input":{"item":"demo:ore"},"results":[{"id":"demo:zinc"}],"secondaries":[{"chance":0.5,"output":{"tag":"c:ingots/zinc"}}]},"slots":slots,"outputs":[{"id":"demo:zinc","chance":1.0},{"id":"demo:zinc","chance":1.0}]}]),
                serde_json::json!([]),
            );
            let slots = &d.categories[0].recipes[0].slots;
            assert_eq!(slots[1].chance, 1.);
            if second {
                assert_eq!(slots[2].chance, 0.5);
            }
        }
    }

    #[test]
    fn ie_background_follows_each_recipe() {
        let cells = |points: &[(i32, i32)]| {
            points.iter().enumerate().map(|(i,&(x,y))|serde_json::from_value::<Slot>(serde_json::json!({"x":x,"y":y,"width":18,"height":18,"kind":"item","role":if i==0{"input"}else{"output"}})).unwrap()).collect::<Vec<_>>()
        };
        let frame = [0, 4, 18, 18];
        for (x, outputs) in [
            (19, vec![(79, 0), (99, 0)]),
            (39, vec![(99, 0), (99, 36)]),
            (30, vec![(90, 0), (108, 0), (90, 18)]),
        ] {
            let mut points = vec![(x, 0)];
            points.extend(outputs);
            let sprites = machine_sprites(
                if x == 30 {
                    "immersiveengineering:arc_recycling"
                } else {
                    "immersiveengineering:arc_furnace"
                },
                (148, 54),
                &cells(&points),
            )
            .unwrap();
            assert!(sprites.contains(&([19, 4, 24, 18], [x + 32, 10])));
            for (x, y) in points {
                assert!(sprites.contains(&(frame, [x, y])));
            }
        }
        for stripped in [true, false] {
            let mut points = vec![(2, 6), (94, 6), (46, 28)];
            if stripped {
                points.push((46, 6));
            }
            let sprites =
                machine_sprites("immersiveengineering:sawmill", (128, 64), &cells(&points))
                    .unwrap();
            assert_eq!(sprites.contains(&([0, 26, 29, 16], [36, 7])), !stripped);
            assert_eq!(sprites.contains(&(frame, [46, 6])), stripped);
            assert!(sprites.contains(&(frame, [46, 28])));
        }
    }

    #[test]
    fn blank_apparatus_background_uses_actual_pedestals() {
        for points in [vec![(47, 12), (47, 76)], vec![(47, 12), (74, 60), (19, 60)]] {
            let cells: Vec<_> = [(47, 44), (89, 9)]
                .into_iter()
                .chain(points)
                .map(|(x, y)| Rect::from_min_size(pos2(x as f32, y as f32), Vec2::splat(18.)))
                .collect();
            let slots:Vec<Slot>=cells.iter().enumerate().map(|(i,r)|serde_json::from_value(serde_json::json!({
                "role":if i==1{"output"}else{"input"},"kind":"item","x":r.min.x as i32,"y":r.min.y as i32,"width":18,"height":18
            })).unwrap()).collect();
            let _ = Context::default().run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut visible = vec![];
                    apparatus_diagram(
                        ui,
                        &slots,
                        &cells,
                        Rect::from_min_size(Pos2::ZERO, vec2(114., 108.)),
                        1.,
                        &HashMap::new(),
                        &mut visible,
                    );
                    assert_eq!(visible[0], "ars_nouveau:enchanting_apparatus");
                    assert_eq!(
                        visible
                            .iter()
                            .filter(|s| s.as_str() == "ars_nouveau:arcane_pedestal")
                            .count(),
                        slots.len() - 2
                    );
                });
            });
        }
    }

    #[test]
    fn pedestal_upgrade_preserves_viewer_only_armor() {
        use serde_json::{Value, json};
        let raw = json!({"type":"ars_nouveau:armor_upgrade","tier":1,"sourceCost":2500,"pedestalItems":[{"tag":"c:rods/blaze"},{"tag":"c:rods/blaze"}]});
        let data = bridge_catalog(
            json!([{"id":"ars_nouveau:first_armor_upgrade","source":"recipe_manager","recipe_type":raw["type"],"raw_json":raw,"slots":[
            {"kind":"item","role":"input","entries":["demo:robe","demo:hood"]},{"kind":"item","role":"output","entries":["demo:robe","demo:hood"]},
            {"kind":"item","role":"input","id":"minecraft:blaze_rod"},{"kind":"item","role":"input","id":"minecraft:blaze_rod"}]}]),
            json!([]),
        );
        let before = &data.categories[0].recipes[0].slots;
        let mut after = before.clone();
        after[3].entries = vec!["demo:crystal".into()];
        let tags = Tags::from([("c:rods/blaze".into(), vec!["minecraft:blaze_rod".into()])]);
        let mut updated = raw.clone();
        for field in crate::recipe_patch::parameters(&raw, true) {
            if field.key == "sourceCost" {
                assert!(field.set(&mut updated, json!(3100)));
            }
        }
        let base =
            crate::recipe_patch::with_draft_parameters(&raw, &updated.to_string()).into_owned();
        let custom =
            crate::recipe_patch::patch_original(&base, before, &after, None, &tags).unwrap();
        let saved: Value = serde_json::from_str(&custom).unwrap();
        assert_eq!(saved["sourceCost"], 3100);
        assert_eq!(saved["tier"], 1);
        assert_eq!(saved["pedestalItems"][0], raw["pedestalItems"][0]);
        assert_eq!(saved["pedestalItems"][1]["item"], "demo:crystal");
        let mut projected = before.clone();
        crate::recipe_patch::project_slots(
            "ars_nouveau:armor_upgrade",
            &Draft {
                kind: Kind::Custom,
                custom,
                ..Default::default()
            },
            &mut projected,
        );
        assert_eq!(projected[0].entries, before[0].entries);
        assert_eq!(projected[3].entries, after[3].entries);
        for lang in [Language::Russian, Language::English] {
            let out = Context::default().run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    recipe_settings(
                        |_, _, _| {},
                        None,
                        ui,
                        lang.text(),
                        &data.categories[0],
                        &raw,
                        true,
                        false,
                        &mut None,
                    );
                });
            });
            for expected in ["2", "2500", lang.text().recipe_parameters[19]] {
                assert!(
                    out.shapes
                        .iter()
                        .any(|s| matches!(&s.shape,Shape::Text(x) if x.galley.text()==expected)),
                    "{expected}"
                );
            }
        }
    }

    #[test]
    fn expanded_tag_machine_brush_round_trip() {
        use serde_json::{Value, json};
        let raw = json!({"type":"powah:energizing","energy":50000,"ingredients":[{"tag":"c:ores/uraninite_regular"}],"result":{"count":5,"id":"powah:uraninite"}});
        let id = "powah:energizing/uraninite_from_ore";
        let members = json!(["powah:uraninite_ore", "powah:deepslate_uraninite_ore"]);
        let data=Arc::new(crate::bridge_v1::Snapshot{
            manifest:json!({"mods":[]}),
            sections:[
                ("tags",json!([{"id":"c:ores/uraninite_regular","registry":"item","entries":members}])),
                ("recipes",json!([{"id":id,"source":"recipe_manager","recipe_type":raw["type"],"raw_json":raw,"slots":[
                    {"kind":"item","role":"input","entries":members,"x":3,"y":4,"width":18,"height":18},
                    {"kind":"item","role":"output","id":"powah:uraninite","count":5,"x":136,"y":4,"width":18,"height":18},
                    {"kind":"energy","role":"input","amount":50000,"unit":"FE","entries":[]}
                ]}]))
            ].into()
        }.dump(std::path::Path::new(".")).unwrap());
        let original = &data.categories[0].recipes[0].slots;
        let mut v = RecipeView::default();
        v.browser.data = Some(data.clone());
        v.browser.pages = vec![(0, vec![0])];
        v.browser.current = Some((0, 0));
        v.browser.editing = true;
        v.browser.slots = original.clone();
        v.draft = Draft {
            kind: Kind::Custom,
            custom: raw.to_string(),
            replaces: true,
            id: id.into(),
            ..Default::default()
        };
        v.browser.bind_original(&v.draft);
        v.browser.selected = Some(0);
        v.browser.pick = Some("minecraft:cherry_log".into());
        let _ = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                v.dump_card(ui, Language::Russian.text(), None, &mut vec![])
            });
        });
        assert!(!v.browser.patch_failed);
        let mut expected = raw.clone();
        expected["ingredients"][0] = json!({"item":"minecraft:cherry_log"});
        assert_eq!(
            serde_json::from_str::<Value>(&v.draft.recipe_json(Some("1.21.1")).unwrap()).unwrap(),
            expected
        );
        let mut before = original.clone();
        before[0].entries.reverse();
        let patch = |slots: &[Slot], raw: &Value, tags: &Tags| {
            crate::recipe_patch::patch_original(raw, slots, &v.browser.slots, None, tags)
        };
        assert!(patch(&before, &raw, &data.tags).is_some());
        before[0].entries.pop();
        assert!(patch(&before, &raw, &data.tags).is_none());
        let mut tags = data.tags.clone();
        tags.insert("demo:other".into(), original[0].entries.clone());
        let mut ambiguous = raw.clone();
        ambiguous["ingredients"]
            .as_array_mut()
            .unwrap()
            .push(json!({"tag":"demo:other"}));
        assert!(patch(original, &ambiguous, &tags).is_none());
    }

    #[test]
    fn energy_edit_round_trip_ru_en() {
        use serde_json::{Value, json};
        let raw = json!({"type":"mekanism:reaction","energy_required":1000,"duration":60,"item_input":{"item":"demo:a"},"result":{"id":"demo:b","components":{"demo:data":42}}});
        let data = Arc::new(bridge_catalog(
            json!([{"id":"mekanism:reaction/test","source":"recipe_manager","recipe_type":"mekanism:reaction","raw_json":raw,"slots":[
                {"kind":"item","role":"input","id":"demo:a"},{"kind":"item","role":"output","id":"demo:b"},{"kind":"energy","role":"input","amount":1000,"unit":"J"}
            ]}]),
            json!([]),
        ));
        for lang in [Language::Russian, Language::English] {
            let mut v = RecipeView::default();
            v.browser.data = Some(data.clone());
            v.browser.slots = data.categories[0].recipes[0].slots.clone();
            v.browser.pages = vec![(0, vec![0])];
            v.browser.current = Some((0, 0));
            v.browser.editing = true;
            v.draft = Draft {
                kind: Kind::Custom,
                custom: raw.to_string(),
                id: "mekanism:reaction/test".into(),
                replaces: true,
                ..Default::default()
            };
            v.browser.bind_original(&v.draft);
            let ctx = Context::default();
            let render = |v: &mut RecipeView| {
                let _ = ctx.run(Default::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        v.dump_card(ui, lang.text(), None, &mut vec![]);
                    });
                });
            };
            let fields = crate::recipe_patch::energy_fields(&raw, &v.browser.slots);
            assert_eq!(fields[0].unit, "J");
            v.browser
                .energy_inputs
                .insert("/energy_required".into(), "-3".into());
            render(&mut v);
            assert!(v.browser.energy_invalid);
            v.browser
                .energy_inputs
                .insert("/energy_required".into(), "2500".into());
            render(&mut v);
            assert!(!v.browser.energy_invalid);
            v.browser.slots[1].count = 2;
            v.sync_browser_slots();
            assert!(!v.browser.patch_failed);
            let mut expected = raw.clone();
            expected["energy_required"] = json!(2500);
            expected["result"]["count"] = json!(2);
            assert_eq!(
                serde_json::from_str::<Value>(&v.draft.custom).unwrap(),
                expected
            );
            assert!(v.draft.script().unwrap().contains("2500"));
            v.discard_slot_edits();
            assert_eq!(serde_json::from_str::<Value>(&v.draft.custom).unwrap(), raw);
        }
    }
    #[test]
    fn material_search_navigation_and_card_ru_en() {
        use serde_json::json;
        let data=Arc::new(crate::bridge_v1::Snapshot{
            manifest:json!({"mods":[]}),
            sections:[
                ("fluids",json!([{"id":"demo:water","names":{"ru_ru":"Вода","en_us":"Water"},"tags":["c:water"]}])),
                ("chemicals",json!([{"id":"demo:water","name":"Hydrogen","tags":["c:gas"]}])),
                ("recipes",json!([{"id":"demo:split","source":"recipe_manager","raw_json":{"type":"demo:machine"},"slots":[
                    {"kind":"fluid","role":"input","tag":"c:water","amount":1000},
                    {"kind":"chemical","role":"output","id":"demo:water","amount":200,"chance":0.25},
                    {"kind":"energy","role":"input","amount":5000}
                ]}]))
            ].into()
        }.dump(Path::new(".")).unwrap());
        assert_eq!(energy_label(5000, "FE"), "5 000 FE");
        for (kind, uses, queries) in [
            (
                Material::Fluid,
                true,
                ["вода", "water", "#c:water", "@demo"],
            ),
            (
                Material::Chemical,
                false,
                ["hydrogen", "demo:water", "#gas", "@demo"],
            ),
        ] {
            let v = &kind.catalog(&data).unwrap().entries["demo:water"];
            for q in queries {
                assert!(v.matches("demo:water", q))
            }
            assert!(!v.matches("demo:water", "#missing"));
            for lang in [Language::Russian, Language::English] {
                let mut view = RecipeView::default();
                view.browser.data = Some(data.clone());
                view.browser.tab = kind;
                for (filter, direction, expected) in
                    [(Material::Item, uses, 0), (kind, !uses, 0), (kind, uses, 1)]
                {
                    view.browser.filter_kind = filter;
                    view.browser.navigate(Some("demo:water"), direction);
                    assert_eq!(view.browser.pages.len(), expected);
                    view.browser.apply_status_filter(&[], None);
                    assert_eq!(view.browser.pages.len(), expected);
                }
                let ctx = Context::default();
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let mut visible = vec![];
                        view.dump_card(ui, lang.text(), None, &mut visible);
                        assert!(visible.contains(&kind.key("demo:water")));
                        assert_eq!(
                            view.resource_picker(ui, lang.text(), 240.).unwrap(),
                            [kind.key("demo:water")]
                        );
                    });
                });
            }
        }
    }
    #[test]
    fn fluid_tooltips_show_millibuckets() {
        for count in [100, 1000] {
            let slot: Slot = serde_json::from_value(serde_json::json!({
                "kind":"fluid","role":"input","x":0,"y":0,"width":18,"height":18,"count":count
            }))
            .unwrap();
            let display = crate::recipe_ir::OutputDisplay::new(slot.count, slot.chance);
            assert_eq!(slot_summary(&slot, &display), format!("{count} mB"));
        }
    }

    fn bridge_catalog(recipes: serde_json::Value, categories: serde_json::Value) -> Dump {
        crate::bridge_v1::Snapshot {
            manifest: serde_json::json!({"mods":[]}),
            sections: [("recipes", recipes), ("categories", categories)].into(),
        }
        .dump(std::path::Path::new("."))
        .unwrap()
    }

    #[test]
    fn fallback_icons_use_nested_registry_ids() {
        use serde_json::json;
        for (input, output, first, last, count) in [
            (
                json!({"block":{"id":"minecraft:grass_block"}}),
                json!({"block":{"id":"minecraft:dirt"}}),
                "minecraft:grass_block",
                "minecraft:dirt",
                1,
            ),
            (
                json!({"fluid":{"id":"minecraft:flowing_water"}}),
                json!({"drops":[{"id":"minecraft:snowball","count":2}]}),
                "minecraft:flowing_water",
                "minecraft:snowball",
                2,
            ),
            (
                json!({"block":{"id":"minecraft:ice"}}),
                json!({"fluid":{"id":"minecraft:water"}}),
                "minecraft:ice",
                "minecraft:water",
                1,
            ),
        ] {
            let raw = json!({"type":"demo:entropy","input":input,"output":output,"mode":"cool"});
            let d = bridge_catalog(
                json!([{"id":"demo:change","source":"recipe_manager","recipe_type":"demo:entropy","raw_json":raw,"slots":[]}]),
                json!([]),
            );
            let c = &d.categories[0];
            let r = &c.recipes[0];
            assert_eq!(r.raw_json.as_ref(), Some(&raw));
            assert_eq!(r.slots[0].entries, [first]);
            assert_eq!(r.slots[0].fluid(), input["fluid"].is_object());
            assert_eq!(r.slots[1].entries, [last]);
            assert_eq!(r.slots[1].fluid(), output["fluid"].is_object());
            assert_eq!(r.slots[1].count, count);
            assert_eq!(r.slots[0].y, 18);
            assert_eq!(r.slots[1].y, 18);
            assert_eq!(category_icon_id(c), last);
        }
    }

    #[test]
    fn named_station_without_viewer_metadata() {
        use serde_json::json;
        let raw = json!({"type":"demo:press","mode":"inscribe","ingredients":{"middle":{"tag":"c:gems/quartz"},"top":{"item":"demo:stamp"}},"result":{"id":"demo:dust","count":1}});
        let snapshot=crate::bridge_v1::Snapshot{
            manifest:json!({"mods":[]}),
            sections:[
                ("names",json!([{"id":"demo:press","kind":"item","name":"Quartz press","language":"en_us"}])),
                ("tags",json!([{"id":"c:gems/quartz","registry":"item","entries":["demo:a","demo:b"]}])),
                ("recipes",json!([{"id":"demo:press/dust","recipe_type":"demo:press","station_type":"demo:press","source":"recipe_manager","raw_json":raw,
                    "slots":[{"kind":"item","role":"input","entries":["demo:stamp"],"x":0,"y":0,"width":18,"height":18},
                    {"kind":"item","role":"input","entries":["demo:b","demo:a"],"x":18,"y":0,"width":18,"height":18},
                    {"kind":"item","role":"output","entries":["demo:dust"],"x":90,"y":18,"width":18,"height":18}]}]))
            ].into()
        };
        let d = snapshot.dump(std::path::Path::new(".")).unwrap();
        let c = &d.categories[0];
        assert_eq!(category_icon_id(c), "demo:press");
        assert_eq!(c.title, "Quartz press");
        let before = &c.recipes[0].slots;
        assert_eq!(before[0].x, before[1].x);
        assert_eq!(before[1].y, 18);
        let mut after = before.clone();
        after[1].entries = vec!["demo:other".into()];
        after[1].kind = "item".into();
        let patched =
            crate::recipe_patch::patch_original(&raw, before, &after, None, &d.tags).unwrap();
        let mut expected = raw;
        expected["ingredients"]["middle"] = json!({"item":"demo:other"});
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&patched).unwrap(),
            expected
        );
    }

    #[test]
    fn smithing_ignores_viewer_probability() {
        use serde_json::json;
        for chance in [None, Some(0.1)] {
            let mut slot = json!({"role":"output","kind":"item","entries":["minecraft:netherite_helmet"],"x":1,"y":1,"width":18,"height":18});
            if let Some(v) = chance {
                slot["chance"] = json!(v);
            }
            let d = bridge_catalog(
                json!([{"id":"minecraft:netherite_helmet_smithing","recipe_type":"minecraft:smithing_transform","slots":[slot]}]),
                json!([]),
            );
            assert_eq!(d.categories[0].recipes[0].slots[0].chance, 1.);
        }
    }
    #[test]
    fn bridge_station_visibility_with_partial_or_complete_categories() {
        use serde_json::json;
        let row = |ty: &str, populated: bool| {
            let slots = if populated {
                json!([
                    {"kind":"item","role":"input","x":0,"y":0,"width":18,"height":18,"entries":["demo:ore"]},
                    {"kind":"item","role":"output","x":90,"y":18,"width":18,"height":18,"entries":["demo:dust"]}
                ])
            } else {
                json!([])
            };
            json!({"id":ty,"source":"recipe_manager","recipe_type":ty,"raw_json":{"type":ty},"slots":slots})
        };
        let recipes = json!([
            row("map_atlases:adding_atlas", false),
            {"id":"demo:lore","source":"recipe_manager","recipe_type":"supplementaries:item_lore",
             "raw_json":{"type":"supplementaries:item_lore","ingredient":{"item":"demo:book"}},"slots":[]},
            row("farmersdelight:dough", false),
            row("sliceanddice:cutting", true),
            {"id":"demo:output_only","source":"recipe_manager","recipe_type":"demo:output_only",
             "raw_json":{"type":"demo:output_only"},
             "slots":[{"kind":"item","role":"output","x":90,"y":18,"width":18,"height":18,"entries":["demo:dust"]}]},
            row("create:milling", true),
            row("minecraft:crafting_shaped", true),
        ]);
        let categories = json!([
            {"id":"create:milling","width":177,"height":53},
            {"id":"minecraft:crafting","width":118,"height":54,"recipe_types":["minecraft:crafting_shaped"]},
            {"id":"farmersdelight:dough","width":118,"height":54}
        ]);
        for status in ["partial", "error", "ok"] {
            let data = crate::bridge_v1::Snapshot {
                manifest: json!({"mods":[],"capabilities":{"categories":{"status":status}}}),
                sections: [
                    ("recipes", recipes.clone()),
                    ("categories", categories.clone()),
                ]
                .into(),
            }
            .dump(std::path::Path::new("."))
            .unwrap();
            let mut b = Browser {
                data: Some(Arc::new(data)),
                ..Default::default()
            };
            b.filter(None);
            if matches!(status, "partial" | "ok") {
                let ids: Vec<_> = b
                    .pages
                    .iter()
                    .map(|(i, _)| b.data.as_ref().unwrap().categories[*i].id.as_str())
                    .collect();
                assert_eq!(
                    ids,
                    [
                        "minecraft:crafting_shaped",
                        "create:milling",
                        "farmersdelight:dough",
                        "sliceanddice:cutting"
                    ],
                    "{status}"
                );
            } else {
                assert_eq!(b.pages.len(), 7);
            }
            b.show_readonly = true;
            b.apply_status_filter(&[], None);
            assert_eq!(b.pages.len(), 7);
        }
    }

    #[test]
    fn assembly_weights_include_hidden_results() {
        use serde_json::json;
        let raw = json!({"type":"create:sequenced_assembly","results":[
            {"item":"create:precision_mechanism","chance":120.0},
            {"item":"create:golden_sheet","chance":8.0,"count":3},
            {"item":"create:andesite_alloy","chance":8.0},
            {"item":"create:cogwheel","chance":5.0},
            {"item":"minecraft:gold_nugget","chance":3.0},
            {"item":"create:shaft","chance":2.0},
            {"item":"create:crushed_raw_gold","chance":2.0},
            {"item":"minecraft:iron_ingot"},{"item":"minecraft:clock"}
        ]});
        let mut row = json!({"id":"create:sequenced_assembly/precision_mechanism",
            "recipe_type":"create:sequenced_assembly","source":"recipe_manager","raw_json":raw,
            "slots":[{"kind":"item","role":"output","x":124,"y":90,"width":18,"height":18,
                "entries":["create:precision_mechanism"],"count":1,"chance":120.0}]});
        for lang in [Language::Russian, Language::English] {
            let data = bridge_catalog(json!([row]), json!([]));
            assert_eq!(data.categories[0].recipes[0].raw_json.as_ref(), Some(&raw));
            let mut view = RecipeView::default();
            view.browser.data = Some(Arc::new(data));
            view.browser.filter(None);
            let _ = Context::default().run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    view.dump_card(ui, lang.text(), None, &mut Vec::new())
                });
            });
            let slot = &view.browser.slots[0];
            assert_eq!((slot.count, slot.chance), (1, 0.8));
            let display = crate::recipe_ir::OutputDisplay::new(slot.count, slot.chance);
            assert_eq!(display.badge.as_deref(), Some("80%"));
            assert_eq!(slot_summary(slot, &display), "× 1 · 80%");
        }
        row.as_object_mut().unwrap().remove("slots");
        let data = bridge_catalog(json!([row]), json!([]));
        let slots = &data.categories[0].recipes[0].slots;
        assert_eq!((slots[1].count, slots[1].chance), (3, 8. / 150.));
    }

    #[test]
    fn injection_chamber_keeps_salt_below_gauge() {
        use serde_json::json;
        let data = bridge_catalog(
            json!([{
                "id":"mekanism:processing/copper/shard/from_ore","recipe_type":"mekanism:injecting",
                "slots":[
                    {"kind":"item","role":"input","x":35,"y":0,"width":18,"height":18,"entries":["minecraft:copper_ore","minecraft:deepslate_copper_ore"]},
                    {"kind":"item","role":"input","x":41,"y":21,"width":6,"height":12,"entries":[]},
                    {"kind":"item","role":"output","x":87,"y":18,"width":18,"height":18,"entries":["mekanism:shard_copper"],"count":4},
                    {"kind":"item","role":"input","x":35,"y":36,"width":18,"height":18,"entries":["mekanism:basic_chemical_tank","mekanism:salt"]}
                ]
            }]),
            json!([{"id":"mekanism:chemical_injection_chamber","width":144,"height":54,
            "recipe_types":["mekanism:chemical_injection_chamber","mekanism:injecting"],"slots":[],
            "background_png":"backgrounds/44_mekanism_chemical_injection_chamber.png"}]),
        );
        let category = &data.categories[0];
        assert_eq!(
            card_positions(&category.recipes[0].slots, category.width as i32),
            [(35, 0), (41, 21), (87, 18), (35, 36)]
        );
    }

    #[test]
    fn splashing_avoids_overlaps_and_wraps_at_card_edge() {
        use serde_json::json;
        let output = |x| json!({"role":"output","kind":"item","x":x,"y":47,"width":18,"height":18,"entries":["demo:x"],"chance":0.25});
        let data = bridge_catalog(
            json!([{"id":"demo:wash","recipe_type":"create:splashing","slots":[output(131),output(141),output(149)]}]),
            json!([{"id":"create:fan_washing","recipe_types":["create:splashing"],"background_png":"wash.png","width":177,"height":80,"slots":[output(150)]}]),
        );
        let slots = &data.categories[0].recipes[0].slots;
        assert_eq!(
            card_positions(slots, 177),
            [(131, 47), (149, 47), (131, 65)]
        );
        assert_eq!(slots[1].x, 141);
        assert_eq!(slots[1].chance, 0.25);
        for lang in [Language::Russian, Language::English] {
            let mut view = RecipeView::default();
            view.browser.data = Some(Arc::new(bridge_catalog(
                json!([{"id":"demo:wash","recipe_type":"create:splashing","source":"recipe_manager","raw_json":{},"slots":slots}]),
                json!([]),
            )));
            view.browser.filter(None);
            let _ = Context::default().run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    view.dump_card(ui, lang.text(), None, &mut Vec::new())
                });
            });
            assert_eq!(view.browser.slots.len(), 3);
        }
    }

    #[test]
    fn wand_uses_its_own_three_by_five_grid() {
        use serde_json::json;
        let cells = |w: i32, h: i32, x: i32, y: i32| {
            (0..w*h).map(|i| json!({"role":"input","kind":"item","x":x+i%w*19,"y":y+i/w*19,"width":18,"height":18})).collect::<Vec<_>>()
        };
        let data = bridge_catalog(
            json!([
                {"id":"create:mechanical_crafting/wand_of_symmetry","recipe_type":MECHANICAL,"raw_json":{"pattern":[" G ","GEG"," P "," B "," O "]},"slots":cells(3,5,25,6)},
                {"id":"demo:wide","recipe_type":MECHANICAL,"width":5,"height":4,"raw_json":{"ingredients":[null,null,null,null,{"item":"demo:a"},{"item":"demo:b"}],"result":{"item":"demo:x"}}}
            ]),
            json!([{"id":MECHANICAL,"recipe_types":[MECHANICAL],"background_png":"mechanical.png","width":177,"height":107,"slots":cells(5,2,6,34)}]),
        );
        let recipes = &data.categories[0].recipes;
        let wand = &recipes[0];
        assert!(!wand.grid_fallback);
        assert_eq!(
            card_positions(&wand.slots, 177),
            (0..15)
                .map(|i| (25 + i % 3 * 19, 6 + i / 3 * 19))
                .collect::<Vec<_>>()
        );
        let wide = &recipes[1];
        assert!(wide.grid_fallback);
        assert_eq!(wide.height, 72);
        assert_eq!(
            card_positions(&wide.slots, 177),
            [(72, 0), (0, 18), (108, 0)]
        );
    }

    #[test]
    fn milling_recovers_foreign_and_empty_input_layouts() {
        use serde_json::json;
        let slot = |role: &str, x: i32, y: i32, item: &str| {
            json!({
                "role":role,"kind":"item","entries":[item],"x":x,"y":y,"width":18,"height":18
            })
        };
        let mut stations = json!([
            {"id":"create:crushing","recipe_types":["create:milling"],"width":177,"height":100,"background_png":"crush.png"},
            {"id":"create:milling","recipe_types":["create:milling"],"width":177,"height":53,"background_png":"mill.png",
             "slots":[slot("input",14,8,""),slot("output",132,26,""),slot("output",151,26,""),slot("output",132,7,"")]}
        ]);
        let rows = json!([
            {"id":"create:milling/terracotta","recipe_type":"create:milling","slots":[slot("input",50,2,"minecraft:terracotta"),slot("output",79,77,"minecraft:red_sand")]},
            {"id":"create:milling/compat/botania/orange_petal","recipe_type":"create:milling","slots":[slot("output",90,18,"minecraft:orange_dye")]},
            {"id":"create:milling/multi","recipe_type":"create:milling","slots":[slot("input",50,2,"a:b"),slot("output",70,77,"a:c"),slot("output",89,77,"a:d")]},
            {"id":"create:milling/custom","recipe_type":"create:milling","slots":[slot("output",145,25,"a:c")]}
        ]);
        for _ in 0..2 {
            let d = bridge_catalog(rows.clone(), stations.clone());
            let mill = &d.categories[0];
            assert_eq!(mill.background_png.as_deref(), Some("mill.png"));
            for r in &mill.recipes {
                assert!(!r.grid_fallback);
                assert_eq!((r.width, r.height), (177, 53));
                let positions = card_positions(&r.slots, 177);
                match r.id.as_str() {
                    "create:milling/terracotta" => assert_eq!(positions, [(14, 8), (138, 26)]),
                    "create:milling/compat/botania/orange_petal" => {
                        assert_eq!(positions, [(138, 26)])
                    }
                    "create:milling/multi" => {
                        assert_eq!(positions, [(14, 8), (132, 26), (151, 26)])
                    }
                    "create:milling/custom" => assert_eq!(positions, [(145, 25)]),
                    _ => panic!(),
                }
            }
            stations.as_array_mut().unwrap().reverse();
        }
    }

    #[test]
    fn bridge_exact_create_station_wins_over_alias() {
        use serde_json::json;
        let mut stations = json!([
            {"id":"create:crushing","recipe_types":["create:crushing","create:milling"],"title":"Crushing","icon_item":"create:crushing_wheel","width":177,"height":100,"background_png":"crush.png"},
            {"id":"create:milling","recipe_types":["create:milling"],"title":"Milling","icon_item":"create:millstone","width":177,"height":53,"background_png":"mill.png"}
        ]);
        let rows = json!([{"id":"create:crushing/raw_tin","recipe_type":"create:crushing"},{"id":"create:milling/grass","recipe_type":"create:milling"}]);
        for _ in 0..2 {
            let d = bridge_catalog(rows.clone(), stations.clone());
            let [crusher, mill] = d.categories.as_slice() else {
                panic!()
            };
            assert_eq!(category_icon_id(crusher), "create:crushing_wheel");
            assert_eq!(category_icon_id(mill), "create:millstone");
            assert_eq!(mill.height, 53);
            for lang in [Language::Russian, Language::English] {
                assert_eq!(category_title(crusher, lang.text()), "Crushing");
                assert_eq!(category_title(mill, lang.text()), "Milling");
            }
            stations.as_array_mut().unwrap().reverse();
        }
        stations[1]["title"] = json!("Crushing");
        let d = bridge_catalog(rows, stations);
        assert_eq!(d.categories[1].title, "Crushing (create:milling)");
    }

    #[test]
    fn custom_table_round_trip_and_energy_layout() {
        use serde_json::json;
        for ty in ["mekanism:mek_data", "demo:custom_shape"] {
            let raw = json!({"type":ty,"pattern":["IRI","RXR","IEI"],"key":{
                "I":{"tag":"c:ingots/tin"},"R":{"item":"minecraft:redstone"},
                "X":{"item":"mekanism:steel_casing"},"E":{"item":"mekanism:energy_tablet"}},
                "result":{"id":"mekanism:resistive_heater","components":{"demo:data":7}},"custom":true});
            let mut row = json!({"id":"mekanism:resistive_heater","source":"recipe_manager","recipe_type":ty,"raw_json":raw});
            if ty.starts_with("demo:") {
                row["station_type"] = json!("minecraft:crafting");
            }
            let data = bridge_catalog(
                json!([row]),
                json!([{"id":"minecraft:crafting","recipe_types":["mekanism:mek_data"]}]),
            );
            let c = &data.categories[0];
            assert_eq!(c.id, "minecraft:crafting_shaped");
            assert!(!readonly(c));
            let recipe = &c.recipes[0];
            let before = recipe_dump::normalize_crafting_slots(&c.id, recipe.slots.clone());
            let mut after = before.clone();
            after[4].entries = vec!["demo:core".into()];
            let patch = crate::recipe_patch::patch_original(
                recipe.raw_json.as_ref().unwrap(),
                &before,
                &after,
                None,
                &Tags::new(),
            )
            .unwrap();
            let edited: serde_json::Value = serde_json::from_str(&patch).unwrap();
            assert_eq!(edited["type"], ty);
            let draft = Draft {
                kind: Kind::Custom,
                custom: patch,
                id: recipe.id.clone(),
                replaces: true,
                ..Default::default()
            };
            let script = draft.script().unwrap();
            assert!(
                script.contains(ty)
                    && script.contains("demo:core")
                    && script.contains("mekanism:resistive_heater")
            );
            assert_eq!(edited["custom"], true);
            assert_eq!(edited["result"], raw["result"]);
            assert!(
                edited["key"]
                    .as_object()
                    .unwrap()
                    .values()
                    .any(|v| v["item"] == "demo:core")
            );
        }
        let data = bridge_catalog(
            json!([{"id":"demo:x","recipe_type":"demo:machine","source":"recipe_manager",
            "raw_json":{"type":"demo:machine"},"slots":[
            {"kind":"item","role":"input","entries":["demo:i"],"x":-1,"y":0},
            {"kind":"energy","role":"input","amount":42,"y":108},
            {"kind":"item","role":"output","entries":["demo:o"],"x":70,"y":8}]}]),
            json!([{"id":"demo:machine","width":120,"height":54,"background_png":"bg.png"}]),
        );
        let r = &data.categories[0].recipes[0];
        assert!(!r.grid_fallback);
        assert_eq!(r.slots[1].count, 42);
        assert_eq!(r.slots[2].x, 70);
    }

    #[test]
    fn short_table_types_keep_registry_targets_and_patch_original_json() {
        use serde_json::json;
        for (ty, mut raw) in [
            (
                "crafting_shaped",
                json!({"pattern":[" A ","ABA"," A "],"key":{"A":{"item":"demo:a"},"B":{"tag":"demo:b"}}}),
            ),
            (
                "crafting_shapeless",
                json!({"ingredients":[{"tag":"demo:b"},{"item":"demo:a"}]}),
            ),
        ] {
            raw["type"] = json!(ty);
            raw["result"] = json!({"id":"demo:out","components":{"demo:custom":7}});
            raw["neoforge:conditions"] = json!([{"type":"demo:enabled"}]);
            let mut slots =
                vec![json!({"kind":"item","role":"output","x":94,"y":18,"entries":["demo:out"]})];
            for i in 0..9 {
                let entries = match (ty, i) {
                    ("crafting_shaped", 1 | 3 | 5 | 7) | ("crafting_shapeless", 0) => {
                        vec!["demo:a"]
                    }
                    ("crafting_shaped", 4) | ("crafting_shapeless", 1) => vec!["demo:y", "demo:x"],
                    _ => vec![],
                };
                slots.push(
                    json!({"kind":"item","role":"input","x":i%3*18,"y":i/3*18,"entries":entries}),
                );
            }
            let data = Arc::new(bridge_catalog(
                json!([{"id":"demo:exact","source":"recipe_manager","id_origin":"registry","station_type":"minecraft:crafting","category_id":"minecraft:crafting","recipe_type":ty,"raw_json":raw,"slots":slots}]),
                json!([{"id":"minecraft:crafting","recipe_types":[ty],"width":116,"height":54,"background_png":"bg.png"}]),
            ));
            let mut browser = Browser {
                data: Some(data.clone()),
                ..Default::default()
            };
            browser.filter(None);
            assert_eq!(browser.target(None).as_deref(), Some("demo:exact"));
            let c = &data.categories[0];
            assert_eq!(c.id, format!("minecraft:{ty}"));
            assert_eq!(c.background_png.as_deref(), Some("bg.png"));
            let r = &c.recipes[0];
            assert!(!r.grid_fallback);
            let before = recipe_dump::normalize_crafting_slots(&c.id, r.slots.clone());
            let mut after = before.clone();
            after
                .iter_mut()
                .find(|s| s.entries == ["demo:a"])
                .unwrap()
                .entries = vec!["demo:replacement".into()];
            let tags = Tags::from([("demo:b".into(), vec!["demo:x".into(), "demo:y".into()])]);
            let patch = crate::recipe_patch::patch_original(
                r.raw_json.as_ref().unwrap(),
                &before,
                &after,
                None,
                &tags,
            )
            .unwrap();
            let edited: serde_json::Value = serde_json::from_str(&patch).unwrap();
            assert!(patch.contains("demo:replacement") && patch.contains("demo:b"));
            for k in ["type", "result", "neoforge:conditions"] {
                assert_eq!(edited[k], raw[k]);
            }
        }
    }

    #[test]
    fn table_tag_result_keeps_serializer_and_unresolved_output() {
        use serde_json::json;
        let mut raw = json!({"type":"demo:convert","neoforge:conditions":[{"type":"demo:enabled"}],"pattern":["AAA","A A","AAA"],"key":{"A":{"item":"demo:dust"}},"result":{"tag":"c:ingots/test","count":2}});
        for resolved in [false, true] {
            let mut slots:Vec<_>=(0..9).filter(|i|*i!=4).map(|i|json!({"kind":"item","role":"input","x":i%3*18,"y":i/3*18,"width":18,"height":18,"entries":["demo:dust"]})).collect();
            let mut tags = Tags::new();
            if resolved {
                slots.push(json!({"kind":"item","role":"output","x":94,"y":18,"width":18,"height":18,"entries":["demo:ingot"],"count":2}));
                tags.insert("c:ingots/test".into(), vec!["demo:ingot".into()]);
            }
            let data = Arc::new(bridge_catalog(
                json!([{"id":"demo:grid","source":"recipe_manager","id_origin":"registry","station_type":"minecraft:crafting","recipe_type":raw["type"],"raw_json":raw,"slots":slots,"outputs":[]}]),
                json!([{"id":"minecraft:crafting","recipe_types":[raw["type"]]}]),
            ));
            let mut browser = Browser {
                data: Some(data.clone()),
                ..Default::default()
            };
            browser.filter(None);
            assert_eq!(browser.target(None).as_deref(), Some("demo:grid"));
            if !resolved {
                let mut view = RecipeView::default();
                view.browser = browser;
                for lang in [Language::Russian, Language::English] {
                    let t = lang.text();
                    let output = Context::default().run(RawInput::default(), |ctx| {
                        CentralPanel::default()
                            .show(ctx, |ui| view.dump_card(ui, t, None, &mut Vec::new()));
                    });
                    assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                        Shape::Text(x) if x.galley.text().contains(t.recipe_missing_result_tag)
                            && x.galley.text().contains("#c:ingots/test × 2"))));
                }
            }
            let c = &data.categories[0];
            assert_eq!(c.id, "minecraft:crafting_shaped");
            let before = recipe_dump::normalize_crafting_slots(&c.id, c.recipes[0].slots.clone());
            assert_eq!(before.len(), 10);
            assert!(before[4].entries.is_empty());
            assert_eq!(
                before[9].entries,
                [if resolved {
                    "demo:ingot"
                } else {
                    "#c:ingots/test"
                }]
            );
            assert_eq!(before[9].count, 2);
            let mut after = before.clone();
            after[9].count = 5;
            let patch =
                crate::recipe_patch::patch_original(&raw, &before, &after, None, &tags).unwrap();
            let mut expected = raw.clone();
            expected["result"]["count"] = json!(5);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&patch).unwrap(),
                expected
            );
            after[9].entries = vec!["demo:other".into()];
            assert!(
                crate::recipe_patch::patch_original(&raw, &before, &after, None, &tags).is_none()
            );
        }
        raw["result"]["id"] = json!("demo:ambiguous");
        assert!(!crate::recipe_patch::custom_shaped(&raw));
    }

    #[test]
    fn typed_table_ingredients_keep_transfer_rules() {
        use serde_json::json;
        let wrapper =
            json!({"type":"demo:transfer","base":{"item":"demo:cell","custom":7},"preserve":true});
        let mut shaped = json!({"type":"demo:assemble","key":{"T":wrapper,"A":{"item":"demo:wire"}},"pattern":[" T ","AAA"],"result":{"id":"demo:upgrade"}});
        let shapeless = json!({"type":"demo:paint","ingredients":[{"type":"demo:transfer","base":{"tag":"demo:cells"},"preserve":true},{"item":"demo:paint"}],"result":{"id":"demo:colored"}});
        for (ty, raw) in [
            ("minecraft:crafting_shaped", &shaped),
            ("minecraft:crafting_shapeless", &shapeless),
        ] {
            let data = Arc::new(bridge_catalog(
                json!([{"id":"demo:upgrade","source":"recipe_manager","id_origin":"registry","station_type":"minecraft:crafting","recipe_type":raw["type"],"raw_json":raw}]),
                json!([{"id":"minecraft:crafting","recipe_types":[raw["type"]]}]),
            ));
            let mut browser = Browser {
                data: Some(data.clone()),
                ..Default::default()
            };
            browser.filter(None);
            assert_eq!(browser.target(None).as_deref(), Some("demo:upgrade"));
            let c = &data.categories[0];
            assert_eq!(c.id, ty);
            let r = &c.recipes[0];
            let mut before = recipe_dump::normalize_crafting_slots(&c.id, r.slots.clone());
            let i = before
                .iter()
                .position(|s| s.entries == ["demo:cell"] || s.entries == ["#demo:cells"])
                .unwrap();
            let tags = Tags::from([(
                "demo:cells".into(),
                vec!["demo:cell".into(), "demo:other".into()],
            )]);
            if raw["ingredients"].is_array() {
                before[i].entries = tags["demo:cells"].clone();
            }
            let mut after = before.clone();
            after[i].entries = vec!["demo:new".into()];
            let patch =
                crate::recipe_patch::patch_original(raw, &before, &after, None, &tags).unwrap();
            let v: serde_json::Value = serde_json::from_str(&patch).unwrap();
            let target = if raw["ingredients"].is_array() {
                &v["ingredients"][0]
            } else {
                let key = v["pattern"][0].as_str().unwrap().trim();
                assert_eq!(v["key"][key]["base"]["custom"], 7);
                &v["key"][key]
            };
            assert_eq!(target["type"], "demo:transfer");
            assert_eq!(target["preserve"], true);
            assert_eq!(target["base"]["item"], "demo:new");
            assert!(target["base"].get("tag").is_none());
            assert_eq!(v["type"], raw["type"]);
            assert_eq!(r.raw_json.as_ref(), Some(raw));
        }
        shaped["key"]["T"]["ingredient"] = json!({"item":"demo:other"});
        assert!(!crate::recipe_patch::custom_shaped(&shaped));
    }

    #[test]
    fn bridge_special_and_jei_visibility() {
        use serde_json::json;
        let mut rows = vec![];
        for ty in [
            "crafting_special",
            "crafting_special_mapcloning",
            "crafting_special_firework_star",
            "crafting_shaped",
        ] {
            rows.push(json!({"id":format!("demo:{ty}"),"source":"recipe_manager","recipe_type":format!("minecraft:{ty}"),"raw_json":{}}));
        }
        for ty in ["minecraft:anvil", "minecraft:brewing", "jei:crafting"] {
            rows.push(json!({"id":ty,"source":"jei","recipe_type":ty}));
        }
        let potion = json!({"type":"cofh_core:crafting_shaped_potion","pattern":["ADA","BEB","CCC"],"result":{"item":"thermal:potion_cake"}});
        rows.push(json!({"id":"thermal:potion_cake","source":"recipe_manager","recipe_type":potion["type"],"raw_json":potion}));
        for ty in [
            "cofh_core:crafting_securable",
            "create:toolbox_dyeing",
            "demo:custom_grid",
        ] {
            rows.push(
                json!({"id":ty,"source":"recipe_manager","recipe_type":ty,"raw_json":{"type":ty}}),
            );
        }
        let data = Arc::new(bridge_catalog(
            json!(rows),
            json!([{"id":"minecraft:crafting","title":"Crafting","recipe_types":["minecraft:crafting_shaped","cofh_core:crafting_shaped_potion","demo:custom_grid"]}]),
        ));
        assert_eq!(data.categories.len(), 5);
        let special = data
            .categories
            .iter()
            .find(|c| c.id == "minecraft:crafting_special")
            .unwrap();
        assert_eq!(special.recipes.len(), 7);
        assert!(
            special
                .recipes
                .iter()
                .any(|r| r.raw_json.as_ref() == Some(&potion))
        );
        assert_eq!(category_icon_id(special), "minecraft:crafting_table");
        assert!(readonly(special));
        assert!(
            special
                .recipes
                .iter()
                .all(|r| r.source == recipe_dump::Source::Unknown && r.category_id == special.id)
        );
        assert_eq!(
            category_title(special, Language::Russian.text()),
            "Верстак (особые)"
        );
        assert_eq!(
            category_title(special, Language::English.text()),
            "Crafting (Special)"
        );
        let mut b = Browser {
            data: Some(data),
            ..Default::default()
        };
        b.filter(None);
        assert_eq!(b.pages.len(), 1);
        assert_eq!(b.category_id(), Some("minecraft:crafting_shaped"));
        b.show_readonly = true;
        b.apply_status_filter(&[], None);
        assert_eq!(b.pages.len(), 5);
        b.category = b.pages.iter().position(|(_, p)| p.len() == 7).unwrap();
        assert!(b.target(None).is_none());
        b.show_readonly = false;
        b.apply_status_filter(&[], None);
        assert_eq!(b.pages.len(), 1);
        assert_eq!(b.category_id(), Some("minecraft:crafting_shaped"));
    }

    #[test]
    fn bridge_station_titles_and_thermal_outputs() {
        use crate::recipe_ir::OutputDisplay;
        use serde_json::json;
        let mut rows = vec![
            json!({"id":"demo:x","recipe_type":"thermal:centrifuge","raw_json":{"result":[{"item":"demo:x","chance":2.5}]},"slots":[{"role":"output","kind":"item","entries":["demo:x"],"chance":1,"x":1,"y":1,"width":18,"height":18}]}),
            json!({"id":"demo:y","recipe_type":"thermal:compression_fuel","outputs":[{"id":"demo:y","additional_chance":0.1}]}),
            json!({"id":"demo:z","recipe_type":"thermal:gourmand_fuel","raw_json":{"result":{"item":"demo:z","extra_chance":0.25}}}),
        ];
        let names = [
            ("blasting", "Плавильня", "Blast Furnace"),
            ("smoking", "Коптильня", "Smoker"),
            ("campfire_cooking", "Костёр", "Campfire"),
            ("stonecutting", "Камнерез", "Stonecutter"),
            ("smithing", "Кузнечный стол", "Smithing Table"),
            (
                "smithing_transform",
                "Стол кузнеца (улучшение)",
                "Smithing Table (Upgrade)",
            ),
            (
                "smithing_trim",
                "Стол кузнеца (отделка)",
                "Smithing Table (Trim)",
            ),
        ];
        for (ty, _, _) in names {
            rows.push(json!({"id":format!("demo:{ty}"),"recipe_type":format!("minecraft:{ty}")}));
        }
        let d = bridge_catalog(
            json!(rows),
            json!([
                {"id":"thermal.centrifuge","title":"Centrifuge"},
                {"id":"thermal.other","recipe_types":["thermal.compression_fuel"],"title":"Compression"},
                {"id":"thermal:gourmand_fuel","recipe_types":[],"title":"Gourmand"}
            ]),
        );
        let category = |id: &str| d.categories.iter().find(|c| c.id == id).unwrap();
        for (ty, ru, en) in names {
            let c = category(&format!("minecraft:{ty}"));
            assert_eq!(category_title(c, Language::Russian.text()), ru);
            assert_eq!(category_title(c, Language::English.text()), en);
        }
        for (ty, title, summary) in [
            ("centrifuge", "Centrifuge", "× 2 (+50%)"),
            ("compression_fuel", "Compression", "× 1 (+10%)"),
            ("gourmand_fuel", "Gourmand", "× 1 (+25%)"),
        ] {
            let c = category(&format!("thermal:{ty}"));
            assert_eq!(c.title, title);
            let s = &c.recipes[0].slots[0];
            assert_eq!(OutputDisplay::new(s.count, s.chance).summary, summary);
        }
        assert_eq!(OutputDisplay::new(1, 1.1).badge.as_deref(), Some("+10%"));
        assert_eq!(OutputDisplay::new(2, 2.).summary, "× 2");
        assert_eq!(OutputDisplay::new(1, 0.25).summary, "× 1 · 25%");
        assert_eq!(OutputDisplay::new(1, 1.).summary, "× 1 · 100%");
    }

    #[test]
    fn selected_output_chance_preview_and_discard() {
        use serde_json::{Value, json};
        for (result, key, initial, count, percent, expected) in [
            ("results", "chance", 0.75, 1, 35., 0.35),
            ("result", "chance", 1.25, 2, 50., 2.5),
            ("outputs", "probability", 1., 1, 12.5, 0.125),
            ("result", "secondary_chance", 0.75, 1, 100., 1.),
        ] {
            let raw = json!({"type":"thermal:smelter", (result):[
                {"item":"demo:a","chance":0.15},
                {"item":"demo:b", (key):initial,"components":{"demo:data":7}}
            ]});
            let data = bridge_catalog(
                json!([{"id":"demo:test","source":"recipe_manager",
                "recipe_type":"thermal:smelter","raw_json":raw}]),
                json!([]),
            );
            let mut view = RecipeView::default();
            view.browser.slots = data.categories[0].recipes[0].slots.clone();
            view.browser.data = Some(Arc::new(data));
            view.browser.pages = vec![(0, vec![0])];
            view.browser.current = Some((0, 0));
            view.draft = Draft {
                kind: Kind::Custom,
                custom: raw.to_string(),
                id: "demo:test".into(),
                replaces: true,
                ..Default::default()
            };
            view.browser.bind_original(&view.draft);
            let i = view
                .browser
                .slots
                .iter()
                .position(|s| s.entries == ["demo:b"])
                .unwrap();
            view.browser.selected = Some(i);
            assert_eq!(view.browser.slots[i].chance, initial);
            for lang in [Language::Russian, Language::English] {
                let t = lang.text();
                let output = Context::default().run(RawInput::default(), |ctx| {
                    CentralPanel::default()
                        .show(ctx, |ui| view.show_edit_parameters_card(ui, t, None));
                });
                let label = if initial > 1. {
                    t.recipe_extra_percent
                } else {
                    t.recipe_percent
                };
                assert!(
                    output.shapes.iter().any(
                        |s| matches!(&s.shape, Shape::Text(text) if text.galley.text() == label)
                    ),
                    "{label}"
                );
            }
            view.browser.slots[i].set_output_percent(count, percent, initial > 1.);
            view.sync_browser_slots();
            assert!(!view.browser.patch_failed);
            let mut edited = raw.clone();
            edited[result][1][key] = json!(expected);
            assert_eq!(
                serde_json::from_str::<Value>(&view.draft.custom).unwrap(),
                edited
            );
            for backend in [Backend::KubeJsV7, Backend::CraftTweaker] {
                let preview = backend
                    .preview(&view.draft, VersionProfile::default(), "demo:test")
                    .unwrap();
                let fragment = if backend == Backend::CraftTweaker {
                    edited.to_string()
                } else {
                    format!("JSON.parse({})", json!(edited.to_string()))
                };
                assert!(preview.contains(&fragment), "{preview}");
            }
            if initial > 1. {
                view.browser.slots[i].set_output_percent(2, 35., false);
                view.sync_browser_slots();
                let normal: Value = serde_json::from_str(&view.draft.custom).unwrap();
                assert_eq!(normal[result][1]["count"], 2);
                assert_eq!(normal[result][1][key], 0.35);
            }
            view.discard_slot_edits();
            assert_eq!(view.browser.slots[i].chance, initial);
            assert_eq!(
                serde_json::from_str::<Value>(&view.draft.custom).unwrap(),
                raw
            );
        }
    }

    #[test]
    fn thermal_lapis_guaranteed_count_is_applied_once() {
        use serde_json::json;
        for count in [8, 1, 3] {
            let dump = bridge_catalog(
                json!([{
                    "id":"thermal:machine/smelter/smelter_lapis_ore",
                    "source":"recipe_manager", "recipe_type":"thermal:smelter",
                    "raw_json":{"type":"thermal:smelter","result":[{"item":"minecraft:lapis_lazuli","chance":8.5}]},
                    "slots":[{"kind":"item","role":"output","index":4,"x":114,"y":14,"width":18,"height":18,
                              "entries":["minecraft:lapis_lazuli"],"count":count}],
                    "outputs":[{"kind":"item","id":"minecraft:lapis_lazuli","count":count,"chance":8.5}]
                }]),
                json!([]),
            );
            let slot = &dump.categories[0].recipes[0].slots[0];
            assert_eq!((slot.count, slot.chance), (count, 8.5));
            let display = crate::recipe_ir::OutputDisplay::new(slot.count, slot.chance);
            let expected = if count == 3 { 3 } else { 8 };
            assert_eq!(display.count, expected);
            assert_eq!(display.badge.as_deref(), Some("+50%"));
            assert_eq!(display.summary, format!("× {expected} (+50%)"));
            let recipe = &dump.categories[0].recipes[0];
            let mut edited = recipe.slots.clone();
            edited[0].set_output_percent(display.count, 25., true);
            let patched = crate::recipe_patch::patch_original(
                recipe.raw_json.as_ref().unwrap(),
                &recipe.slots,
                &edited,
                None,
                &dump.tags,
            )
            .unwrap();
            let raw: serde_json::Value = serde_json::from_str(&patched).unwrap();
            assert_eq!(
                raw["result"][0],
                json!({"item":"minecraft:lapis_lazuli","chance":expected as f64 + 0.25})
            );
        }
    }

    #[test]
    fn crushing_edit_outputs_ru_en() {
        use serde_json::json;
        let raw = json!({"type":"create:crushing","processing_time":250,"ingredients":[{"item":"demo:ore"}],
            "results":[{"id":"demo:copper","count":5,"components":{"demo:grade":3}},{"id":"demo:copper","chance":0.25},{"id":"demo:stone","chance":0.125}]});
        let data = Arc::new(bridge_catalog(
            json!([{"id":"demo:crush","source":"recipe_manager","raw_json":raw,
            "slots":[{"kind":"item","role":"input","id":"demo:ore"},
                {"kind":"item","role":"output","id":"demo:copper","count":5},
                {"kind":"item","role":"output","id":"demo:copper","chance":0.25},
                {"kind":"item","role":"output","id":"demo:stone","chance":0.125}]}]),
            json!([]),
        ));
        for lang in [Language::Russian, Language::English] {
            let t = lang.text();
            let mut view = RecipeView::default();
            view.browser.data = Some(data.clone());
            view.browser.filter(None);
            view.browser.current = Some((0, 0));
            view.browser.slots = data.categories[0].recipes[0].slots.clone();
            view.draft = Draft {
                kind: Kind::Custom,
                custom: raw.to_string(),
                replaces: true,
                ..Default::default()
            };
            view.browser.editing = true;
            view.browser.bind_original(&view.draft);
            view.browser.selected = Some(2);
            let ctx = Context::default();
            ctx.enable_accesskit();
            let click = |view: &mut RecipeView, label: &str| {
                let frame = |view: &mut RecipeView, events| {
                    ctx.run(
                        RawInput {
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| view.output_controls(ui, t));
                        },
                    )
                };
                let pos = crate::item_picker::item_position(&frame(view, vec![]), label).unwrap();
                for pressed in [true, false] {
                    frame(
                        view,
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
            let parse = |view: &RecipeView| {
                serde_json::from_str::<serde_json::Value>(&view.draft.custom).unwrap()
            };
            click(&mut view, t.recipe_add_output);
            assert!(view.browser.picking_output);
            assert_eq!(parse(&view), raw);
            click(&mut view, t.cancel);
            assert!(!view.browser.picking_output);
            click(&mut view, t.recipe_add_output);
            view.pick_brush_item("#demo:ore".into());
            assert!(view.browser.picking_output);
            view.pick_brush_item("demo:iron".into());
            assert!(!view.browser.picking_output);
            assert_eq!(
                parse(&view)["results"][3],
                json!({"id":"demo:iron","count":1})
            );
            assert_eq!(view.browser.selected, Some(4));
            view.discard_slot_edits();
            view.browser.selected = Some(2);
            click(&mut view, t.recipe_remove_output);
            assert!(!view.browser.patch_failed);
            let mut expected = raw.clone();
            expected["results"].as_array_mut().unwrap().remove(1);
            assert_eq!(parse(&view), expected);
            let original = &data.categories[0].recipes[0].slots;
            let mut projected = original.clone();
            crate::recipe_patch::project_slots("create:crushing", &view.draft, &mut projected);
            assert_eq!(projected.len(), 3);
            assert_eq!(projected[2].entries, ["demo:stone"]);
            view.held = Some("demo:gold".into());
            click(&mut view, t.recipe_add_output);
            let i = view.browser.selected.unwrap();
            assert!(crate::recipe_patch::editable_chance(
                &raw, original, i, &data.tags
            ));
            view.browser.slots[i].set_output_percent(2, 50., false);
            view.sync_browser_slots();
            expected["results"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"demo:gold","count":2,"chance":0.5}));
            assert_eq!(parse(&view), expected);
            crate::recipe_patch::project_slots("create:crushing", &view.draft, &mut projected);
            assert_eq!(projected[3].entries, ["demo:gold"]);
            assert_eq!(projected[3].chance, 0.5);
            view.discard_slot_edits();
            assert_eq!(parse(&view), raw);
            assert_eq!(view.browser.slots.len(), 4);
            let mut reordered = original.clone();
            reordered.swap(1, 2);
            assert!(crate::recipe_patch::output_array(&raw, &reordered).is_none());
        }
    }

    #[test]
    fn mechanical_brush_drag_keeps_scroll_offset() {
        use serde_json::json;
        let raw = json!({"type":MECHANICAL,"pattern":["A"],"key":{"A":{"item":"demo:a"}},"result":{"id":"demo:x"}});
        let mut view = RecipeView::default();
        view.browser.data = Some(Arc::new(bridge_catalog(
            json!([{"id":"demo:make","source":"recipe_manager","raw_json":raw}]),
            json!([]),
        )));
        view.browser.filter(None);
        view.browser.editing = true;
        view.browser.current = Some((0, 0));
        view.draft = Draft {
            kind: Kind::Custom,
            custom: raw.to_string(),
            replaces: true,
            ..Default::default()
        };
        view.browser.bind_original(&view.draft);
        let (grid, mut slots) = MechanicalGrid::empty(9, 9);
        slots[0].entries = vec!["demo:start".into()];
        slots[81].entries = vec!["demo:x".into()];
        view.browser.grid = Some(grid);
        view.browser.slots = slots;
        view.held = Some("demo:paint".into());
        let ctx = Context::default();
        ctx.enable_accesskit();
        let frame = |view: &mut RecipeView, events| {
            let mut offset = 0.;
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        offset = recipe_scroll(true)
                            .max_height(440.)
                            .show(ui, |ui| {
                                view.dump_card(ui, Language::Russian.text(), None, &mut vec![]);
                            })
                            .state
                            .offset
                            .y;
                    });
                },
            );
            assert_eq!(offset, 0.);
            out
        };
        let pos =
            crate::item_picker::item_position(&frame(&mut view, vec![]), "demo:start").unwrap();
        let below = pos + vec2(0., 144.);
        for (button, start, end) in [
            (PointerButton::Primary, below, pos),
            (PointerButton::Secondary, below, pos),
        ] {
            let event = |pos, pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(
                &mut view,
                vec![Event::PointerMoved(start), event(start, true)],
            );
            frame(&mut view, vec![Event::PointerMoved(end)]);
            frame(&mut view, vec![event(end, false)]);
            for i in [0, 18] {
                assert_eq!(
                    view.browser.slots[i].entries.is_empty(),
                    button == PointerButton::Secondary
                );
            }
        }
    }

    #[test]
    fn mechanical_card_in_both_languages() {
        use serde_json::json;
        let mut c: recipe_dump::Category = serde_json::from_value(
            json!({"id":"demo:alias","title":"Machine","width":90,"height":90}),
        )
        .unwrap();
        let raw = json!({"type":MECHANICAL,"pattern":["A "," A"],"key":{"A":{"item":"demo:a"}},"result":{"id":"demo:x"},"accept_mirrored":true});
        c.recipes.push(serde_json::from_value(json!({"id":"demo:x","category_id":"demo:alias","source":"recipe_manager","slots":[],"raw_json":raw})).unwrap());
        let data = Arc::new(Dump {
            schema_version: 2,
            mods: vec![],
            categories: vec![c],
            enchantments: Default::default(),
            resources: Default::default(),
            fluids: Default::default(),
            tags: Default::default(),
            notes: vec![],
            viewer: String::new(),
            game: Default::default(),
        });
        for lang in [Language::Russian, Language::English] {
            let mut view = RecipeView::default();
            view.browser.data = Some(data.clone());
            view.browser.filter(None);
            let ctx = Context::default();
            let draw = |view: &mut RecipeView| {
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.dump_card(ui, lang.text(), None, &mut Vec::new())
                    });
                });
            };
            draw(&mut view);
            assert!(view.browser.grid.is_none());
            view.draft = Draft {
                kind: Kind::Custom,
                custom: raw.to_string(),
                replaces: true,
                id: "demo:x".into(),
                ..Draft::default()
            };
            view.browser.editing = true;
            view.browser.bind_original(&view.draft);
            draw(&mut view);
            assert_eq!(view.browser.slots.len(), 5);
            assert!(view.browser.grid.unwrap().mirrored);
            view.browser.resume();
            draw(&mut view);
            view.browser.create();
            draw(&mut view);
            assert_eq!(view.browser.slots.len(), 26);
            assert!(view.browser.slots.iter().all(|s| s.entries.is_empty()));
            assert!(!view.browser.grid.unwrap().mirrored);
            view.browser.slots[12].entries.push("demo:new".into());
            view.browser.slots[25].entries.push("demo:out".into());
            view.sync_browser_slots();
            let v: serde_json::Value = serde_json::from_str(&view.draft.custom).unwrap();
            assert_eq!(v["pattern"], json!(["A"]));
            assert_eq!(v["type"], MECHANICAL);
            assert_eq!(v["accept_mirrored"], false);
        }
    }
    #[test]
    fn station_visibility_and_search() {
        use serde_json::json;
        let mut categories = Vec::new();
        for (id, title, source) in [
            ("demo:craft", "Craft", "recipe_manager"),
            ("minecraft:brewing", "Brewing", "synthetic_emi"),
            ("emi_loot:trial", "Trial", "synthetic_emi"),
            ("jer:other", "Other", "recipe_manager"),
            ("demo:other", "Mob Drops", "recipe_manager"),
            ("jei:information", "X", "recipe_manager"),
            ("emi:tag_recipes", "X", "synthetic_emi"),
            ("demo:tags", "X", "synthetic_emi"),
            ("emi:fuel", "X", "recipe_manager"),
            ("demo:data", "X", "datamap"),
        ] {
            let mut c: recipe_dump::Category =
                serde_json::from_value(json!({"id":id,"title":title,"width":1,"height":1}))
                    .unwrap();
            c.recipes.push(
                serde_json::from_value(
                    json!({"id":"demo:x","category_id":id,"source":source,"slots":[]}),
                )
                .unwrap(),
            );
            categories.push(c);
        }
        let mut b = Browser::default();
        b.data = Some(Arc::new(Dump {
            schema_version: 2,
            mods: vec![],
            categories,
            enchantments: Default::default(),
            resources: Default::default(),
            fluids: Default::default(),
            tags: Default::default(),
            notes: vec![],
            viewer: String::new(),
            game: Default::default(),
        }));
        b.filter(None);
        assert_eq!(b.pages, vec![(0, vec![0])]);
        b.show_readonly = true;
        b.apply_status_filter(&[], None);
        assert_eq!(b.pages.len(), 2);
        b.query = "brewing".into();
        b.filter(None);
        assert!(!b.can_create());
        b.show_readonly = false;
        b.apply_status_filter(&[], None);
        assert!(b.pages.is_empty());
    }
    #[test]
    fn source_controls_even_valid_looking_ids() {
        let mut b = Browser::default();
        let mut category: recipe_dump::Category = serde_json::from_value(
            serde_json::json!({"id":"demo:c","width":1,"height":1,"title":"demo"}),
        )
        .unwrap();
        for source in ["recipe_manager", "synthetic_emi", "datamap", "unknown"] {
            category.recipes.push(serde_json::from_value(serde_json::json!({"id":"demo:valid","category_id":"demo:c","source":source,"slots":[]})).unwrap());
        }
        b.data = Some(Arc::new(Dump {
            schema_version: 2,
            mods: vec![],
            categories: vec![category],
            enchantments: Default::default(),
            resources: Default::default(),
            fluids: Default::default(),
            tags: Default::default(),
            notes: vec![],
            viewer: String::new(),
            game: Default::default(),
        }));
        b.pages = vec![(0, vec![0, 1, 2, 3])];
        assert_eq!(b.target(None).as_deref(), Some("demo:valid"));
        for page in 1..4 {
            b.page = page;
            assert_eq!(b.target(None), None);
        }
    }
    #[test]
    fn dump_pages_tags_and_card_in_both_languages() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let root = game.join(".modklin/dump");
        fs::create_dir_all(root.join("recipes"))?;
        assert!(recipe_dump::load(game).is_err());
        fs::write(root.join("meta.json"), r#"{"viewer":"emi"}"#)?;
        fs::write(
            root.join("categories.json"),
            r#"[{"id":"create:deploying","title":"Deploying","width":177,"height":70,"workstations":["create:deployer"]},{"id":"minecraft:smelting","title":"Smelting","width":82,"height":38}]"#,
        )?;
        fs::write(
            root.join("tags.json"),
            r##"{"#demo:wood":["demo:oak","demo:birch"]}"##,
        )?;
        let r = serde_json::json!({"id":"demo:recipe","category_id":"create:deploying","slots":[
{"x":26,"y":50,"width":18,"height":18,"role":"input","kind":"tag","entries":["#demo:wood"]},
{"x":131,"y":50,"width":18,"height":18,"role":"output","kind":"item","entries":["demo:result"],"chance":120.0}]});
        fs::write(root.join("recipes/first.json"), r.to_string())?;
        let mut other = r.clone();
        other["category_id"] = "minecraft:smelting".into();
        other["slots"][0]["entries"][0] = "demo:coal".into();
        fs::write(
            root.join("recipes/second.json"),
            serde_json::json!([other]).to_string(),
        )?;
        let data = recipe_dump::load(game).unwrap();
        assert_eq!(data.viewer, "EMI");
        assert_eq!(data.categories[0].recipes[0].slots[1].chance, 120.);
        assert_eq!(data.categories[1].recipes.len(), 1);
        fs::write(
            root.join("recipes.json"),
            serde_json::json!([r, r]).to_string(),
        )?;
        assert_eq!(
            recipe_dump::load(game).unwrap().categories[0].recipes.len(),
            2
        );

        let mut view = RecipeView::default();
        view.browser.data = Some(Arc::new(data));
        view.browser.navigate(Some("demo:oak"), false);
        assert!(view.browser.pages.is_empty());
        view.browser.navigate(Some("demo:result"), false);
        assert_eq!(view.browser.pages.len(), 2);
        view.browser.navigate(Some("demo:result"), true);
        assert!(view.browser.pages.is_empty());
        view.browser.filter(Some("demo:oak"));
        assert_eq!(view.browser.pages, vec![(0, vec![0])]);
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut point = None;
        for (time, lang, id) in [
            (0., Language::English, "demo:oak"),
            (1.1, Language::Russian, "demo:birch"),
        ] {
            let mut visible = vec![];
            let output = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 650.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.dump_card(ui, lang.text(), None, &mut visible);
                        assert!(ui.min_rect().width() <= 460.);
                    });
                },
            );
            point = crate::item_picker::item_position(&output, "#demo:wood").or(point);
            assert!(visible.iter().any(|v| v == id));
            assert!(view.draft.script().unwrap().contains("demo:wood"));
        }
        let pos = point.unwrap();
        // Browsing either mouse button must never clear or replace the ingredient.
        for button in [PointerButton::Secondary, PointerButton::Primary] {
            for pressed in [true, false] {
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 650.))),
                        events: vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            view.dump_card(ui, Language::English.text(), None, &mut vec![])
                        });
                    },
                );
            }
            assert_eq!(view.browser.uses, Some(button == PointerButton::Secondary));
            assert!(view.draft.custom.contains("demo:wood"));
        }
        view.browser.filter(Some("demo:oak"));
        let assets = Source {
            game: game.into(),
            client: None,
            asset_sources: Default::default(),
        };
        for lang in [Language::Russian, Language::English] {
            let t = lang.text();
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(2560., 1440.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.show(
                            ui,
                            t,
                            None,
                            &[],
                            &assets,
                            Availability {
                                kubejs: true,
                                writable: true,
                                busy: false,
                            },
                            Some("1.21.1"),
                        );
                    });
                },
            );
            assert!(crate::item_picker::item_position(&output, t.recipe_edit_exact).is_some());
            assert!(crate::item_picker::item_position(&output, t.recipe_create_new).is_some());
            assert!(
                crate::item_picker::item_position(&output, t.recipe_remove_from_game).is_some()
            );
            assert!(!output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(x) if x.galley.text().contains("ServerEvents.recipes"))));
        }
        // A filtered view should open all templates on the same station and restore
        // both the draft and the original filter when navigating back.
        view.browser.create();
        let card = |view: &mut RecipeView| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 650.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.dump_card(ui, Language::Russian.text(), None, &mut vec![])
                    });
                },
            );
        };
        card(&mut view);
        assert!(view.browser.creating());
        assert_eq!(view.browser.pages.len(), 2);
        assert_eq!(view.browser.category_id(), Some("create:deploying"));
        assert!(
            view.browser
                .slots
                .iter()
                .all(|slot| slot.entries.is_empty())
        );
        assert!(!view.draft.replaces && view.draft.id.is_empty());
        view.browser.selected = Some(0);
        view.browser.pick = Some("demo:stone".into());
        card(&mut view);
        view.browser.selected = Some(1);
        view.browser.pick = Some("demo:result".into());
        card(&mut view);
        let script = view.draft.script().unwrap();
        assert!(script.contains("demo:stone") && !script.contains("event.remove"));
        view.browser.query = "smelting".into();
        view.browser.search_templates();
        card(&mut view);
        assert_eq!(view.browser.category_id(), Some("minecraft:smelting"));
        view.browser.query.clear();
        view.browser.search_templates();
        card(&mut view);
        assert_eq!(view.draft.script().unwrap(), script);
        view.browser.resume();
        card(&mut view);
        assert_eq!(view.browser.query, "demo:oak");
        assert_eq!(view.browser.pages.len(), 1);
        assert!(view.draft.custom.contains("demo:wood"));
        view.browser.editing = true;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 650.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    view.dump_card(ui, Language::English.text(), None, &mut vec![])
                });
            },
        );
        let pos = crate::item_picker::item_position(&output, "#demo:wood").unwrap();

        for button in [PointerButton::Primary, PointerButton::Secondary] {
            for pressed in [true, false] {
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 650.))),
                        events: vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            view.dump_card(ui, Language::Russian.text(), None, &mut vec![]);
                        });
                    },
                );
            }
            if button == PointerButton::Primary {
                view.browser.pick = Some("demo:stone".into());
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 650.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            view.dump_card(ui, Language::Russian.text(), None, &mut vec![])
                        });
                    },
                );
            }
            assert_eq!(
                view.draft.custom.contains("demo:stone"),
                button == PointerButton::Primary
            );
        }
        assert_eq!(
            recipe_dump::source_id("toomanyrecipeviewers:/create/deploying/a").as_deref(),
            Some("create:deploying/a")
        );
        Ok(())
    }
    #[test]
    fn create_mixing_frames_follow_slot_alpha() {
        let ctx = Context::default();
        for scale in [1, 2] {
            let mut png = image::RgbaImage::new(64 * scale, 48 * scale);
            // Opaque panel around a transparent 18x18 slot and a hollow fluid tank.
            for (x, y, pixel) in png.enumerate_pixels_mut() {
                let (x, y) = (x / scale, y / scale);
                let mixing = (33..51).contains(&x) && (21..39).contains(&y);
                let tank = (5..19).contains(&x) && (5..35).contains(&y);
                if !mixing && !tank {
                    *pixel = image::Rgba([90, 90, 90, 255]);
                }
            }
            let bg = Background::new(
                &ctx,
                "mixing".into(),
                Icon {
                    width: png.width() as usize,
                    height: png.height() as usize,
                    rgba: png.into_raw(),
                },
            );
            for kind in ["item", "fluid"] {
                let mut slot: Slot = serde_json::from_value(serde_json::json!({
                    "x":33,"y":21,"width":18,"height":18,"kind":kind,"role":"input"
                }))
                .unwrap();
                assert!(bg.needs_frame(&slot, 64, 48));
                slot.y = 2;
                assert!(!bg.needs_frame(&slot, 64, 48));
                slot.x = 4;
                slot.y = 4;
                slot.width = 16;
                slot.height = 32;
                assert!(!bg.needs_frame(&slot, 64, 48));
            }
        }
    }

    #[test]
    fn static_tags_and_safe_background() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let folder = game.join("kubejs/data/demo/tags/item");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("wood.json"), r#"{"values":["demo:oak"]}"#)?;
        let assets = Source {
            game: game.into(),
            client: None,
            asset_sources: Default::default(),
        };
        let tags = assets.item_tags(vec![RecipeRef {
            id: "#demo:wood".into(),
            source: "kubejs/data/demo/tags/item/wood.json".into(),
        }]);
        assert_eq!(tags["#demo:wood"], ["demo:oak"]);
        let bg = game.join(".modklin/dump/backgrounds");
        fs::create_dir_all(&bg)?;
        image::RgbaImage::new(354, 140)
            .save(bg.join("test.png"))
            .unwrap();
        let img = recipe_dump::background(game, "backgrounds/test.png").unwrap();
        assert_eq!((img.width, img.height), (354, 140));
        assert!(recipe_dump::background(game, "../backgrounds/test.png").is_none());
        Ok(())
    }

    #[test]
    fn samples_jei_surface_color() {
        let light = vec![Color32::from_rgb(0xC6, 0xC6, 0xC6); 16];
        let mut dark = vec![Color32::from_rgb(0x2B, 0x2E, 0x36); 16];
        dark[5] = Color32::WHITE;
        let transparent = vec![Color32::TRANSPARENT; 16];

        assert_eq!(
            sample_surface_color(&light, 4, 4),
            Some(Color32::from_rgb(0xC6, 0xC6, 0xC6))
        );
        assert!(is_light_surface(Color32::from_rgb(0xC6, 0xC6, 0xC6)));
        assert_eq!(
            sample_surface_color(&dark, 4, 4),
            Some(Color32::from_rgb(0x2B, 0x2E, 0x36))
        );
        assert!(!is_light_surface(Color32::from_rgb(0x2B, 0x2E, 0x36)));
        assert_eq!(sample_surface_color(&transparent, 4, 4), None);
    }

    #[test]
    fn resolves_variant_custom_data_icon_id() {
        let attachment: recipe_dump::Slot = serde_json::from_value(serde_json::json!({
            "kind": "item",
            "role": "output",
            "x": 0,
            "y": 0,
            "width": 18,
            "height": 18,
            "entries": ["tacz:attachment"],
            "variants": [{
                "id": "tacz:attachment",
                "components": {
                    "minecraft:custom_data": {
                        "AttachmentId": "tacz:scope_reap_ir"
                    }
                }
            }]
        }))
        .unwrap();
        assert_eq!(
            slot_icon_id(&attachment, "tacz:attachment"),
            "tacz:scope_reap_ir"
        );

        let plain: recipe_dump::Slot = serde_json::from_value(serde_json::json!({
            "kind": "item",
            "role": "input",
            "x": 0,
            "y": 0,
            "width": 18,
            "height": 18,
            "entries": ["minecraft:iron_ingot"]
        }))
        .unwrap();
        assert_eq!(
            slot_icon_id(&plain, "minecraft:iron_ingot"),
            "minecraft:iron_ingot"
        );
    }

    #[test]
    fn formats_ticks_as_seconds() {
        assert_eq!(format_ticks_seconds(200), "10");
        assert_eq!(format_ticks_seconds(100), "5");
        assert_eq!(format_ticks_seconds(10), "0.5");
        assert_eq!(format_ticks_seconds(5), "0.25");
        assert_eq!(format_ticks_seconds(1), "0.05");
    }

    #[test]
    fn dynamic_captions_extracts_structure_variant_and_requirements() {
        let raw = serde_json::json!({
            "type": "demo:locate_structure",
            "structure": {"tag": "demo:wilden_den"},
            "requirements": {"arcana": 32.5, "eterna": 100.0},
            "max_requirements": {"arcana": -1, "quanta": 13.5}
        });
        let slot: Slot = serde_json::from_value(serde_json::json!({
            "kind": "item",
            "role": "output",
            "x": 85,
            "y": 9,
            "width": 18,
            "height": 18,
            "entries": ["demo:wayfinder"],
            "variants": [{
                "id": "demo:wayfinder",
                "components": {"demo:wayfinder_data": {"text": "Wilden Den"}}
            }]
        }))
        .unwrap();
        let captions = dynamic_captions(Some(&raw), &[slot]);
        assert!(captions.contains(&("structure".into(), "#demo:wilden_den".into())));
        assert!(captions.contains(&("requirements".into(), "arcana 32.5 · eterna 100".into())));
        assert!(captions.contains(&("max requirements".into(), "quanta 13.5".into())));
        assert!(captions.contains(&("wayfinder data".into(), "Wilden Den".into())));
    }

    #[test]
    fn exact_id_rejects_synthetic_jei_and_emi_ids() {
        assert!(recipe_dump::exact_id(
            "allthemods:clear_draconicevolution/crafting_core"
        ));
        assert!(!recipe_dump::exact_id("modklin_bridge:jei/abc123"));
        assert!(!recipe_dump::exact_id("emi:/crafting/demo"));
        assert!(!recipe_dump::exact_id(""));
    }

    #[test]
    fn custom_shapeless_maps_to_recipe_manager_and_preserves_type() {
        let valid = serde_json::json!({
            "type": "kubejs:shapeless",
            "ingredients": [{"item": "demo:core"}],
            "result": {"id": "demo:core", "count": 1}
        });
        assert!(crate::recipe_patch::custom_shapeless(&valid));
        let invalid_empty = serde_json::json!({
            "type": "demo:special",
            "ingredients": [],
            "result": {"id": "demo:core"}
        });
        assert!(!crate::recipe_patch::custom_shapeless(&invalid_empty));
        let invalid_shaped = serde_json::json!({
            "type": "demo:special",
            "pattern": ["A"],
            "key": {"A": {"item": "demo:a"}},
            "ingredients": [{"item": "demo:a"}],
            "result": {"id": "demo:core"}
        });
        assert!(!crate::recipe_patch::custom_shapeless(&invalid_shaped));
        let invalid_sequence = serde_json::json!({
            "type": "create:sequenced_assembly",
            "ingredients": [{"item": "demo:a"}],
            "sequence": [],
            "result": {"id": "demo:core"}
        });
        assert!(!crate::recipe_patch::custom_shapeless(&invalid_sequence));
    }

    #[test]
    fn contains_lower_handles_ascii_and_unicode() {
        assert!(contains_lower("minecraft:iron_ingot", "iron"));
        assert!(contains_lower("Iron Ingot", "iron"));
        assert!(contains_lower("Дробление руды", "дробл"));
        assert!(!contains_lower("minecraft:copper_ingot", "iron"));
    }
}
