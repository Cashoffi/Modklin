use crate::{
    config_files as files,
    config_text::{Command, Editor},
    locale::Text,
    project::Project,
};
use eframe::egui::*;
use std::collections::BTreeSet;
use std::io;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum Update {
    Tree(files::Listing),
    Open(String, files::Document, Option<usize>),
    Save(String, files::Document),
    Folder(String),
    Search(files::Search),
    ModTree(String, files::Listing),
    Archive(String, files::Document),
}

const MAX_TABS: usize = 16;

enum ModAction {
    List(String),
    Open(String, String),
}

fn entry_button(
    ui: &mut Ui,
    name: &str,
    directory: bool,
    expanded: bool,
    selected: bool,
    enabled: bool,
) -> Response {
    let label = if directory {
        format!("      {name}")
    } else if let Some((_, extension)) = name.rsplit_once('.')
        && extension.len() <= 10
    {
        let badge = if extension.eq_ignore_ascii_case("properties") {
            "PROP".into()
        } else {
            extension.to_ascii_uppercase()
        };
        format!("{badge}  ·  {name}")
    } else {
        name.into()
    };
    let response = ui.add_enabled(enabled, Button::selectable(selected, label).truncate());
    if directory {
        let origin = pos2(response.rect.left() + 6., response.rect.center().y);
        let style = ui.style().interact(&response);
        let stroke = Stroke::new(1.1_f32, style.text_color());
        let points = if expanded {
            [vec2(0., -2.), vec2(2.5, 0.5), vec2(5., -2.)]
        } else {
            [vec2(1., -3.), vec2(3.5, -0.5), vec2(1., 2.)]
        };
        ui.painter().add(Shape::line(
            points.map(|point| origin + point).to_vec(),
            stroke,
        ));
        let folder = Rect::from_min_size(origin + vec2(8., -3.), vec2(9., 6.));
        ui.painter()
            .rect_stroke(folder, 1, stroke, StrokeKind::Inside);
        ui.painter().line_segment(
            [folder.left_top(), folder.left_top() + vec2(4., -1.)],
            stroke,
        );
    }
    response
}

#[derive(Default)]
pub struct ConfigEditor {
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
    mod_tree: Option<files::Listing>,
    mod_filter: String,
    mod_expanded: BTreeSet<String>,
    expanded: BTreeSet<String>,
    folder: Option<String>,
    file_filter: String,
    search_tab: bool,
    search_query: String,
    case_sensitive: bool,
    results: Option<files::Search>,
    create: Option<bool>,
    name: String,
    reload: bool,
}

impl ConfigEditor {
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
        match result {
            Err(error) => self.error = Some(error),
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
                            format!("• {name}")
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
            let modal = Modal::new(Id::new("config_close_tab")).show(ui.ctx(), |ui| {
                ui.label(t.config_confirm_close);
                ui.weak(&self.tabs[index].path);
                ui.horizontal(|ui| {
                    if ui.button(t.config_discard).clicked() {
                        self.close_tab(index);
                        self.close_confirmation = None;
                    }
                    if ui.button(t.cancel).clicked() {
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
        match editor.show(ui, t, writable, busy) {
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
        ComboBox::from_id_salt("config_mod_jar")
            .selected_text(self.mod_path.as_deref().unwrap_or(t.config_choose_jar))
            .truncate()
            .width(width)
            .show_ui(ui, |ui| {
                for file in project
                    .files
                    .iter()
                    .filter(|file| file.path.starts_with("mods/"))
                {
                    if ui
                        .add_enabled(
                            !busy,
                            Button::selectable(
                                self.mod_path.as_ref() == Some(&file.path),
                                file.path.as_str(),
                            )
                            .truncate(),
                        )
                        .clicked()
                    {
                        action = Some(ModAction::List(file.path.clone()));
                        ui.close();
                    }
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
            if ui
                .add_enabled(!busy, Button::new(t.config_refresh))
                .clicked()
            {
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
            let modal = Modal::new(Id::new("create_config")).show(ui.ctx(), |ui| {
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
                            Button::new(t.config_create),
                        )
                        .clicked()
                    {
                        create_action = Some((
                            directory,
                            self.folder
                                .as_ref()
                                .map_or_else(|| name.into(), |folder| format!("{folder}/{name}")),
                        ));
                    }
                    if ui.button(t.cancel).clicked() {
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
                        ui.selectable_value(&mut self.search_tab, false, t.files);
                        ui.selectable_value(&mut self.search_tab, true, t.config_content);
                    });
                    if self.search_tab {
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
                            .add_enabled(enabled, Button::new(t.config_content))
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
                            if self.search_tab {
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
        if let Some(action) = mod_action {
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
            if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
                self.active = index;
                self.tabs[index].line = line;
                self.select_parent(&path);
            } else if self.tabs.len() >= MAX_TABS {
                self.tab_limit = true;
            } else {
                let root = root.clone();
                self.spawn(ui.ctx(), move || {
                    let doc = files::read(&root, &path)?;
                    Ok(Update::Open(path, doc, line))
                });
            }
        } else if search {
            let root = root.clone();
            let query = self.search_query.trim().to_owned();
            let case = self.case_sensitive;
            self.spawn(ui.ctx(), move || {
                Ok(Update::Search(files::search(&root, &query, case)?))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::{fs, time::Duration};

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
}
