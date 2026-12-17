use crate::ui::mc_theme::{choice, mc_button, mc_panel_frame};
use crate::{
    github::{self, Error, Event, vault},
    locale::{Language, SettingsText, Text},
};
use eframe::egui::{self, Context, Ui};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

fn license_text(language: Language) -> String {
    let document = match language {
        Language::English => include_str!("../../LICENSE.md"),
        Language::Russian => include_str!("../../LICENSE.ru.md"),
    };
    document
        .lines()
        .skip_while(|line| !line.starts_with("# "))
        .map(|line| line.trim_start_matches('#').trim_start())
        .collect::<Vec<_>>()
        .join("\n")
}

fn portable_dir(exe: &std::path::Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    dir.join("Modklin.portable")
        .is_file()
        .then(|| dir.join("Data"))
}

pub fn portable_data() -> Option<&'static std::path::Path> {
    static DATA: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DATA.get_or_init(|| portable_dir(&std::env::current_exe().ok()?))
        .as_deref()
}
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(data) = portable_data() {
        return Some(data.join("cache"));
    }
    let var = if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "XDG_CACHE_HOME"
    };
    Some(
        PathBuf::from(std::env::var_os(var)?)
            .join("Modklin")
            .join("cache"),
    )
}

#[derive(Default, Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
#[serde(default)]
pub struct Filters {
    pub hide_removed: bool,
    pub show_readonly: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub language: Language,
    pub scale: f32,
    pub pixel_everywhere: bool,
    folder: PathBuf,
    pub reopen: bool,
    pub check_updates: bool,
    pub name: String,
    pub email: String,
    pub public: bool,
    pub ignore: bool,
    pub git: PathBuf,
    pub editor: PathBuf,
    pub remember: bool,
    pub filters: Filters,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::English,
            scale: 1.,
            pixel_everywhere: false,
            folder: Default::default(),
            reopen: false,
            check_updates: true,
            name: String::new(),
            email: String::new(),
            public: false,
            ignore: true,
            git: Default::default(),
            editor: Default::default(),
            remember: false,
            filters: Default::default(),
        }
    }
}
impl Settings {
    fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn apply_appearance(&self, ctx: &Context) {
        ctx.set_theme(egui::Theme::Dark);
        crate::ui::mc_theme::apply(ctx, false, self.pixel_everywhere);
    }
    pub fn load(raw: Option<String>, language: Language) -> Self {
        let mut s = raw
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or(Self {
                language,
                ..Default::default()
            });
        s.scale = s.scale.clamp(0.85, 1.5);
        if !s.remember {
            s.filters = Filters::default();
        }
        s
    }
    pub fn dialog(&self) -> rfd::FileDialog {
        let d = rfd::FileDialog::new();
        if self.folder.as_os_str().is_empty() {
            d
        } else {
            d.set_directory(&self.folder)
        }
    }
}

#[derive(Default)]
struct Git {
    path: PathBuf,
    name: String,
    email: String,
}
pub fn git_path() -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|v| {
        std::env::split_paths(&v)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(if cfg!(windows) { "git.exe" } else { "git" }))
            .find(|p| p.is_file())
    })
}
fn detect() -> Git {
    let Some(path) = git_path() else {
        return Git::default();
    };
    let get = |key: &str| {
        let mut cmd = Command::new(&path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.args(["config", "--global", "--get", key])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    };
    Git {
        name: get("user.name"),
        email: get("user.email"),
        path,
    }
}

#[derive(Default)]
enum UpdateState {
    #[default]
    Idle,
    Current,
    Unavailable,
    Available(crate::updater::Update),
    Installing,
    Installed,
    Failed,
}
#[derive(Default)]
pub struct Updates {
    started: bool,
    dismissed: bool,
    state: UpdateState,
    job: Option<Receiver<UpdateState>>,
}
impl Updates {
    fn run(&mut self, ctx: &Context, job: impl FnOnce() -> UpdateState + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.dismissed = false;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }
    fn check(&mut self, ctx: &Context) {
        self.state = UpdateState::Idle;
        self.run(ctx, || match crate::updater::check() {
            Ok(Some(update)) => UpdateState::Available(update),
            Ok(None) => UpdateState::Current,
            Err(()) => UpdateState::Unavailable,
        })
    }
    pub fn poll(&mut self, ctx: &Context, automatic: bool) {
        if !self.started {
            self.started = true;
            if automatic && !cfg!(debug_assertions) {
                self.check(ctx)
            }
        }
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(state) => self.state = state,
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                    return;
                }
                Err(_) => self.state = UpdateState::Failed,
            }
            self.job = None;
        }
    }
    pub fn installing(&self) -> bool {
        matches!(self.state, UpdateState::Installing)
    }
    pub fn notify(&self) -> bool {
        !self.dismissed
            && matches!(
                self.state,
                UpdateState::Available(_)
                    | UpdateState::Installing
                    | UpdateState::Installed
                    | UpdateState::Failed
            )
    }
    pub fn show(&mut self, ui: &mut Ui, l: &SettingsText, banner: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(concat!("Modklin ", env!("CARGO_PKG_VERSION")));
            if self.job.is_some() {
                ui.spinner();
                return;
            }
            match &self.state {
                UpdateState::Available(update) => {
                    ui.colored_label(crate::ui::mc_theme::GOLD, format!("v{}", update.version));
                    if cfg!(all(windows, target_arch = "x86_64", not(debug_assertions)))
                        && ui.add(mc_button(l.install).emerald()).clicked()
                    {
                        let UpdateState::Available(update) =
                            std::mem::replace(&mut self.state, UpdateState::Installing)
                        else {
                            return;
                        };
                        self.run(ui.ctx(), move || match crate::updater::install(update) {
                            Ok(()) => UpdateState::Installed,
                            Err(()) => UpdateState::Failed,
                        });
                        return;
                    }
                }
                UpdateState::Installed => {
                    ui.label(l.installed);
                }
                UpdateState::Current => {
                    ui.label(l.current);
                }
                UpdateState::Unavailable => {
                    ui.weak(l.unavailable);
                }
                UpdateState::Failed => {
                    ui.colored_label(ui.visuals().error_fg_color, l.update_failed);
                }
                _ => {}
            }
            if !banner
                && !matches!(self.state, UpdateState::Installed)
                && ui.add(mc_button(l.check_now)).clicked()
            {
                self.check(ui.ctx());
            }
            ui.hyperlink_to(l.releases, crate::updater::RELEASES);
            if banner && ui.add(mc_button(l.later)).clicked() {
                self.dismissed = true;
            }
        });
    }
}

#[derive(Default)]
pub struct Panel {
    pub updates: Updates,
    tab: usize,
    started: bool,
    git: Git,
    detecting: Option<Receiver<Git>>,
    account: Option<github::User>,
    stored: bool,
    restoring: bool,
    job: Option<Receiver<Event>>,
    cancel: Option<Sender<()>>,
    code: Option<(String, String)>,
    error: Option<Error>,
    folder_error: bool,
}
impl Panel {
    fn run(
        &mut self,
        ctx: &Context,
        task: impl FnOnce() -> Result<Option<github::User>, Error> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.error = None;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(task().map(Event::Done).unwrap_or_else(Event::Failed));
            ctx.request_repaint();
        });
    }
    pub fn account_login(&self) -> Option<&str> {
        self.account.as_ref().map(|u| u.login.as_str())
    }
    pub fn open_git_tab(&mut self) {
        self.tab = 1;
    }
    pub fn restore_account(&mut self, ctx: &Context) {
        if !self.started {
            self.start(ctx);
        }
    }
    fn start(&mut self, ctx: &Context) {
        self.started = true;
        self.restoring = true;
        let (tx, rx) = mpsc::channel();
        self.detecting = Some(rx);
        let wake = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(detect());
            wake.request_repaint();
        });
        self.run(ctx, || {
            vault::read()?
                .map(|token| github::profile(&token))
                .transpose()
        });
    }
    fn login(&mut self, ctx: &Context) {
        let (tx, rx) = mpsc::channel();
        let (stop, cancel) = mpsc::channel();
        self.cancel = Some(stop);
        self.job = Some(rx);
        self.error = None;
        let ctx = ctx.clone();
        thread::spawn(move || {
            if let Err(e) = github::login(&tx, cancel, || ctx.request_repaint()) {
                let _ = tx.send(Event::Failed(e));
            }
            ctx.request_repaint();
        });
    }
    fn stop(&mut self) {
        self.job = None;
        self.cancel = None;
        self.code = None;
    }
    pub fn git_settings(&self, settings: &Settings) -> Settings {
        let mut s = settings.clone();
        if let Some(user) = &self.account {
            if s.name.trim().is_empty() {
                s.name = user.name.clone().unwrap_or_else(|| user.login.clone());
            }
            if s.email.trim().is_empty() {
                s.email = user.email.clone().unwrap_or_default();
            }
        }
        s
    }
    pub fn poll(&mut self, ctx: &Context) {
        if let Some(rx) = &self.detecting
            && let Ok(git) = rx.try_recv()
        {
            self.git = git;
            self.detecting = None;
        }
        let Some(rx) = &self.job else { return };
        let event = match rx.try_recv() {
            Ok(Event::Code(code, url)) => {
                self.code = Some((code, url));
                ctx.request_repaint();
                return;
            }
            Ok(e) => e,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Event::Failed(Error::Service),
        };
        self.stop();
        match event {
            // Only the active receiver can commit a successful sign-in.
            Event::Authorized(user, token) => self.run(ctx, move || {
                vault::write(&token)?;
                Ok(Some(user))
            }),
            Event::Done(user) => {
                self.stored = user.is_some();
                self.account = user;
            }
            Event::Failed(e) => {
                if self.restoring && e != Error::Vault {
                    self.stored = true;
                }
                self.error = Some(e);
            }
            Event::Code(..) => unreachable!(),
        }
        self.restoring = false;
    }
    fn github(&mut self, ui: &mut Ui, t: &Text, l: &SettingsText, s: &mut Settings) {
        self.restore_account(ui.ctx());
        if let Some(e) = self.error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                match e {
                    Error::Vault => l.vault,
                    Error::Denied => l.denied,
                    Error::Expired => l.expired,
                    Error::Network => l.network,
                    Error::Service => l.service,
                },
            );
        }
        if let Some((code, url)) = &self.code {
            ui.label(l.hint);
            ui.horizontal_wrapped(|ui| {
                ui.heading(code);
                if ui.add(mc_button(l.copy)).clicked() {
                    ui.ctx().copy_text(code.clone());
                }
                ui.hyperlink_to(l.verify, url);
            });
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(u) = &self.account {
                ui.strong(format!("@{}", u.login));
            }
            if self.job.is_some() {
                ui.spinner();
                if self.cancel.is_some() && ui.add(mc_button(t.cancel)).clicked() {
                    self.stop();
                }
            } else {
                if self.account.is_none() && ui.add(mc_button(l.login)).clicked() {
                    self.login(ui.ctx());
                }
                if self.stored && self.job.is_none() && ui.add(mc_button(l.logout)).clicked() {
                    self.run(ui.ctx(), || {
                        vault::remove()?;
                        Ok(None)
                    });
                }
            }
        });
        ui.separator();
        let user = self.account.as_ref();
        let name = user
            .map(|u| u.name.as_deref().unwrap_or(&u.login))
            .unwrap_or(&self.git.name);
        let email = user
            .and_then(|u| u.email.as_deref())
            .unwrap_or(&self.git.email);
        for (label, value, hint) in [(l.name, &mut s.name, name), (l.email, &mut s.email, email)] {
            ui.label(label);
            let mut field = if value.is_empty() {
                hint.to_owned()
            } else {
                value.clone()
            };
            if ui
                .add(egui::TextEdit::singleline(&mut field).desired_width(360.))
                .changed()
            {
                *value = field;
            }
        }
        ui.label(l.visibility);
        ui.horizontal(|ui| {
            choice(ui, &mut s.public, false, l.private);
            choice(ui, &mut s.public, true, l.public);
        });
        ui.checkbox(&mut s.ignore, l.ignore);
        ui.label(l.path);
        let detected = self.git.path.to_string_lossy();
        path_edit(
            ui,
            &mut s.git,
            if detected.is_empty() {
                l.auto
            } else {
                &detected
            },
            l.pick,
            false,
        );
    }
    pub fn show(&mut self, ui: &mut Ui, t: &Text, s: &mut Settings) {
        let l = s.language.preferences();
        ui.heading(egui::RichText::new(t.settings).size(28.));
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            for (idx, label) in [l.general, l.git, l.editors, l.data]
                .into_iter()
                .enumerate()
            {
                choice(ui, &mut self.tab, idx, label);
            }
        });
        ui.add_space(8.);
        egui::ScrollArea::vertical()
            .id_salt(self.tab)
            .show(ui, |ui| {
                mc_panel_frame(ui).inner_margin(14).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.;
                    match self.tab {
                        0 => {
                            ui.strong(t.interface_language);
                            ui.horizontal_wrapped(|ui| {
                                choice(ui, &mut s.language, Language::English, l.english);
                                choice(ui, &mut s.language, Language::Russian, l.russian);
                            });
                            ui.label(l.scale);
                            egui::ComboBox::from_id_salt("interface_scale")
                                .selected_text(format!("{:.0}%", s.scale * 100.0))
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for percent in (85..=150).step_by(5) {
                                        ui.selectable_value(
                                            &mut s.scale,
                                            percent as f32 / 100.0,
                                            format!("{percent}%"),
                                        );
                                    }
                                });
                            ui.label(l.font);
                            ui.horizontal_wrapped(|ui| {
                                choice(ui, &mut s.pixel_everywhere, true, l.all);
                                choice(ui, &mut s.pixel_everywhere, false, l.titles);
                            });
                            ui.separator();
                            ui.label(l.folder);
                            path_edit(ui, &mut s.folder, "", l.pick, true);
                            ui.checkbox(&mut s.reopen, l.last);
                            ui.separator();
                            ui.checkbox(&mut s.check_updates, l.auto_update);
                            self.updates.show(ui, &l, false);
                        }
                        1 => self.github(ui, t, &l, s),
                        2 => {
                            ui.strong(l.editor);
                            path_edit(ui, &mut s.editor, l.system, l.pick, false);
                            if ui.checkbox(&mut s.remember, l.filters).changed() && !s.remember {
                                s.filters = Filters::default();
                            }
                        }
                        _ => {
                            ui.heading(format!("Modklin {}", env!("CARGO_PKG_VERSION")));
                            ui.label(format!("{} — Cashoffi", l.original_author));
                            ui.hyperlink("https://github.com/Cashoffi/Modklin");
                            ui.hyperlink_to(
                                l.version_source,
                                concat!(
                                    env!("CARGO_PKG_REPOSITORY"),
                                    "/tree/v",
                                    env!("CARGO_PKG_VERSION")
                                ),
                            );
                            ui.collapsing(l.license_text, |ui| {
                                ui.label(license_text(s.language));
                            });
                            ui.separator();
                            let data = portable_data()
                                .map(PathBuf::from)
                                .or_else(|| eframe::storage_dir("Modklin"));
                            for (label, dir) in [(l.open, data), (l.open_cache, cache_dir())] {
                                if ui.add(mc_button(label)).clicked() {
                                    self.folder_error = dir
                                        .and_then(|p| {
                                            std::fs::create_dir_all(&p).ok()?;
                                            Command::new("explorer.exe").arg(p).spawn().ok()
                                        })
                                        .is_none();
                                }
                            }
                            if self.folder_error {
                                ui.label(l.failed);
                            }
                            if ui.add(mc_button(l.reset)).clicked() {
                                s.reset();
                            }
                        }
                    }
                });
            });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn restore(s: &Settings) -> Settings {
        Settings::load(Some(serde_json::to_string(s).unwrap()), Language::English)
    }
    #[test]
    fn saved_light_theme_is_ignored() {
        let ctx = Context::default();
        ctx.set_theme(egui::Theme::Light);
        let s = Settings::load(
            Some(r#"{"light":true,"scale":1.25,"pixel_everywhere":true}"#.into()),
            Language::English,
        );
        s.apply_appearance(&ctx);
        assert!(ctx.style().visuals.dark_mode);
        assert_eq!(s.scale, 1.25);
        assert!(s.pixel_everywhere);
        assert!(serde_json::to_value(s).unwrap().get("light").is_none());
    }
    #[test]
    fn legacy_partial_reset() {
        let legacy = Settings::load(None, Language::Russian);
        assert!(legacy.language == Language::Russian);
        let mut s = Settings::load(
            Some(r#"{"unknown":7,"scale":2,"folder":"Мои сборки","reopen":true}"#.into()),
            Language::Russian,
        );
        assert_eq!(s.scale, 1.5);
        assert!(s.ignore && !s.public && s.reopen);
        assert_eq!(restore(&s), s);
        s.reset();
        assert_eq!(restore(&s), Settings::default());
    }
    #[test]
    fn filters_roundtrip() {
        let mut view = crate::recipe_view::RecipeView::default();
        for hide_removed in [true, false] {
            for show_readonly in [true, false] {
                let filters = Filters {
                    hide_removed,
                    show_readonly,
                };
                view.restore_filters(filters);
                let mut s = Settings {
                    remember: true,
                    filters: view.filters(),
                    ..Default::default()
                };
                let mut reopened = crate::recipe_view::RecipeView::default();
                reopened.restore_filters(restore(&s).filters);
                let root = tempfile::tempdir().unwrap();
                reopened.load_dump(root.path().to_owned());
                assert_eq!(reopened.filters(), filters);
                s.remember = false;
                assert_eq!(restore(&s).filters, Filters::default());
            }
        }
    }
    #[test]
    fn portable_data_requires_sibling_marker() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Modklin.exe");
        assert!(portable_dir(&exe).is_none());
        std::fs::write(dir.path().join("Modklin.portable"), "").unwrap();
        assert_eq!(portable_dir(&exe), Some(dir.path().join("Data")));
    }
    #[test]
    fn license_in_both_languages() {
        for (language, heading) in [
            (Language::English, "4. Required attribution and links"),
            (
                Language::Russian,
                "4. Обязательное указание автора и источника",
            ),
        ] {
            let text = license_text(language);
            assert!(text.starts_with("Modklin License 1.0\n\n©"));
            assert!(!text.contains(".md)"));
            assert!(text.contains(heading));
            assert!(text.contains("© 2026 Cashoffi"));
            assert!(text.contains("https://github.com/Cashoffi/Modklin"));
            for section in 1..=7 {
                assert_eq!(
                    text.lines()
                        .filter(|line| line.starts_with(&format!("{section}. ")))
                        .count(),
                    1
                );
            }
        }
    }

    #[test]
    fn settings_tabs_both_languages() {
        for language in [Language::Russian, Language::English] {
            let ctx = Context::default();
            crate::ui::mc_theme::install(&ctx);
            crate::design::apply_theme(&ctx, false);
            let mut panel = Panel {
                started: true,
                ..Default::default()
            };
            let mut s = Settings {
                language,
                ..Default::default()
            };
            for tab in 0..4 {
                panel.tab = tab;
                let output = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| panel.show(ui, language.text(), &mut s));
                });
                assert!(!output.shapes.is_empty());
                if tab == 3 {
                    assert!(output.shapes.iter().any(|shape| {
                        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text().contains("Cashoffi") && text.galley.text().contains(language.preferences().original_author))
                    }));
                }
                if tab == 0 {
                    assert!(!output.shapes.iter().any(|shape| {
                        matches!(&shape.shape, egui::Shape::Text(text) if matches!(text.galley.text(),"Theme"|"Тема"|"Dark"|"Light"|"Тёмная"|"Светлая"))
                    }));
                    assert!(output.shapes.iter().any(|shape| {
                        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "100%")
                    }));
                }
            }
        }
    }
    #[test]
    fn cancelled_job_cannot_commit() {
        let (tx, rx) = mpsc::channel();
        let mut panel = Panel {
            job: Some(rx),
            ..Default::default()
        };
        panel.stop();
        let user = github::User {
            login: "sample".into(),
            name: None,
            email: None,
        };
        assert!(tx.send(Event::Authorized(user, "sample".into())).is_err());
        assert!(panel.account.is_none());
    }
}

fn path_edit(ui: &mut Ui, path: &mut PathBuf, hint: &str, pick: &str, folder: bool) {
    ui.horizontal_wrapped(|ui| {
        let mut value = path.to_string_lossy().into_owned();
        if ui
            .add(
                egui::TextEdit::singleline(&mut value)
                    .desired_width((ui.available_width() - 100.).clamp(100., 430.))
                    .hint_text(hint),
            )
            .changed()
        {
            *path = value.into();
        }
        if ui.add(mc_button(pick)).clicked() {
            let d = rfd::FileDialog::new();
            if let Some(p) = if folder {
                d.pick_folder()
            } else {
                d.add_filter("exe", &["exe"]).pick_file()
            } {
                *path = p;
            }
        }
    });
}
