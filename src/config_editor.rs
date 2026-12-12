use crate::{config_files as files, locale::Text, project::Project};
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
}

struct Editor {
    path: String,
    original: Option<files::Document>,
    text: String,
    line: Option<usize>,
}

#[derive(Default)]
pub struct ConfigEditor {
    tree: Option<files::Listing>,
    pending: Option<Receiver<io::Result<Update>>>,
    error: Option<io::Error>,
    saved: bool,
    editor: Option<Editor>,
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
        self.editor.as_ref().is_some_and(|editor| {
            editor
                .original
                .as_ref()
                .is_none_or(|doc| editor.text != doc.text)
        })
    }

    fn spawn(&mut self, ctx: &Context, task: impl FnOnce() -> io::Result<Update> + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.pending = Some(receiver);
        self.error = None;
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
                self.editor = Some(Editor {
                    path,
                    text: doc.text.clone(),
                    original: Some(doc),
                    line,
                });
            }
            Ok(Update::Save(path, doc)) => {
                self.editor = Some(Editor {
                    path,
                    text: doc.text.clone(),
                    original: Some(doc),
                    line: None,
                });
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
        }
    }

    fn select_parent(&mut self, path: &str) {
        self.folder = path.rsplit_once('/').map(|(parent, _)| parent.into());
        for (index, _) in path.match_indices('/') {
            self.expanded.insert(path[..index].into());
        }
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
            ui.add_enabled_ui(writable && !busy && !dirty, |ui| {
                ui.menu_button(format!("＋ {}", t.config_create), |ui| {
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
            if busy {
                ui.spinner();
                ui.weak(t.config_working);
            } else if dirty {
                ui.strong(t.config_unsaved);
            } else if self.saved {
                ui.weak(t.config_saved);
            }
        });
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
                self.editor = Some(Editor {
                    path,
                    original: None,
                    text: String::new(),
                    line: None,
                });
            }
        }

        ui.separator();
        let mut open = None;
        let mut search = false;
        let width = (ui.available_width() * 0.37).clamp(150., 300.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(width);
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
                                            .add_enabled(!busy && !dirty, row)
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
                                        let prefix = if entry.directory {
                                            if self.expanded.contains(&entry.path) {
                                                "▾ "
                                            } else {
                                                "▸ "
                                            }
                                        } else {
                                            ""
                                        };
                                        let selected = if entry.directory {
                                            self.folder.as_ref() == Some(&entry.path)
                                        } else {
                                            self.editor
                                                .as_ref()
                                                .is_some_and(|doc| doc.path == entry.path)
                                        };
                                        if ui
                                            .add_enabled(
                                                entry.directory || !busy && !dirty,
                                                Button::selectable(
                                                    selected,
                                                    format!("{prefix}{name}"),
                                                )
                                                .truncate(),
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
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                let Some(editor) = &mut self.editor else {
                    ui.weak(t.config_pick);
                    return;
                };
                ui.add(Label::new(RichText::new(&editor.path).strong()).truncate())
                    .on_hover_text(&editor.path);
                let mut save = false;
                let mut discard = false;
                ui.horizontal_wrapped(|ui| {
                    save = ui
                        .add_enabled(writable && dirty && !busy, Button::new(t.config_save))
                        .clicked()
                        || writable
                            && dirty
                            && !busy
                            && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::S));
                    discard = ui
                        .add_enabled(dirty && !busy, Button::new(t.config_discard))
                        .clicked();
                    if let Some(line) = editor.line {
                        ui.weak(format!("#{line}"));
                    }
                });
                if save {
                    let root = root.clone();
                    let path = editor.path.clone();
                    let text = editor.text.clone();
                    let original = editor.original.clone();
                    self.spawn(ui.ctx(), move || {
                        let doc = files::save(&root, &path, original, text)?;
                        Ok(Update::Save(path, doc))
                    });
                    return;
                }
                if discard {
                    self.editor = None;
                    self.error = None;
                    return;
                }
                let id = ui.id().with(("config_text", &editor.path));
                ScrollArea::both()
                    .id_salt("config_editor_scroll")
                    .show(ui, |ui| {
                        let mut read_only = editor.text.as_str();
                        let buffer: &mut dyn TextBuffer = if writable && !busy {
                            &mut editor.text
                        } else {
                            &mut read_only
                        };
                        let output = TextEdit::multiline(buffer)
                            .id(id)
                            .code_editor()
                            .desired_width(ui.available_width())
                            .desired_rows(18)
                            .show(ui);
                        if let Some(line) = editor.line.take() {
                            let start = editor
                                .text
                                .split_inclusive('\n')
                                .take(line.saturating_sub(1))
                                .map(|s| s.chars().count())
                                .sum();
                            let cursor = text::CCursor::new(start);
                            ui.scroll_to_rect(
                                output
                                    .galley
                                    .pos_from_cursor(cursor)
                                    .translate(output.galley_pos.to_vec2()),
                                Some(Align::Center),
                            );
                            let mut state = output.state;
                            state
                                .cursor
                                .set_char_range(Some(text::CCursorRange::one(cursor)));
                            state.store(ui.ctx(), id);
                            output.response.request_focus();
                            ui.ctx().request_repaint();
                        }
                    });
            });
        });
        if let Some((path, line)) = open {
            let root = root.clone();
            self.spawn(ui.ctx(), move || {
                let doc = files::read(&root, &path)?;
                Ok(Update::Open(path, doc, line))
            });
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
                        Shape::Text(text) if text.galley.text() == "example.toml" => {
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
                assert_eq!(editor.editor.as_ref().unwrap().text, "enabled = true\n");
                assert!(!editor.dirty());
                frame(&mut editor, vec![]);
            }
        }
        Ok(())
    }
}
