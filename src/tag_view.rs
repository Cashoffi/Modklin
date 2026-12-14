use super::*;
use crate::{config_files::Document, tags::*};
use std::io;

#[derive(Default)]
pub struct TagView {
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
    pub fn start(&mut self, root: &Path) {
        if self.root == root {
            return;
        }
        *self = Self {
            root: root.into(),
            open: self.open,
            kind: "item".into(),
            ..Default::default()
        };
        let path = self.root.clone();
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(load(&path));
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
                        self.kind = "fluid".into()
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
        let accent = Color32::from_rgb(99, 102, 241);
        ui.visuals_mut().selection.bg_fill = accent;
        ui.visuals_mut().widgets.active.bg_fill = accent;
        Frame::new()
            .fill(Color32::from_rgb(27, 30, 38))
            .inner_margin(10)
            .show(ui, |ui| {
                ui.columns(3, |cols| {
                    let [left, center, right] = cols else { return };
                    left.horizontal(|ui| {
                        for key in ["item", "fluid"] {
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
                    let source = |id: &str| {
                        resource(reg, id).map_or_else(String::new, |e| e.source.to_string())
                    };
                    if !id.is_empty() {
                        let p = set.0.get(&id).cloned().unwrap_or_default();
                        let title = format!("#{id}");
                        if center
                            .add(Button::new(RichText::new(&title).strong()).wrap())
                            .on_hover_text(t.registry_copy)
                            .clicked()
                        {
                            center.ctx().copy_text(title)
                        }
                        center.horizontal_wrapped(|ui| {
                            if set.0.contains_key(&id) {
                                ui.colored_label(
                                    Color32::LIGHT_BLUE,
                                    if p.new { t.tag_badge } else { t.tag_changed },
                                );
                                if ui
                                    .button(if p.new {
                                        t.tag_delete
                                    } else {
                                        t.recipe_reset_patch
                                    })
                                    .clicked()
                                {
                                    set.reset(&id);
                                    if p.new {
                                        f.selected.clear()
                                    }
                                }
                            }
                            if !p.new && ui.button(t.tag_clear).clicked() {
                                set.remove_all(&id);
                            }
                        });
                        center.weak(t.tag_grid);
                        let items: Vec<_> = base
                            .union(&p.add)
                            .chain(p.remove.difference(base))
                            .collect();
                        let n = (center.available_width() / 46.).floor().max(1.) as usize;
                        let height = (center.available_height() - 215.).max(60.);
                        ScrollArea::vertical()
                            .id_salt(("grid", kind, &id))
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show_rows(center, 42., items.len().div_ceil(n), |ui, range| {
                                for row in range {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.;
                                        for e in items.iter().skip(row * n).take(n) {
                                            let on = p.has(base, e);
                                            let added = p.add.contains(*e);
                                            let color = if !on {
                                                Color32::LIGHT_RED
                                            } else if added {
                                                Color32::LIGHT_GREEN
                                            } else {
                                                Color32::from_gray(75)
                                            };
                                            let (rect, res) = ui.allocate_exact_size(
                                                vec2(42., 42.),
                                                Sense::click(),
                                            );
                                            ui.painter().rect_stroke(
                                                rect,
                                                5,
                                                Stroke::new(1.5_f32, color),
                                                StrokeKind::Inside,
                                            );
                                            let k = key(e);
                                            if !e.starts_with('#') {
                                                visible.push((k.clone(), source(e)));
                                            }
                                            let tint = Color32::from_white_alpha(if on {
                                                255
                                            } else {
                                                85
                                            });
                                            if let Some(Some(tex)) = view.textures.get(&k) {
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
                                            if res.secondary_clicked() {
                                                set.set(&id, base, e, !on);
                                            }
                                            res.on_hover_ui(|ui| {
                                                if let Some(item) = resource(reg, e) {
                                                    ui.strong(item.display_name(t.russian));
                                                }
                                                ui.monospace(*e);
                                            });
                                        }
                                    });
                                }
                            });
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
                    } else {
                        center.weak(t.tag_none);
                    }
                    center.separator();
                    center.strong(t.tag_preview);
                    center.horizontal_wrapped(|ui| {
                        copy = ui.button(t.recipe_copy).clicked();
                        save_all = ui
                            .add_enabled(
                                mode.writable && !mode.busy && self.saving.is_none(),
                                Button::new(t.tag_save).fill(accent),
                            )
                            .on_hover_text(PATH)
                            .clicked();
                    });
                    ScrollArea::both()
                        .id_salt("tag_preview")
                        .show(center, |ui| {
                            if let Some(p) = set.0.get(&id) {
                                let fragment = Changes::from([(
                                    kind.clone(),
                                    TagPatchset([(id.clone(), p.clone())].into()),
                                )]);
                                if let Ok(code) = KubeJsTagExporter.export(&fragment) {
                                    ui.monospace(code);
                                }
                            } else {
                                ui.weak("—");
                            }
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
            match KubeJsTagExporter.export(&data.changes) {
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
                        let _ = tx.send(save(&root, original, text));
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
            .show_rows(ui, 26., names.len(), |ui, range| {
                for id in names.iter().skip(range.start).take(range.len()) {
                    let p = set.0.get(id);
                    let count = p.unwrap_or(&default).count(tags.get(id).unwrap_or(&empty));
                    let badge = p.map_or("", |p| if p.new { t.tag_badge } else { t.tag_changed });
                    let label = format!("{count}  {badge}  #{id}");
                    if ui
                        .add_sized(
                            [ui.available_width(), 26.],
                            Button::selectable(id == &self.selected, label).truncate(),
                        )
                        .on_hover_text(id)
                        .clicked()
                    {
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
