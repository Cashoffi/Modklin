use crate::{
    locale::{GitText, Language, Text},
    project_git::{Action, Error, Repo, State},
    settings::Settings,
};
use eframe::egui::{self, Context, Ui};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
};

struct Update {
    state: Result<State, Error>,
    result: Result<Option<Vec<String>>, Error>,
    action: Action,
}
#[derive(Default)]
pub struct GitView {
    state: Option<State>,
    job: Option<Receiver<Update>>,
    error: Option<Error>,
    message: String,
    name: String,
    repos: Option<Vec<String>>,
    selected: String,
    confirm: Option<Action>,
    done: Option<Action>,
    active: bool,
    writing: bool,
}
impl GitView {
    pub fn busy(&self) -> bool {
        self.writing
    }
    pub fn leave(&mut self) {
        self.active = false;
        self.repos = None;
        self.selected.clear();
        self.confirm = None;
    }
    fn start(&mut self, ctx: &Context, root: &Path, settings: Settings, action: Action) {
        let repo = Repo::new(root.to_owned(), settings);
        let expected = if matches!(action, Action::Status | Action::List) {
            State::default()
        } else {
            self.state.clone().unwrap_or_default()
        };
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.error = None;
        self.done = None;
        self.writing = !matches!(action, Action::Status | Action::List);
        if matches!(action, Action::List) {
            self.repos = None;
            self.selected.clear();
        }
        std::thread::spawn(move || {
            let result = repo.apply(&action, &expected);
            let state = repo.status();
            let _ = tx.send(Update {
                state,
                result,
                action,
            });
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) -> bool {
        let Some(job) = &self.job else { return false };
        let result = match job.try_recv() {
            Ok(update) => update,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => {
                self.job = None;
                self.writing = false;
                self.error = Some(Error::Git);
                return false;
            }
        };
        self.job = None;
        self.writing = false;
        self.state = match result.state {
            Ok(s) => Some(s),
            Err(e) => {
                self.error = Some(e);
                None
            }
        };
        match result.result {
            Err(e) => {
                self.error = Some(e);
                false
            }
            Ok(repos) => {
                if let Some(repos) = repos {
                    self.selected = repos.first().cloned().unwrap_or_default();
                    self.repos = Some(repos);
                }
                if matches!(result.action, Action::Commit(_)) {
                    self.message.clear();
                }
                if matches!(result.action, Action::Create(_)) {
                    self.name.clear();
                }
                let reload = matches!(result.action, Action::Pull | Action::Revert);
                if !matches!(result.action, Action::Status | Action::List) {
                    self.done = Some(result.action);
                }
                reload
            }
        }
    }
    pub fn show(&mut self, ui: &mut Ui, t: &Text, root: &Path, settings: Settings, blocked: bool) {
        let l = t.git();
        let prefs = if t.russian {
            Language::Russian
        } else {
            Language::English
        }
        .preferences();
        if !self.active && self.job.is_none() {
            self.active = true;
            self.start(ui.ctx(), root, settings.clone(), Action::Status);
        }
        let mut next = None;
        let free = self.job.is_none() && self.confirm.is_none();
        ui.horizontal_wrapped(|ui| {
            ui.heading(egui::RichText::new(l.title).size(27.));
            if ui.add_enabled(free, egui::Button::new(l.refresh)).clicked() {
                next = Some(Action::Status);
            }
            if self.job.is_some() {
                ui.spinner();
            }
            if let Some(e) = self.error {
                ui.colored_label(ui.visuals().error_fg_color, error_text(e, &l, prefs.vault));
            } else if let Some(done) = &self.done {
                ui.label(if matches!(done, Action::Revert) {
                    l.stash
                } else {
                    l.done
                });
            }
        });
        ui.weak(root.display().to_string());
        if blocked {
            ui.label(l.busy);
        }
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let Some(state) = &self.state else { return };
            ui.add_enabled_ui(free && !blocked, |ui| {
                if !state.initialized {
                    ui.label(l.init_hint);
                    if settings.ignore {
                        ui.weak(l.ignore);
                    }
                    if ui.button(l.init).clicked() {
                        next = Some(Action::Init)
                    }
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.strong(l.branch);
                    ui.monospace(if state.branch.is_empty() {
                        l.detached
                    } else {
                        &state.branch
                    });
                    ui.separator();
                    ui.label(state.origin.as_deref().unwrap_or(l.none));
                    if ui
                        .add_enabled(state.origin.is_some(), egui::Button::new(l.push))
                        .clicked()
                    {
                        next = Some(Action::Push);
                    }
                    if ui
                        .add_enabled(state.origin.is_some(), egui::Button::new(l.pull))
                        .clicked()
                    {
                        next = Some(Action::Pull);
                    }
                });
                ui.collapsing(l.link, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(l.visibility);
                        ui.strong(if settings.public {
                            prefs.public
                        } else {
                            prefs.private
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.name)
                                .hint_text(l.repo)
                                .desired_width(200.),
                        );
                        if ui
                            .add_enabled(!self.name.trim().is_empty(), egui::Button::new(l.create))
                            .clicked()
                        {
                            self.confirm = Some(Action::Create(self.name.trim().to_owned()));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(l.list).clicked() {
                            next = Some(Action::List);
                        }
                        if let Some(repos) = &self.repos {
                            if repos.is_empty() {
                                ui.label(l.no_repos);
                            } else {
                                egui::ComboBox::from_id_salt("github_repos")
                                    .selected_text(&self.selected)
                                    .show_ui(ui, |ui| {
                                        for name in repos {
                                            ui.selectable_value(
                                                &mut self.selected,
                                                name.clone(),
                                                name,
                                            );
                                        }
                                    });
                                if ui.button(l.bind).clicked() {
                                    self.confirm = Some(Action::Bind(self.selected.clone()));
                                }
                            }
                        }
                    });
                });
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.message)
                        .hint_text(l.message)
                        .desired_width(ui.available_width()),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button(l.commit).clicked() {
                        next = Some(Action::Commit(self.message.clone()));
                    }
                    if ui
                        .add_enabled(!state.changes.is_empty(), egui::Button::new(l.revert))
                        .clicked()
                    {
                        self.confirm = Some(Action::Revert);
                    }
                });
            });
            if let Some(action) = self.confirm.clone() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    match &action {
                        Action::Revert => {
                            ui.label(l.warn);
                        }
                        Action::Create(name) | Action::Bind(name) => {
                            ui.strong(name);
                            if state.origin.is_some() {
                                ui.label(l.replace);
                            }
                        }
                        _ => {}
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!blocked, egui::Button::new(l.confirm))
                            .clicked()
                        {
                            next = self.confirm.take();
                        }
                        if ui.button(t.cancel).clicked() {
                            self.confirm = None;
                        }
                    });
                });
            }
            if !state.initialized {
                return;
            }
            ui.separator();
            ui.strong(format!("{} ({})", l.changes, state.changes.len()));
            if state.changes.is_empty() {
                ui.weak(l.clean);
            }
            for change in &state.changes {
                let label = if change.code.contains('R') {
                    l.renamed
                } else if change.code.contains('D') {
                    l.removed
                } else if change.code.contains(['A', '?']) {
                    l.new
                } else {
                    l.edited
                };
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(&change.code);
                    ui.label(label);
                    if let Some(old) = &change.from {
                        ui.weak(old);
                    }
                    ui.label(&change.path);
                });
            }
        });
        if let Some(action) = next {
            self.start(ui.ctx(), root, settings, action);
        }
    }
}
#[test]
fn git_screen_languages() {
    for language in [Language::Russian, Language::English] {
        let ctx = Context::default();
        let mut view = GitView {
            active: true,
            state: Some(State {
                initialized: true,
                branch: "main".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let t = language.text();
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                view.show(ui, t, Path::new("demo"), Settings::default(), false)
            });
        });
        for label in [t.git().commit, t.git().clean, t.git().refresh] {
            assert!(
                out.shapes.iter().any(
                    |item| matches!(&item.shape,egui::Shape::Text(x) if x.galley.text()==label)
                ),
                "{label}"
            );
        }
    }
}
fn error_text(e: Error, l: &GitText, vault: &'static str) -> &'static str {
    match e {
        Error::Missing => l.missing,
        Error::Io => l.io,
        Error::Git => l.git,
        Error::Empty => l.empty,
        Error::Identity => l.identity,
        Error::Message => l.no_message,
        Error::Conflict => l.conflict,
        Error::Dirty => l.dirty,
        Error::Network => l.network,
        Error::Remote => l.remote,
        Error::Login => l.login,
        Error::Vault => vault,
        Error::Api => l.api,
        Error::Protected => l.protected,
        Error::NoHead => l.head,
        Error::Changed => l.changed,
        Error::Branch => l.no_branch,
    }
}
