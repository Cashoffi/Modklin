use super::{ItemPickerWidget, ProjectFile, RecipeView, Registry, Source};
use crate::ui::mc_theme::mc_button;
use crate::{
    locale::{Text, ViewerText as L},
    viewer_tooltips::*,
};
use eframe::egui::*;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};
const CARD: Color32 = Color32::from_rgb(27, 30, 38);
const ACCENT: Color32 = crate::design::ACCENT;
type Loaded = Result<(Document, Catalog), String>;
#[derive(Default)]
pub struct ViewerView {
    pub open: bool,
    root: PathBuf,
    loading: Option<Receiver<Loaded>>,
    failed: bool,
    error: String,
    query: String,
    tag_mode: bool,
    doc: Document,
    saved: Document,
    catalog: Catalog,
    indexed: bool,
    tab: usize,
    selected: [usize; 3],
    tips: bool,
    done: bool,
}
impl ViewerView {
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
        if self.root != assets.game {
            let root = assets.game.clone();
            let ctx = ui.ctx().clone();
            let (tx, rx) = mpsc::channel();
            *self = Self {
                open: true,
                root: root.clone(),
                loading: Some(rx),
                ..Default::default()
            };
            std::thread::spawn(move || {
                let _ = tx.send(Document::load(&root).map(|d| (d, Catalog::load(&root))));
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.loading {
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Disconnected) => Some(Err(CONFIG.into())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(r) = result {
                self.loading = None;
                match r {
                    Ok((doc, c)) => {
                        self.saved = doc.clone();
                        self.doc = doc;
                        self.catalog = c
                    }
                    Err(e) => {
                        self.failed = true;
                        self.error = e
                    }
                }
            }
        }
        let l = t.viewer();
        let common = t.stages();
        let mut back = false;
        let dirty = self.doc != self.saved || view.pack_language.dirty;
        if dirty {
            self.done = false
        }
        ui.horizontal_wrapped(|ui| {
            back = crate::ui::mc_theme::back(ui, t, true);
            ui.heading(l.title);
            if dirty {
                ui.colored_label(Color32::GOLD, t.config_unsaved);
            } else if self.done {
                ui.label(t.unifier().saved);
            }
        });
        if self.loading.is_some() {
            ui.spinner();
            return back;
        }
        if self.failed {
            ui.label(&self.error);
            return back;
        }
        if !self.indexed
            && let Some(reg) = registry
        {
            self.catalog.items.extend(
                reg.entries
                    .iter()
                    .filter(|e| e.kind == crate::registry::Kind::Item)
                    .map(|e| e.id.clone()),
            );
            self.indexed = true;
        }
        view.poll(ui.ctx());
        let Some(lang) = view.pack_language.show(ui, t, &assets.game, |code| {
            self.doc
                .info
                .iter()
                .flat_map(|r| {
                    r.lines
                        .iter()
                        .map(|l| &l.text)
                        .chain((!r.title.is_empty()).then_some(&r.title))
                })
                .chain(
                    self.doc
                        .tooltips
                        .iter()
                        .flat_map(|r| r.lines.iter().map(|l| &l.text)),
                )
                .filter(|v| !v.has_locale(code))
                .count()
        }) else {
            return back;
        };
        if view.profile.ct() {
            ui.weak(
                t.script_notes()[if view.profile.capabilities.supports_jei {
                    3
                } else {
                    4
                }],
            );
        }
        let result = self.doc.generate(view.profile, &self.catalog);
        ui.horizontal_wrapped(|ui| {
            for (i, label) in l.tabs.iter().enumerate() {
                crate::ui::mc_theme::choice(ui, &mut self.tab, i, *label);
            }
            if ui
                .add_enabled(writable && result.is_ok(), mc_button(common.save).emerald())
                .clicked()
            {
                match self
                    .doc
                    .save_with(&lang, &assets.game, view.profile, &self.catalog)
                {
                    Ok(()) => {
                        self.saved = self.doc.clone();
                        view.pack_language.dirty = false;
                        self.done = true;
                        self.error.clear()
                    }
                    Err(e) => {
                        self.error = if e.kind() == std::io::ErrorKind::AlreadyExists {
                            l.conflict.into()
                        } else {
                            e.to_string()
                        }
                    }
                }
            }
        });
        if !self.error.is_empty() {
            ui.colored_label(Color32::GOLD, &self.error);
        }
        if let Err(Invalid(section, i)) = &result {
            ui.colored_label(
                Color32::GOLD,
                format!("{} · {} — {}", l.tabs[*section], i + 1, l.invalid[*section]),
            );
        }
        if self.doc.needs_fluid_dump(view.profile, &self.catalog) {
            ui.colored_label(Color32::GOLD, l.fluid_dump);
        }
        if !view.profile.ct()
            && view.profile.version == crate::mc_version_profile::McVersion(1, 20, 1)
        {
            ui.weak(l.legacy);
        }
        ui.separator();
        if self.tab == 3 {
            ui.horizontal_wrapped(|ui| {
                crate::ui::mc_theme::choice(
                    ui,
                    &mut self.tips,
                    false,
                    if view.profile.ct() {
                        "jei.zs"
                    } else {
                        "modklin-viewer.js"
                    },
                );
                crate::ui::mc_theme::choice(
                    ui,
                    &mut self.tips,
                    true,
                    if view.profile.ct() {
                        "tooltips.zs"
                    } else {
                        "modklin-tooltips.js"
                    },
                );
            });
            if let Ok(s) = result {
                let js = if self.tips { s.tips } else { s.viewer };
                if js.is_empty() {
                    ui.weak(t.unifier().none);
                } else {
                    ScrollArea::both().id_salt("viewer_js").show(ui, |ui| {
                        ui.add(
                            Label::new(RichText::new(js).monospace())
                                .extend()
                                .selectable(true),
                        );
                    });
                }
            }
            return back;
        }
        let tab = self.tab;
        let selected = &mut self.selected[tab];
        let doc = &mut self.doc;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(248., ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(248.);
                    if ui.add(mc_button(l.add).emerald()).clicked() {
                        *selected = match tab {
                            0 => {
                                doc.hide.push(HideEntryRule {
                                    enabled: true,
                                    ..Default::default()
                                });
                                doc.hide.len() - 1
                            }
                            1 => {
                                doc.info.push(InfoPageRule {
                                    enabled: true,
                                    targets: vec![String::new()],
                                    lines: vec![TooltipLine::default()],
                                    ..Default::default()
                                });
                                doc.info.len() - 1
                            }
                            _ => {
                                doc.tooltips.push(TooltipRule {
                                    enabled: true,
                                    targets: vec![String::new()],
                                    lines: vec![TooltipLine::default()],
                                    ..Default::default()
                                });
                                doc.tooltips.len() - 1
                            }
                        };
                    }
                    ScrollArea::vertical()
                        .id_salt(("viewer_list", tab))
                        .show(ui, |ui| match tab {
                            0 => list(ui, &l, selected, &mut doc.hide, |r| {
                                (
                                    &mut r.enabled,
                                    format!("{} · {}", l.kinds[r.kind as usize], r.target),
                                )
                            }),
                            1 => list(ui, &l, selected, &mut doc.info, |r| {
                                (
                                    &mut r.enabled,
                                    if r.title.is_empty() {
                                        r.targets.join(", ")
                                    } else {
                                        lang.display(&r.title).to_owned()
                                    },
                                )
                            }),
                            _ => list(ui, &l, selected, &mut doc.tooltips, |r| {
                                (&mut r.enabled, r.targets.join(", "))
                            }),
                        });
                },
            );
            ui.separator();
            ui.vertical(|ui| {
                ScrollArea::vertical()
                    .id_salt(("viewer_edit", tab, *selected))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new()
                            .fill(CARD)
                            .inner_margin(12)
                            .corner_radius(8)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let mut picker = Picker {
                                    view,
                                    t,
                                    assets,
                                    registry,
                                    files,
                                    query: &mut self.query,
                                    tag_mode: &mut self.tag_mode,
                                    c: &self.catalog,
                                };
                                match tab {
                                    0 if *selected < doc.hide.len() => {
                                        let r = &mut doc.hide[*selected];
                                        choose(ui, &mut r.kind, Kind::ALL, &l.kinds);
                                        if r.kind == Kind::Category {
                                            r.target_mode = Mode::Id
                                        } else {
                                            choose(ui, &mut r.target_mode, Mode::ALL, &l.modes);
                                        }
                                        ui.add(
                                            TextEdit::singleline(&mut r.target)
                                                .desired_width(f32::INFINITY)
                                                .hint_text(
                                                    [
                                                        "minecraft:dirt",
                                                        "#c:ingots/steel",
                                                        "@minecraft",
                                                        "/^minecraft:.*$/",
                                                    ]
                                                        [r.target_mode as usize],
                                                ),
                                        );
                                        if r.kind != Kind::Category {
                                            if picker.view.profile.kube != Some(6) {
                                                ui.checkbox(&mut r.completely, l.complete)
                                                    .on_hover_text(l.hint);
                                            }
                                            if matches!(r.target_mode, Mode::Id | Mode::Tag)
                                                && let Some(s) = picker.show(
                                                    ui,
                                                    &l,
                                                    r.kind,
                                                    r.target_mode == Mode::Tag,
                                                )
                                            {
                                                r.target = s
                                            }
                                        }
                                        ui.label(l.note);
                                        ui.text_edit_multiline(&mut r.note);
                                    }
                                    1 if *selected < doc.info.len() => {
                                        let r = &mut doc.info[*selected];
                                        choose(ui, &mut r.kind, &Kind::ALL[..2], &l.kinds);
                                        picker.targets(ui, &l, r.kind, &mut r.targets);
                                        ui.label(l.head);
                                        lang.edit(ui, &mut r.title, false);
                                        lines(ui, &lang, &l, &mut r.lines);
                                    }
                                    2 if *selected < doc.tooltips.len() => {
                                        let r = &mut doc.tooltips[*selected];
                                        picker.targets(ui, &l, Kind::Item, &mut r.targets);
                                        choose(ui, &mut r.modifier, Modifier::ALL, &l.keys);
                                        if r.modifier != Modifier::Always {
                                            ui.checkbox(
                                                &mut r.require_not_pressed,
                                                l.invert[r.modifier as usize - 1],
                                            );
                                        }
                                        lines(ui, &lang, &l, &mut r.lines);
                                        ui.collapsing(l.remove, |ui| {
                                            ui.colored_label(Color32::GOLD, l.warn);
                                            ui.checkbox(&mut r.clear_existing, l.clear);
                                            if !r.clear_existing {
                                                r.remove_lines.retain_mut(|i| {
                                                    ui.horizontal(|ui| {
                                                        ui.add(
                                                            DragValue::new(i)
                                                                .range(0..=i32::MAX as usize),
                                                        );
                                                        !ui.small_button(l.del).clicked()
                                                    })
                                                    .inner
                                                });
                                                if ui.add(mc_button(l.index)).clicked() {
                                                    r.remove_lines.push(1)
                                                }
                                            }
                                        });
                                    }
                                    _ => {
                                        ui.weak(l.empty);
                                    }
                                }
                            });
                    });
            });
        });
        back
    }
}
fn choose<T: Copy + PartialEq>(ui: &mut Ui, v: &mut T, values: &[T], labels: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        for (x, label) in values.iter().zip(labels) {
            crate::ui::mc_theme::choice(ui, v, *x, *label);
        }
    });
}
fn list<T>(
    ui: &mut Ui,
    l: &L,
    selected: &mut usize,
    rows: &mut Vec<T>,
    row: impl Fn(&mut T) -> (&mut bool, String),
) {
    let mut del = None;
    for (i, r) in rows.iter_mut().enumerate() {
        let (enabled, title) = row(r);
        ui.horizontal(|ui| {
            ui.checkbox(enabled, "");
            let response = ui.add(mc_button("").red().fit(32.)).on_hover_text(l.del);
            crate::design::paint_trash(
                ui.painter(),
                response.rect.shrink(3.),
                ui.visuals().text_color(),
            );
            if response.clicked() {
                del = Some(i)
            }
            if ui
                .add(
                    mc_button(&format!("{}. {title}", i + 1))
                        .selected(*selected == i)
                        .fit(ui.available_width()),
                )
                .on_hover_text(title)
                .clicked()
            {
                *selected = i
            }
        });
    }
    if let Some(i) = del {
        rows.remove(i);
        if *selected > i || *selected >= rows.len() {
            *selected = selected.saturating_sub(1)
        }
    }
}
struct Picker<'a> {
    view: &'a mut RecipeView,
    t: &'a Text,
    assets: &'a Source,
    registry: Option<&'a Registry>,
    files: &'a [ProjectFile],
    query: &'a mut String,
    tag_mode: &'a mut bool,
    c: &'a Catalog,
}
impl Picker<'_> {
    fn show(&mut self, ui: &mut Ui, l: &L, kind: Kind, tags: bool) -> Option<String> {
        let mut picked = None;
        ui.collapsing(l.pick, |ui| {
            if !tags
                && kind == Kind::Item
                && let Some(registry) = self.registry
            {
                let result = ItemPickerWidget {
                    id: "viewer_items",
                    registry,
                    files: self.files,
                    textures: &self.view.textures,
                    height: 222.,
                    tags: false,
                    enabled: true,
                    selected: None,
                }
                .show(ui, self.t);
                if let Some(e) = result.picked {
                    picked = Some(e.id.clone())
                }
                if result.page_changed {
                    self.view.icons = None
                }
                self.view.load_icons(
                    ui.ctx(),
                    self.assets,
                    result
                        .visible
                        .iter()
                        .map(|e| (e.id.clone(), e.source.to_string()))
                        .collect(),
                );
            }
            if !tags && kind == Kind::Item {
                return;
            }
            ui.add(TextEdit::singleline(self.query).hint_text(self.t.stages().search));
            let mut choices: Vec<_> = match (kind, tags) {
                (Kind::Fluid, true) => self.c.fluid_tags.keys().collect(),
                (Kind::Fluid, false) => self.c.fluids.iter().collect(),
                _ => self.c.tags.keys().collect(),
            };
            choices.retain(|v| v.contains(self.query.as_str()));
            choices.sort();
            ScrollArea::vertical()
                .max_height(145.)
                .id_salt("choices")
                .show_rows(ui, 20., choices.len(), |ui, range| {
                    for id in &choices[range] {
                        if ui.add(Button::new(id.as_str()).truncate()).clicked() {
                            picked = Some(id.to_string())
                        }
                    }
                });
        });
        picked
    }
    fn targets(&mut self, ui: &mut Ui, l: &L, kind: Kind, targets: &mut Vec<String>) {
        ui.strong(l.targets);
        targets.retain_mut(|id| {
            ui.horizontal(|ui| {
                let keep = !ui.small_button(l.del).clicked();
                ui.add(
                    TextEdit::singleline(id)
                        .desired_width(f32::INFINITY)
                        .hint_text(if kind == Kind::Fluid {
                            "minecraft:water"
                        } else {
                            "minecraft:dirt / #c:ingots/steel / @modid"
                        }),
                );
                keep
            })
            .inner
        });
        if ui.small_button(l.more).clicked() {
            targets.push(String::new())
        }
        if kind == Kind::Item {
            ui.horizontal(|ui| {
                crate::ui::mc_theme::choice(ui, self.tag_mode, false, l.kinds[0]);
                crate::ui::mc_theme::choice(ui, self.tag_mode, true, l.modes[1]);
            });
        }
        if let Some(id) = self.show(ui, l, kind, kind == Kind::Item && *self.tag_mode)
            && !targets.contains(&id)
        {
            if let Some(empty) = targets.iter_mut().find(|x| x.is_empty()) {
                *empty = id
            } else {
                targets.push(id)
            }
        }
    }
}
fn color(c: McTextColor) -> Color32 {
    let rgb = [
        0xffffff, 0xaaaaaa, 0x555555, 0xffaa00, 0xffff55, 0x55ff55, 0x00aa00, 0x55ffff, 0x00aaaa,
        0x5555ff, 0xff5555, 0xaa0000, 0xff55ff, 0xaa00aa,
    ][c as usize] as u32;
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
fn lines(ui: &mut Ui, lang: &crate::pack_lang::Settings, l: &L, rows: &mut Vec<TooltipLine>) {
    ui.separator();
    let mut del = None;
    for (i, line) in rows.iter_mut().enumerate() {
        lang.edit(ui, &mut line.text, true);
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt(("color", i))
                .selected_text(RichText::new(line.color.method()).color(color(line.color)))
                .show_ui(ui, |ui| {
                    for c in McTextColor::ALL {
                        ui.selectable_value(
                            &mut line.color,
                            *c,
                            RichText::new(c.method()).color(color(*c)),
                        );
                    }
                });
            ui.checkbox(&mut line.bold, RichText::new(l.bold).strong());
            ui.checkbox(&mut line.italic, RichText::new(l.italic).italics());
            if ui.small_button(l.del).clicked() {
                del = Some(i)
            }
        });
    }
    if let Some(i) = del {
        rows.remove(i);
    }
    if ui.add(mc_button(l.line)).clicked() {
        rows.push(TooltipLine::default())
    }
    ui.weak(l.preview);
    Frame::new()
        .fill(crate::design::BG_DEEP)
        .stroke(Stroke::new(1_f32, ACCENT))
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if rows.iter().all(|l| l.text.is_empty()) {
                ui.weak(l.no_lines);
            }
            for line in rows.iter().filter(|l| !l.text.is_empty()) {
                let mut s = RichText::new(lang.display(&line.text)).color(color(line.color));
                if line.bold {
                    s = s.strong()
                }
                if line.italic {
                    s = s.italics()
                }
                ui.add(Label::new(s).wrap());
            }
        });
}

#[test]
fn viewer_tabs_and_creation() {
    use crate::locale::Language;
    for lang in [Language::Russian, Language::English] {
        for ct in [false, true] {
            for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
                let tmp = tempfile::tempdir().unwrap();
                let assets = Source {
                    game: tmp.path().into(),
                    client: None,
                    asset_sources: Default::default(),
                };
                let ctx = Context::default();
                let t = lang.text();
                let l = t.viewer();
                let mut editor = ViewerView {
                    root: assets.game.clone(),
                    ..Default::default()
                };
                let mut view = RecipeView::default();
                if ct {
                    use crate::mc_version_profile::{
                        McVersion, ModLoader, ScriptBackend, VersionProfile,
                    };
                    view.configure(
                        VersionProfile::new(
                            McVersion(1, 20, 1),
                            ModLoader::Forge,
                            Some(ScriptBackend::CraftTweaker),
                        ),
                        false,
                        true,
                    );
                }
                let mut frame = |editor: &mut ViewerView, events| {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            SidePanel::left("nav").exact_width(206.).show(ctx, |_| {});
                            CentralPanel::default().show(ctx, |ui| {
                                let bounds = ui.available_rect_before_wrap();
                                editor.show(
                                    ui,
                                    t,
                                    &mut view,
                                    &assets,
                                    Some(&Registry::default()),
                                    &[],
                                    true,
                                );
                                assert!(
                                    bounds.expand(1.).contains_rect(ui.min_rect()),
                                    "{bounds:?} {:?} {}",
                                    ui.min_rect(),
                                    editor.tab
                                );
                            });
                        },
                    )
                };
                let mut click = |e: &mut ViewerView, label: &str| {
                    let _ = frame(e, vec![]);
                    let out = frame(e, vec![]);
                    let pos = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(x) if x.galley.text() == label => {
                                Some(x.pos + x.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("{label}"));
                    for pressed in [true, false] {
                        let _ = frame(
                            e,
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
                for i in [1, 0, 2] {
                    click(&mut editor, l.tabs[i]);
                    assert_eq!(editor.tab, i);
                    click(&mut editor, l.add);
                    match i {
                        0 => editor.doc.hide[0].target = "minecraft:dirt".into(),
                        1 => {
                            editor.doc.info[0].targets[0] = "minecraft:dirt".into();
                            editor.doc.info[0].lines[0].text = "Info".into();
                        }
                        _ => {
                            editor.doc.tooltips[0].targets[0] = "minecraft:dirt".into();
                            editor.doc.tooltips[0].lines[0].text = "Test".into();
                        }
                    }
                }
                click(&mut editor, "en_us");
                click(&mut editor, l.tabs[3]);
                assert_eq!(editor.tab, 3);
                click(
                    &mut editor,
                    if ct {
                        "tooltips.zs"
                    } else {
                        "modklin-tooltips.js"
                    },
                );
                assert!(editor.tips);
                click(&mut editor, if ct { "jei.zs" } else { "modklin-viewer.js" });
                assert!(!editor.tips);
                click(&mut editor, t.stages().save);
                assert_eq!(Document::load(tmp.path()).unwrap(), editor.doc);
                if ct {
                    assert!(tmp.path().join("scripts/modklin/tooltips.zs").is_file());
                    assert!(tmp.path().join("scripts/modklin/jei.zs").is_file());
                    assert!(!tmp.path().join("kubejs").exists())
                }
                assert_eq!(
                    crate::pack_lang::Settings::load(tmp.path())
                        .unwrap()
                        .active_locale,
                    "en_us"
                );
            }
        }
    }
}
