use super::{
    Availability, ItemPickerWidget, ProjectFile, RecipeView, Registry, Source, VersionProfile,
};
use crate::ui::mc_theme::mc_button;
use crate::{
    design,
    dump_registries::{self, Registries},
    ftb_quests::*,
    locale::{QuestText as L, Text},
    snbt::{self, SnbtValue as V},
};
use eframe::egui::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::Duration,
};
#[path = "quest_canvas.rs"]
mod canvas;
#[path = "quest_chain_view.rs"]
mod chain_view;
#[path = "quest_forms.rs"]
mod forms;
#[path = "ftb_quests_ui_assets.rs"]
mod ui_assets;
use FtbQuestsProfile as Profile;
const CARD: Color32 = Color32::from_rgb(38, 41, 46);
const ACCENT: Color32 = Color32::from_rgb(146, 208, 48);
const LINE: Color32 = Color32::from_rgb(16, 18, 21);
const UV: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
const RED: Color32 = Color32::from_rgb(245, 68, 49);
type Paint = fn(&Painter, Rect, Color32);
fn square(ui: &mut Ui, name: &str, color: Color32, paint: Paint) -> Response {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(28.), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    let p = ui.painter();
    p.rect_filled(
        r,
        0,
        if response.hovered() {
            Color32::from_gray(88)
        } else {
            CARD
        },
    );
    crate::ui::mc_theme::bevel(p, r, Color32::from_gray(82), LINE);
    paint(
        p,
        r.shrink(5.),
        if response.hovered() {
            Color32::WHITE
        } else {
            color
        },
    );
    response
        .on_hover_text(name)
        .on_hover_cursor(CursorIcon::PointingHand)
}
fn menu_row(
    ui: &mut Ui,
    name: &str,
    color: Color32,
    paint: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width().max(212.), 22.), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    let p = ui.painter();
    canvas::grid(p, r, r.min, 11.);
    if response.hovered() {
        p.rect_filled(r, 0, Color32::from_gray(77));
    }
    paint(
        p,
        Rect::from_center_size(r.left_center() + vec2(12., 0.), Vec2::splat(16.)),
        color,
    );
    p.text(
        r.left_center() + vec2(26., 0.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14.),
        if ui.is_enabled() {
            Color32::WHITE
        } else {
            Color32::GRAY
        },
    );
    response
}
fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, LINE))
        .corner_radius(0)
        .inner_margin(9)
}
fn add(ui: &mut Ui, label: &str) -> bool {
    ui.add(mc_button(&format!("+ {label}")).emerald()).clicked()
}
fn field(ui: &mut Ui, label: &str, s: &mut String) -> bool {
    ui.weak(label);
    ui.add(TextEdit::singleline(s).desired_width(f32::INFINITY))
        .changed()
}
fn num<N: emath::Numeric>(ui: &mut Ui, label: &str, n: &mut N) -> bool {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(DragValue::new(n).speed(if N::INTEGRAL { 1. } else { 0.05 }))
            .changed()
    })
    .inner
}
fn tri(ui: &mut Ui, l: &L, label: &str, n: &mut Option<bool>) {
    ui.label(label);
    ui.horizontal_wrapped(|ui| {
        for (v, s) in [(None, l.default), (Some(true), l.yes), (Some(false), l.no)] {
            ui.selectable_value(n, v, s);
        }
    });
}
fn select(ui: &mut Ui, label: &str, s: &mut String, choices: &[&str]) {
    ui.label(label);
    ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(s.as_str())
        .width(ui.available_width().min(190.))
        .show_ui(ui, |ui| {
            for &v in choices {
                ui.selectable_value(s, v.into(), v);
            }
        });
}
fn child(ui: &mut Ui, id: &str, r: Rect) -> Ui {
    let mut c = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    c.set_clip_rect(r.intersect(ui.clip_rect()));
    c.spacing_mut().item_spacing = vec2(6., 6.);
    c.spacing_mut().text_edit_width = r.width().min(150.);
    c
}
fn thread<T: Send + 'static>(ctx: &Context, f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}
type Lang = BTreeMap<String, Fields>;
fn localized<'a>(lang: &'a Lang, locale: &str, key: &str) -> Option<&'a V> {
    let key = canonical(key);
    lang.get(locale)?
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}
fn translate(lang: &mut Lang, locale: &str, key: String, v: V) {
    let key = canonical(&key);
    let fields = lang.entry(locale.into()).or_default();
    if !filled(&v) {
        fields.retain(|(k, _)| *k != key);
        return;
    }
    if let Some((_, old)) = fields.iter_mut().find(|(k, _)| *k == key) {
        *old = v
    } else {
        fields.push((key, v))
    }
}
fn label(lang: &Lang, locale: &str, prefix: &str, id: &str, inline: &Option<String>) -> String {
    let key = format!("{prefix}.{id}.title");
    inline
        .clone()
        .or_else(|| {
            [locale, "en_us"]
                .into_iter()
                .chain(lang.keys().map(String::as_str))
                .find_map(|s| match localized(lang, s, &key) {
                    Some(V::String(s)) if !s.trim().is_empty() => Some(s.clone()),
                    _ => None,
                })
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| id.into())
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Icon(String),
    Item(String),
    TableItem(String, usize),
    Picture(String),
    Insert([f64; 2]),
    Description(String, String),
}
#[derive(Clone, Default, PartialEq, Debug)]
enum Dialog {
    #[default]
    None,
    Quest(String),
    Image(String),
    Chapter,
    Group(String),
    Links([f64; 2]),
    Issues,
    Reload(usize),
    Delete,
}
#[derive(Default)]
struct Editor {
    folded: bool,
    creating: Option<(bool, String)>,
    pinned: bool,
    editing: bool,
    jump: Option<String>,
    #[cfg(test)]
    controls: HashMap<String, Pos2>,
    collapsed: HashSet<String>,
    active_group: Option<String>,
    renaming: Option<(String, String)>,
    chapter: String,
    table: String,
    tables: bool,
    locale: String,
    dialog: Dialog,
    picker: bool,
    target: Option<Target>,
    png: Option<Target>,
    camera: canvas::Camera,
    properties: bool,
    tile: Option<forms::Tile>,
    #[cfg(test)]
    layout: Option<forms::TestLayout>,
    preview: usize,
    page: usize,
    aspect: bool,
    assets: ui_assets::Assets,
    textures: HashMap<String, Option<TextureHandle>>,
    requests: HashSet<String>,
    chain_request: Option<(String, String)>,
}
struct Resources<'a> {
    locales: Vec<String>,
    stage_text: crate::locale::StageText,
    chain_menu_label: &'static str,
    stages: &'a [String],
    l: &'a L,
    profile: Profile,
    writable: bool,
    regs: Option<&'a Registries>,
    reg: &'a Registry,
    icons: &'a HashMap<String, Option<TextureHandle>>,
    visible: Vec<(String, String)>,
    ids: &'a mut HashSet<String>,
    titles: &'a TitleIndex,
    quests: Vec<(String, String)>,
    tables: Vec<(i64, String)>,
}
impl Resources<'_> {
    fn id(&mut self) -> String {
        snbt::new_id(self.ids)
    }
    fn item(&mut self, p: &Painter, r: Rect, id: &str) {
        if let Some(Some(tex)) = self.icons.get(id) {
            p.image(tex.id(), r, UV, Color32::WHITE);
        } else {
            design::paint_diamond(p, r.shrink(r.width() * 0.16), Color32::GRAY);
            if !id.is_empty() && !self.icons.contains_key(id) {
                let source = super::resource(self.reg, id)
                    .map(|e| e.source.to_string())
                    .unwrap_or_default();
                self.visible.push((id.into(), source));
            }
        }
    }
}
impl Editor {
    fn texture(&mut self, path: &str) -> Option<TextureId> {
        if !self.textures.contains_key(path) && !path.is_empty() {
            self.requests.insert(path.into());
        }
        self.textures.get(path)?.as_ref().map(TextureHandle::id)
    }
    fn icon(&mut self, res: &mut Resources, p: &Painter, r: Rect, icon: Option<&QuestIcon>) {
        match icon {
            Some(QuestIcon::Item(s)) => res.item(p, r, &s.id),
            Some(QuestIcon::Custom(path)) => {
                if let Some(id) = self.texture(path) {
                    p.image(id, r, UV, Color32::WHITE);
                } else {
                    design::paint_upload(p, r, Color32::GRAY)
                }
            }
            None => design::paint_book(p, r, Color32::LIGHT_GRAY),
        }
    }
    fn slot(&mut self, ui: &mut Ui, res: &mut Resources, target: Target, icon: Option<&QuestIcon>) {
        let (r, response) = ui.allocate_exact_size(Vec2::splat(40.), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, res.l.item));
        let active = response.hovered() || self.target.as_ref() == Some(&target);
        ui.painter().rect(
            r,
            0,
            Color32::from_gray(21),
            Stroke::new(1_f32, if active { ACCENT } else { LINE }),
            StrokeKind::Inside,
        );
        self.icon(res, ui.painter(), r.shrink(5.), icon);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.picker = true;
            self.target = Some(target)
        }
    }
    fn edit(&mut self, d: Dialog) {
        self.dialog = d;
        self.editing = false;
        self.pinned = false;
        self.tile = None;
        self.properties = false;
        self.page = 0;
        self.target = None;
        self.picker = false;
    }
    fn pick(&mut self, doc: &mut FtbQuests, id: String) {
        let Some(target) = self.target.take() else {
            return;
        };
        let set = |s: &mut Option<QuestItemStack>| {
            s.get_or_insert_with(|| QuestItemStack::new(&id)).id = id.clone()
        };
        match target {
            Target::Icon(key) => self.set_icon(doc, &key, QuestIcon::Item(QuestItemStack::new(id))),
            Target::TableItem(table, index) => {
                if let Some(r) = doc
                    .reward_tables
                    .get_mut(&table)
                    .and_then(|t| t.rewards.get_mut(index))
                {
                    set(&mut r.item)
                }
            }
            Target::Item(key) => {
                if let Dialog::Quest(qid) = &self.dialog
                    && let Some(q) = doc
                        .chapters
                        .get_mut(&self.chapter)
                        .and_then(|c| c.quests.iter_mut().find(|q| q.id == *qid))
                {
                    if let Some(t) = q.tasks.iter_mut().find(|t| t.id == key) {
                        set(&mut t.item)
                    } else if let Some(r) = q.rewards.iter_mut().find(|r| r.id == key) {
                        set(&mut r.item)
                    }
                }
            }
            _ => {}
        }
        self.picker = false;
    }
    fn set_icon(&self, doc: &mut FtbQuests, key: &str, icon: QuestIcon) {
        if let Some(c) = doc.chapters.get_mut(&self.chapter) {
            if c.id == key {
                c.icon = Some(icon)
            } else if let Some(q) = c.quests.iter_mut().find(|q| q.id == key) {
                q.icon = Some(icon)
            }
        }
    }
    fn imported(&mut self, doc: &mut FtbQuests, target: Target, path: String) {
        if let Target::Icon(id) = target {
            self.set_icon(doc, &id, QuestIcon::Custom(path));
            return;
        }
        let mut ids = doc.ids().map(str::to_ascii_uppercase).collect();
        let Some(c) = doc.chapters.get_mut(&self.chapter) else {
            return;
        };
        match target {
            Target::Insert([x, y]) => {
                let id = snbt::new_id(&mut ids);
                c.images.push(QuestImage {
                    id,
                    image: path,
                    x,
                    y,
                    width: 4.,
                    height: 3.,
                    ..Default::default()
                });
                self.camera.select_image(c.images.len() - 1);
            }
            Target::Picture(id) => {
                if let Some(i) = c.images.iter_mut().find(|i| i.id == id) {
                    i.image = path
                }
            }
            Target::Description(id, locale) => {
                if let Some(q) = c.quests.iter_mut().find(|q| q.id == id) {
                    let mut text = forms::description(q, &doc.lang, &locale);
                    if !text.is_empty() {
                        text.push('\n')
                    }
                    text.push_str(&format!("{{image:{path}}}"));
                    forms::set_description(q, &mut doc.lang, &locale, &text);
                }
            }
            _ => {}
        }
    }
    fn add_chapter(&mut self, doc: &mut FtbQuests, l: &L) {
        let id = snbt::new_id(&mut doc.ids().map(str::to_owned).collect());
        let name = format!("chapter_{}", id.to_ascii_lowercase());
        let title = format!("{} {}", l.chapter, doc.chapters.len() + 1);
        let group = self
            .active_group
            .take()
            .or_else(|| doc.chapters.get(&self.chapter).map(|c| c.group.clone()))
            .unwrap_or_default();
        self.collapsed.remove(&group);
        let c = Chapter {
            group,
            id: id.clone(),
            filename: name.clone(),
            order_index: i32::MAX,
            ..Default::default()
        };
        doc.set_translation(
            &self.locale,
            &format!("chapter.{id}.title"),
            V::String(title),
        );
        doc.chapters.insert(name.clone(), c);
        doc.reindex();
        self.chapter = name;
        self.camera = Default::default();
        self.edit(Dialog::None)
    }
}

fn group_choices(
    titles: &TitleIndex,
    groups: &[ChapterGroup],
    lang: &Lang,
    locale: &str,
    l: &L,
) -> Vec<(String, String)> {
    std::iter::once((String::new(), l.ungrouped.into()))
        .chain(groups.iter().map(|g| {
            (
                g.id.clone(),
                titles.label(lang, locale, "chapter_group", &g.id, &g.title),
            )
        }))
        .collect()
}
fn menu_title(ui: &mut Ui, name: &str, id: &str, l: &L) {
    ui.strong(format!("\"{name}\""));
    ui.separator();
    if menu_row(ui, l.copy_id, Color32::LIGHT_BLUE, design::paint_copy).clicked() {
        ui.ctx().copy_text(id.into());
        ui.close()
    }
}
fn order_menu(ui: &mut Ui, l: &L, i: usize, len: usize) -> Option<usize> {
    if ui
        .add_enabled_ui(i > 0, |ui| {
            menu_row(ui, l.up, ACCENT, |p, r, c| {
                design::paint_chevron_down(p, r, false, c)
            })
        })
        .inner
        .clicked()
    {
        ui.close();
        return Some(i - 1);
    }
    if ui
        .add_enabled_ui(i + 1 < len, |ui| {
            menu_row(ui, l.down, ACCENT, |p, r, c| {
                design::paint_chevron_down(p, r, true, c)
            })
        })
        .inner
        .clicked()
    {
        ui.close();
        return Some(i + 1);
    }
    None
}
type Loaded = Result<
    (
        FtbQuests,
        ChapterFiles,
        Option<Registries>,
        ui_assets::Assets,
    ),
    String,
>;
type Saved = (ChapterFiles, Result<FtbQuests, String>);
type Imported = Result<Option<(Target, String)>, String>;
type Pixels = Vec<(String, Option<image::RgbaImage>)>;
// Field positions stay stable while editing text. Inserts and removals
// change the lengths, so refresh the index before the next frame.
#[derive(Default)]
struct TitleIndex {
    lengths: BTreeMap<String, usize>,
    titles: BTreeMap<String, HashMap<String, usize>>,
}
impl TitleIndex {
    fn refresh(&mut self, lang: &Lang) -> bool {
        if self.lengths.len() == lang.len()
            && lang
                .iter()
                .all(|(code, fields)| self.lengths.get(code) == Some(&fields.len()))
        {
            return false;
        }
        self.lengths = lang
            .iter()
            .map(|(code, fields)| (code.clone(), fields.len()))
            .collect();
        self.titles = lang
            .iter()
            .map(|(code, fields)| {
                let mut index = HashMap::new();
                for (i, (key, _)) in fields.iter().enumerate() {
                    if key.ends_with(".title") {
                        index.entry(key.clone()).or_insert(i);
                    }
                }
                (code.clone(), index)
            })
            .collect();
        true
    }
    fn label(
        &self,
        lang: &Lang,
        locale: &str,
        prefix: &str,
        id: &str,
        inline: &Option<String>,
    ) -> String {
        if inline.is_some() {
            return label(lang, locale, prefix, id, inline);
        }
        let key = canonical(&format!("{prefix}.{id}.title"));
        for code in [locale, "en_us"]
            .into_iter()
            .chain(lang.keys().map(String::as_str))
        {
            if let Some(&i) = self.titles.get(code).and_then(|titles| titles.get(&key)) {
                let Some((actual, value)) = lang.get(code).and_then(|f| f.get(i)) else {
                    continue;
                };
                if *actual != key {
                    return label(lang, locale, prefix, id, inline);
                }
                if let V::String(text) = value
                    && !text.trim().is_empty()
                {
                    return text.clone();
                }
            }
        }
        id.into()
    }
}
#[derive(Default)]
pub struct QuestView {
    titles: TitleIndex,
    missing: HashMap<String, usize>,
    used_ids: Option<HashSet<String>>,
    stages: Option<Vec<String>>,
    pub open: bool,
    root: PathBuf,
    profile: usize,
    doc: Option<FtbQuests>,
    files: ChapterFiles,
    editor: Editor,
    regs: Option<Registries>,
    loading: Option<Receiver<Loaded>>,
    saving: Option<Receiver<Saved>>,
    importing: Option<Receiver<Imported>>,
    images: Option<Receiver<Pixels>>,
    chain_loading: Option<Receiver<(String, String, crate::quest_chain::RecipeGraph)>>,
    chain: Option<chain_view::ChainModal>,
    chain_undo: Option<(String, Chapter)>,
    error: String,
    saved: bool,
    #[cfg(test)]
    rects: Option<(Rect, Rect, Option<Rect>)>,
}
impl QuestView {
    fn start(&mut self, ctx: &Context, game: PathBuf, auto: VersionProfile, profile: usize) {
        *self = Self {
            open: true,
            root: game.clone(),
            profile,
            ..Default::default()
        };
        let version = match profile {
            1 => VersionProfile::detect(Some("1.21.1"), None),
            2 => VersionProfile::detect(Some("1.20.1"), None),
            _ => auto,
        };
        self.loading = Some(thread(ctx, move || {
            let (doc, files) = ChapterFiles::open(&game, version).map_err(|e| e.to_string())?;
            Ok((
                doc,
                files,
                dump_registries::load(&game).ok().flatten(),
                ui_assets::Assets::load(&game).unwrap_or_default(),
            ))
        }));
    }
    fn poll(&mut self, ctx: &Context, t: &Text) {
        let l = t.quests();
        if let Some((qid, item_id, graph)) = ready(&mut self.chain_loading)
            && let Some(doc) = self.doc.as_ref()
            && let Some(chapter) = doc.chapters.get(&self.editor.chapter)
        {
            let plan = crate::quest_chain::ChainPlan::build(
                qid,
                item_id,
                chapter,
                &graph,
                crate::quest_chain::ChainOptions::default(),
            );
            self.chain = Some(chain_view::ChainModal {
                graph,
                plan,
                loading: false,
            });
        }
        if let Some(result) = ready(&mut self.loading) {
            match result {
                Ok((doc, files, regs, assets)) => {
                    self.editor.assets = assets;
                    self.editor.chapter = doc
                        .chapters
                        .iter()
                        .min_by_key(|(_, c)| c.order_index)
                        .map(|(n, _)| n.clone())
                        .unwrap_or_default();
                    self.editor.locale = doc.settings.active_locale.clone();
                    self.editor.preview = 2;
                    self.files = files;
                    self.regs = regs;
                    self.titles = Default::default();
                    self.missing.clear();
                    self.used_ids = None;
                    self.doc = Some(doc)
                }
                Err(e) => self.error = format!("{} · {e}", l.loaderror),
            }
        }
        if let Some((files, result)) = ready(&mut self.saving) {
            self.files = files;
            match result {
                Ok(doc) => {
                    self.titles = Default::default();
                    self.missing.clear();
                    self.used_ids = None;
                    self.doc = Some(doc);
                    self.saved = true;
                    self.chain_undo = None;
                }
                Err(e) => self.error = format!("{} · {e}", l.saveerror),
            }
        }
        if let Some(result) = ready(&mut self.importing) {
            match result {
                Ok(Some((target, path))) => {
                    self.editor.textures.remove(&path);
                    self.used_ids = None;
                    self.editor
                        .imported(self.doc.as_mut().unwrap(), target, path)
                }
                Ok(None) => {}
                Err(e) => self.error = format!("{} · {e}", l.pngerror),
            }
        }
        if let Some(batch) = ready(&mut self.images) {
            for (key, img) in batch {
                self.editor.requests.remove(&key);
                self.editor.textures.insert(
                    key.clone(),
                    img.map(|img| {
                        ctx.load_texture(
                            key.clone(),
                            ColorImage::from_rgba_unmultiplied(
                                [img.width() as usize, img.height() as usize],
                                img.as_raw(),
                            ),
                            if img.width().max(img.height()) > 128
                                && !key.starts_with("ftbquests:textures/shapes/")
                                && !key.starts_with("ftbquests:textures/gui/")
                                && !key.starts_with("ftbquests:textures/tasks/")
                                && !key.starts_with("ftblibrary:textures/icons/")
                            {
                                TextureOptions::LINEAR
                            } else {
                                TextureOptions::NEAREST
                            },
                        )
                    }),
                );
            }
        }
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
        if self.root != assets.game {
            self.start(ui.ctx(), assets.game.clone(), view.profile, 0)
        }
        view.poll(ui.ctx());
        self.stages
            .get_or_insert_with(|| crate::astages::stage_ids(&assets.game).unwrap_or_default());
        self.poll(ui.ctx(), t);
        let l = t.quests();
        let mut close = false;
        let waiting = self.loading.is_some()
            || self.saving.is_some()
            || self.importing.is_some()
            || self.chain_loading.is_some();
        if self.saved && ui.input(|i| i.pointer.any_pressed() || !i.keys_down.is_empty()) {
            self.saved = false
        }
        let mut reload_disk = false;
        if waiting || !self.error.is_empty() || self.doc.is_none() || !mode.writable {
            ui.horizontal_wrapped(|ui| {
                if self.doc.is_none() {
                    close = crate::ui::mc_theme::back(ui, t, !waiting);
                }
                if waiting {
                    ui.spinner();
                    ui.ctx().request_repaint_after(Duration::from_millis(60));
                }

                if !mode.writable {
                    ui.weak(l.readonly);
                }
                if !self.error.is_empty() {
                    let status = self.error.split(" · ").next().unwrap_or_default();
                    ui.colored_label(ui.visuals().error_fg_color, status)
                        .on_hover_text(&self.error);
                    if ui
                        .add(mc_button(l.copy_error))
                        .on_hover_text(&self.error)
                        .clicked()
                    {
                        ui.ctx().copy_text(self.error.clone())
                    }
                    if self.doc.is_some()
                        && !waiting
                        && ui
                            .add(mc_button(l.retry))
                            .on_hover_text(&self.error)
                            .clicked()
                    {
                        reload_disk = true;
                    }
                }
            });
        }
        if reload_disk {
            self.start(ui.ctx(), assets.game.clone(), view.profile, self.profile);
            return close;
        }
        if waiting {
            ui.disable()
        }
        let Some(doc) = self.doc.as_mut() else {
            if !waiting && ui.add(mc_button(l.retry)).clicked() {
                self.start(ui.ctx(), assets.game.clone(), view.profile, self.profile)
            }
            return close;
        };
        let e = &mut self.editor;
        view.pack_language.merge(&self.root, &doc.settings);
        if self.saved {
            view.pack_language.dirty = false;
        }
        let empty = Registry::default();
        if self.titles.refresh(&doc.lang) {
            self.missing.clear();
        }
        let mut res = Resources {
            titles: &self.titles,
            locales: doc.settings.locales.clone(),
            stage_text: t.stages(),
            chain_menu_label: t.quest_chain().menu,
            stages: self.stages.as_deref().unwrap_or_default(),
            l,
            profile: doc.profile,
            writable: mode.writable,
            regs: self.regs.as_ref(),
            reg: registry.unwrap_or(&empty),
            icons: &view.textures,
            visible: vec![],
            ids: self
                .used_ids
                .get_or_insert_with(|| doc.ids().map(str::to_ascii_uppercase).collect()),
            quests: vec![],
            tables: vec![],
        };
        if matches!(e.dialog, Dialog::Links(_) | Dialog::Image(_))
            || matches!(e.dialog, Dialog::Quest(_))
        {
            // The compact quest window only uses names for linked quests.
            // Build the full choice list when a selector is available.
            let selected = match &e.dialog {
                Dialog::Quest(id) if !e.properties => doc
                    .chapters
                    .get(&e.chapter)
                    .and_then(|c| c.quests.iter().find(|q| q.id == *id)),
                _ => None,
            };
            let fallback = doc.fallback();
            for q in doc.chapters.values().flat_map(|c| &c.quests) {
                if let Some(current) = selected
                    && !current.dependencies.contains(&q.id)
                    && !q.dependencies.contains(&current.id)
                {
                    continue;
                }
                let name = q
                    .title
                    .as_ref()
                    .or_else(|| {
                        let key = canonical(&format!("quest.{}.title", q.id));
                        [e.locale.as_str(), fallback].into_iter().find_map(|code| {
                            let i = *res.titles.titles.get(code)?.get(&key)?;
                            match doc.lang.get(code)?.get(i)? {
                                (actual, V::String(text)) if actual == &key && !text.is_empty() => {
                                    Some(text)
                                }
                                _ => None,
                            }
                        })
                    })
                    .unwrap_or(&q.id);
                res.quests.push((q.id.clone(), name.clone()));
            }
        }
        if e.tables || matches!(e.dialog, Dialog::Quest(_)) {
            for table in doc.reward_tables.values() {
                if let Some(id) = snbt::parse_id(&table.id) {
                    res.tables.push((
                        id,
                        self.titles.label(
                            &doc.lang,
                            &e.locale,
                            "reward_table",
                            &table.id,
                            &table.title,
                        ),
                    ))
                }
            }
        }
        let mut save = false;
        let area = ui.available_rect_before_wrap();
        let bar = area.with_min_x(area.right() - 32.);
        let mut rail = child(ui, "quest_rail", bar.shrink(2.));
        if e.creating.is_some() {
            rail.disable();
        }
        rail.spacing_mut().item_spacing.y = 2.;
        rail.painter().rect_filled(bar, 0, LINE);
        let gold = Color32::from_rgb(255, 170, 0);
        let tables = square(&mut rail, l.tables, gold, design::paint_archive);
        #[cfg(test)]
        e.controls.insert(l.tables.into(), tables.rect.center());
        let snap = square(
            &mut rail,
            &format!("{} · {}", l.snap, ["0.5", "1.0", l.off][e.camera.snap]),
            if e.camera.snap == 2 {
                Color32::GRAY
            } else {
                ACCENT
            },
            design::paint_grid,
        );
        if snap.clicked() {
            e.camera.snap = (e.camera.snap + 1) % 3;
        }
        if square(&mut rail, l.check, ACCENT, design::paint_check).clicked() {
            e.edit(Dialog::Issues)
        }
        rail.with_layout(Layout::bottom_up(Align::Center), |ui| {
            close = crate::ui::mc_theme::back_response(square(
                ui,
                t.tool_back,
                Color32::WHITE,
                design::paint_back,
            ));
            let options = square(ui, l.file_settings, Color32::WHITE, design::paint_gear);
            #[cfg(test)]
            e.controls
                .insert(l.file_settings.into(), options.rect.center());
            Popup::menu(&options)
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_width(350.);
                    ui.strong(l.file_settings);
                    field(ui, l.shape, &mut doc.data.default_quest_shape);
                    tri(ui, l, l.lines, &mut doc.data.default_hide_dependency_lines);
                    tri(ui, l, l.consume, &mut doc.data.default_consume_items);
                    ui.separator();
                    if !e.tables && doc.chapters.contains_key(&e.chapter) {
                        e.tools(ui, doc, &mut res);
                    }
                    if e.assets.loaded() {
                        ui.horizontal(|ui| {
                            crate::ui::mc_theme::choice(
                                ui,
                                &mut e.assets.enabled,
                                true,
                                l.ftb_theme,
                            );
                            crate::ui::mc_theme::choice(
                                ui,
                                &mut e.assets.enabled,
                                false,
                                l.modklin_theme,
                            );
                        });
                    }
                    if ui.add(mc_button(l.picker).selected(e.picker)).clicked() {
                        e.picker = !e.picker;
                        ui.close()
                    }
                    let profiles = [l.auto, "1.21+ (2101)", "1.20.1 (2001)"];
                    ui.menu_button(profiles[self.profile], |ui| {
                        ui.weak(l.profile);
                        for (i, p) in profiles.iter().enumerate() {
                            if ui.add(mc_button(*p).selected(i == self.profile)).clicked() {
                                e.edit(Dialog::Reload(i));
                                ui.close_kind(UiKind::Menu)
                            }
                        }
                    });
                });
            ui.add_enabled_ui(mode.writable && !mode.busy, |ui| {
                let response = square(ui, l.save, ACCENT, design::paint_save);
                save = response.clicked();
                #[cfg(test)]
                e.controls.insert(l.save.into(), response.rect.center());
            });
        });
        if tables.clicked() {
            e.tables = !e.tables;
            e.folded = false;
            e.edit(Dialog::None)
        }
        let area = area.with_max_x(bar.left());
        let left = area.with_max_x(area.left() + if e.folded { 20. } else { 248. });
        let right = e.picker.then(|| area.with_min_x(area.right() - 330.));
        let workspace = area
            .with_min_x(left.right())
            .with_max_x(right.map_or(area.right(), |r| r.left() - 4.));
        let center = workspace.with_max_y(workspace.bottom() - 50.);
        #[cfg(test)]
        {
            self.rects = Some((left, center, right));
        }
        let mut a = child(ui, "quests_list", left);
        canvas::grid(a.painter(), left, left.min, 14.);
        if e.folded {
            let r = Rect::from_center_size(left.center(), vec2(20., 50.));
            design::paint_chevron(a.painter(), r.shrink2(vec2(2., 17.)), true, Color32::WHITE);
            if a.interact(left, a.id(), Sense::click())
                .on_hover_text(l.chapters)
                .clicked()
            {
                e.folded = false
            }
        } else {
            card().fill(Color32::TRANSPARENT).show(&mut a, |ui| {
                ui.set_min_height((ui.available_height() - 2.).max(0.));
                e.list(ui, doc, &mut res)
            });
        }
        let mut b = child(ui, "quests_canvas", center);
        if e.tables {
            e.table_editor(&mut b, doc, &mut res)
        } else if doc.chapters.contains_key(&e.chapter) {
            e.canvas(&mut b, doc, &mut res)
        } else {
            canvas::grid(b.painter(), center, center.center(), 16.);
            let initialized = self.files.initialized;
            let size = vec2(304., if initialized { 104. } else { 66. }).min(center.size());
            let panel = Rect::from_center_size(center.center(), size);
            b.painter()
                .rect(panel, 0, CARD, Stroke::new(1_f32, LINE), StrokeKind::Inside);
            let mut empty = child(&mut b, "empty_quests", panel.shrink(8.));
            empty.vertical_centered(|ui| {
                ui.add_space(8.);
                if initialized {
                    ui.label(RichText::new(l.no_chapters).strong());
                    ui.add_space(4.);
                }
                let label = if initialized {
                    l.first_chapter
                } else {
                    l.create
                };
                if ui
                    .add(mc_button(label).emerald().min_size(vec2(0., 30.)))
                    .clicked()
                {
                    e.add_chapter(doc, l);
                    res.ids.insert(doc.chapters[&e.chapter].id.clone());
                }
            });
        }
        let mut lang = child(
            ui,
            "quest_lang",
            workspace.with_min_y(center.bottom()).shrink(2.),
        );
        Frame::new()
            .fill(CARD)
            .inner_margin(3)
            .show(&mut lang, |ui| {
                let settings = view.pack_language.compact(ui, t, |code| {
                    *self
                        .missing
                        .entry(code.to_owned())
                        .or_insert_with(|| doc.missing(code))
                });
                if e.locale != settings.active_locale {
                    e.renaming = None;
                    e.locale = settings.active_locale.clone();
                }
                doc.settings = settings;
            });
        if self.saved {
            ui.painter().text(
                center.right_bottom() - vec2(12., 12.),
                Align2::RIGHT_BOTTOM,
                t.config_saved,
                FontId::proportional(14.),
                ACCENT,
            );
        }
        if e.creating.is_some() || matches!(e.dialog, Dialog::Quest(_)) {
            let shade = area.with_max_x(center.right());
            ui.painter()
                .rect_filled(shade, 0, Color32::from_black_alpha(112));
            ui.interact(
                shade,
                ui.id().with("quest_backdrop"),
                Sense::click_and_drag(),
            );
        }
        let creating = e.creating.is_some();
        e.creation_dialog(ui, area, doc, l);
        if creating && e.creating.is_none() {
            res.ids.extend(doc.ids().map(str::to_ascii_uppercase));
        }
        let mut reset = None;
        if let Some(r) = right {
            let mut c = child(ui, "quest_picker", r);
            c.horizontal(|ui| {
                ui.heading(l.picker);
                if ui.add(mc_button(l.close)).clicked() {
                    e.picker = false
                }
            });
            if e.target.is_none() {
                c.weak(l.target);
            }
            let result = ItemPickerWidget {
                id: "ftb_items",
                registry: res.reg,
                files,
                textures: &view.textures,
                height: c.available_height(),
                tags: false,
                enabled: e.target.is_some(),
                selected: None,
            }
            .show(&mut c, t);
            if result.page_changed {
                view.icons = None
            }
            res.visible.extend(
                result
                    .visible
                    .iter()
                    .map(|x| (x.id.clone(), x.source.to_string())),
            );
            if let Some(entry) = result.picked {
                e.pick(doc, entry.id.clone())
            }
        }
        if e.dialog != Dialog::None {
            reset = e.window(ui, area.with_max_x(center.right()), doc, &mut res);
        }
        if let Some((qid, item_id)) = e.chain_request.take() {
            let game = self.root.clone();
            self.chain = None;
            self.chain_loading = Some(thread(ui.ctx(), move || {
                (qid, item_id, crate::quest_chain::RecipeGraph::load(&game))
            }));
        }
        if let Some(modal) = self.chain.as_mut()
            && let Some(chapter) = doc.chapters.get(&e.chapter)
        {
            let (close_chain, apply_chain) = modal.show(
                ui,
                area.with_max_x(center.right()),
                chapter,
                &mut res,
                &t.quest_chain(),
            );
            if apply_chain {
                if let Some(chapter) = doc.chapters.get(&e.chapter) {
                    self.chain_undo = Some((e.chapter.clone(), chapter.clone()));
                }
                let mut used = chain_view::used_ids(doc);
                if let Some(chapter) = doc.chapters.get_mut(&e.chapter) {
                    crate::quest_chain::apply_to_chapter(&modal.plan, chapter, &mut used);
                    res.ids.extend(used);
                }
                self.chain = None;
            } else if close_chain {
                self.chain = None;
            }
        }
        if let Some((ch_key, _)) = self.chain_undo.as_ref()
            && ch_key != &e.chapter
        {
            self.chain_undo = None;
        }
        if self.chain.is_none() && self.chain_undo.is_some() {
            let chain_l = t.quest_chain();
            Area::new(Id::new("ftb_quest_chain_undo"))
                .anchor(Align2::CENTER_BOTTOM, vec2(0., -52.))
                .show(ui.ctx(), |ui| {
                    Frame::new()
                        .fill(CARD)
                        .stroke(Stroke::new(1_f32, LINE))
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.add(mc_button(chain_l.undo)).clicked()
                                    && let Some((key, prev)) = self.chain_undo.take()
                                {
                                    doc.chapters.insert(key, prev);
                                    res.ids.extend(doc.ids().map(str::to_ascii_uppercase));
                                }
                                if ui.add(mc_button("×")).clicked() {
                                    self.chain_undo = None;
                                }
                            });
                        });
                });
        }
        if e.locale != doc.settings.active_locale {
            view.pack_language.select(&e.locale);
            doc.settings.include(&e.locale);
            doc.settings.active_locale = e.locale.clone();
        }
        if save {
            let game = self.root.clone();
            let mut copy = doc.clone();
            let mut snapshot = self.files.clone();
            self.error.clear();
            self.saving = Some(thread(ui.ctx(), move || {
                let result = snapshot
                    .save(&game, &mut copy)
                    .map(|_| copy)
                    .map_err(|e| e.to_string());
                (snapshot, result)
            }));
        }
        if let Some(target) = e.png.take().filter(|_| mode.writable) {
            let game = self.root.clone();
            let profile = doc.profile;
            let slug = res.id().to_ascii_lowercase();
            self.error.clear();
            self.importing = Some(thread(ui.ctx(), move || {
                let Some(file) = rfd::FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                import_png(&game, &file, &slug, profile)
                    .map(|s| Some((target, s)))
                    .map_err(|e| e.to_string())
            }));
        }
        if self.images.is_none() && !e.requests.is_empty() {
            let game = self.root.clone();
            let paths = e.assets.paths.clone();
            let keys = std::mem::take(&mut e.requests);
            self.images = Some(thread(ui.ctx(), move || {
                keys.into_iter()
                    .filter(|k| !k.is_empty())
                    .take(6)
                    .map(|k| {
                        let v = ui_assets::resolve(&game, &paths, &k);
                        (k, v)
                    })
                    .collect()
            }))
        }
        view.load_icons(ui.ctx(), assets, res.visible);
        if let Some(profile) = reset {
            self.start(ui.ctx(), assets.game.clone(), view.profile, profile)
        }
        if close {
            self.stages = None
        }
        close
    }
}
fn ready<T>(rx: &mut Option<Receiver<T>>) -> Option<T> {
    let value = rx.as_ref()?.try_recv().ok()?;
    *rx = None;
    Some(value)
}

impl Editor {
    fn creation_dialog(&mut self, ui: &mut Ui, area: Rect, doc: &mut FtbQuests, l: &L) {
        let Some((group, mut name)) = self.creating.take() else {
            return;
        };
        let mut ok = false;
        let mut cancel = false;
        Window::new(if group { l.group } else { l.chapter })
            .id(Id::new("new_chapter"))
            .title_bar(false)
            .resizable(false)
            .fixed_pos(area.center() - vec2(165., 45.))
            .frame(card())
            .show(ui.ctx(), |ui| {
                ui.strong(if group { l.group } else { l.chapter });
                ui.horizontal(|ui| {
                    let input = ui.add(TextEdit::singleline(&mut name).desired_width(230.));
                    input.request_focus();
                    let apply = square(ui, l.accept, ACCENT, design::paint_check);
                    #[cfg(test)]
                    self.controls.insert(l.accept.into(), apply.rect.center());
                    ok = apply.clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                    cancel = square(ui, l.cancel, RED, design::paint_clear).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape));
                });
            });
        if cancel {
            return;
        }
        if !ok || name.trim().is_empty() {
            self.creating = Some((group, name));
            return;
        }
        let key = if group {
            let id = snbt::new_id(&mut doc.ids().map(str::to_owned).collect());
            doc.groups.chapter_groups.push(ChapterGroup {
                id: id.clone(),
                order_index: doc.groups.chapter_groups.len() as i32,
                ..Default::default()
            });
            self.active_group = Some(id.clone());
            format!("chapter_group.{id}.title")
        } else {
            self.add_chapter(doc, l);
            format!("chapter.{}.title", doc.chapters[&self.chapter].id)
        };
        doc.set_translation(&self.locale, &key, V::String(name.trim().into()));
    }
    fn list(&mut self, ui: &mut Ui, doc: &mut FtbQuests, res: &mut Resources) {
        let l = res.l;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
            design::paint_book(ui.painter(), r, Color32::GOLD);
            ui.strong(if self.tables { l.tables } else { l.book });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fold = square(ui, l.chapters, Color32::WHITE, design::paint_back);
                #[cfg(test)]
                self.controls.insert(l.chapters.into(), fold.rect.center());
                if fold.clicked() {
                    self.folded = true
                }
                if !self.tables {
                    let add = square(ui, l.book, ACCENT, forms::plus);
                    #[cfg(test)]
                    self.controls.insert(l.book.into(), add.rect.center());
                    Popup::menu(&add).show(|ui| {
                        for (group, name) in [(false, l.chapter), (true, l.group)] {
                            if menu_row(ui, name, ACCENT, forms::plus).clicked() {
                                self.creating = Some((group, name.into()));
                                ui.close()
                            }
                        }
                    });
                }
            });
        });
        ui.separator();
        if self.tables {
            if add(ui, l.table) {
                let id = res.id();
                let name = format!("table_{}", id.to_ascii_lowercase());
                doc.reward_tables.insert(
                    name.clone(),
                    RewardTable {
                        id,
                        loot_size: Some(1),
                        ..Default::default()
                    },
                );
                self.table = name;
            }
            ScrollArea::vertical().show(ui, |ui| {
                for (key, t) in &doc.reward_tables {
                    let text =
                        res.titles
                            .label(&doc.lang, &self.locale, "reward_table", &t.id, &t.title);
                    if ui
                        .add(
                            mc_button(&text)
                                .selected(self.table == *key)
                                .fit(ui.available_width()),
                        )
                        .clicked()
                    {
                        self.table = key.clone();
                        self.target = None
                    }
                }
            });
            return;
        }
        doc.groups.chapter_groups.sort_by_key(|g| g.order_index);
        let choices = group_choices(
            res.titles,
            &doc.groups.chapter_groups,
            &doc.lang,
            &self.locale,
            l,
        );
        ScrollArea::vertical()
            .id_salt("chapter_list")
            .show(ui, |ui| {
                for (i, (group, name)) in choices.iter().enumerate() {
                    let mut keys: Vec<_> = doc
                        .chapters
                        .iter()
                        .filter(|(_, c)| {
                            c.group == *group
                                || i == 0 && !choices.iter().any(|(id, _)| id == &c.group)
                        })
                        .map(|(k, c)| (c.order_index, k.clone()))
                        .collect();
                    keys.sort();
                    if i > 0 {
                        let mut remove = false;
                        let mut swap = None;
                        let mut create = false;
                        ui.push_id(group, |ui| {
                            if let Some((id, draft)) = &mut self.renaming
                                && id == group
                            {
                                let field = ui.add(
                                    TextEdit::singleline(draft)
                                        .hint_text(name)
                                        .desired_width(f32::INFINITY),
                                );
                                field.request_focus();
                                if ui.input(|i| i.key_pressed(Key::Enter)) {
                                    let title = draft.trim().to_owned();
                                    translate(
                                        &mut doc.lang,
                                        &self.locale,
                                        format!("chapter_group.{group}.title"),
                                        V::String(title),
                                    );
                                    self.renaming = None;
                                } else if ui.input(|i| i.key_pressed(Key::Escape))
                                    || field.clicked_elsewhere()
                                {
                                    self.renaming = None
                                }
                                return;
                            }
                            ui.horizontal(|ui| {
                                let closed = self.collapsed.contains(group);
                                let (r, arrow) =
                                    ui.allocate_exact_size(Vec2::splat(16.), Sense::click());
                                design::paint_chevron_down(
                                    ui.painter(),
                                    r,
                                    !closed,
                                    ui.visuals().text_color(),
                                );
                                let w = (ui.available_width() - 66.).max(40.);
                                let header = ui
                                    .add_sized(
                                        [w, 24.],
                                        Label::new(RichText::new(name).strong().color(
                                            if self.active_group.as_ref() == Some(group) {
                                                Color32::WHITE
                                            } else {
                                                Color32::LIGHT_GRAY
                                            },
                                        ))
                                        .truncate()
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_text(name);
                                ui.weak(keys.len().to_string());
                                create = square(ui, l.add_in_group, ACCENT, forms::plus)
                                    .on_hover_text(l.add_in_group)
                                    .clicked();
                                let mut rename = header.double_clicked();
                                if arrow.clicked() || header.clicked() {
                                    self.active_group = Some(group.clone());
                                    if closed {
                                        self.collapsed.remove(group);
                                    } else {
                                        self.collapsed.insert(group.clone());
                                    }
                                }
                                header.context_menu(|ui| {
                                    menu_title(ui, name, group, l);
                                    if menu_row(
                                        ui,
                                        l.properties,
                                        Color32::WHITE,
                                        design::paint_gear,
                                    )
                                    .clicked()
                                    {
                                        self.edit(Dialog::Group(group.clone()));
                                        ui.close()
                                    }
                                    if menu_row(ui, l.add_in_group, ACCENT, forms::plus).clicked() {
                                        create = true;
                                        ui.close()
                                    }
                                    if menu_row(
                                        ui,
                                        l.rename_group,
                                        Color32::WHITE,
                                        design::paint_pencil,
                                    )
                                    .clicked()
                                    {
                                        rename = true;
                                        ui.close()
                                    }
                                    swap = order_menu(ui, l, i - 1, choices.len() - 1);
                                    if menu_row(
                                        ui,
                                        l.delete_chapter_group,
                                        RED,
                                        design::paint_trash,
                                    )
                                    .clicked()
                                    {
                                        remove = true;
                                        ui.close()
                                    }
                                });
                                if rename {
                                    let draft = match localized(
                                        &doc.lang,
                                        &self.locale,
                                        &format!("chapter_group.{group}.title"),
                                    ) {
                                        Some(V::String(v)) => v.clone(),
                                        _ => String::new(),
                                    };
                                    self.renaming = Some((group.clone(), draft));
                                }
                            });
                        });
                        if create {
                            self.active_group = Some(group.clone());
                            self.creating = Some((false, l.chapter.into()));
                            break;
                        }
                        if remove {
                            doc.groups.chapter_groups.remove(i - 1);
                            for (_, key) in keys {
                                doc.move_chapter(&key, String::new());
                            }
                            doc.reindex();
                            self.active_group = None;
                            break;
                        }
                        if let Some(to) = swap {
                            doc.groups.chapter_groups.swap(i - 1, to);
                            doc.reindex();
                            break;
                        }
                        if self.collapsed.contains(group) {
                            continue;
                        }
                    }
                    for (n, (_, key)) in keys.iter().enumerate() {
                        let c = &doc.chapters[key];
                        let name =
                            res.titles
                                .label(&doc.lang, &self.locale, "chapter", &c.id, &c.title);
                        let mut destination = None;
                        let mut swap = None;
                        ui.push_id(key, |ui| {
                            ui.horizontal(|ui| {
                                if i > 0 {
                                    ui.add_space(14.);
                                }
                                let width =
                                    (ui.available_width() - ui.spacing().item_spacing.x - 28.)
                                        .max(40.);
                                let (rect, row) =
                                    ui.allocate_exact_size(vec2(width, 28.), Sense::click());
                                let icon = Rect::from_center_size(
                                    rect.left_center() + vec2(16., 0.),
                                    Vec2::splat(20.),
                                );
                                self.icon(res, ui.painter(), icon, c.icon.as_ref());
                                let text = rect.with_min_x(icon.right() + 4.).shrink2(vec2(3., 0.));
                                let color = ui.visuals().text_color();
                                let mut job = text::LayoutJob::simple_singleline(
                                    name.clone(),
                                    TextStyle::Button.resolve(ui.style()),
                                    color,
                                );
                                job.wrap.max_width = text.width();
                                job.wrap.max_rows = 1;
                                job.wrap.break_anywhere = true;
                                let title = ui.painter().layout_job(job);
                                ui.painter().galley(
                                    text.center() - title.size() * 0.5,
                                    title,
                                    color,
                                );
                                row.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &name)
                                });
                                let row = row.on_hover_text(&name);
                                if row.hovered() || self.chapter == *key {
                                    ui.painter().rect_stroke(
                                        row.rect,
                                        0,
                                        Stroke::new(
                                            2_f32,
                                            if row.hovered() {
                                                Color32::WHITE
                                            } else {
                                                Color32::GRAY
                                            },
                                        ),
                                        StrokeKind::Inside,
                                    );
                                }
                                if square(ui, l.delete_chapter, RED, design::paint_clear).clicked()
                                {
                                    if self.chapter != *key {
                                        self.camera = Default::default();
                                    }

                                    self.chapter = key.clone();
                                    self.edit(Dialog::Delete);
                                }
                                if row.clicked() || row.secondary_clicked() {
                                    self.active_group = None;
                                    if self.chapter != *key {
                                        self.camera = Default::default();
                                    }
                                    self.chapter = key.clone();
                                    self.edit(Dialog::None)
                                }
                                row.context_menu(|ui| {
                                    menu_title(ui, &name, &c.id, l);
                                    if menu_row(ui, l.edit, Color32::WHITE, design::paint_pencil)
                                        .clicked()
                                        || menu_row(
                                            ui,
                                            l.settings,
                                            Color32::WHITE,
                                            design::paint_gear,
                                        )
                                        .clicked()
                                    {
                                        self.edit(Dialog::Chapter);
                                        ui.close()
                                    }
                                    ui.menu_button(l.move_group, |ui| {
                                        for (id, name) in &choices {
                                            if ui.selectable_label(id == &c.group, name).clicked() {
                                                destination = Some(id.clone());
                                                ui.close_kind(UiKind::Menu);
                                            }
                                        }
                                    });
                                    swap = order_menu(ui, l, n, keys.len());
                                    if menu_row(ui, l.delete_chapter, RED, design::paint_trash)
                                        .clicked()
                                    {
                                        self.edit(Dialog::Delete);
                                        ui.close()
                                    }
                                });
                            })
                        });
                        if let Some(id) = destination {
                            self.collapsed.remove(&id);
                            doc.move_chapter(key, id);
                            return;
                        }
                        if let Some(to) = swap {
                            keys.swap(n, to);
                            for (j, (_, k)) in keys.iter().enumerate() {
                                doc.chapters.get_mut(k).unwrap().order_index = j as i32;
                            }
                            return;
                        }
                    }
                }
            });
    }
    fn tools(&mut self, ui: &mut Ui, doc: &mut FtbQuests, res: &mut Resources) {
        let l = res.l;
        let pos = self.camera.center();
        if add(ui, l.quest) {
            self.new_quest(doc, res, pos)
        }
        if ui
            .add_enabled(res.writable, mc_button(&format!("+ {}", l.image)).emerald())
            .clicked()
        {
            self.png = Some(Target::Insert(pos))
        }
        if ui
            .add(mc_button(l.connect).selected(self.camera.linking))
            .clicked()
        {
            self.camera.linking = !self.camera.linking;
            self.camera.parent = None;
            ui.close()
        }
        if self.camera.linking {
            ui.weak(if self.camera.parent.is_some() {
                l.child
            } else {
                l.parent
            });
        }
        ui.menu_button(
            format!("{} · {}", l.snap, ["0.5", "1.0", l.off][self.camera.snap]),
            |ui| {
                for (i, s) in ["0.5", "1.0", l.off].iter().enumerate() {
                    if ui.selectable_value(&mut self.camera.snap, i, *s).clicked() {
                        ui.close()
                    }
                }
            },
        );
        if ui.add(mc_button(l.center)).clicked() {
            self.camera.pan = Vec2::ZERO;
            self.camera.zoom = 1.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::io;
    struct Screen {
        registry: Registry,
        ctx: Context,
        view: QuestView,
        recipe: RecipeView,
        t: &'static Text,
        size: Vec2,
        assets: Source,
    }
    impl Screen {
        fn frame(&mut self, events: Vec<Event>) -> FullOutput {
            self.input(events, Modifiers::NONE)
        }
        fn input(&mut self, events: Vec<Event>, modifiers: Modifiers) -> FullOutput {
            let size = self.size;
            self.ctx.run(
                RawInput {
                    modifiers,
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    SidePanel::left("sidebar")
                        .exact_width(240.)
                        .show(ctx, |_| {});
                    CentralPanel::default().show(ctx, |ui| {
                        let close = self.view.show(
                            ui,
                            self.t,
                            &mut self.recipe,
                            Some(&self.registry),
                            &[],
                            &self.assets,
                            Availability {
                                writable: true,
                                kubejs: true,
                                busy: false,
                            },
                        );
                        if close {
                            self.view.open = false;
                        }
                        if let Some((a, b, c)) = self.view.rects {
                            assert!(
                                (a.width() == 20. || (240.0..=270.).contains(&a.width()))
                                    && a.left() >= 240.
                                    && a.right() <= b.left()
                                    && b.width() > 250.,
                                "{a:?} {b:?}"
                            );
                            if let Some(c) = c {
                                assert!(
                                    (320.0..=360.).contains(&c.width()) && b.right() <= c.left()
                                )
                            }
                            for r in [Some(a), Some(b), c].into_iter().flatten() {
                                assert!(
                                    r.right() <= size.x && r.bottom() <= size.y && r.top() > 0.,
                                    "{r:?}"
                                )
                            }
                        }
                    });
                },
            )
        }

        fn drag(&mut self, start: Pos2, end: Pos2) {
            self.frame(vec![Event::PointerMoved(start)]);
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![button(start, true)]);
            self.frame(vec![Event::PointerMoved(start.lerp(end, 0.5))]);
            self.frame(vec![Event::PointerMoved(end)]);
            self.frame(vec![button(end, false)]);
            self.frame(vec![]);
        }
        fn key(&mut self, key: Key) {
            for pressed in [true, false] {
                self.frame(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
        fn click_at(&mut self, pos: Pos2) {
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
        fn control(&mut self, name: &str) {
            self.frame(vec![]);
            self.frame(vec![]);
            self.click_at(self.view.editor.controls[name])
        }
        fn option(&mut self, name: &str) {
            let l = self.t.quests();
            self.control(l.file_settings);
            self.click(name);
            if name != l.connect {
                self.control(l.file_settings);
            }
        }
        fn click(&mut self, name: &str) {
            self.press_label(name, PointerButton::Primary);
        }
        fn press_label(&mut self, name: &str, button: PointerButton) -> FullOutput {
            for _ in 0..50 {
                let out = self.frame(vec![]);
                if let Some(p) = out.shapes.iter().rev().find_map(|s| match &s.shape {
                    Shape::Text(x)
                        if x.galley.text() == name
                            && s.clip_rect.contains(x.pos + x.galley.size() * 0.5) =>
                    {
                        Some(x.pos + x.galley.size() * 0.5)
                    }
                    _ => None,
                }) {
                    self.frame(vec![Event::PointerMoved(p)]);
                    let event = |pressed| Event::PointerButton {
                        pos: p,
                        button,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    self.frame(vec![event(true)]);
                    return self.frame(vec![event(false)]);
                }
                std::thread::sleep(Duration::from_millis(6));
            }
            panic!("missing {name}: {}", self.view.error)
        }
        fn add(&mut self, name: &str) {
            let l = self.t.quests();
            if name == l.chapter || name == l.group {
                self.control(l.book);
                self.click(name);
                self.control(l.accept);
            } else if name == l.quest {
                self.option(&format!("+ {name}"))
            } else {
                self.click(&format!("+ {name}"))
            }
        }
        fn mixed_selection(&mut self, chapter: &str) {
            let l = self.t.quests();
            let c = self
                .view
                .doc
                .as_mut()
                .unwrap()
                .chapters
                .get_mut(chapter)
                .unwrap();
            c.quest_links.push(QuestLink {
                id: "00000000000000BA".into(),
                linked_quest: c.quests[0].id.clone(),
                x: -1.,
                ..Default::default()
            });
            c.images[0].dependency = c.quests[1].id.clone();
            self.frame(vec![]);
            self.frame(vec![]);
            let center = self.view.rects.unwrap().1.center();
            self.drag(center - vec2(102., 38.), center + vec2(104., 98.));
            assert_eq!(self.view.editor.camera.count(), 4);
            for expected in [3, 4] {
                self.frame(vec![Event::PointerMoved(center)]);
                for pressed in [true, false] {
                    self.input(
                        vec![Event::PointerButton {
                            pos: center,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::SHIFT,
                        }],
                        Modifiers::SHIFT,
                    );
                }
                assert_eq!(self.view.editor.camera.count(), expected);
            }
            self.key(Key::Escape);
            assert_eq!(self.view.editor.camera.count(), 0);
            for pressed in [true, false] {
                self.input(
                    vec![Event::Key {
                        key: Key::A,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::CTRL,
                    }],
                    Modifiers::CTRL,
                );
            }
            assert_eq!(self.view.editor.camera.count(), 4);
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton {
                    pos: center,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.click(l.duplicate_group);
            let doc = self.view.doc.as_ref().unwrap();
            let c = &doc.chapters[chapter];
            assert_eq!(
                (c.quests.len(), c.quest_links.len(), c.images.len()),
                (4, 2, 2)
            );
            let copy = &c.quests[2];
            assert_eq!(c.quests[3].dependencies, vec![copy.id.clone()]);
            assert_eq!(c.quest_links[1].linked_quest, copy.id);
            assert_eq!(c.images[1].dependency, c.quests[3].id);
            assert_ne!(copy.tasks[0].id, c.quests[0].tasks[0].id);
            assert!(forms::description(copy, &doc.lang, "en_us").contains("Hello"));
            assert!(doc.validate().is_empty());
            self.frame(vec![]);
            self.key(Key::Delete);
            let c = &self.view.doc.as_ref().unwrap().chapters[chapter];
            assert_eq!(
                (c.quests.len(), c.quest_links.len(), c.images.len()),
                (2, 1, 1)
            );
        }
    }
    fn test_screen(game: &std::path::Path, t: &'static Text) -> Screen {
        let s = Screen {
            ctx: Context::default(),
            registry: Default::default(),
            recipe: Default::default(),
            view: Default::default(),
            t,
            size: vec2(1200., 740.),
            assets: Source {
                game: game.into(),
                client: None,
                asset_sources: Default::default(),
            },
        };
        design::apply_theme(&s.ctx, false);
        s
    }
    #[test]
    fn project_locales_and_untranslated_count() -> io::Result<()> {
        for language in [Language::Russian, Language::English] {
            let tmp = tempfile::tempdir()?;
            let game = tmp.path();
            let t = language.text();
            let l = t.quests();
            let mut s = test_screen(game, t);
            s.click(l.create);
            let chapter = s.view.editor.chapter.clone();
            let key = format!(
                "chapter.{}.title",
                s.view.doc.as_ref().unwrap().chapters[&chapter].id
            );
            let [_, missing, add] = t.pack_language();
            let check = |s: &mut Screen, locale: &str, n: usize| {
                let out = s.frame(vec![]);
                let doc = s.view.doc.as_ref().unwrap();
                assert_eq!(doc.settings.active_locale, locale);
                assert_eq!(s.view.editor.locale, locale);
                assert_eq!(doc.missing(locale), n);
                let caption = format!("{missing} {n}");
                assert!(
                    out.shapes.iter().any(|c| match &c.shape {
                        Shape::Text(x) =>
                            x.galley.text() == caption
                                && c.clip_rect
                                    .contains_rect(Rect::from_min_size(x.pos, x.galley.size())),
                        _ => false,
                    }),
                    "missing or clipped {caption}"
                );
            };
            check(&mut s, "ru_ru", 0);
            s.click("+");
            s.click("de_de");
            check(&mut s, "de_de", 1);
            s.view
                .doc
                .as_mut()
                .unwrap()
                .set_translation("de_de", &key, V::String("Anfang".into()));
            check(&mut s, "de_de", 0);
            s.click("+");
            s.frame(vec![]);
            s.frame(vec![]);
            s.click("xx_yy");
            s.frame(vec![Event::Text("NL_NL".into())]);
            s.click(add);
            check(&mut s, "nl_nl", 1);
            s.view
                .doc
                .as_mut()
                .unwrap()
                .set_translation("nl_nl", &key, V::String("Begin".into()));
            s.click("en_us");
            check(&mut s, "en_us", 1);
            s.view
                .doc
                .as_mut()
                .unwrap()
                .set_translation("en_us", &key, V::String("Start".into()));
            s.click("ru_ru");
            check(&mut s, "ru_ru", 0);
            s.click("de_de");
            check(&mut s, "de_de", 0);
            assert!(!game.join("config").exists());
            s.control(l.save);
            for _ in 0..250 {
                s.frame(vec![]);
                if s.view.saved {
                    break;
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            assert!(s.view.saved, "{}", s.view.error);
            let saved = FtbQuests::load(game, VersionProfile::default())?;
            for (code, value) in [
                ("ru_ru", format!("{} 1", l.chapter)),
                ("en_us", "Start".into()),
                ("de_de", "Anfang".into()),
                ("nl_nl", "Begin".into()),
            ] {
                assert!(saved.settings.locales.iter().any(|v| v == code));
                assert_eq!(saved.translation(code, &key), Some(&V::String(value)));
                assert_eq!(saved.missing(code), 0);
                assert!(
                    game.join(format!("config/ftbquests/quests/lang/{code}.snbt"))
                        .is_file()
                );
            }
            for code in ["fr_fr", "es_es", "pt_br", "ja_jp", "ko_kr", "it_it"] {
                s.view.doc.as_mut().unwrap().settings.include(code);
            }
            s.frame(vec![]);
            s.frame(vec![]);
            s.click("+");
            s.click("zh_cn");
            check(&mut s, "zh_cn", 1);
            for _ in 0..40 {
                s.frame(vec![]);
            }
            let out = s.frame(vec![]);
            assert!(
                out.shapes.iter().any(|c| match &c.shape {
                    Shape::Text(x) =>
                        x.galley.text() == "zh_cn"
                            && c.clip_rect
                                .contains_rect(Rect::from_min_size(x.pos, x.galley.size())),
                    _ => false,
                }),
                "new active locale not scrolled into view"
            );
        }
        Ok(())
    }
    #[test]
    fn quest_breadcrumb_closes_loaded_editor() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        for lang in [Language::Russian, Language::English] {
            let t = lang.text();
            let mut s = test_screen(tmp.path(), t);
            s.view.open = true;
            s.click(t.quests().create);
            s.frame(vec![]);
            assert!(s.view.open);
            crate::ui::mc_theme::request_back(&s.ctx);
            s.frame(vec![]);
            assert!(!s.view.open);
        }
        Ok(())
    }
    #[test]
    fn chapter_menu_and_grid_creation() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let t = Language::English.text();
        let l = t.quests();
        let mut s = test_screen(tmp.path(), t);
        s.click(l.create);
        s.add(l.chapter);
        let key = s.view.editor.chapter.clone();
        let id = s.view.doc.as_ref().unwrap().chapters[&key].id.clone();
        s.press_label(l.chapter, PointerButton::Secondary);
        let out = s.press_label(l.copy_id, PointerButton::Primary);
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c,OutputCommand::CopyText(text) if text==&id))
        );
        s.press_label(l.chapter, PointerButton::Secondary);
        s.click(l.up);
        assert_eq!(s.view.doc.as_ref().unwrap().chapters[&key].order_index, 0);
        s.press_label(l.chapter, PointerButton::Secondary);
        s.click(l.down);
        assert_eq!(s.view.doc.as_ref().unwrap().chapters[&key].order_index, 1);
        s.press_label(l.chapter, PointerButton::Secondary);
        s.click(l.delete_chapter);
        assert!(s.view.doc.as_ref().unwrap().chapters.contains_key(&key));
        s.click(l.confirm);
        assert!(!s.view.doc.as_ref().unwrap().chapters.contains_key(&key));
        s.frame(vec![]);
        let pos = s.view.rects.unwrap().1.center() + vec2(64., -64.);
        s.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            s.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        for _ in 0..6 {
            s.frame(vec![]);
        }
        s.click(l.energy);
        let doc = s.view.doc.as_ref().unwrap();
        let q = &doc.chapters[&s.view.editor.chapter].quests[0];
        assert_eq!((q.x, q.y), (1., -1.));
        assert_eq!(q.tasks[0].kind, TaskKind::Energy);
        assert_eq!(s.view.editor.dialog, Dialog::Quest(q.id.clone()));
        assert!(!tmp.path().join("config").exists());
        Ok(())
    }
    #[test]
    fn editor_ru_en_roundtrip() -> io::Result<()> {
        for lang in [Language::Russian, Language::English] {
            for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
                let tmp = tempfile::tempdir()?;
                let game = tmp.path();
                crate::astages::StageProject {
                    stages: vec![crate::astages::StageDef {
                        id: "gate".into(),
                        ..Default::default()
                    }],
                }
                .save(game)?;
                let dump = game.join(".modklin/dump");
                std::fs::create_dir_all(dump.join("ftbquests_assets"))?;
                image::RgbaImage::new(16, 16)
                    .save(dump.join("ftbquests_assets/node.png"))
                    .unwrap();
                std::fs::write(
                    dump.join("ftbquests_ui.json"),
                    r##"{
"ftb_quests_present":true,
"theme_defaults":{"quest_view_background":"#123456","background":"#143658"},
"shapes":{"circle":{"background":"ftbquests_assets/node.png"},"custom":{"outline":"ftbquests_assets/node.png"}},
"missing_textures":["demo:textures/missing.png"]
}"##,
                )?;
                let t = lang.text();
                let l = t.quests();
                let ctx = Context::default();
                ctx.enable_accesskit();
                design::apply_theme(&ctx, false);
                let mut registry = Registry::default();
                let mut recipe = RecipeView::default();
                for id in ["minecraft:apple", "minecraft:stick"] {
                    registry.entries.push(crate::registry::Entry {
                        id: id.into(),
                        kind: crate::registry::Kind::Item,
                        tag_registry: None,
                        source: "minecraft".into(),
                        names: Default::default(),
                    });
                    recipe.textures.insert(id.into(), None);
                }
                registry.picker_order = std::array::from_fn(|_| vec![0, 1]);
                let mut s = Screen {
                    registry,
                    ctx,
                    t,
                    size,
                    view: Default::default(),
                    recipe,
                    assets: Source {
                        game: game.into(),
                        client: None,
                        asset_sources: Default::default(),
                    },
                };
                s.click("en_us");
                assert_eq!(s.view.doc.as_ref().unwrap().settings.active_locale, "en_us");
                s.control(l.chapters);
                assert!(s.view.editor.folded);
                s.frame(vec![]);
                let (left, center, _) = s.view.rects.unwrap();
                assert_eq!(left.width(), 20.);
                s.click_at(left.center());
                assert!(!s.view.editor.folded);
                s.frame(vec![]);
                assert!(s.view.rects.unwrap().1.width() < center.width());
                assert_eq!(s.view.editor.locale, "en_us");
                s.click("ru_ru");
                assert_eq!(s.view.editor.locale, "ru_ru");
                s.click(l.create);
                assert!(s.view.editor.assets.enabled);
                assert!(s.view.editor.assets.shapes.contains_key("custom"));
                s.option(l.modklin_theme);
                assert!(!s.view.editor.assets.enabled);
                s.option(l.ftb_theme);
                assert!(s.view.editor.assets.enabled);
                s.add(l.group);
                s.add(l.chapter);
                let grouped = s.view.editor.chapter.clone();
                let doc = s.view.doc.as_ref().unwrap();
                let gid = doc.groups.chapter_groups[0].id.clone();
                assert_eq!(doc.chapters[&grouped].group, gid);
                // Keep the preceding add button outside egui's multi-click interval.
                for _ in 0..30 {
                    s.frame(vec![]);
                }
                s.click(l.group);
                assert!(s.view.editor.collapsed.contains(&gid));
                s.click(l.group);
                assert!(!s.view.editor.collapsed.contains(&gid));
                assert!(s.view.editor.renaming.is_some());
                s.frame(vec![]);
                s.key(Key::Escape);
                assert!(s.view.editor.renaming.is_none());
                for _ in 0..30 {
                    s.frame(vec![]);
                }
                s.click(l.group);
                s.click(l.group);
                s.frame(vec![]);
                s.frame(vec![Event::Text("123".into())]);
                s.key(Key::Enter);
                assert!(s.view.editor.renaming.is_none());
                let doc = s.view.doc.as_ref().unwrap();
                let title = label(
                    &doc.lang,
                    &s.view.editor.locale,
                    "chapter_group",
                    &gid,
                    &doc.groups.chapter_groups[0].title,
                );
                assert!(title.contains("123"), "{title}");
                assert!(!game.join("config").exists());
                s.add(l.quest);
                s.add(l.quest);

                s.frame(vec![]);
                let center = s.view.rects.unwrap().1.center();
                s.drag(center - vec2(40., 40.), center + vec2(99., 42.));
                assert_eq!(s.view.editor.camera.count(), 2);
                s.drag(center, center + vec2(33., 65.));
                let chapter = s.view.editor.chapter.clone();
                let c = &s.view.doc.as_ref().unwrap().chapters[&chapter];
                assert_eq!(
                    c.quests.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>(),
                    vec![(0.5, 1.), (1.5, 1.)]
                );
                s.key(Key::Delete);
                assert!(
                    s.view.doc.as_ref().unwrap().chapters[&chapter]
                        .quests
                        .is_empty()
                );
                s.add(l.quest);
                s.add(l.quest);
                let sprite = "ftbquests:textures/shapes/circle/background.png";
                for _ in 0..100 {
                    s.frame(vec![]);
                    if s.view.editor.textures.contains_key(sprite) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
                let id = s.view.editor.textures[sprite].as_ref().unwrap().id();
                assert!(
                    s.frame(vec![])
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape,Shape::Mesh(m) if m.texture_id==id))
                );
                s.option(l.connect);
                s.frame(vec![]);
                let center = s.view.rects.unwrap().1.center();
                s.click_at(center);
                s.click_at(center + vec2(64., 0.));
                let chapter = s.view.editor.chapter.clone();
                let quests = &s.view.doc.as_ref().unwrap().chapters[&chapter].quests;
                assert_eq!(quests[1].dependencies, vec![quests[0].id.clone()]);
                let key = quests[0].id.clone();
                s.option(l.connect);
                s.frame(vec![]);
                assert!(!s.view.editor.camera.linking);
                for _ in 0..30 {
                    s.frame(vec![]);
                }
                let point = s.view.rects.unwrap().1.center();
                s.click_at(point);
                s.click_at(point);
                assert_eq!(s.view.editor.dialog, Dialog::Quest(key.clone()));
                // Wait for the window's fade-in before comparing exact theme colors.
                for _ in 0..20 {
                    s.frame(vec![]);
                }
                let themed_window = |out: FullOutput| {
                    out.shapes.iter().any(
                    |s| matches!(&s.shape,Shape::Rect(r) if r.fill==Color32::from_rgb(18,52,86))
                )
                };
                assert!(themed_window(s.frame(vec![])));
                let before = s.view.editor.layout.as_ref().unwrap().bounds;
                let grip = before.center_top() + vec2(0., 8.);
                s.drag(grip, grip + vec2(36., 0.));
                let after = s.view.editor.layout.as_ref().unwrap().bounds;
                assert!(
                    (after.left() - before.left() - 36.).abs() < 2.,
                    "{before:?} -> {after:?}"
                );
                assert_eq!(before.size(), after.size());
                s.option(l.modklin_theme);
                assert!(!themed_window(s.frame(vec![])));
                s.option(l.ftb_theme);
                assert!(themed_window(s.frame(vec![])));
                let layout = s.view.editor.layout.as_ref().unwrap();
                assert!(
                    layout.bounds.width() > 640. && layout.bounds.width() < 760.,
                    "{:?}",
                    layout.bounds
                );
                assert_eq!(layout.description.width(), layout.bounds.width());
                assert!(
                    (0.44..0.51).contains(&(layout.description.height() / layout.bounds.height()))
                );
                assert!(
                    layout.add_task.x < layout.bounds.center().x
                        && layout.add_reward.x > layout.bounds.center().x
                );
                s.click_at(layout.add_reward);
                s.click(l.item);
                s.frame(vec![]);
                s.click_at(s.view.editor.layout.as_ref().unwrap().add_task);
                s.click(l.item);
                let doc = s.view.doc.as_mut().unwrap();
                let q = &mut doc.chapters.get_mut(&chapter).unwrap().quests[0];
                assert_eq!(q.tasks.len(), 1);
                assert_eq!(q.rewards.len(), 1);
                let task = q.tasks[0].id.clone();
                let reward = q.rewards[0].id.clone();
                for (id, item) in [(task, "minecraft:apple"), (reward, "minecraft:stick")] {
                    s.frame(vec![]);
                    s.frame(vec![]);
                    let layout = s.view.editor.layout.as_ref().unwrap();
                    let (tile, pos) = if item == "minecraft:apple" {
                        (forms::Tile::Task(0), layout.first_task.unwrap())
                    } else {
                        (forms::Tile::Reward(0), layout.first_reward.unwrap())
                    };
                    s.click_at(pos);
                    assert_eq!(s.view.editor.tile, Some(tile));
                    let out = s.frame(vec![]);
                    let slot = crate::item_picker::item_position(&out, l.item).unwrap();
                    s.click_at(slot);
                    assert_eq!(s.view.editor.target, Some(Target::Item(id)));
                    s.frame(vec![]);
                    assert!(s.view.rects.unwrap().2.is_some());
                    let output = s.frame(vec![]);
                    let p = crate::item_picker::item_position(&output, item).unwrap();
                    assert!(s.view.rects.unwrap().2.unwrap().contains(p));
                    s.click_at(p);
                    assert!(!s.view.editor.picker);
                }
                for _ in 0..6 {
                    s.frame(vec![]);
                }
                s.click(&format!("     {}     ", l.edit));
                for (locale, text) in [("ru_ru", "&aПривет"), ("en_us", "&aHello")] {
                    s.frame(vec![]);
                    s.frame(vec![]);
                    s.click(if locale == "ru_ru" { "RU" } else { "EN" });
                    assert_eq!(s.view.editor.locale, locale);
                    s.click("&a");
                    s.frame(vec![Event::Text(text[2..].to_string())]);
                    s.add(l.pagebreak);
                    let out = s.frame(vec![Event::Text("2".into())]);
                    let desc = forms::description(
                        &s.view.doc.as_ref().unwrap().chapters[&chapter].quests[0],
                        &s.view.doc.as_ref().unwrap().lang,
                        locale,
                    );
                    assert_eq!(desc, format!("{text}\n{{@pagebreak}}\n2"));
                    assert!(out.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(x) if x.galley.text().contains(&text[2..])&&x.galley.job.sections.iter().any(|s|s.format.color==Color32::from_rgb(85,255,85)))));
                }
                s.frame(vec![]);
                s.click_at(s.view.editor.layout.as_ref().unwrap().add_reward);
                s.click(t.stages().preset);
                s.click(t.stages().revoke);
                s.click(t.stages().quiet);
                s.click(t.stages().raw);
                let reward = &s.view.doc.as_ref().unwrap().chapters[&chapter].quests[0].rewards[1];
                assert_eq!(reward.command, "astages remove @s gate false false false");
                assert_eq!(reward.permission_level, Some(2));
                s.view.editor.edit(Dialog::None);
                let file = game.join("demo.png");
                image::RgbaImage::new(4, 4).save(&file).unwrap();
                let path = import_png(game, &file, "sky", Profile::V2101)?;
                s.view.editor.imported(
                    s.view.doc.as_mut().unwrap(),
                    Target::Insert([2., 2.]),
                    path.clone(),
                );
                assert!(texture(game, &path).is_some());
                s.mixed_selection(&chapter);
                s.frame(vec![]);
                s.control(l.tables);
                s.add(l.table);
                s.add(l.reward);
                s.click(l.item);
                s.control(l.save);
                for _ in 0..150 {
                    s.frame(vec![]);
                    if s.view.saved {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(4))
                }
                assert!(s.view.saved, "{}", s.view.error);
                s.view.editor.tables = false;
                s.view.doc.as_mut().unwrap().chapters.clear();
                let output = s.frame(vec![]);
                assert!(
                    output.shapes.iter().any(
                        |s| matches!(&s.shape,Shape::Text(t) if t.galley.text()==l.no_chapters)
                    )
                );
                s.click(l.first_chapter);
                assert_eq!(s.view.doc.as_ref().unwrap().chapters.len(), 1);
                let doc = FtbQuests::load(game, VersionProfile::default())?;
                let c = &doc.chapters[&chapter];
                let q = &c.quests[0];
                assert_eq!(q.tasks[0].item.as_ref().unwrap().id, "minecraft:apple");
                assert_eq!(q.rewards[0].item.as_ref().unwrap().id, "minecraft:stick");
                assert_eq!(
                    q.rewards[1].command,
                    "astages remove @s gate false false false"
                );
                assert_eq!(c.quests[1].dependencies, vec![key]);
                assert_eq!(c.images[0].image, path);
                assert_eq!(doc.reward_tables.values().next().unwrap().rewards.len(), 1);
                for (locale, text) in [("ru_ru", "&aПривет"), ("en_us", "&aHello")] {
                    assert!(forms::description(q, &doc.lang, locale).starts_with(text))
                }
            }
        }
        Ok(())
    }
}
