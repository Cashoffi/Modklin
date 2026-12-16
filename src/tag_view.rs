use super::*;
use crate::{config_files::Document, tags::*};
use std::io;

use crate::design::{self, BG_CARD, BG_DEEP, BG_PANEL, BORDER_DARK};

const TAG_ACCENT: Color32 = Color32::from_rgb(99, 102, 241);
const SLOT: f32 = 42.;
const GAP: f32 = 6.;
const ROW: f32 = 34.;

fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_DARK))
        .corner_radius(10)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn tag_row(ui: &mut Ui, id: &str, count: usize, badge: &str, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let title = format!("#{id}");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &title));
    let painter = ui.painter();
    if active || response.hovered() {
        painter.rect_filled(rect, 6, BG_CARD);
    }
    if active || response.has_focus() {
        painter.rect_stroke(
            rect,
            6,
            Stroke::new(1.0_f32, TAG_ACCENT),
            StrokeKind::Inside,
        );
    }
    let mut right = rect.right() - 8.;
    let mut pill = |text: &str, color: Color32| {
        let g = painter.layout_no_wrap(text.into(), FontId::proportional(11.), color);
        let size = vec2(g.size().x + 12., 18.);
        let r = Rect::from_center_size(pos2(right - size.x / 2., rect.center().y), size);
        painter.rect_filled(r, 8, Color32::from_rgb(38, 43, 54));
        painter.galley(r.center() - g.size() * 0.5, g, color);
        right = r.left() - 6.;
    };
    pill(&count.to_string(), ui.visuals().text_color());
    if !badge.is_empty() {
        pill(badge, Color32::LIGHT_BLUE);
    }
    let x = rect.left() + 8.;
    let color = if active {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    let text = WidgetText::from(RichText::new(&title).size(12.5).color(color)).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        (right - x).max(1.),
        TextStyle::Body,
    );
    painter.galley(pos2(x, rect.center().y - text.size().y / 2.), text, color);
    response.on_hover_text(title)
}

fn tag_slot(
    ui: &mut Ui,
    e: &str,
    on: bool,
    added: bool,
    texture: Option<&TextureHandle>,
) -> Response {
    let color = if !on {
        Color32::from_rgb(164, 80, 89)
    } else if added {
        Color32::LIGHT_GREEN
    } else {
        Color32::from_gray(75)
    };
    let (rect, res) = ui.allocate_exact_size(Vec2::splat(SLOT), Sense::click());
    ui.painter().rect_filled(rect, 6, BG_DEEP);
    ui.painter()
        .rect_stroke(rect, 5, Stroke::new(1.5_f32, color), StrokeKind::Inside);
    let tint = Color32::from_white_alpha(if on { 255 } else { 85 });
    if let Some(tex) = texture {
        ui.painter().image(
            tex.id(),
            rect.shrink(5.),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            tint,
        );
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            if e.starts_with('#') {
                "#".into()
            } else {
                e.rsplit(':')
                    .next()
                    .unwrap_or(e)
                    .chars()
                    .take(3)
                    .collect::<String>()
            },
            FontId::monospace(12.),
            tint,
        );
    }
    if !on || added {
        ui.painter().text(
            rect.left_top(),
            Align2::LEFT_TOP,
            if on { "+" } else { "−" },
            FontId::monospace(16.),
            color,
        );
    }
    res
}
fn preview(
    profile: crate::mc_version_profile::VersionProfile,
    center: &mut Ui,
    t: &Text,
    kind: &str,
    id: &str,
    set: &TagPatchset,
    bottom: f32,
    writable: bool,
) -> (bool, bool) {
    let mut copy = false;
    let mut save_all = false;
    card(center, |center| {
        center.horizontal_wrapped(|ui| {
            ui.strong(t.tag_preview);
            if profile.ct() {
                ui.monospace("tags.zs");
            }
            copy = ui.button(t.recipe_copy).clicked();
            save_all = ui
                .add_enabled(writable, Button::new(t.tag_save).fill(TAG_ACCENT))
                .on_hover_text(if profile.ct() { ZS } else { PATH })
                .clicked();
        });
        Frame::new()
            .fill(BG_DEEP)
            .corner_radius(6)
            .inner_margin(8)
            .show(center, |center| {
                center.set_width(center.available_width());
                let code_height = (bottom - center.cursor().top() - 24.).max(76.);
                ScrollArea::both()
                    .max_height(code_height)
                    .auto_shrink([false, false])
                    .id_salt(("tag_preview", kind, &id))
                    .show(center, |ui| {
                        if let Some(p) = set.0.get(id) {
                            let fragment = Changes::from([(
                                kind.to_owned(),
                                TagPatchset([(id.to_owned(), p.clone())].into()),
                            )]);
                            if let Ok(code) = generate(profile, &fragment) {
                                ui.monospace(code);
                            }
                        } else {
                            ui.weak("—");
                        }
                    });
            });
    });
    (copy, save_all)
}
fn header(ui: &mut Ui, t: &Text, id: &str, set: &mut TagPatchset) {
    let changed = set.0.get(id).map(|p| p.new);
    let new = changed.unwrap_or(false);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let title = format!("#{id}");
            let width = (ui.available_width() - 28.).max(1.);
            ui.allocate_ui(vec2(width, 20.), |ui| {
                ui.add(Label::new(RichText::new(&title).strong()).truncate())
                    .on_hover_text(&title);
            });
            if design::small_icon_button(ui, true, design::paint_copy)
                .on_hover_text(t.registry_copy)
                .clicked()
            {
                ui.ctx().copy_text(title);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if changed.is_some() {
                Frame::new()
                    .fill(Color32::from_rgb(42, 45, 73))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(7, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(if new { t.tag_badge } else { t.tag_changed })
                                .size(11.)
                                .strong()
                                .color(Color32::from_rgb(186, 190, 255)),
                        );
                    });
            }
            if new {
                if ui.button(t.tag_delete).clicked() {
                    set.reset(id);
                }
            } else {
                if ui
                    .add_enabled(changed.is_some(), Button::new(t.tag_reset))
                    .clicked()
                {
                    set.reset(id);
                }
                if ui.button(t.tag_clear).clicked() {
                    set.remove_all(id);
                }
            }
        });
    });
}

#[derive(Default)]
pub struct TagView {
    profile: crate::mc_version_profile::VersionProfile,
    pub open: bool,
    root: PathBuf,
    loading: Option<Receiver<io::Result<Data>>>,
    data: Option<Data>,
    saving: Option<Receiver<io::Result<Document>>>,
    error: Option<String>,
    saved: bool,
    kind: String,
    form: Form,
}
#[derive(Default)]
struct Form {
    selected: String,
    query: String,
    status: usize,
    reverse: String,
    new: String,
    entry: String,
    invalid: bool,
}
impl TagView {
    pub fn start(&mut self, root: &Path, profile: crate::mc_version_profile::VersionProfile) {
        if self.root == root && self.profile == profile {
            return;
        }
        *self = Self {
            profile,
            root: root.into(),
            open: self.open,
            kind: "item".into(),
            ..Default::default()
        };
        let path = self.root.clone();
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(load_for(&path, profile));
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
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            self.loading = None;
            match result {
                Ok(data) => {
                    if !data.catalogs.contains_key("item") {
                        self.kind = data.catalogs.keys().next().cloned().unwrap_or_default()
                    }
                    self.data = Some(data)
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if let Some(rx) = &self.saving
            && let Ok(result) = rx.try_recv()
        {
            self.saving = None;
            match result {
                Ok(doc) => {
                    if let Some(data) = &mut self.data {
                        data.original = Some(doc);
                        self.saved = true
                    }
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            close = ui.button(format!("‹ {}", t.recipe_tools)).clicked();
            ui.heading(t.tag_editor);
            if self.loading.is_some() || self.saving.is_some() {
                ui.spinner();
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(80));
            }
            if let Some(e) = &self.error {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("{} · {e}", t.tag_error),
                );
            }
            if self.saved {
                ui.weak(t.config_saved);
            }
        });
        let Some(data) = &mut self.data else {
            return close;
        };
        if data.catalogs.is_empty() {
            ui.weak(t.tag_missing);
            return close;
        }
        if self.saving.is_some() {
            ui.disable();
        }

        let mut visible = vec![];
        let mut save_all = false;
        let mut copy = false;
        let empty_registry = Registry::default();

        ui.visuals_mut().selection.bg_fill = TAG_ACCENT;
        ui.visuals_mut().widgets.active.bg_fill = TAG_ACCENT;
        Frame::new().fill(BG_PANEL).inner_margin(10).show(ui, |ui| {
            ui.columns(3, |cols| {
                let [left, center, right] = cols else { return };
                left.horizontal(|ui| {
                    for key in ["item", "block", "fluid"] {
                        if data.catalogs.contains_key(key)
                            && ui
                                .selectable_value(&mut self.kind, key.into(), key)
                                .changed()
                        {
                            self.form = Form::default();
                        }
                    }
                });
                let kind = &self.kind;
                let fluid = kind == "fluid";
                let catalog = &data.catalogs[kind];
                let tags = &catalog.tags;
                let set = data.changes.entry(kind.clone()).or_default();
                let previous = set.clone();
                let f = &mut self.form;
                f.list(left, t, set, tags);
                let id = f.selected.clone();
                let empty = Members::new();
                let base = tags.get(&id).unwrap_or(&empty);
                let reg = if fluid {
                    &empty_registry
                } else {
                    registry.unwrap_or(&empty_registry)
                };
                let key = |id: &str| {
                    if fluid {
                        format!("fluid/{id}")
                    } else {
                        id.to_owned()
                    }
                };
                let source =
                    |id: &str| resource(reg, id).map_or_else(String::new, |e| e.source.to_string());
                let bottom = center.max_rect().bottom();
                ScrollArea::vertical()
                    .id_salt("tag_cards")
                    .auto_shrink([false, false])
                    .show(center, |center| {
                        center.spacing_mut().item_spacing.y = 8.;
                        if !id.is_empty() {
                            header(center, t, &id, set);
                            let p = set.0.get(&id).cloned().unwrap_or_default();
                            card(center, |center| {
                                center.spacing_mut().item_spacing.y = GAP;
                                center.weak(t.tag_grid);
                                let items: Vec<_> = base
                                    .union(&p.add)
                                    .chain(p.remove.difference(base))
                                    .collect();
                                let n = ((center.available_width() - 8.) / (SLOT + GAP))
                                    .floor()
                                    .max(1.) as usize;
                                let height =
                                    ((bottom - center.cursor().top() - 192.) * 0.68).max(SLOT);
                                ScrollArea::vertical()
                                    .id_salt(("grid", kind, &id))
                                    .max_height(height)
                                    .auto_shrink([false, false])
                                    .show_rows(
                                        center,
                                        SLOT,
                                        items.len().div_ceil(n),
                                        |ui, range| {
                                            for row in range {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = GAP;
                                                    for e in items.iter().skip(row * n).take(n) {
                                                        let on = p.has(base, e);
                                                        let added = p.add.contains(*e);
                                                        let k = key(e);
                                                        if !e.starts_with('#') {
                                                            visible.push((k.clone(), source(e)));
                                                        }
                                                        let res = tag_slot(
                                                            ui,
                                                            e,
                                                            on,
                                                            added,
                                                            view.textures
                                                                .get(&k)
                                                                .and_then(Option::as_ref),
                                                        );
                                                        if res.secondary_clicked() {
                                                            set.set(&id, base, e, !on);
                                                        }
                                                        res.on_hover_ui(|ui| {
                                                            if let Some(item) = resource(reg, e) {
                                                                ui.strong(
                                                                    item.display_name(t.russian),
                                                                );
                                                            }
                                                            ui.monospace(*e);
                                                        });
                                                    }
                                                });
                                            }
                                        },
                                    );
                                center.horizontal(|ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut f.entry)
                                            .hint_text("namespace:path / #namespace:path")
                                            .desired_width((ui.available_width() - 100.).max(55.)),
                                    );
                                    if ui.button(t.recipe_add).clicked() {
                                        f.invalid = !set.set(&id, base, f.entry.trim(), true);
                                        if !f.invalid {
                                            f.entry.clear();
                                        }
                                    }
                                });
                                if f.invalid {
                                    center.colored_label(Color32::LIGHT_RED, t.tag_invalid);
                                }
                            });
                        } else {
                            card(center, |ui| {
                                ui.weak(t.tag_none);
                            });
                        }
                        (copy, save_all) = preview(
                            view.profile,
                            center,
                            t,
                            kind,
                            &id,
                            set,
                            bottom,
                            mode.writable && !mode.busy && self.saving.is_none(),
                        );
                    });
                right.weak(t.tag_hint);
                let result = ItemPickerWidget {
                    id: if fluid { "tag_fluids" } else { "tag_items" },
                    registry: reg,
                    files,
                    textures: &view.textures,
                    height: right.available_height(),
                    tags: false,
                    enabled: true,
                    selected: None,
                }
                .tag_browser(right, t, &catalog.picker, fluid);
                for e in result.visible {
                    visible.push((key(&e.id), e.source.to_string()));
                }
                match result.context {
                    Some(ContextAction::Uses(e)) => {
                        f.reverse = e;
                        f.query.clear();
                        f.status = 0;
                    }
                    Some(ContextAction::ShowRecipes(e)) if !f.selected.is_empty() => {
                        set.set(&id, base, &e, true);
                    }
                    _ => (),
                }
                if *set != previous {
                    self.saved = false;
                }
            });
        });
        view.load_icons(ui.ctx(), assets, visible);

        if copy || save_all {
            let profile = view.profile;
            let changes = data.changes.clone();
            match generate(profile, &changes) {
                Err(e) => self.error = Some(e.to_string()),
                Ok(text) if copy => ui.ctx().copy_text(text),
                Ok(text) => {
                    let root = self.root.clone();
                    let original = data.original.clone();
                    let (tx, rx) = mpsc::channel();
                    self.saving = Some(rx);
                    self.error = None;
                    self.saved = false;
                    std::thread::spawn(move || {
                        let _ = tx.send(save_for(&root, profile, original, text, &changes));
                    });
                }
            }
        }
        close
    }
}
impl Form {
    fn list(&mut self, ui: &mut Ui, t: &Text, set: &mut TagPatchset, tags: &Tags) {
        ui.add(
            TextEdit::singleline(&mut self.query)
                .desired_width(f32::INFINITY)
                .hint_text(t.tag_search),
        );
        let new = set.0.values().filter(|p| p.new).count();
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                t.recipe_filter_all.to_string(),
                format!("{} ({})", t.tag_modified, set.0.len() - new),
                format!("{} ({new})", t.tag_new),
            ]
            .into_iter()
            .enumerate()
            {
                ui.selectable_value(&mut self.status, i, label);
            }
        });
        if !self.reverse.is_empty()
            && ui
                .button(format!("× {} {}", t.tag_contains, self.reverse))
                .clicked()
        {
            self.reverse.clear()
        }
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.new)
                    .desired_width((ui.available_width() - 120.).max(55.))
                    .hint_text("namespace:path"),
            );
            if ui.button(t.tag_create).clicked() && set.create(tags, self.new.trim()) {
                *self = Self {
                    selected: self.new.trim().into(),
                    ..Default::default()
                };
            }
        });
        if !self.new.is_empty()
            && (!crate::recipes::valid_id(self.new.trim())
                && !crate::crafttweaker_gen::ore(self.new.trim())
                || tags.contains_key(self.new.trim())
                || set.0.contains_key(self.new.trim()))
        {
            ui.colored_label(Color32::LIGHT_RED, t.tag_invalid);
        }
        let mut names = if self.reverse.is_empty() {
            set.names(tags)
        } else {
            set.reverse(tags, &self.reverse)
        };
        let q = self.query.trim().trim_start_matches('#').to_lowercase();
        names.retain(|id| {
            id.contains(&q)
                && (self.status == 0 || set.0.get(id).is_some_and(|p| p.new == (self.status == 2)))
        });
        if !names.contains(&self.selected) {
            self.selected = names.first().cloned().unwrap_or_default();
        }
        let empty = Members::new();
        let default = Patch::default();
        ScrollArea::vertical()
            .id_salt(("tag_list", &self.query, self.status, &self.reverse))
            .show_rows(ui, ROW, names.len(), |ui, range| {
                for id in names.iter().skip(range.start).take(range.len()) {
                    let p = set.0.get(id);
                    let count = p.unwrap_or(&default).count(tags.get(id).unwrap_or(&empty));
                    let badge = p.map_or("", |p| if p.new { t.tag_badge } else { t.tag_changed });
                    if tag_row(ui, id, count, badge, id == &self.selected).clicked() {
                        self.selected = id.clone();
                        self.invalid = false;
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    #[test]
    fn long_id_leaves_room_for_count() {
        let ctx = Context::default();
        let mut row = Rect::NOTHING;
        let id = format!("example:{}", "long_name_".repeat(12));
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(246., 90.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(230.);
                    row = tag_row(ui, &id, 1234, Language::Russian.text().tag_changed, true).rect;
                });
            },
        );
        let text = |prefix: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(x) if x.galley.text().starts_with(prefix) => Some(x),
                    _ => None,
                })
                .unwrap()
        };
        let title = text("#example:");
        let count = text("1234");
        assert!(
            title.galley.elided,
            "{row:?} {:?} {:?}",
            title.galley.size(),
            title.galley.job.wrap
        );
        assert!((title.pos.x - row.left() - 8.).abs() < 1.);
        assert!(
            title.pos.x + title.galley.size().x < text(Language::Russian.text().tag_changed).pos.x
        );
        assert!((row.right() - count.pos.x - count.galley.size().x - 14.).abs() < 1.);
        assert!(out.shapes.iter().any(
            |s| matches!(&s.shape,Shape::Rect(r) if r.rect==row && r.stroke.color==TAG_ACCENT)
        ));
    }

    #[test]
    fn tags_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let dump = root.join(".modklin/dump");
        std::fs::create_dir_all(&dump)?;
        std::fs::write(
            dump.join("tags.json"),
            r##"{"#c:wood":["x:log"],"#c:z":["x:extra"]}"##,
        )?;
        std::fs::write(
            dump.join("fluid_tags.json"),
            r##"{"#c:liquid":["x:oil"],"#c:z":["x:extra"]}"##,
        )?;
        let assets = Source {
            game: root.into(),
            client: None,
            asset_sources: Default::default(),
        };
        for (language, width) in [(Language::Russian, 760.), (Language::English, 1400.)] {
            let ctx = Context::default();
            ctx.enable_accesskit();
            let mut editor = TagView {
                kind: "item".into(),
                data: Some(load(root)?),
                ..Default::default()
            };
            let mut view = RecipeView::default();
            for (kind, id) in [("item", "c:wood"), ("fluid", "c:liquid")] {
                editor.kind = kind.into();
                editor.form = Form::default();
                let mut frame = |editor: &mut TagView, events| {
                    ctx.run(
                        RawInput {
                            events,
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| {
                                editor.show(
                                    ui,
                                    language.text(),
                                    &mut view,
                                    None,
                                    &[],
                                    &assets,
                                    Availability {
                                        kubejs: true,
                                        writable: true,
                                        busy: false,
                                    },
                                );
                            });
                        },
                    )
                };
                let output = frame(&mut editor, vec![]);
                assert_eq!(editor.form.selected, id);
                let pos = crate::item_picker::item_position(&output, "x:extra").unwrap();
                for button in [PointerButton::Primary, PointerButton::Secondary] {
                    for pressed in [true, false] {
                        frame(
                            &mut editor,
                            vec![
                                Event::PointerMoved(pos),
                                Event::PointerButton {
                                    pos,
                                    button,
                                    pressed,
                                    modifiers: Modifiers::default(),
                                },
                            ],
                        );
                    }
                }
                assert!(
                    editor.data.as_ref().unwrap().changes[kind].0[id]
                        .add
                        .contains("x:extra")
                );
                assert_eq!(editor.form.reverse, "x:extra");
                assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(x) if x.galley.text()==language.text().tag_preview)));
            }
        }
        Ok(())
    }
}
