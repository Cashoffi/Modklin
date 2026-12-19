use crate::ui::mc_theme::mc_button;
use crate::{
    config_files as files,
    config_text::{Command, Editor},
    locale::Text,
    project::Project,
    recipe_assets, recipe_view, registry,
    registry_view::RegistryView,
};
use eframe::egui::*;
use std::collections::BTreeSet;
use std::io;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum Update {
    External,
    RecipeExported,
    Tree(files::Listing),
    Open(String, files::Document, Option<usize>),
    Save(String, files::Document),
    Folder(String),
    Search(files::Search),
    ModTree(String, files::Listing),
    Archive(String, files::Document),
    Registry(registry::Registry),
    RecipeSaved(String, files::Document),
}

const MAX_TABS: usize = 16;

#[derive(Default, PartialEq)]
enum BrowserTab {
    #[default]
    Files,
    Registry,
    Search,
}

enum ModAction {
    List(String),
    Open(String, String),
}

fn format_badge(name: &str, dark: bool) -> Option<(String, Color32, Color32)> {
    let (_, extension) = name.rsplit_once('.')?;
    if extension.is_empty()
        || extension.len() > 10
        || !extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return None;
    }
    let extension = extension.to_ascii_lowercase();
    let (label, light, dark_colors) = match extension.as_str() {
        "toml" => (
            "TOML",
            [0x79, 0x45, 0x16, 0xfa, 0xe9, 0xd7],
            [0xf8, 0xba, 0x84, 0x41, 0x2d, 0x24],
        ),
        "json" | "json5" | "mcmeta" => (
            "",
            [0x2c, 0x63, 0x3c, 0xdf, 0xf0, 0xe2],
            [0xaa, 0xd6, 0xa0, 0x2b, 0x3c, 0x2c],
        ),
        "yaml" | "yml" => (
            "YAML",
            [0x59, 0x41, 0x86, 0xee, 0xe6, 0xf9],
            [0xcb, 0xb5, 0xf3, 0x3a, 0x31, 0x4c],
        ),
        "cfg" | "ini" => (
            "",
            [0x1e, 0x60, 0x64, 0xdc, 0xef, 0xee],
            [0x97, 0xd7, 0xd2, 0x26, 0x3b, 0x3b],
        ),
        "properties" => (
            "PROP",
            [0x2b, 0x57, 0x85, 0xe2, 0xed, 0xfa],
            [0xa1, 0xc8, 0xf4, 0x2a, 0x39, 0x4c],
        ),
        "js" | "ts" | "zs" => (
            "",
            [0x6a, 0x53, 0x0c, 0xf5, 0xed, 0xce],
            [0xe8, 0xd0, 0x87, 0x40, 0x37, 0x20],
        ),
        _ => (
            "",
            [0x51, 0x52, 0x60, 0xe9, 0xe8, 0xef],
            [0xbe, 0xbf, 0xca, 0x33, 0x33, 0x3b],
        ),
    };
    let label = if label.is_empty() {
        extension.to_ascii_uppercase()
    } else {
        label.to_owned()
    };
    let [r, g, b, bg_r, bg_g, bg_b] = if dark { dark_colors } else { light };
    Some((
        label,
        Color32::from_rgb(r, g, b),
        Color32::from_rgb(bg_r, bg_g, bg_b),
    ))
}

fn entry_button(
    ui: &mut Ui,
    name: &str,
    directory: bool,
    expanded: bool,
    selected: bool,
    enabled: bool,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, name)
        });
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let style = ui.style().interact(&response);
        if selected || response.hovered() || response.has_focus() {
            let fill = if selected {
                visuals.widgets.active.weak_bg_fill
            } else {
                visuals.widgets.hovered.weak_bg_fill
            };
            painter.rect_filled(rect, 5, fill);
        }
        if selected {
            painter.rect_filled(
                Rect::from_min_size(rect.left_top() + vec2(0., 4.), vec2(2., rect.height() - 8.)),
                1,
                visuals.selection.stroke.color,
            );
        }
        if response.has_focus() {
            painter.rect_stroke(rect, 5, visuals.selection.stroke, StrokeKind::Inside);
        }

        let mut x = rect.left() + 6.;
        let y = rect.center().y;
        if directory {
            let origin = pos2(x, y);
            let stroke = Stroke::new(1.1_f32, style.text_color());
            let points = if expanded {
                [vec2(0., -2.), vec2(2.5, 0.5), vec2(5., -2.)]
            } else {
                [vec2(1., -3.), vec2(3.5, -0.5), vec2(1., 2.)]
            };
            painter.add(Shape::line(
                points.map(|point| origin + point).to_vec(),
                stroke,
            ));
            let folder = Rect::from_min_size(origin + vec2(8., -3.), vec2(10., 7.));
            painter.rect_stroke(folder, 1, stroke, StrokeKind::Inside);
            painter.line_segment(
                [folder.left_top(), folder.left_top() + vec2(4., -1.)],
                stroke,
            );
            x += 24.;
        } else if let Some((label, foreground, background)) = format_badge(name, visuals.dark_mode)
        {
            let type_galley = painter.layout_no_wrap(label, FontId::monospace(10.), foreground);
            let badge = Rect::from_min_size(pos2(x, y - 7.5), vec2(type_galley.size().x + 8., 15.));
            painter.rect_filled(badge, 3, background);
            painter.galley(
                badge.center() - type_galley.size() * 0.5,
                type_galley,
                foreground,
            );
            x = badge.right() + 6.;
        }

        let color = style.text_color();
        let mut label =
            text::LayoutJob::simple_singleline(name.to_owned(), FontId::proportional(13.), color);
        label.wrap.max_width = (rect.right() - x - 5.).max(0.);
        label.wrap.max_rows = 1;
        label.wrap.break_anywhere = true;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(label));
        painter.galley(pos2(x, y - galley.size().y * 0.5), galley, color);
        response
    })
    .inner
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolScreen {
    WorldRules,
    StarterKit,
    Trades,
    Patchouli,
    Advancements,
}

#[derive(Clone, Copy)]
pub(crate) enum Tool {
    Recipes,
    Unifier,
    Singularities,
    Startup,
    Viewer,
    Tags,
    Worldgen,
    Quests,
    Stages,
    Loot,
    Dialog(ToolScreen),
}

fn tool_card(ui: &mut Ui, t: &Text, tool: Tool, title: &str, width: f32) -> Response {
    use crate::ui::mc_theme as mc;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 70.), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), title));
    let desc = t.tool_description(tool);
    let p = ui.painter();
    mc::button_face(p, rect, &response, mc::BG_CARD, false);
    if response.hovered() {
        p.rect_stroke(
            rect,
            0,
            Stroke::new(2_f32, Color32::WHITE),
            StrokeKind::Inside,
        );
    }
    let slot = Rect::from_center_size(rect.left_center() + vec2(34., 0.), Vec2::splat(46.));
    mc::mc_slot(p, slot, false, false);
    crate::design::paint_tool(p, slot, tool);
    let x = slot.right() + 11.;
    let space = rect.right() - x - 9.;
    let mut clipped = false;
    for (text, dy, size, color) in [
        (title, -11., 16., Color32::WHITE),
        (desc, 11., 13., Color32::from_gray(202)),
    ] {
        let mut job =
            text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
        job.wrap.max_width = space.max(1.);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        clipped |= galley.elided;
        p.galley(
            pos2(x, rect.center().y + dy - galley.size().y / 2.),
            galley,
            color,
        );
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if clipped {
        response.on_hover_text(format!("{title}\n{desc}"))
    } else {
        response
    }
}
pub fn tool_header(ui: &mut Ui, t: &Text, title: &str, dirty: bool, enabled: bool) -> (bool, bool) {
    editor_header(ui, t, title, dirty, enabled, t.lt_save)
}

pub fn panel_frame(ui: &Ui) -> Frame {
    crate::ui::mc_theme::mc_panel_frame(ui)
        .fill(crate::ui::mc_theme::BG_PANEL)
        .stroke(Stroke::new(1_f32, crate::design::BORDER_DARK))
        .inner_margin(9)
        .corner_radius(3)
}

pub fn pane(ui: &mut Ui, id: impl std::hash::Hash, rect: Rect) -> Ui {
    framed_pane(ui, id, rect, panel_frame(ui))
}
pub fn framed_pane(ui: &mut Ui, id: impl std::hash::Hash, rect: Rect, frame: Frame) -> Ui {
    let inner = rect.shrink(10.);
    ui.painter().add(frame.paint(inner));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    child.shrink_clip_rect(rect.shrink(2.));
    child
}

pub fn column(ui: &mut Ui, width: f32, height: f32, draw: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut child = pane(ui, ui.next_auto_id(), rect);
    draw(&mut child);
}

pub fn list_layout(ui: &mut Ui, t: &Text, empty: bool, action: &str) -> (Ui, Ui, bool) {
    let area = ui.available_rect_before_wrap();
    let split = area.left() + (area.width() * 0.23).clamp(280., 320.);
    let left = pane(ui, "list", area.with_max_x(split));
    let mut right = pane(ui, "editor", area.with_min_x(split + 10.));
    let mut add = false;
    if empty {
        empty_card(&mut right, 120., |ui| {
            ui.add_space(6.);
            ui.label(t.editor_empty());
            ui.add_space(8.);
            add = ui.add(mc_button(action).emerald()).clicked();
        });
    }
    ui.advance_cursor_after_rect(area);
    (left, right, add)
}

pub fn empty_card(ui: &mut Ui, height: f32, draw: impl FnOnce(&mut Ui)) {
    let area = ui.available_rect_before_wrap();
    let size = vec2(area.width().min(414.), height.min(area.height()));
    let frame = panel_frame(ui).fill(crate::design::BG_CARD);
    let mut card = framed_pane(
        ui,
        "empty",
        Rect::from_center_size(area.center(), size),
        frame,
    );
    card.vertical_centered(draw);
}

pub fn search(ui: &mut Ui, hint: &str) -> String {
    let key = ui.id().with("list_filter");
    let mut query = ui.data_mut(|d| d.get_temp::<String>(key).unwrap_or_default());
    if ui
        .add(
            TextEdit::singleline(&mut query)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        ui.data_mut(|d| d.insert_temp(key, query.clone()));
    }
    query.trim().to_lowercase()
}

pub fn editor_header(
    ui: &mut Ui,
    t: &Text,
    title: &str,
    dirty: bool,
    enabled: bool,
    label: &str,
) -> (bool, bool) {
    editor_header_with_actions(ui, t, title, dirty, enabled, label, |_| {})
}
pub fn editor_header_with_actions(
    ui: &mut Ui,
    t: &Text,
    title: &str,
    dirty: bool,
    enabled: bool,
    label: &str,
    actions: impl FnOnce(&mut Ui),
) -> (bool, bool) {
    let mut back = false;
    let mut save = false;
    let offset = (ui.clip_rect().left() - ui.next_widget_position().x).max(0.);
    let width = ui.available_width().min(ui.clip_rect().width());
    ui.allocate_ui_with_layout(
        vec2(width + offset, 32.),
        Layout::left_to_right(Align::Center),
        |ui| {
            if offset > 0. {
                ui.add_space(offset);
            }
            back = crate::ui::mc_theme::back(ui, t, true);
            ui.heading(title);
            if dirty {
                ui.colored_label(ui.visuals().warn_fg_color, t.config_unsaved);
                actions(ui);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save = ui
                    .add_enabled(
                        enabled,
                        crate::ui::mc_theme::mc_button(label)
                            .emerald()
                            .min_size(vec2(110., 32.)),
                    )
                    .clicked();
            });
        },
    );
    ui.separator();
    (back, save)
}

pub enum DialogAction {
    Close,
    EnsureRegistry,
    Saved,
}

#[derive(Default)]
pub struct ConfigEditor {
    profile_edit: Option<(
        String,
        crate::mc_version_profile::ModLoader,
        crate::mc_version_profile::ScriptBackend,
    )>,
    profile_error: Option<String>,
    screen: Option<ToolScreen>,
    rules: crate::world_rules_view::WorldRulesView,
    starter_kit: crate::starter_kit_view::StarterKitView,
    trades: crate::trade_view::TradeView,
    patchouli: crate::patchouli_view::PatchouliView,
    advancements: crate::advancements_view::AdvancementsView,
    tree: Option<files::Listing>,
    pending: Option<Receiver<io::Result<Update>>>,
    error: Option<io::Error>,
    saved: bool,
    tabs: Vec<Editor>,
    active: usize,
    close_confirmation: Option<usize>,
    tab_limit: bool,
    mods_visible: bool,
    mod_path: Option<String>,
    mod_picker_query: String,
    mod_tree: Option<files::Listing>,
    mod_filter: String,
    mod_expanded: BTreeSet<String>,
    expanded: BTreeSet<String>,
    folder: Option<String>,
    file_filter: String,
    browser_tab: BrowserTab,
    registry: RegistryView,
    pub recipe_view: recipe_view::RecipeView,
    pub external_editor: std::path::PathBuf,
    pub tags: recipe_view::tag_view::TagView,
    pub loot: recipe_view::loot_rules_view::LootView,
    pub worldgen: recipe_view::worldgen_rules_view::WorldgenView,
    pub stages: recipe_view::astages_view::StageView,
    unifier: recipe_view::unifier_view::UnifierView,
    singularities: recipe_view::singularities_view::SingularitiesView,
    startup: recipe_view::startup_content_view::View,
    viewer: recipe_view::viewer_tooltips_view::ViewerView,
    pub quests: recipe_view::ftb_quests_view::QuestView,
    recipe_visible: bool,
    recipe_registry_requested: bool,
    syncing_recipes: bool,
    search_query: String,
    case_sensitive: bool,
    results: Option<files::Search>,
    create: Option<bool>,
    name: String,
    reload: bool,
}

impl ConfigEditor {
    pub fn load_dump(&mut self, game: std::path::PathBuf) {
        self.recipe_view.load_dump(game);
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn dirty(&self) -> bool {
        self.tabs.iter().any(Editor::dirty)
    }

    fn spawn(&mut self, ctx: &Context, task: impl FnOnce() -> io::Result<Update> + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.pending = Some(receiver);
        self.error = None;
        self.tab_limit = false;
        self.saved = false;
        std::thread::spawn(move || {
            let _ = sender.send(task());
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(io::Error::other("config worker stopped")),
            Err(TryRecvError::Empty) => return,
        };
        self.pending = None;
        if std::mem::take(&mut self.syncing_recipes) && result.is_err() {
            self.recipe_view.reload_saved_entries();
        }
        match result {
            Err(error) => self.error = Some(error),
            Ok(Update::Registry(index)) => {
                self.registry.index = Some(index);
                self.recipe_view.reset_catalog();
            }
            Ok(Update::RecipeSaved(path, doc)) => {
                self.select_parent(&path);
                if self.tabs.len() < MAX_TABS && self.tabs.iter().all(|editor| editor.path != path)
                {
                    self.open_tab(Editor::new(path, Some(doc), None, false));
                }
                self.saved = true;
                self.reload = true;
                self.results = None;
            }
            Ok(Update::RecipeExported) => self.saved = true,
            Ok(Update::Tree(tree)) => {
                if self.folder.is_none()
                    && tree
                        .entries
                        .iter()
                        .any(|entry| entry.path == "config" && entry.directory)
                {
                    self.folder = Some("config".into());
                    self.expanded.insert("config".into());
                }
                self.tree = Some(tree);
            }
            Ok(Update::Open(path, doc, line)) => {
                self.select_parent(&path);
                self.open_tab(Editor::new(path, Some(doc), line, false));
            }
            Ok(Update::External) => {}
            Ok(Update::Save(path, doc)) => {
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) {
                    tab.original = Some(doc);
                }
                self.saved = true;
                self.reload = true;
                self.results = None;
            }
            Ok(Update::Folder(path)) => {
                self.select_parent(&path);
                self.expanded.insert(path.clone());
                self.folder = Some(path);
                self.reload = true;
            }
            Ok(Update::Search(results)) => self.results = Some(results),
            Ok(Update::ModTree(path, tree)) => {
                self.mod_path = Some(path);
                self.mod_tree = Some(tree);
                self.mod_expanded.clear();
            }
            Ok(Update::Archive(path, doc)) => {
                self.open_tab(Editor::new(path, Some(doc), None, true))
            }
        }
    }

    fn select_parent(&mut self, path: &str) {
        self.folder = path.rsplit_once('/').map(|(parent, _)| parent.into());
        for (index, _) in path.match_indices('/') {
            self.expanded.insert(path[..index].into());
        }
    }

    fn open_tab(&mut self, editor: Editor) {
        self.active = self.tabs.len();
        self.tabs.push(editor);
    }

    fn close_tab(&mut self, index: usize) {
        self.tabs.remove(index);
        self.tab_limit = false;
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
    }

    fn show_tabs(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        writable: bool,
        busy: bool,
        root: &std::path::Path,
    ) {
        ui.set_width(ui.available_width());
        let mut close = None;
        ScrollArea::horizontal()
            .id_salt("config_tabs")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, editor) in self.tabs.iter().enumerate() {
                        let name = editor.path.rsplit('/').next().unwrap_or(&editor.path);
                        let label = if editor.dirty() {
                            format!("* {name}")
                        } else {
                            name.into()
                        };
                        Frame::new()
                            .fill(ui.visuals().faint_bg_color)
                            .inner_margin(Margin::symmetric(3, 2))
                            .corner_radius(5)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            Button::selectable(index == self.active, label),
                                        )
                                        .on_hover_text(&editor.path)
                                        .clicked()
                                    {
                                        self.active = index;
                                        self.saved = false;
                                    }
                                    if ui
                                        .add_enabled(!busy, Button::new("×").small())
                                        .on_hover_text(t.config_close_tab)
                                        .clicked()
                                    {
                                        close = Some(index);
                                    }
                                });
                            });
                    }
                });
            });
        if let Some(index) = close {
            if self.tabs[index].dirty() {
                self.close_confirmation = Some(index);
            } else {
                self.close_tab(index);
            }
        }
        if let Some(index) = self.close_confirmation {
            let modal =
                crate::ui::mc_theme::dialog(Id::new("config_close_tab")).show(ui.ctx(), |ui| {
                    ui.label(t.config_confirm_close);
                    ui.weak(&self.tabs[index].path);
                    ui.horizontal(|ui| {
                        if ui.add(mc_button(t.config_discard).red()).clicked() {
                            self.close_tab(index);
                            self.close_confirmation = None;
                        }
                        if ui.add(mc_button(t.cancel)).clicked() {
                            self.close_confirmation = None;
                        }
                    });
                });
            if modal.should_close() {
                self.close_confirmation = None;
            }
        }
        ui.separator();
        let Some(editor) = self.tabs.get_mut(self.active) else {
            ui.weak(t.config_pick);
            return;
        };
        if !editor.archive && editor.original.is_some() {
            let lang = if t.russian {
                crate::locale::Language::Russian
            } else {
                crate::locale::Language::English
            };
            if ui
                .add_enabled(
                    !busy && !editor.dirty(),
                    Button::new(lang.preferences().external),
                )
                .clicked()
            {
                let path = editor.path.clone();
                let program = self.external_editor.clone();
                let root = root.to_path_buf();
                self.spawn(ui.ctx(), move || {
                    files::open_external(&root, &path, &program)?;
                    Ok(Update::External)
                });
                return;
            }
        }
        match editor.show(ui, t, writable, busy, self.registry.index.as_ref()) {
            Some(Command::Save) => {
                let root = root.to_path_buf();
                let path = editor.path.clone();
                let text = editor.text.clone();
                let original = editor.original.clone();
                self.spawn(ui.ctx(), move || {
                    let doc = files::save(&root, &path, original, text)?;
                    Ok(Update::Save(path, doc))
                });
            }
            Some(Command::Discard) => {
                if let Some(editor) = self.tabs.get_mut(self.active)
                    && let Some(original) = &editor.original
                {
                    editor.text = original.text.clone();
                } else {
                    self.close_tab(self.active);
                }
                self.error = None;
            }
            None => {}
        }
    }

    fn show_mods(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        busy: bool,
    ) -> Option<ModAction> {
        let mut action = None;
        let width = ui.available_width();
        let caption = self.mod_path.as_deref().unwrap_or(t.config_choose_jar);
        let picker = ui
            .add_enabled(
                !busy,
                Button::new(caption).truncate().min_size(vec2(width, 28.)),
            )
            .on_hover_text(caption);
        if picker.clicked() {
            self.mod_picker_query.clear();
        }
        let visible = ui.ctx().content_rect();
        let popup_width = 560_f32.min(visible.width() - 24.);
        let align = if picker.rect.right() >= visible.center().x {
            RectAlign::BOTTOM_END
        } else {
            RectAlign::BOTTOM_START
        };
        Popup::menu(&picker)
            .align(align)
            .width(popup_width)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(popup_width);
                let search = ui.add(
                    TextEdit::singleline(&mut self.mod_picker_query)
                        .hint_text(t.config_find_jar)
                        .desired_width(ui.available_width()),
                );
                if picker.clicked() {
                    search.request_focus();
                }
                let query = self.mod_picker_query.trim().to_lowercase();
                let mut found = false;
                ScrollArea::vertical()
                    .max_height((visible.height() * 0.55).min(380.))
                    .show(ui, |ui| {
                        for file in project
                            .files
                            .iter()
                            .filter(|file| file.path.starts_with("mods/"))
                        {
                            let name = file.path.strip_prefix("mods/").unwrap_or(&file.path);
                            if !name.to_lowercase().contains(&query) {
                                continue;
                            }
                            found = true;
                            if ui
                                .add_enabled(
                                    !busy,
                                    Button::selectable(
                                        self.mod_path.as_ref() == Some(&file.path),
                                        name,
                                    )
                                    .wrap()
                                    .min_size(vec2(ui.available_width(), 26.)),
                                )
                                .on_hover_text(&file.path)
                                .clicked()
                            {
                                action = Some(ModAction::List(file.path.clone()));
                                ui.close();
                            }
                        }
                    });
                if !found {
                    ui.weak(t.no_matches);
                }
            });
        ui.add(
            TextEdit::singleline(&mut self.mod_filter)
                .hint_text(t.config_name_filter)
                .desired_width(width),
        );
        let Some(tree) = &self.mod_tree else {
            return action;
        };
        if tree.limited {
            ui.weak(t.config_limited);
        }
        let filter = self.mod_filter.trim().to_lowercase();
        ScrollArea::vertical()
            .id_salt("config_mod_entries")
            .show(ui, |ui| {
                for entry in &tree.entries {
                    let name = entry.path.rsplit('/').next().unwrap_or(&entry.path);
                    let parents = entry
                        .path
                        .match_indices('/')
                        .map(|(index, _)| &entry.path[..index]);
                    if if filter.is_empty() {
                        !parents
                            .clone()
                            .all(|parent| self.mod_expanded.contains(parent))
                    } else {
                        !entry.path.to_lowercase().contains(&filter)
                    } {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.add_space((parents.count().min(7) * 12) as f32);
                        if entry_button(
                            ui,
                            name,
                            entry.directory,
                            self.mod_expanded.contains(&entry.path),
                            false,
                            !busy,
                        )
                        .on_hover_text(&entry.path)
                        .clicked()
                        {
                            if entry.directory {
                                if !self.mod_expanded.remove(&entry.path) {
                                    self.mod_expanded.insert(entry.path.clone());
                                }
                            } else if let Some(path) = &self.mod_path {
                                action = Some(ModAction::Open(path.clone(), entry.path.clone()));
                            }
                        }
                    });
                }
            });
        action
    }

    fn build_registry(&mut self, ctx: &Context, project: &Project, root: &std::path::Path) {
        let root = root.to_path_buf();
        let source = project.prism_game.as_ref().map(|_| project.source.clone());
        let minecraft = project.minecraft.clone();
        let mods: Vec<_> = project
            .files
            .iter()
            .filter(|file| file.path.starts_with("mods/") && file.enabled == Some(true))
            .map(|file| file.path.clone())
            .collect();
        self.spawn(ctx, move || {
            Ok(Update::Registry(registry::build(
                &root,
                source.as_deref(),
                minecraft.as_deref(),
                &mods,
            )))
        });
    }

    pub fn show(&mut self, ui: &mut Ui, t: &Text, project: &Project) {
        ui.heading(RichText::new(t.configs).size(27.));
        ui.weak(&project.name);
        ui.add_space(8.);
        let Some(root) = project
            .prism_game
            .as_ref()
            .or_else(|| project.snapshot.as_ref().map(|_| &project.source))
        else {
            ui.label(t.config_unavailable);
            return;
        };
        let writable = project.prism_game.is_some() && cfg!(windows);
        if !self.busy() && (self.reload || self.tree.is_none() && self.error.is_none()) {
            self.reload = false;
            let root = root.clone();
            let saved = self.saved;
            self.spawn(ui.ctx(), move || Ok(Update::Tree(files::list(&root)?)));
            self.saved = saved;
        }

        let busy = self.busy();
        let dirty = self.dirty();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(writable && !busy && self.tabs.len() < MAX_TABS, |ui| {
                ui.menu_button(format!("+ {}", t.config_create), |ui| {
                    for (directory, label) in [(false, t.config_file), (true, t.config_folder)] {
                        if ui.button(label).clicked() {
                            self.create = Some(directory);
                            self.name.clear();
                            ui.close();
                        }
                    }
                });
            });
            if ui.add_enabled(!busy, mc_button(t.config_refresh)).clicked() {
                self.reload = true;
                ui.ctx().request_repaint();
            }
            ui.toggle_value(&mut self.mods_visible, t.config_jars);
            if busy {
                ui.spinner();
                ui.weak(t.config_working);
            } else if dirty {
                ui.strong(t.config_unsaved);
            } else if self.saved {
                ui.weak(t.config_saved);
            }
        });
        if self.tab_limit {
            ui.weak(t.config_tab_limit);
        }
        if !writable {
            ui.weak(t.config_readonly);
        }
        if let Some(error) = &self.error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                match error.kind() {
                    io::ErrorKind::Interrupted => t.config_changed,
                    io::ErrorKind::InvalidData => t.config_binary,
                    _ => t.config_error,
                },
            )
            .on_hover_text(error.to_string());
            if error.kind() == io::ErrorKind::Other {
                ui.label(error.to_string());
            }
        }
        let mut create_action = None;
        if let Some(directory) = self.create {
            let modal =
                crate::ui::mc_theme::dialog(Id::new("create_config")).show(ui.ctx(), |ui| {
                    ui.heading(if directory {
                        t.config_folder
                    } else {
                        t.config_file
                    });
                    ui.label(format!(
                        "{} · {}",
                        t.config_path,
                        self.folder.as_deref().unwrap_or(".")
                    ));
                    ui.add(TextEdit::singleline(&mut self.name).hint_text(t.config_name));
                    ui.horizontal(|ui| {
                        let name = self.name.trim();
                        if ui
                            .add_enabled(
                                !name.is_empty() && !name.contains(['/', '\\']),
                                mc_button(t.config_create).emerald(),
                            )
                            .clicked()
                        {
                            create_action = Some((
                                directory,
                                self.folder.as_ref().map_or_else(
                                    || name.into(),
                                    |folder| format!("{folder}/{name}"),
                                ),
                            ));
                        }
                        if ui.add(mc_button(t.cancel)).clicked() {
                            self.create = None;
                        }
                    });
                });
            if modal.should_close() || create_action.is_some() {
                self.create = None;
            }
        }
        if let Some((directory, path)) = create_action {
            if directory {
                let root = root.clone();
                self.spawn(ui.ctx(), move || {
                    files::create_folder(&root, &path)?;
                    Ok(Update::Folder(path))
                });
            } else {
                self.error = None;
                self.saved = false;
                if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
                    self.active = index;
                } else {
                    self.open_tab(Editor::new(path, None, None, false));
                }
            }
        }

        ui.separator();
        let mut open = None;
        let mut search = false;
        let mut rebuild_registry = false;
        let wide = ui.available_width() >= 850.;
        let mut mod_action = None;
        if self.mods_visible && wide {
            SidePanel::right("config_mod_files")
                .default_width(240.)
                .min_width(180.)
                .show_inside(ui, |ui| {
                    ui.strong(t.config_jars);
                    mod_action = self.show_mods(ui, t, project, busy);
                });
        }
        let width = (ui.available_width() * 0.32).clamp(150., 250.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(width);
                    if self.mods_visible && !wide {
                        mod_action = self.show_mods(ui, t, project, busy);
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        crate::ui::mc_theme::choice(
                            ui,
                            &mut self.browser_tab,
                            BrowserTab::Files,
                            t.files,
                        );
                        crate::ui::mc_theme::choice(
                            ui,
                            &mut self.browser_tab,
                            BrowserTab::Registry,
                            t.registry,
                        );
                        crate::ui::mc_theme::choice(
                            ui,
                            &mut self.browser_tab,
                            BrowserTab::Search,
                            t.config_content,
                        );
                    });
                    if self.browser_tab == BrowserTab::Registry {
                        rebuild_registry = self.registry.show(ui, t, busy);
                        return;
                    }
                    if self.browser_tab == BrowserTab::Search {
                        let query = ui.add_enabled(
                            !busy,
                            TextEdit::singleline(&mut self.search_query)
                                .hint_text(t.config_query)
                                .desired_width(width),
                        );
                        let case = ui.add_enabled(
                            !busy,
                            Checkbox::new(&mut self.case_sensitive, t.config_case),
                        );
                        if query.changed() || case.changed() {
                            self.results = None;
                        }
                        let enter =
                            query.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                        let enabled = !busy && !self.search_query.trim().is_empty();
                        search = ui
                            .add_enabled(enabled, mc_button(t.config_content))
                            .clicked()
                            || enabled && enter;
                    } else {
                        ui.add(
                            TextEdit::singleline(&mut self.file_filter)
                                .hint_text(t.config_name_filter)
                                .desired_width(width),
                        );
                        ui.horizontal(|ui| {
                            if ui.small_button("/").on_hover_text(t.config_root).clicked() {
                                self.folder = None;
                            }
                            if let Some(folder) = &self.folder {
                                ui.add(Label::new(RichText::new(folder).weak()).truncate())
                                    .on_hover_text(folder);
                            }
                        });
                    }
                    ScrollArea::vertical()
                        .id_salt("config_list")
                        .show(ui, |ui| {
                            ui.set_width(width);
                            if self.browser_tab == BrowserTab::Search {
                                if let Some(results) = &self.results {
                                    if results.limited {
                                        ui.weak(t.config_limited);
                                    }
                                    if results.matches.is_empty() {
                                        ui.weak(t.no_matches);
                                    }
                                    for hit in &results.matches {
                                        let caption = format!("{} · {}", hit.path, hit.line);
                                        let row =
                                            Button::selectable(false, caption.clone()).truncate();
                                        if ui
                                            .add_enabled(!busy, row)
                                            .on_hover_text(caption)
                                            .clicked()
                                        {
                                            open = Some((hit.path.clone(), Some(hit.line)));
                                        }
                                        ui.add(
                                            Label::new(RichText::new(&hit.preview).weak())
                                                .truncate(),
                                        )
                                        .on_hover_text(&hit.preview);
                                    }
                                }
                            } else if let Some(tree) = &self.tree {
                                if tree.limited {
                                    ui.weak(t.config_limited);
                                }
                                if tree.entries.is_empty() {
                                    ui.weak(t.config_empty);
                                }
                                let filter = self.file_filter.trim().to_lowercase();
                                for entry in &tree.entries {
                                    let name = entry.path.rsplit('/').next().unwrap_or(&entry.path);
                                    let parents = entry
                                        .path
                                        .match_indices('/')
                                        .map(|(index, _)| &entry.path[..index]);
                                    let visible = if filter.is_empty() {
                                        parents.clone().all(|parent| self.expanded.contains(parent))
                                    } else {
                                        entry.path.to_lowercase().contains(&filter)
                                    };
                                    if !visible {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add_space((parents.count().min(7) * 12) as f32);
                                        let selected = if entry.directory {
                                            self.folder.as_ref() == Some(&entry.path)
                                        } else {
                                            self.tabs
                                                .get(self.active)
                                                .is_some_and(|doc| doc.path == entry.path)
                                        };
                                        if entry_button(
                                            ui,
                                            name,
                                            entry.directory,
                                            self.expanded.contains(&entry.path),
                                            selected,
                                            entry.directory || !busy,
                                        )
                                        .on_hover_text(&entry.path)
                                        .clicked()
                                        {
                                            if entry.directory {
                                                if !self.expanded.remove(&entry.path) {
                                                    self.expanded.insert(entry.path.clone());
                                                }
                                                self.folder = Some(entry.path.clone());
                                            } else {
                                                open = Some((entry.path.clone(), None));
                                            }
                                        }
                                    });
                                }
                            }
                        });
                },
            );
            ui.separator();
            ui.vertical(|ui| self.show_tabs(ui, t, writable, busy, root));
        });
        if rebuild_registry {
            self.build_registry(ui.ctx(), project, root);
        } else if let Some(action) = mod_action {
            match action {
                ModAction::List(path) => {
                    let root = root.clone();
                    self.spawn(ui.ctx(), move || {
                        let listing = files::mod_listing(&root, &path)?;
                        Ok(Update::ModTree(path, listing))
                    });
                }
                ModAction::Open(path, entry) => {
                    let caption = format!("{path}!/{entry}");
                    if let Some(index) = self.tabs.iter().position(|tab| tab.path == caption) {
                        self.active = index;
                    } else if self.tabs.len() >= MAX_TABS {
                        self.tab_limit = true;
                    } else {
                        let root = root.clone();
                        self.spawn(ui.ctx(), move || {
                            let doc = files::read_mod_entry(&root, &path, &entry)?;
                            Ok(Update::Archive(caption, doc))
                        });
                    }
                }
            }
        } else if let Some((path, line)) = open {
            self.open_document(ui.ctx(), root, path, line);
        } else if search {
            let root = root.clone();
            let query = self.search_query.trim().to_owned();
            let case = self.case_sensitive;
            self.spawn(ui.ctx(), move || {
                Ok(Update::Search(files::search(&root, &query, case)?))
            });
        }
    }

    pub fn refresh_after_git(&mut self) {
        self.invalidate_screens();
        self.reload = true;
        if !self.dirty() && !self.busy() {
            self.tabs.clear();
            self.active = 0;
            self.close_confirmation = None;
        }
    }
    pub fn invalidate_screens(&mut self) {
        self.rules.invalidate();
        self.starter_kit.invalidate();
        self.trades.invalidate();
        self.patchouli.invalidate();
        self.advancements.invalidate();
    }

    pub fn leave_recipes(&mut self) {
        self.recipe_view.leave_builder();
        self.stages.gate = None;
        self.recipe_visible = false;
        self.recipe_registry_requested = false;
    }
    pub fn tool_title(&self, t: &Text) -> Option<&'static str> {
        if let Some(screen) = self.screen {
            return Some(match screen {
                ToolScreen::WorldRules => t.wr_title,
                ToolScreen::StarterKit => t.sk_title,
                ToolScreen::Trades => t.gp_villagers,
                ToolScreen::Patchouli => t.pb_title,
                ToolScreen::Advancements => t.adv_title,
            });
        }
        [
            (self.recipe_visible, t.recipe_builder),
            (self.tags.open, t.tag_editor),
            (self.loot.open, t.loot.title),
            (self.worldgen.open, t.wg.title),
            (self.quests.open, t.quests().title),
            (self.stages.open, t.stages().title),
            (self.unifier.open, t.unifier().title),
            (self.singularities.open, t.singularities().title),
            (self.startup.open, t.startup().title),
            (self.viewer.open, t.viewer().title),
        ]
        .into_iter()
        .find_map(|(open, title)| open.then_some(title))
    }
    pub fn recipes_open(&self) -> bool {
        self.recipe_visible
    }
    fn catalog_open(&self) -> bool {
        self.screen.is_none()
            && !self.recipe_visible
            && !self.tags.open
            && !self.loot.open
            && !self.worldgen.open
            && !self.quests.open
            && !self.stages.open
            && !self.unifier.open
            && !self.singularities.open
            && !self.startup.open
            && !self.viewer.open
    }
    pub fn profile_settings(&mut self, ui: &mut Ui, t: &Text, project: &mut Project) {
        use crate::mc_version_profile::*;
        if !self.catalog_open() || project.snapshot.is_none() {
            return;
        }
        let labels = t.profile_labels();
        let p = project.profile;
        let game = project.prism_game.as_ref().unwrap_or(&project.source);
        let mc = project.minecraft.clone().unwrap_or_default();
        let heading = format!(
            "{} · {} · {:?} · {:?}",
            labels[0], mc, p.loader, p.script_backend
        );
        CollapsingHeader::new(heading)
            .id_salt("project-profile")
            .show(ui, |ui| {
                let (v, l, b) = self
                    .profile_edit
                    .get_or_insert((mc, p.loader, p.script_backend));
                ui.horizontal_wrapped(|ui| {
                    ui.label(labels[1]);
                    ui.add(TextEdit::singleline(v).desired_width(80.));
                    let version = parse_version(v);
                    let loaders = version.unwrap_or(McVersion(0, 0, 0)).loaders();
                    if version.is_some() && !loaders.contains(l) {
                        *l = ModLoader::Forge;
                    }
                    ui.label(labels[2]);
                    ComboBox::from_id_salt("loader")
                        .selected_text(format!("{l:?}"))
                        .show_ui(ui, |ui| {
                            for &x in loaders {
                                ui.selectable_value(l, x, format!("{x:?}"));
                            }
                        });
                    let candidate =
                        VersionProfile::new(version.unwrap_or(McVersion(0, 0, 0)), *l, Some(*b));
                    let c = candidate.capabilities;
                    *b = candidate.script_backend;
                    ui.label(labels[3]);
                    for (x, enabled) in [
                        (ScriptBackend::KubeJS, c.supports_kubejs),
                        (ScriptBackend::CraftTweaker, c.supports_crafttweaker),
                        (ScriptBackend::DatapackOnly, true),
                    ] {
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.selectable_value(b, x, format!("{x:?}"));
                        });
                    }
                    let next = VersionProfile::new(candidate.version, *l, Some(*b));
                    if ui
                        .add_enabled(version.is_some(), mc_button(t.config_save).emerald())
                        .clicked()
                    {
                        match crate::project_profile::save(game, v, next) {
                            Ok(()) => {
                                project.minecraft = Some(v.clone());
                                project.loader = Some(format!("{l:?}"));
                                project.profile = next;
                                self.profile_error = None;
                                self.recipe_view.reset_catalog();
                            }
                            Err(e) => self.profile_error = Some(e.to_string()),
                        }
                    }
                });
                let c = VersionProfile::new(
                    parse_version(v).unwrap_or(McVersion(0, 0, 0)),
                    *l,
                    Some(*b),
                )
                .capabilities;
                ui.horizontal_wrapped(|ui| {
                    for (text, show) in [
                        (labels[4], c.supports_datapacks),
                        ("AStages", c.supports_astages),
                        ("JEI", c.supports_jei),
                        ("REI", c.supports_rei),
                        ("JeiTweaker", c.requires_jeitweaker),
                        ("LootTweaker", c.requires_loottweaker),
                        (labels[10], c.requires_external_lang_pack),
                        (t.scripts_disabled(c), *b == ScriptBackend::DatapackOnly),
                    ] {
                        if show {
                            ui.weak(text);
                        }
                    }
                    if let Some(reg) = c.biome_modifier_registry {
                        ui.weak(reg);
                    }
                    if let Some(e) = &self.profile_error {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                });
            });
    }
    fn limitation(
        &self,
        t: &Text,
        p: crate::mc_version_profile::VersionProfile,
    ) -> Option<&'static str> {
        use crate::mc_version_profile::ScriptBackend::*;
        let a = t.profile_labels();
        let c = p.capabilities;
        if self.stages.open && !c.supports_astages {
            return Some(a[6]);
        }
        if self.worldgen.open {
            return (!c.supports_biome_modifiers).then_some(a[8]);
        }
        if matches!(self.screen, Some(ToolScreen::Trades)) && p.script_backend != KubeJS {
            return Some(a[7]);
        }
        if self.screen.is_some() {
            return (!c.supports_datapacks && !matches!(self.screen, Some(ToolScreen::Patchouli)))
                .then_some(t.profile_limit(false));
        }
        if self.quests.open || self.catalog_open() {
            return None;
        }
        if p.script_backend == DatapackOnly {
            return Some(t.scripts_disabled(c));
        }

        if self.loot.open && !c.supports_loot_scripts {
            return Some(t.profile_limit(true));
        }
        None
    }
    pub fn show_tools(&mut self, ui: &mut Ui, t: &Text, project: &Project) {
        let size = ui.available_size();
        // Keep the item picker usable alongside the form at high zoom.
        let min_width = if self.unifier.open || self.viewer.open || self.startup.open {
            720.
        } else {
            930.
        };
        let min_height = if self.worldgen.open { 710. } else { 610. };
        if !self.catalog_open()
            && !self.recipe_visible
            && !self.quests.open
            && (size.x < min_width || size.y < min_height)
        {
            ScrollArea::both()
                .id_salt(("editor_canvas", self.tool_title(t)))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let size = size.max(vec2(min_width, min_height));
                    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                        ui.set_min_size(size);
                        self.tools_content(ui, t, project);
                    });
                });
        } else {
            self.tools_content(ui, t, project);
        }
    }
    fn tools_content(&mut self, ui: &mut Ui, t: &Text, project: &Project) {
        let Some(root) = project
            .prism_game
            .as_ref()
            .or_else(|| project.snapshot.as_ref().map(|_| &project.source))
        else {
            ui.label(t.config_unavailable);
            return;
        };
        let writable = project.prism_game.is_some() && cfg!(windows);
        let limit = self.limitation(t, project.profile);
        if let Some(reason) = limit {
            ui.colored_label(ui.visuals().warn_fg_color, reason);
        }
        let writable = writable && limit.is_none();
        if let Some(screen) = self.screen {
            let index = self.registry.index.as_ref();
            let busy = self.busy();
            let action = match screen {
                ToolScreen::WorldRules => self.rules.show(ui, t, project),
                ToolScreen::StarterKit => self.starter_kit.show(ui, t, project, index, busy),
                ToolScreen::Trades => self.trades.show(ui, t, project, index, busy),
                ToolScreen::Patchouli => self.patchouli.show(ui, t, project, index, busy),
                ToolScreen::Advancements => self.advancements.show(ui, t, project, index, busy),
            };
            match action {
                Some(DialogAction::Close) => self.screen = None,
                Some(DialogAction::EnsureRegistry) => self.ensure_registry(ui.ctx(), project),
                Some(DialogAction::Saved) => {}
                None => {}
            }
            return;
        }
        if self.catalog_open() {
            ui.heading(RichText::new(t.recipe_tools).size(27.));
            ui.weak(&project.name);
            ScrollArea::vertical()
                .id_salt("tools_catalog")
                .show(ui, |ui| {
                    let width = ui.available_width().min(1380.);
                    let gap = 12.;
                    let cols = (((width + gap) / (270. + gap)) as usize).clamp(1, 4);
                    let card_width = (width - gap * (cols - 1) as f32) / cols as f32;
                    let mut group = |heading: &str, labels: &[(&str, Tool)]| {
                        ui.add_space(12.);
                        let header = ui.label(RichText::new(heading).strong().size(16.));
                        ui.painter().hline(
                            header.rect.right() + 14. ..=header.rect.left() + width,
                            header.rect.center().y,
                            Stroke::new(1_f32, crate::ui::mc_theme::EDGE),
                        );
                        ui.add_space(3.);
                        let mut clicked = None;
                        for row in labels.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for &(label, tool) in row {
                                    if tool_card(ui, t, tool, label, card_width).clicked() {
                                        clicked = Some(tool);
                                    }
                                }
                            });
                            ui.add_space(2.);
                        }
                        clicked
                    };
                    let content = group(
                        t.tools_content,
                        &[
                            (t.recipe_builder, Tool::Recipes),
                            (t.unifier().title, Tool::Unifier),
                            (t.startup().title, Tool::Startup),
                            (t.viewer().title, Tool::Viewer),
                            (t.tag_editor, Tool::Tags),
                            (t.singularities().title, Tool::Singularities),
                            (t.wg.title, Tool::Worldgen),
                        ],
                    );
                    let progress = group(
                        t.tools_progress,
                        &[
                            (t.quests().title, Tool::Quests),
                            (t.stages().title, Tool::Stages),
                            (t.gp_patchouli, Tool::Dialog(ToolScreen::Patchouli)),
                            (t.gp_advancements, Tool::Dialog(ToolScreen::Advancements)),
                        ],
                    );
                    const SHOW_WORLD_RULES: bool = false;
                    let mut world = vec![
                        (t.gp_starter_kit, Tool::Dialog(ToolScreen::StarterKit)),
                        (t.gp_villagers, Tool::Dialog(ToolScreen::Trades)),
                        (t.loot.title, Tool::Loot),
                    ];
                    if SHOW_WORLD_RULES {
                        world.insert(0, (t.gp_world_rules, Tool::Dialog(ToolScreen::WorldRules)));
                    }
                    let economy = group(t.tools_economy, &world);
                    if let Some(tool) = content.or(progress).or(economy) {
                        match tool {
                            Tool::Recipes => self.recipe_visible = true,
                            Tool::Unifier => self.unifier.open = true,
                            Tool::Singularities => self.singularities.open = true,
                            Tool::Startup => self.startup.open = true,
                            Tool::Viewer => self.viewer.open = true,
                            Tool::Tags => self.tags.open = true,
                            Tool::Worldgen => self.worldgen.open = true,
                            Tool::Quests => self.quests.open = true,
                            Tool::Stages => self.stages.open = true,
                            Tool::Loot => self.loot.open = true,
                            Tool::Dialog(screen) => self.screen = Some(screen),
                        }
                    }
                });
        }

        if self.recipe_visible
            || self.tags.open
            || self.loot.open
            || self.worldgen.open
            || self.quests.open
            || self.stages.open
            || self.unifier.open
            || self.singularities.open
            || self.startup.open
            || self.viewer.open
        {
            if !ui.visuals().dark_mode {
                *ui.visuals_mut() = crate::design::visuals(false);
                crate::design::surface(ui);
            }
            if (!self.startup.open || self.startup.needs_registry())
                && self.registry.index.is_none()
                && !self.busy()
                && !self.recipe_registry_requested
            {
                self.recipe_registry_requested = true;
                self.build_registry(ui.ctx(), project, root);
            }
            let busy = self.busy();
            let assets = recipe_assets::Source {
                game: root.clone(),
                asset_sources: self
                    .registry
                    .index
                    .as_ref()
                    .map(|index| index.asset_sources.clone())
                    .unwrap_or_default(),
                client: registry::client_jar(
                    project
                        .prism_game
                        .as_ref()
                        .map(|_| project.source.as_path()),
                    project.minecraft.as_deref(),
                ),
            };
            let installed = |id: &str| crate::recipe_export::installed(&project.files, id);
            let kubejs = installed("kubejs");
            self.recipe_view
                .configure(project.profile, kubejs, installed("crafttweaker"));
            let mode = recipe_view::Availability {
                kubejs,
                writable,
                busy,
            };
            if self.startup.open {
                if self.startup.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    &assets,
                    self.registry.index.as_ref(),
                    &project.files,
                    writable && !busy,
                ) {
                    self.startup.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.viewer.open {
                if self.viewer.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    &assets,
                    self.registry.index.as_ref(),
                    &project.files,
                    writable && !busy,
                ) {
                    self.viewer.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.unifier.open {
                if self
                    .unifier
                    .show(ui, t, &mut self.recipe_view, &assets, writable && !busy)
                {
                    self.unifier.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.singularities.open {
                if self.singularities.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    &assets,
                    self.registry.index.as_ref(),
                    &project.files,
                    writable && !busy,
                ) {
                    self.singularities.open = false;
                }
                return;
            }
            if self.stages.open {
                if self.stages.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    self.registry.index.as_ref(),
                    &project.files,
                    &assets,
                    writable,
                ) {
                    self.stages.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.quests.open {
                if self.quests.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    self.registry.index.as_ref(),
                    &project.files,
                    &assets,
                    mode,
                ) {
                    self.quests.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.worldgen.open {
                self.worldgen.start(project);
                if self.worldgen.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    self.registry.index.as_ref(),
                    &project.files,
                    &assets,
                    mode,
                ) {
                    self.worldgen.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.loot.open {
                self.loot.start(root);
                if self.loot.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    self.registry.index.as_ref(),
                    &project.files,
                    &assets,
                    mode,
                ) {
                    self.loot.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.tags.open {
                self.tags.start(root, project.profile);
                if self.tags.show(
                    ui,
                    t,
                    &mut self.recipe_view,
                    self.registry.index.as_ref(),
                    &project.files,
                    &assets,
                    mode,
                ) {
                    self.tags.open = false;
                    self.recipe_registry_requested = false;
                }
                return;
            }
            if self.stages.gate_ui(
                ui,
                t,
                root,
                writable && !busy && project.profile.capabilities.supports_astages,
            ) {
                self.recipe_visible = false;
                return;
            }
            let mut back = false;
            ui.horizontal_wrapped(|ui| {
                back = crate::ui::mc_theme::back(ui, t, true);
                ui.heading(t.recipe_builder);
            });
            if back {
                self.leave_recipes();
                return;
            }
            self.recipe_view
                .show_header(ui, t, self.registry.index.as_ref(), &assets);
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, t.config_error)
                    .on_hover_text(error.to_string());
            } else if self.saved {
                ui.weak(t.config_saved);
            } else if busy {
                ui.spinner();
            }
            let body_action = self.recipe_view.show(
                ui,
                t,
                self.registry.index.as_ref(),
                &project.files,
                &assets,
                mode,
                project.minecraft.as_deref(),
            );
            match body_action {
                Some(recipe_view::Action::Gate(gate)) => self.stages.gate = Some(*gate),
                Some(recipe_view::Action::Build) => self.build_registry(ui.ctx(), project, root),
                Some(recipe_view::Action::Sync(entries, affected)) => {
                    if busy || !writable {
                        self.recipe_view.reload_saved_entries();
                        return;
                    }
                    self.syncing_recipes = true;
                    let (backend, profile) = self.recipe_view.export();
                    let root = root.clone();
                    self.spawn(ui.ctx(), move || {
                        if let Some((path, document)) =
                            backend.sync_scripts(&root, &entries, &affected, profile)?
                        {
                            Ok(Update::RecipeSaved(path, document))
                        } else {
                            Ok(Update::RecipeExported)
                        }
                    });
                }
                Some(recipe_view::Action::Export(path, data)) => self.spawn(ui.ctx(), move || {
                    std::fs::write(path, data)?;
                    Ok(Update::RecipeExported)
                }),
                None => {}
            }
        }
    }

    pub fn ensure_registry(&mut self, ctx: &Context, project: &Project) {
        if self.registry.index.is_some() || self.busy() {
            return;
        }
        let Some(root) = project
            .prism_game
            .as_ref()
            .or_else(|| project.snapshot.as_ref().map(|_| &project.source))
        else {
            return;
        };
        self.build_registry(ctx, project, root);
    }

    fn open_document(
        &mut self,
        ctx: &Context,
        root: &std::path::Path,
        path: String,
        line: Option<usize>,
    ) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            self.active = index;
            self.tabs[index].line = line;
            self.select_parent(&path);
        } else if self.tabs.len() >= MAX_TABS {
            self.tab_limit = true;
        } else {
            let root = root.to_path_buf();
            self.spawn(ctx, move || {
                let doc = files::read(&root, &path)?;
                Ok(Update::Open(path, doc, line))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::{fs, time::Duration};
    #[test]
    fn profile_switch_and_banner() -> io::Result<()> {
        for lang in [Language::Russian, Language::English] {
            let t = lang.text();
            for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
                let tmp = tempfile::tempdir()?;
                let root = tmp.path();
                fs::create_dir_all(root.join("minecraft/kubejs"))?;
                fs::write(root.join("mmc-pack.json"),br#"{"components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"net.minecraftforge","version":"47"}]}"#)?;
                let mut project = crate::project::open(root.into())?;
                let ctx = Context::default();
                ctx.style_mut(|s| s.animation_time = 0.);
                let mut ed = ConfigEditor::default();
                // Simulate editing the version while NeoForge is still selected.
                ed.profile_edit = Some((
                    "1.20.1".into(),
                    crate::mc_version_profile::ModLoader::NeoForge,
                    project.profile.script_backend,
                ));
                ed.registry.index = Some(Default::default());
                let frame = |ed: &mut ConfigEditor, p: &mut Project, events| {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| {
                                ed.profile_settings(ui, t, p);
                                if ed.stages.open {
                                    ed.show_tools(ui, t, p);
                                }
                            });
                        },
                    )
                };
                let locate = |out: FullOutput, label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(x) if x.galley.text().starts_with(label) => {
                                Some(x.visual_bounding_rect().center())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("{label}"))
                };
                frame(&mut ed, &mut project, vec![]);
                for label in [t.profile_labels()[0], "CraftTweaker", t.config_save] {
                    let pos = locate(frame(&mut ed, &mut project, vec![]), label);
                    for pressed in [true, false] {
                        frame(
                            &mut ed,
                            &mut project,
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
                assert_eq!(project.loader.as_deref(), Some("Forge"));
                assert_eq!(
                    project.profile.script_backend,
                    crate::mc_version_profile::ScriptBackend::CraftTweaker
                );
                ed.stages.open = true;
                let pos = locate(frame(&mut ed, &mut project, vec![]), t.profile_labels()[6]);
                assert!(pos.y < 60.);
            }
        }
        Ok(())
    }
    #[test]
    fn editor_headers_and_languages_at_ui_scales() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir_all(dir.path().join("minecraft/mods"))?;
        std::fs::write(
            dir.path().join("mmc-pack.json"),
            br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"}]}"#,
        )?;
        let project = crate::project::open(dir.path().into())?;
        for language in [Language::Russian, Language::English] {
            let t = language.text();
            for screen in 0..12 {
                let mut editor = ConfigEditor::default();
                editor.registry.index = Some(Default::default());
                match screen {
                    0 => editor.startup.open = true,
                    1 => editor.viewer.open = true,
                    2 => editor.stages.open = true,
                    3 => editor.tags.open = true,
                    4 => editor.worldgen.open = true,
                    5 => editor.loot.open = true,
                    6 => editor.unifier.open = true,
                    _ => {
                        editor.screen = Some(
                            [
                                ToolScreen::WorldRules,
                                ToolScreen::StarterKit,
                                ToolScreen::Trades,
                                ToolScreen::Patchouli,
                                ToolScreen::Advancements,
                            ][screen - 7],
                        )
                    }
                }
                let title = editor.tool_title(t).unwrap();
                let save = match screen {
                    3 => t.tag_save,
                    4 | 5 => t.loot.save,
                    _ => t.lt_save,
                };
                let ctx = Context::default();
                crate::design::apply_theme(&ctx, false);
                for size in [vec2(1280., 720.), vec2(1920., 1080.)] {
                    for scale in [0.85, 1., 1.5] {
                        let bounds = Rect::from_min_size(Pos2::ZERO, size / scale);
                        for attempt in 0..100 {
                            let out = ctx.run(
                                RawInput {
                                    screen_rect: Some(bounds),
                                    ..Default::default()
                                },
                                |ctx| {
                                    SidePanel::left("sidebar")
                                        .exact_width(230.)
                                        .show(ctx, |_| {});
                                    CentralPanel::default()
                                        .show(ctx, |ui| editor.show_tools(ui, t, &project));
                                },
                            );
                            let pos = |label: &str| {
                                out.shapes.iter().find_map(|s| match &s.shape {
                                    Shape::Text(x) if x.galley.text() == label => {
                                        Some(Rect::from_min_size(x.pos, x.galley.size()))
                                    }
                                    _ => None,
                                })
                            };
                            let lang = pos(t.pack_language()[0]);
                            if attempt < 99
                                && (attempt == 0
                                    || pos(title).is_none()
                                    || (screen < 3 && lang.is_none()))
                            {
                                std::thread::sleep(std::time::Duration::from_millis(2));
                                continue;
                            }
                            let get = |label: &str| {
                                pos(label)
                                    .unwrap_or_else(|| panic!("{title} missing {label} {bounds:?}"))
                            };
                            let (back, name, button) = (get(t.tool_back), get(title), get(save));
                            assert!(
                                back.right() < name.left()
                                    && name.right() < button.left()
                                    && bounds.contains_rect(button)
                                    && (button.center().y - back.center().y).abs() < 6.,
                                "{title} {bounds:?} {back:?} {name:?} {button:?}"
                            );
                            if screen == 10 {
                                let input = get(t.pb_book_name_hint);
                                let action = get(t.pb_create_book);
                                assert!(
                                    get(t.pack_language()[0]).top() > back.bottom()
                                        && input.bottom() < action.top()
                                );
                            }
                            if screen < 3 {
                                let empty = get(t.editor_empty());
                                assert!(
                                    empty.top() > lang.unwrap().bottom()
                                        && empty.left() > back.right(),
                                    "{title} {empty:?}"
                                );
                                let tab =
                                    get([t.startup().items, t.viewer().tabs[0], t.stages().editor]
                                        [screen]);
                                assert!(
                                    tab.top() > back.bottom() && lang.unwrap().top() > tab.bottom()
                                );
                            }
                            break;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn tools_catalog_round_trip_with_legacy_scripts() -> io::Result<()> {
        fn find(shape: &Shape, label: &str) -> Option<Rect> {
            match shape {
                Shape::Text(t) if t.galley.text() == label => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                Shape::Vec(v) => v.iter().find_map(|s| find(s, label)),
                _ => None,
            }
        }
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::write(
            root.join("mmc-pack.json"),
            br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"}]}"#,
        )?;
        let legacy = [
            "startup_scripts/modklin-custom.js",
            "startup_scripts/modklin-item-properties.js",
            "client_scripts/modklin-tooltips.js",
        ]
        .map(|name| root.join("minecraft/kubejs").join(name));
        let raw = "// Generated by Modklin\nvar MODKLIN_NOTES = [];";
        for path in &legacy {
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, raw)?;
        }
        let project = crate::project::open(root.into())?;
        for language in [Language::Russian, Language::English] {
            let t = language.text();
            for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
                let ctx = Context::default();
                crate::design::apply_theme(&ctx, size.x > 1500.);
                let mut editor = ConfigEditor::default();
                editor.registry.index = Some(Default::default());
                let frame = |editor: &mut ConfigEditor, events| {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            SidePanel::left("sidebar")
                                .exact_width(230.)
                                .show(ctx, |ui| {
                                    crate::project_navigation(
                                        ui,
                                        &mut { crate::Page::Tools },
                                        t,
                                        Some(&project),
                                    )
                                });
                            CentralPanel::default()
                                .show(ctx, |ui| editor.show_tools(ui, t, &project));
                        },
                    )
                };
                let pos = |out: &FullOutput, label: &str| {
                    out.shapes
                        .iter()
                        .rev()
                        .find_map(|c| {
                            find(&c.shape, label)
                                .filter(|r| c.clip_rect.expand(1.).contains_rect(*r))
                        })
                        .unwrap_or_else(|| panic!("missing or clipped {label} at {size:?}"))
                        .center()
                };
                let click = |editor: &mut ConfigEditor, pos| {
                    for pressed in [true, false] {
                        frame(
                            editor,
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
                frame(&mut editor, vec![]);
                let catalog = frame(&mut editor, vec![]);
                assert!(!catalog.shapes.iter().any(|c| {
                    find(
                        &c.shape,
                        if t.russian {
                            "Геймплей"
                        } else {
                            "Gameplay"
                        },
                    )
                    .is_some()
                }));
                for label in [
                    t.tools_content,
                    t.tools_progress,
                    t.tools_economy,
                    t.recipe_builder,
                    t.unifier().title,
                    t.singularities().title,
                    t.startup().title,
                    t.viewer().title,
                    t.tag_editor,
                    t.wg.title,
                    t.quests().title,
                    t.stages().title,
                    t.loot.title,
                ] {
                    pos(&catalog, label);
                }
                assert!(
                    !catalog
                        .shapes
                        .iter()
                        .any(|c| find(&c.shape, t.gp_world_rules).is_some())
                );
                let recipes = pos(&catalog, t.recipe_builder);
                let fourth = pos(&catalog, t.viewer().title);
                assert_eq!((recipes.y - fourth.y).abs() < 1., size.x > 1500.);
                let summary = pos(&catalog, t.tool_description(Tool::Recipes));
                assert!(summary.y > recipes.y && summary.y - recipes.y < 30.);
                let hovered = frame(&mut editor, vec![Event::PointerMoved(summary)]);
                assert!(hovered.shapes.iter().any(|s|matches!(&s.shape,Shape::Rect(r) if r.rect.contains(summary)&&r.rect.height()==70.&&r.stroke.color==Color32::WHITE)));
                for (label, screen) in [
                    (t.gp_starter_kit, ToolScreen::StarterKit),
                    (t.gp_villagers, ToolScreen::Trades),
                    (t.gp_patchouli, ToolScreen::Patchouli),
                    (t.gp_advancements, ToolScreen::Advancements),
                ] {
                    let out = frame(&mut editor, vec![]);
                    click(&mut editor, pos(&out, label));
                    assert_eq!(editor.screen, Some(screen));
                    frame(&mut editor, vec![]);
                    let out = frame(&mut editor, vec![]);
                    let back = pos(&out, t.tool_back);
                    assert!(back.y < 60. && back.x > 230.);
                    let title = pos(&out, label);
                    assert!(title.y < 60. && title.x > back.x);
                    assert!(pos(&out, t.lt_save).x > size.x - 150.);
                    assert!(
                        !out.shapes
                            .iter()
                            .any(|c| find(&c.shape, t.tools_content).is_some())
                    );
                    click(&mut editor, back);
                    assert_eq!(editor.screen, None, "{label}");
                    pos(&frame(&mut editor, vec![]), t.tools_content);
                }
            }
        }
        for path in legacy {
            assert_eq!(std::fs::read_to_string(path)?, raw);
        }
        Ok(())
    }

    #[test]
    fn worldgen_tools_layout_and_save() -> io::Result<()> {
        use crate::worldgen_rules::*;
        for language in [Language::Russian, Language::English] {
            for (size, manual) in [
                (vec2(1200., 740.), false),
                (vec2(1920., 1080.), false),
                (vec2(1200., 740.), true),
            ] {
                let tmp = tempfile::tempdir()?;
                let game = tmp.path().join("minecraft");
                fs::create_dir_all(game.join("mods"))?;
                let dump = game.join(".modklin/dump");
                fs::create_dir_all(&dump)?;
                fs::write(tmp.path().join("mmc-pack.json"),br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1"}]}"#)?;
                fs::write(
                    dump.join("meta.json"),
                    r#"{"mods":[{"id":"industrialupgrade"}]}"#,
                )?;
                if !manual {
                    fs::write(
                        dump.join("registries.json"),
                        r#"{"source":"integrated_server","entities":[
                            {"id":"demo:seat","name":"Seat","category":"misc"},
                            {"id":"minecraft:wolf","name":"Canis","category":"creature"},
                            {"id":"demo:bat","name":"Bat","category":"ambient"}
                        ],"entity_tags":{},"biomes":[],"biome_tags":{},"dimensions":[],"structures":[],"placed_features":["demo:custom"],"loot_tables":[],"advancements":[],"mob_effects":[],"enchantments":[]}"#,
                    )?;
                }
                let project = crate::project::open(tmp.path().into())?;
                let mut editor = ConfigEditor::default();
                let mut reg = crate::registry::Registry::default();
                let mut languages = crate::item_names::Languages::default();
                languages.merge("ru_ru", r#"{"entity.minecraft.wolf":"Волк"}"#.as_bytes());
                languages.merge("en_us", br#"{"entity.minecraft.wolf":"Wolf"}"#.as_slice());
                reg.entity_names = languages.into_entity_names();
                for i in 0..180 {
                    reg.entries.push(crate::registry::Entry {
                        id: format!("demo:ore{i:03}"),
                        kind: crate::registry::Kind::Block,
                        tag_registry: None,
                        source: "demo".into(),
                        names: Default::default(),
                    });
                }
                reg.picker_order = std::array::from_fn(|_| (0..180).collect());
                editor.registry.index = Some(reg);
                editor.worldgen.start(&project);
                let ctx = Context::default();
                crate::design::apply_theme(&ctx, false);
                ctx.enable_accesskit();
                let t = language.text();
                let l = &t.wg;
                let mut frame = |events| {
                    ctx.run(
                        RawInput {
                            events,
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            ..Default::default()
                        },
                        |ctx| {
                            SidePanel::left("sidebar")
                                .exact_width(240.)
                                .show(ctx, |_| {});
                            CentralPanel::default().show(ctx, |ui| {
                                editor.show_tools(ui, t, &project);
                                if let Some(rect) = editor.worldgen.picker_rect {
                                    assert!(
                                        rect.right() <= size.x && rect.bottom() <= size.y,
                                        "{rect:?} {size:?}"
                                    );
                                    assert!((339.9..=420.1).contains(&rect.width()), "{rect:?}");
                                }
                            });
                        },
                    )
                };
                let position = |out: &FullOutput, label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(x) if x.galley.text() == label => {
                                Some(x.pos + x.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .or_else(|| crate::item_picker::item_position(out, label))
                };
                macro_rules! click {
                    ($label:expr) => {{
                        let label = $label;
                        frame(vec![]);
                        let pos = (0..60)
                            .find_map(|_| {
                                let out = frame(vec![]);
                                let p = position(&out, label);
                                if p.is_none() {
                                    std::thread::sleep(Duration::from_millis(5))
                                }
                                p
                            })
                            .unwrap_or_else(|| panic!("missing {label}"));
                        for pressed in [true, false] {
                            frame(vec![
                                Event::PointerMoved(pos),
                                Event::PointerButton {
                                    pos,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Default::default(),
                                },
                            ]);
                        }
                    }};
                }
                click!(l.title);
                if manual {
                    click!(l.entity_id);
                    frame(vec![Event::Text("minecraft:wolf".into())]);
                    click!(l.id);
                    assert!(position(&frame(vec![]), l.missing).is_some());
                } else {
                    let name = if t.russian { "Волк" } else { "Wolf" };
                    click!(l.all);
                    let out = frame(vec![]);
                    assert!(position(&out, "Seat").is_none());
                    assert!(position(&out, "Bat").is_some());
                    assert!(position(&out, "minecraft:wolf").is_some());
                    let search = position(&out, l.mob_search).unwrap();
                    let manual = position(&out, l.entity_id).unwrap();
                    assert!(manual.y > position(&out, "Bat").unwrap().y && manual.y > search.y);
                    click!(l.other);
                    assert!(position(&frame(vec![]), "Seat").is_some());
                    click!(l.all);
                    click!(l.mob_search);
                    let query = if size.x == 1200. { "Волк" } else { "Wolf" };
                    frame(vec![Event::Text(query.into())]);
                    let out = frame(vec![]);
                    assert!(position(&out, "Bat").is_none());
                    assert!(out.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(x) if x.pos.x<530. && x.galley.text()==name)));
                }
                click!(l.add);
                click!(l.ores);
                assert!(position(&frame(vec![]), l.ore_search).is_some());
                if manual {
                    click!(l.feature_id);
                    frame(vec![Event::Text("demo:custom".into())]);
                    click!(l.id);
                }
                assert!(position(&frame(vec![]), "industrialupgrade").is_some());
                click!(l.disable);
                click!(l.new);
                click!("demo:ore000");
                click!(l.preview);
                assert!(position(&frame(vec![]), l.copy).is_some());
                click!(t.loot.save);
                for _ in 0..100 {
                    if position(&frame(vec![]), t.config_saved).is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let rules = WorldgenPatchset::load(&game).unwrap();
                assert_eq!(rules.mobs.len(), 1);
                assert!(
                    matches!(&rules.mobs[0].action,MobSpawnAction::AddSpawn{entity_id,..} if entity_id=="minecraft:wolf")
                );
                assert_eq!(rules.ores.len(), 2);
                assert!(
                    matches!(&rules.ores[0].action,OreGenAction::RemoveFeature{feature_ids} if feature_ids==&["demo:custom"])
                );
                assert!(
                    matches!(&rules.ores[1].action,OreGenAction::AddStandardOre{ore,..} if ore.block_id=="demo:ore000")
                );
                assert!(game.join("datapacks/Modklin/pack.mcmeta").is_file());
                assert!(editor.worldgen.picker_rect.is_some());
            }
        }
        Ok(())
    }
    #[test]
    fn loot_tools_in_both_languages() -> io::Result<()> {
        use crate::loot_rules::*;
        for language in [Language::Russian, Language::English] {
            let tmp = tempfile::tempdir()?;
            let game = tmp.path().join("minecraft");
            fs::create_dir_all(game.join("mods"))?;
            let tables = game.join("kubejs/data/demo/loot_table/entities");
            fs::create_dir_all(&tables)?;
            fs::write(
                tables.join("mob.json"),
                r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"demo:bone","functions":[{"function":"minecraft:set_count","count":{"min":0,"max":2}}]}]}]}"#,
            )?;
            if language == Language::Russian {
                let dump = game.join(".modklin/dump");
                fs::create_dir_all(&dump)?;
                fs::write(
                    dump.join("registries.json"),
                    r#"{"source":"integrated_server","entities":[{"id":"demo:mob","name":"Зомби","category":"monster"}],"entity_tags":{},"biomes":[],"biome_tags":{},"dimensions":[],"structures":[],"placed_features":[],"loot_tables":[{"id":"demo:entities/mob","kind":"entity"}],"advancements":[],"mob_effects":[],"enchantments":[]}"#,
                )?;
            }

            fs::create_dir_all(game.join("kubejs"))?;
            fs::write(tmp.path().join("mmc-pack.json"),br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1"}]}"#)?;
            let project = crate::project::open(tmp.path().into())?;
            let ctx = Context::default();
            ctx.enable_accesskit();
            let t = language.text();
            let l = &t.loot;
            let mut editor = ConfigEditor::default();
            let mut reg = crate::registry::Registry::default();
            let mut names = crate::item_names::Languages::default();
            names.merge("ru_ru", r#"{"item.demo.gem":"Самоцвет"}"#.as_bytes());
            names.merge("en_us", r#"{"item.demo.gem":"Gemstone"}"#.as_bytes());
            let gem = if t.russian {
                "Самоцвет"
            } else {
                "Gemstone"
            };
            reg.entries.push(crate::registry::Entry {
                kind: crate::registry::Kind::Item,
                id: "demo:gem".into(),
                source: "demo".into(),
                tag_registry: None,
                names: names.names(crate::registry::Kind::Item, "demo:gem", None),
            });
            reg.picker_order = std::array::from_fn(|_| vec![0]);
            editor.registry.index = Some(reg);
            let mut frame = |events| {
                ctx.run(
                    RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1650., 1350.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| editor.show_tools(ui, t, &project));
                    },
                )
            };
            fn pos(out: &FullOutput, label: &str) -> Option<Pos2> {
                // A popup can reuse a label from the underlying native drop row.
                out.shapes
                    .iter()
                    .rev()
                    .find_map(|s| match &s.shape {
                        Shape::Text(x) if x.galley.text() == label => {
                            Some(x.pos + x.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .or_else(|| crate::item_picker::item_position(out, label))
            }
            macro_rules! click {
                ($label:expr) => {{
                    let label = $label;
                    // Allow newly inserted rows and the preview panel to settle.
                    frame(vec![]);
                    frame(vec![]);
                    let mut point = None;
                    for _ in 0..50 {
                        let out = frame(vec![]);
                        point = if label == "demo:gem" {
                            crate::item_picker::item_position(&out, gem)
                        } else {
                            pos(&out, label)
                        };
                        if point.is_some() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let pos = point.unwrap_or_else(|| panic!("Missing {label}"));
                    for pressed in [true, false] {
                        frame(vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::default(),
                            },
                        ]);
                    }
                }};
            }
            frame(vec![]);
            click!(l.title);
            click!(l.exclude);
            assert!(pos(&frame(vec![]), l.missing_lootjs).is_some());
            assert!(pos(&frame(vec![]), "entities/mob, demo").is_some());
            if language == Language::Russian {
                assert!(pos(&frame(vec![]), "Зомби").is_some());
            }
            click!(l.undo);
            assert!(pos(&frame(vec![]), l.reset).is_none());
            let preview = |out: &FullOutput| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(x) if x.galley.text().contains("LootJS.modifiers(") => {
                            Some(x.galley.text().to_owned())
                        }
                        _ => None,
                    })
                    .unwrap_or_default()
            };
            click!("2");
            frame(vec![Event::Text("5".into())]);
            click!("LootJS 3 (1.21+)");
            let js = preview(&frame(vec![]));
            assert!(
                js.contains(
                    ".removeLoot('demo:bone').addLoot(LootEntry.of('demo:bone').setCount([0, 5])"
                ) && !js.contains("randomChance"),
                "{js}"
            );
            click!("100.0 %");
            frame(vec![Event::Text("35".into())]);
            for (version, method) in [
                ("LootJS 2 (1.20.1)", "limitCount"),
                ("LootJS 3 (1.21+)", "setCount"),
            ] {
                click!(version);
                let out = frame(vec![]);
                let js = preview(&out);
                assert!(js.contains(&format!(".removeLoot('demo:bone').addLoot(LootEntry.of('demo:bone').{method}([0, 5]).when(c => c.randomChance(0.35))")),"{js}");
                assert!(pos(&out, l.modified).is_some());
                assert!(pos(&out, l.action[0]).is_none());
            }
            click!(l.row_reset);
            let out = frame(vec![]);
            assert!(pos(&out, "2").is_some() && pos(&out, "100.0 %").is_some());
            assert!(!preview(&out).contains("demo:bone"));
            click!(l.add_condition);
            click!(l.condition[0]);
            let out = frame(vec![]);
            let value = pos(&out, "50.0 %").unwrap();
            let on_line = |label: &str| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(x)
                            if x.galley.text() == label
                                && (x.pos.y + x.galley.size().y * 0.5 - value.y).abs() < 4. =>
                        {
                            Some(Rect::from_min_size(x.pos, x.galley.size()))
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let name = on_line(l.condition[0]);
            assert!(
                on_line(l.when[0]).right() < on_line(l.when[1]).left()
                    && on_line(l.when[1]).right() < name.left()
                    && name.right() + 4. < on_line("50.0 %").left()
            );
            click!(l.reset);
            click!(l.filter_buttons[0]);
            click!(l.remove_modes[1]);
            click!("demo:gem");
            let js = preview(&frame(vec![]));
            assert!(js.contains("removeLoot") && js.contains("not("), "{js}");
            click!(l.remove_modes[0]);
            assert!(preview(&frame(vec![])).contains("removeLoot('demo:gem')"));
            click!(l.reset);
            click!(l.filter_buttons[1]);
            let out = frame(vec![]);
            for label in l.replace_labels {
                assert!(pos(&out, label).is_some());
            }
            click!(l.reset);
            click!(l.swap);
            click!("demo:gem");
            click!("LootJS 2 (1.20.1)");
            assert!(
                frame(vec![])
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Text(x)
                if x.galley.text().contains("addEntityLootModifier('demo:mob')")
                    && x.galley.text().contains(".replaceLoot('demo:bone'")
                    && x.galley.text().contains("demo:gem")))
            );
            click!(l.reset);
            click!("demo:gem");
            assert!(pos(&frame(vec![]), l.reset).is_some());
            let out = frame(vec![]);
            assert!(pos(&out, l.bonuses[0]).is_some());
            assert!(pos(&out, l.bonuses[1]).is_none());
            assert!(out.shapes.iter().any(
                |s| matches!(&s.shape,Shape::Text(x) if x.galley.text()==gem && x.pos.x<1200.)
            ));
            click!(l.exclude);
            click!(l.tabs[5]);
            assert!(pos(&frame(vec![]), l.new_rule).is_some());
            for kind in [1, 2] {
                click!(l.new_rule);
                click!(l.starters[kind]);
                click!(&format!("+ {}", l.action[0]));
                let out = frame(vec![]);
                assert_eq!(pos(&out, l.bonuses[0]).is_some(), kind == 2);
                assert!(pos(&out, l.bonuses[1]).is_some());
                click!(l.remove);
            }
            click!(l.new_rule);
            click!(l.starters[0]);
            click!(l.query);
            if language == Language::Russian {
                frame(vec![Event::Text("зом".into())]);
                click!("Зомби  demo:mob");
            } else {
                frame(vec![Event::Text("demo:mob".into())]);
                click!(l.add);
            }
            click!(l.remove);
            click!(&format!("{} (1)", l.tabs[4]));
            assert!(pos(&frame(vec![]), "demo:entities/mob").is_some());
            click!(l.add_condition);
            click!(l.condition[2]);
            click!(&format!("+ {}", l.action[1]));
            assert!(pos(&frame(vec![]), l.active_pool).is_some());
            click!(l.action[1]);
            assert!(pos(&frame(vec![]), l.active_pool).is_none());
            click!(l.action[1]);
            assert!(pos(&frame(vec![]), l.active_pool).is_some());
            click!("demo:gem");
            click!(l.empty);
            click!("LootJS 2 (1.20.1)");
            let out = frame(vec![]);
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,Shape::Text(x) if x.galley.text().contains(t.loot_warning("LootJS 2 supports only item entries in this exporter"))))
            );
            click!("LootJS 3 (1.21+)");
            click!(l.save);
            let script = game.join("kubejs/server_scripts/modklin-loot.js");
            for _ in 0..100 {
                frame(vec![]);
                if script.is_file() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let p = LootPatchset::load(&game)?;
            assert_eq!(p.rules.len(), 1);
            assert!(
                matches!(&p.rules[0].actions[..], [
                    LootActionRule::RemoveLoot{filter:ItemFilterSpec::Id(old)},
                    LootActionRule::AddEntry(LootEntrySpec::Item{id,..}),
                    LootActionRule::AddWeightedPool{entries,..}
                ] if id=="demo:gem" && old=="demo:bone" && entries.len()==2),
                "{p:?}"
            );
            let js = fs::read_to_string(script)?;
            assert!(
                js.contains("addEntityModifier('demo:mob').killedByPlayer()"),
                "{js}"
            );
            assert!(
                js.contains("LootEntry.of('demo:gem')") && js.contains("LootEntry.empty()"),
                "{js}"
            );
        }
        Ok(())
    }

    #[test]
    fn archive_picker_shows_full_name_beside_a_narrow_panel() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let mods = fixture.path().join("mods");
        fs::create_dir(&mods)?;
        let name = "ArmorStatuses-1.21.1-0.1.1-NeoForge-with-long-build-identifier.jar";
        fs::write(mods.join(name), b"")?;
        let project = crate::project::open(fixture.path().into())?;
        let text = Language::Russian.text();
        let context = Context::default();
        crate::design::apply_theme(&context, false);
        let mut editor = ConfigEditor::default();
        let frame = |editor: &mut ConfigEditor, events| {
            context.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(760., 460.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.add_space(560.);
                            ui.vertical(|ui| {
                                editor.show_mods(ui, text, &project, false);
                            });
                        });
                    });
                },
            )
        };
        let position = |output: &FullOutput, label: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        let output = frame(&mut editor, vec![]);
        let point = position(&output, text.config_choose_jar).unwrap();
        for pressed in [true, false] {
            frame(
                &mut editor,
                vec![
                    Event::PointerMoved(point),
                    Event::PointerButton {
                        pos: point,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        let output = frame(&mut editor, vec![]);
        let item = position(&output, name).unwrap();
        assert!(item.x < point.x && item.x > 0.);
        editor.mod_picker_query = "no matching archive".into();
        assert!(position(&frame(&mut editor, vec![]), name).is_none());
        Ok(())
    }

    #[test]
    fn config_formats_have_distinct_badges_in_both_themes() {
        for dark in [false, true] {
            let (toml_label, toml_fg, toml_bg) = format_badge("General.TOML", dark).unwrap();
            let (json_label, json_fg, json_bg) = format_badge("endrem.json", dark).unwrap();
            assert_eq!(toml_label, "TOML");
            assert_eq!(json_label, "JSON");
            assert_ne!(toml_fg, json_fg);
            assert_ne!(toml_bg, json_bg);
            assert_eq!(format_badge("client.properties", dark).unwrap().0, "PROP");
            assert_eq!(format_badge("client.toml.bak", dark).unwrap().0, "BAK");
            assert!(format_badge("README", dark).is_none());
        }
    }

    fn finish_job(editor: &mut ConfigEditor) {
        let job = editor.pending.take().unwrap();
        let result = job.recv_timeout(Duration::from_secs(3)).unwrap();
        let (sender, receiver) = mpsc::channel();
        sender.send(result).unwrap();
        editor.pending = Some(receiver);
        editor.poll();
        assert!(editor.error.is_none());
    }

    #[test]
    fn opens_a_config_from_the_tree_on_both_languages() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/config"))?;
        fs::write(
            root.join("minecraft/config/example.toml"),
            "enabled = true\n",
        )?;
        fs::write(root.join("minecraft/config/server.toml"), "port = 1234\n")?;
        let project = crate::project::open(root.into())?;
        for language in [Language::Russian, Language::English] {
            for (width, light) in [(490., false), (970., true)] {
                let context = Context::default();
                crate::design::apply_theme(&context, light);
                let mut editor = ConfigEditor::default();
                let frame = |editor: &mut ConfigEditor, events| {
                    context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 420.))),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .show(ctx, |ui| editor.show(ui, language.text(), &project));
                        },
                    )
                };
                frame(&mut editor, vec![]);
                finish_job(&mut editor);
                let output = frame(&mut editor, vec![]);
                let point = output
                    .shapes
                    .iter()
                    .find_map(|clipped| match &clipped.shape {
                        Shape::Text(text) if text.galley.text().ends_with("example.toml") => {
                            Some(text.pos + text.galley.size() / 2.)
                        }
                        _ => None,
                    })
                    .unwrap();
                for pressed in [true, false] {
                    frame(
                        &mut editor,
                        vec![
                            Event::PointerMoved(point),
                            Event::PointerButton {
                                pos: point,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                }
                finish_job(&mut editor);
                assert_eq!(editor.tabs[editor.active].text, "enabled = true\n");
                assert!(!editor.dirty());
                editor.tabs[0].text = "enabled = false\n".into();
                let output = frame(&mut editor, vec![]);
                let point = output
                    .shapes
                    .iter()
                    .find_map(|clipped| match &clipped.shape {
                        Shape::Text(text) if text.galley.text().ends_with("server.toml") => {
                            Some(text.pos + text.galley.size() / 2.)
                        }
                        _ => None,
                    })
                    .unwrap();
                for pressed in [true, false] {
                    frame(
                        &mut editor,
                        vec![
                            Event::PointerMoved(point),
                            Event::PointerButton {
                                pos: point,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                }
                finish_job(&mut editor);
                assert_eq!(editor.tabs.len(), 2);
                assert_eq!(editor.tabs[editor.active].text, "port = 1234\n");
                assert_eq!(editor.tabs[0].text, "enabled = false\n");
                assert!(editor.dirty());
            }
        }
        Ok(())
    }

    #[test]
    fn recipe_page_picks_mod_machine_and_loads_template_in_both_languages() -> io::Result<()> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let jar = fs::File::create(root.join("minecraft/mods/create-test.jar"))?;
        let mut zip = zip::ZipWriter::new(jar);
        let options = SimpleFileOptions::default();
        zip.start_file("META-INF/neoforge.mods.toml", options)?;
        zip.write_all(
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"create\"\ndisplayName=\"Create\"\n",
        )?;
        zip.start_file("data/create/recipe/crush_one.json", options)?;
        zip.write_all(
            br#"{"type":"create:crushing","ingredients":[{"item":"minecraft:cobblestone"}],"results":[{"id":"minecraft:gravel","count":1}],"processing_time":120}"#,
        )?;
        zip.start_file("data/create/recipe/crush_two.json", options)?;
        zip.write_all(
            br#"{"type":"create:crushing","ingredients":[{"item":"minecraft:stone"}],"results":[{"id":"minecraft:cobblestone","count":1}]}"#,
        )?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;
        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for (size, dark) in [
                (vec2(760., 460.), true),
                (vec2(1200., 740.), false),
                (vec2(1920., 1080.), true),
                (vec2(2560., 1440.), true),
            ] {
                let context = Context::default();
                context.enable_accesskit();
                crate::design::apply_theme(&context, dark);
                let mut editor = ConfigEditor::default();
                let frame = |editor: &mut ConfigEditor, events| {
                    context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .show(ctx, |ui| editor.show_tools(ui, text, &project));
                        },
                    )
                };
                let position = |output: &FullOutput, label: &str| {
                    fn find(shape: &Shape, label: &str) -> Option<Pos2> {
                        match shape {
                            Shape::Text(text) if text.galley.text() == label => {
                                Some(text.pos + text.galley.size() * 0.5)
                            }
                            Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
                            _ => None,
                        }
                    }
                    output
                        .shapes
                        .iter()
                        .find_map(|clipped| find(&clipped.shape, label))
                };
                let click = |editor: &mut ConfigEditor, point: Pos2| {
                    for pressed in [true, false] {
                        frame(
                            editor,
                            vec![
                                Event::PointerMoved(point),
                                Event::PointerButton {
                                    pos: point,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                },
                            ],
                        );
                    }
                };

                let output = frame(&mut editor, vec![]);
                click(&mut editor, position(&output, text.recipe_builder).unwrap());
                frame(&mut editor, vec![]);
                finish_job(&mut editor);
                let mut output = frame(&mut editor, vec![]);
                for _ in 0..100 {
                    if position(&output, text.recipe_create_new).is_some() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    output = frame(&mut editor, vec![]);
                }
                assert!(position(&output, text.recipe_json).is_none());
                if size.x >= 960. {
                    let preview = position(&output, text.recipe_preview_title).unwrap();
                    let edit = position(&output, text.recipe_edit_exact).unwrap();
                    let create = position(&output, text.recipe_create_new).unwrap();
                    assert!(
                        preview.y < edit.y && edit.x < create.x && (edit.y - create.y).abs() < 2.
                    );
                }
                if size.x >= 1920. {
                    click(
                        &mut editor,
                        position(&output, text.recipe_edit_exact).unwrap(),
                    );
                    for _ in 0..100 {
                        output = frame(&mut editor, vec![]);
                        if position(&output, text.recipe_json).is_some() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    assert!(position(&output, text.recipe_code).is_some());
                    assert!(position(&output, text.recipe_json).is_some());
                    assert!(position(&output, text.recipe_ingredients).is_none());
                    assert!(
                        crate::item_picker::item_position(&output, "create:crushing").is_some()
                    );
                    click(&mut editor, position(&output, text.recipe_back).unwrap());
                    output = frame(&mut editor, vec![]);
                }
                click(
                    &mut editor,
                    position(&output, text.recipe_create_new).unwrap(),
                );
                frame(&mut editor, vec![]);
                let output = frame(&mut editor, vec![]);
                assert!(crate::item_picker::item_position(&output, "create:crushing").is_some());
                assert!(position(&output, text.recipe_back).is_some(), "{size:?}");
                click(&mut editor, position(&output, text.recipe_classic).unwrap());
                frame(&mut editor, vec![]);
                let output = frame(&mut editor, vec![]);
                if size.x >= 1920. {
                    let board = position(&output, text.recipe_output).unwrap();
                    let code = position(&output, text.recipe_code).unwrap();
                    let catalog = position(&output, text.recipe_search_name).unwrap();
                    let export = position(&output, text.recipe_export_json).unwrap();
                    let copy = position(&output, text.recipe_copy).unwrap();
                    let save = position(&output, text.recipe_save).unwrap();
                    let hand = position(&output, text.recipe_in_hand).unwrap();
                    let use_id = position(&output, text.recipe_use_id).unwrap();
                    assert!(board.x < catalog.x && code.x < catalog.x);
                    assert!(board.y < code.y && catalog.y < code.y);
                    assert!(catalog.x > size.x * 0.5 && catalog.x < size.x);
                    assert!(
                        export.x < copy.x && copy.x < save.x && save.x < catalog.x,
                        "{size:?}: export {export:?}, copy {copy:?}, save {save:?}, catalog {catalog:?}"
                    );
                    assert!(
                        (export.y - save.y).abs() < 4.,
                        "{size:?}: export {export:?}, copy {copy:?}, save {save:?}"
                    );
                    assert!(save.y > code.y && save.y < size.y);
                    assert!(hand.x < use_id.x && (hand.y - use_id.y).abs() < 10.);
                }
                let machine_button =
                    crate::item_picker::item_position(&output, text.recipe_machine).unwrap();
                assert!(machine_button.x > 0. && machine_button.x < size.x);
                assert!(machine_button.y > 0. && machine_button.y < size.y);
                click(&mut editor, machine_button);

                let expected_subtitle = format!("Create, {}: 2", text.recipe_machine_count);
                let start = std::time::Instant::now();
                let mut crushing = None;
                let mut has_subtitle = false;
                let mut has_hint = false;
                while start.elapsed() < Duration::from_secs(3) {
                    let output = frame(&mut editor, vec![]);
                    has_hint |= position(&output, text.recipe_pick_machine_or_existing).is_some();
                    has_subtitle |= position(&output, &expected_subtitle).is_some();
                    if let Some(point) = position(&output, "create:crushing") {
                        crushing = Some(point);
                        if has_subtitle {
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                assert!(has_hint, "empty machine state should show calm hint");
                assert!(has_subtitle, "machine row should show mod name and count");
                let crushing = crushing.expect("machine list should include create:crushing");
                click(&mut editor, crushing);

                let start = std::time::Instant::now();
                let mut loaded = false;
                while start.elapsed() < Duration::from_secs(3) {
                    let output = frame(&mut editor, vec![]);
                    if position(&output, text.recipe_json).is_some()
                        && position(&output, text.recipe_ingredients).is_some()
                        && (size.y < 500. || position(&output, text.recipe_results).is_some())
                    {
                        loaded = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                assert!(
                    loaded,
                    "machine template should load at {size:?} after click at {crushing:?}"
                );

                let output = frame(&mut editor, vec![]);
                assert!(position(&output, text.recipe_json).is_some());
                assert!(position(&output, text.recipe_machine_choose).is_some());
                if size.y >= 500. {
                    let recipe_id = position(&output, "create:crush_one").unwrap();
                    let another_machine = position(&output, text.recipe_machine_choose).unwrap();
                    assert!((recipe_id.y - another_machine.y).abs() < 5.);
                    assert!(position(&output, &format!("(6 {})", text.recipe_seconds)).is_some());
                    let add = position(&output, text.recipe_add).unwrap();
                    click(&mut editor, add);
                }

                let output = frame(&mut editor, vec![]);
                assert!(position(&output, text.config_close).is_none());
                assert!(editor.recipes_open());
                click(&mut editor, position(&output, text.tool_back).unwrap());
                assert!(!editor.recipe_visible);
            }
        }
        Ok(())
    }
}
