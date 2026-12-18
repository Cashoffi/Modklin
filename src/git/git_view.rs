use crate::ui::mc_theme::mc_button;
use crate::{
    github::Invitation,
    locale::{GitText, Language, Text},
    project_git::{Action, Branch, Error, Outcome, Repo, Revision, State, valid_login},
    settings::Settings,
};
use eframe::egui::{self, Context, Ui};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
};

#[derive(Default)]
struct History {
    compare: Option<Branch>,
    offset: usize,
    rows: Vec<Revision>,
    selected: usize,
    files: Vec<String>,
    job: Option<Receiver<Result<HistoryData, Error>>>,
    error: bool,
    loaded: bool,
}
enum HistoryData {
    Page(Vec<Revision>),
    Files(Vec<String>),
}
impl History {
    fn load(&mut self, ctx: &Context, repo: Repo, head: String, files_only: bool) {
        let compare = self.compare.clone();
        let offset = self.offset;
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.error = false;
        self.loaded = true;
        self.files.clear();
        if !files_only {
            self.rows.clear();
            self.selected = 0;
        }
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let result = if files_only {
                repo.revision_files(&head).map(HistoryData::Files)
            } else {
                repo.history(&head, compare.as_ref(), offset)
                    .map(HistoryData::Page)
            };
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }
    fn show(&mut self, ui: &mut Ui, l: &GitText, state: &State, root: &Path, settings: &Settings) {
        let Some(head) = &state.head else {
            ui.weak(l.no_commits);
            return;
        };
        let repo = || Repo::new(root.to_owned(), settings.clone());
        let mut page = !self.loaded;
        let mut files = false;
        if let Some(job) = &self.job {
            match job.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    self.job = None;
                    match result {
                        Ok(Ok(HistoryData::Page(rows))) => {
                            self.rows = rows;
                            files = true;
                        }
                        Ok(Ok(HistoryData::Files(paths))) => self.files = paths,
                        _ => self.error = true,
                    }
                }
            }
        }
        let before = self.compare.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(l.compare);
            egui::ComboBox::from_id_salt("compare_branch")
                .selected_text(
                    self.compare
                        .as_ref()
                        .map(branch_label)
                        .unwrap_or_else(|| l.all_commits.into()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.compare, None, l.all_commits);
                    for b in &state.branches {
                        if b.remote || b.name != state.branch {
                            ui.selectable_value(
                                &mut self.compare,
                                Some(b.clone()),
                                branch_label(b),
                            );
                        }
                    }
                });
            if self.offset > 0 && ui.add(mc_button(l.previous)).clicked() {
                self.offset -= 50;
                page = true;
            }
            if self.rows.len() > 50 && ui.add(mc_button(l.next)).clicked() {
                self.offset += 50;
                page = true;
            }
            if self.job.is_some() {
                ui.spinner();
            }
        });
        if before != self.compare {
            self.offset = 0;
            page = true;
        }
        if self.compare.is_some() {
            ui.weak(l.unique);
        }
        if page {
            self.load(ui.ctx(), repo(), head.clone(), false);
            return;
        }
        if self.error {
            ui.colored_label(ui.visuals().error_fg_color, l.git);
        }
        if self.rows.is_empty() {
            if self.job.is_none() && !self.error {
                ui.weak(l.no_commits);
            }
            return;
        }
        let height = ui.available_height().clamp(170., 620.);
        ui.columns(2, |cols| {
            egui::ScrollArea::vertical()
                .id_salt(("commits", self.offset))
                .max_height(height)
                .show(&mut cols[0], |ui| {
                    for (i, row) in self.rows.iter().take(50).enumerate() {
                        if ui
                            .add(
                                egui::Button::selectable(self.selected == i, &row.subject)
                                    .truncate()
                                    .min_size(egui::vec2(ui.available_width(), 25.)),
                            )
                            .on_hover_text(&row.subject)
                            .clicked()
                        {
                            self.selected = i;
                            files = true;
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!("{} · {}", row.author, row.date))
                                    .weak()
                                    .small(),
                            )
                            .truncate(),
                        );
                        ui.separator();
                    }
                });
            let row = &self.rows[self.selected];
            egui::ScrollArea::vertical()
                .id_salt(("revision", &row.hash))
                .max_height(height)
                .show(&mut cols[1], |ui| {
                    ui.strong(&row.subject);
                    ui.label(format!("{} · {}", row.author, row.date));
                    ui.monospace(&row.hash);
                    ui.separator();
                    ui.strong(l.files);
                    if !files {
                        for path in &self.files {
                            ui.label(path);
                        }
                    }
                });
        });
        if files {
            self.load(
                ui.ctx(),
                repo(),
                self.rows[self.selected].hash.clone(),
                true,
            );
        }
    }
}
fn branch_label(b: &Branch) -> String {
    if b.remote {
        format!("origin/{}", b.name)
    } else {
        b.name.clone()
    }
}
#[derive(Default)]
struct Picker {
    query: String,
    name: String,
}
impl Picker {
    fn show(&mut self, ui: &mut Ui, l: &GitText, state: &State, next: &mut Option<Action>) {
        ui.strong(l.branch);
        egui::ComboBox::from_id_salt("current_branch")
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(176.)
            .height(360.)
            .selected_text(if state.branch.is_empty() {
                l.detached
            } else {
                &state.branch
            })
            .show_ui(ui, |ui| {
                ui.set_width(300.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(l.filter)
                        .desired_width(ui.available_width()),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.name)
                            .hint_text(l.new_branch)
                            .desired_width(135.),
                    );
                    if ui
                        .add_enabled(
                            !self.name.trim().is_empty(),
                            mc_button(l.create_branch).emerald(),
                        )
                        .clicked()
                    {
                        *next = Some(Action::NewBranch(self.name.trim().to_owned()));
                        ui.close();
                    }
                });
                let query = self.query.trim().to_lowercase();
                let mut found = false;
                for remote in [false, true] {
                    let mut header = false;
                    for b in state
                        .branches
                        .iter()
                        .filter(|b| b.remote == remote && b.name.to_lowercase().contains(&query))
                    {
                        if remote
                            && state
                                .branches
                                .iter()
                                .any(|local| !local.remote && local.name == b.name)
                        {
                            continue;
                        }
                        if !header {
                            ui.separator();
                            ui.weak(if remote { l.remote_branches } else { l.local });
                            header = true;
                        }
                        found = true;
                        let current = !remote && b.name == state.branch;
                        if ui.selectable_label(current, branch_label(b)).clicked() {
                            if !current {
                                *next = Some(Action::Switch(b.clone()));
                            }
                            ui.close();
                        }
                    }
                }
                if !found {
                    ui.weak(l.no_matches);
                }
            });
    }
}
struct Update {
    state: Result<State, Error>,
    result: Result<Outcome, Error>,
    action: Action,
}
#[derive(Default)]
pub struct GitView {
    checked: Option<std::time::Instant>,
    login: String,
    invitation: Option<Invitation>,
    picker: Picker,
    history: History,
    show_history: bool,
    state: Option<State>,
    job: Option<Receiver<Update>>,
    error: Option<Error>,
    message: String,
    name: String,
    repos: Option<Vec<String>>,
    selected: String,
    collisions: Vec<String>,
    confirm: Option<Action>,
    done: Option<Action>,
    active: bool,
    writing: bool,
}
impl GitView {
    pub fn busy(&self) -> bool {
        self.writing
    }
    pub fn refresh_status(&mut self, ctx: &Context, root: &Path, settings: &Settings) {
        let interval = std::time::Duration::from_secs(10);
        if self.job.is_none() && self.checked.is_none_or(|last| last.elapsed() >= interval) {
            self.start(ctx, root, settings.clone(), Action::Status);
        }
        ctx.request_repaint_after(interval);
    }
    pub fn summary(&self, t: &Text) -> String {
        match &self.state {
            Some(s) if s.initialized => {
                format!("{} • {} {}", s.branch, s.changes.len(), t.git_changes)
            }
            Some(_) => t.git_none.into(),
            None if self.error.is_some() => t.git_error.into(),
            None => t.git_wait.into(),
        }
    }
    pub fn leave(&mut self) {
        self.active = false;
        self.repos = None;
        self.selected.clear();
        self.collisions.clear();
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
        self.invitation = None;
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
        self.history = History::default();
        self.checked = Some(std::time::Instant::now());
        self.state = match result.state {
            Ok(s) => Some(s),
            Err(e) => {
                self.error = Some(e);
                None
            }
        };
        if matches!(result.action, Action::Connect(_)) {
            self.collisions.clear();
        }
        match result.result {
            Ok(Outcome::Collisions(paths)) => {
                self.collisions = paths;
                false
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
            Ok(outcome) => {
                if let Outcome::Invitation(result) = outcome {
                    self.invitation = Some(result);
                    self.login.clear();
                }
                if let Outcome::Repositories(repos) = outcome {
                    self.selected = repos.first().cloned().unwrap_or_default();
                    self.repos = Some(repos);
                }
                if matches!(result.action, Action::Commit(_) | Action::Send(_)) {
                    self.message.clear();
                }
                if matches!(result.action, Action::Create(_)) {
                    self.name.clear();
                }
                if matches!(result.action, Action::NewBranch(_) | Action::Switch(_)) {
                    self.picker = Picker::default();
                }
                let reload = matches!(
                    result.action,
                    Action::Connect(_) | Action::Pull | Action::Revert | Action::Switch(_)
                );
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
            if ui.add_enabled(free, mc_button(l.refresh)).clicked() {
                next = Some(Action::Status);
            }
            if self.job.is_some() {
                ui.spinner();
            }
            if let Some(e) = self.error {
                ui.colored_label(ui.visuals().error_fg_color, error_text(e, &l, prefs.vault));
            } else if let (Some(invitation), Some(Action::Invite(_, login))) =
                (self.invitation, &self.done)
            {
                let message = match invitation {
                    Invitation::Sent => l.sent,
                    Invitation::AlreadyMember => l.member,
                    Invitation::Granted => l.granted,
                };
                ui.label(format!("@{login} · {message}"));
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
                if state.head.is_none() {
                    ui.strong(l.connect);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.selected)
                                .desired_width(300.)
                                .hint_text("https://github.com/owner/repo.git"),
                        );
                        if ui.add(mc_button(l.list)).clicked() {
                            next = Some(Action::List)
                        }
                        if let Some(repos) = &self.repos {
                            egui::ComboBox::from_id_salt("join_repo")
                                .selected_text(l.repo)
                                .show_ui(ui, |ui| {
                                    for name in repos {
                                        ui.selectable_value(&mut self.selected, name.clone(), name);
                                    }
                                });
                        }
                        if ui
                            .add_enabled(!self.selected.trim().is_empty(), mc_button(l.bind))
                            .clicked()
                        {
                            next = Some(Action::Connect(self.selected.trim().into()))
                        }
                    });
                    if !self.collisions.is_empty() {
                        ui.strong(l.conflict);
                        ui.monospace(self.collisions.join("\n"));
                    }
                    ui.separator();
                }
                if !state.initialized {
                    ui.label(l.init_hint);
                    if settings.ignore {
                        ui.weak(l.ignore);
                    }
                    if ui.add(mc_button(l.init).emerald()).clicked() {
                        next = Some(Action::Init)
                    }
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    if state.origin.is_some() && self.collisions.is_empty() {
                        if ui.add(mc_button(l.pull).emerald()).clicked() {
                            next = Some(Action::Pull)
                        }
                        if ui.add(mc_button(l.send).emerald()).clicked() {
                            next = Some(Action::Send(self.message.clone()))
                        }
                        ui.separator();
                    }
                    self.picker.show(ui, &l, state, &mut next);
                    ui.separator();
                    ui.label(state.origin.as_deref().unwrap_or(l.none));
                    if ui
                        .add_enabled(state.origin.is_some(), mc_button(l.fetch))
                        .clicked()
                    {
                        next = Some(Action::Fetch);
                    }
                    if ui
                        .add_enabled(state.origin.is_some(), mc_button(l.push))
                        .clicked()
                    {
                        next = Some(Action::Push);
                    }
                });
                ui.collapsing(l.team, |ui| {
                    let Some(repo) = state.github_repo() else {
                        ui.weak(l.link_first);
                        return;
                    };
                    ui.weak(l.help);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login)
                                .hint_text(l.username)
                                .desired_width(185.),
                        );
                        let login = self
                            .login
                            .trim()
                            .strip_prefix('@')
                            .unwrap_or(self.login.trim());
                        if ui
                            .add_enabled(!login.is_empty(), mc_button(l.invite))
                            .clicked()
                        {
                            if valid_login(login) {
                                self.confirm = Some(Action::Invite(repo.into(), login.into()));
                            } else {
                                self.error = Some(Error::InvalidLogin);
                            }
                        }
                        if ui.add(mc_button(l.copy_url)).clicked() {
                            ui.ctx().copy_text(format!("https://github.com/{repo}.git"));
                        }
                    });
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
                            .add_enabled(
                                !self.name.trim().is_empty(),
                                mc_button(l.create).emerald(),
                            )
                            .clicked()
                        {
                            self.confirm = Some(Action::Create(self.name.trim().to_owned()));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(mc_button(l.list)).clicked() {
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
                                if ui.add(mc_button(l.bind)).clicked() {
                                    self.confirm = Some(Action::Bind(self.selected.clone()));
                                }
                            }
                        }
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    crate::ui::mc_theme::choice(
                        ui,
                        &mut self.show_history,
                        false,
                        format!("{} ({})", l.changes, state.changes.len()),
                    );
                    crate::ui::mc_theme::choice(ui, &mut self.show_history, true, l.history);
                });
                if self.show_history {
                    return;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.message)
                        .hint_text(l.message)
                        .desired_width(ui.available_width()),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.add(mc_button(l.commit).emerald()).clicked() {
                        next = Some(Action::Commit(self.message.clone()));
                    }
                    if ui
                        .add_enabled(!state.changes.is_empty(), mc_button(l.revert).red())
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
                        Action::Invite(repo, login) => {
                            ui.strong(format!("@{login} · {repo}"));
                            ui.label(l.access);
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
                            .add_enabled(!blocked, mc_button(l.confirm).emerald())
                            .clicked()
                        {
                            next = self.confirm.take();
                        }
                        if ui.add(mc_button(t.cancel)).clicked() {
                            self.confirm = None;
                        }
                    });
                });
            }
            if !state.initialized {
                return;
            }
            ui.separator();
            if self.show_history {
                if self.job.is_none() {
                    self.history.show(ui, &l, state, root, &settings);
                }
                return;
            }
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
                origin: Some("https://github.com/demo/pack.git".into()),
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
        for label in [
            t.git().commit,
            t.git().clean,
            t.git().refresh,
            t.git().history,
            t.git().push,
            t.git().pull,
            t.git().send,
            t.git().connect,
            t.git().fetch,
            t.git().branch,
        ] {
            assert!(
                out.shapes.iter().any(
                    |item| matches!(&item.shape,egui::Shape::Text(x) if x.galley.text()==label)
                ),
                "{label}"
            );
        }
    }
}
#[test]
fn branch_dropdown_selects_local_and_remote() {
    for language in [Language::Russian, Language::English] {
        let ctx = Context::default();
        let mut picker = Picker::default();
        let mut next = None;
        let l = language.text().git();
        let state = State {
            branch: "main".into(),
            branches: vec![
                Branch {
                    name: "main".into(),
                    remote: false,
                },
                Branch {
                    name: "pack".into(),
                    remote: false,
                },
                Branch {
                    name: "test".into(),
                    remote: true,
                },
            ],
            ..Default::default()
        };
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| picker.show(ui, &l, &state, &mut next));
                },
            )
        };
        let mut click = |label: &str| {
            draw(vec![]);
            let out = draw(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(x) if x.galley.text() == label => {
                        Some(x.pos + x.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{label}"));
            draw(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                draw(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
        };
        click("main");
        let remote = language == Language::Russian;
        click(if remote { "origin/test" } else { "pack" });
        assert!(matches!(next,Some(Action::Switch(b)) if b.remote==remote));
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
        Error::InvalidLogin => l.bad_login,
        Error::InvitationFailed => l.invite_failed,
        Error::Vault => vault,
        Error::Api => l.api,
        Error::Protected => l.protected,
        Error::NoHead => l.head,
        Error::Changed => l.changed,
        Error::Branch => l.no_branch,
        Error::InvalidBranch => l.invalid,
    }
}

#[test]
fn shell_git_summary() {
    let t = crate::Language::English.text();
    let mut git = GitView {
        state: Some(State::default()),
        ..Default::default()
    };
    assert_eq!(git.summary(t), "No repository");
    git.state = Some(State {
        initialized: true,
        branch: "feature/demo".into(),
        ..Default::default()
    });
    assert_eq!(git.summary(t), "feature/demo • 0 changed");
}
