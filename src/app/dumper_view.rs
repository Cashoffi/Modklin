use crate::{
    dumper::{self, Error, Installed, Target},
    dumper_releases::{self as releases, Build, Release},
    locale::{DumperText as D, Text},
    project::{self, Project},
    ui::mc_theme,
};
use eframe::egui;
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

fn message(e: Error) -> D {
    match e {
        Error::Profile => D::Profile,
        Error::Offline => D::Offline,
        Error::Rate => D::Rate,
        Error::Github => D::Github,
        Error::Hash => D::Hash,
        Error::Invalid => D::Invalid,
        Error::Io => D::Io,
        Error::Conflict => D::Conflict,
    }
}
enum Event {
    Progress(f32),
    Done(Target, Result<D, Error>),
}
type Local = (Result<Option<Installed>, Error>, dumper::Dump);

#[test]
fn dumper_panel_ru_en_offline() {
    use crate::locale::Language;
    for (lang, expected) in [
        (Language::Russian, "Не установлен"),
        (Language::English, "Not installed"),
    ] {
        for (light, width, height) in [(true, 760., 460.), (false, 1200., 740.)] {
            let ctx = egui::Context::default();
            crate::design::apply_theme(&ctx, light);
            let t = Target {
                game: Default::default(),
                mc: "1.21.1".into(),
                loader: "fabric".into(),
            };
            let mut view = Manager {
                target: Some(t.clone()),
                network: Some(Error::Offline),
                fabric_missing: true,
                local: Some((Ok(None), dumper::Dump::Missing)),
                open: true,
                ..Default::default()
            };
            let text = lang.text();
            assert_eq!(text.dumper(view.status(&t, None)), expected);
            for _ in 0..2 {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, height),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::SidePanel::left("test")
                            .exact_width(196.)
                            .show(ctx, |ui| view.sidebar(ui, text));
                        view.show(ctx, text, false);
                    },
                );
                assert!(!output.shapes.is_empty());
                assert!(!view.busy() && view.request.is_none());
            }
        }
    }
}
#[derive(Default)]
pub struct Manager {
    target: Option<Target>,
    fabric_missing: bool,
    open: bool,
    confirm: bool,
    local: Option<Local>,
    scan: Option<Receiver<Local>>,
    cache: Option<(Instant, Vec<Release>)>,
    request: Option<Receiver<Result<Vec<Release>, Error>>>,
    network: Option<Error>,
    job: Option<Receiver<Event>>,
    progress: Option<f32>,
    result: Option<Result<D, Error>>,
    copied: Option<(&'static str, Instant)>,
}

impl Manager {
    pub fn sync_profile(&mut self, p: &Project) {
        if self.target.as_ref().is_some_and(|t| {
            t.mc != p.minecraft.as_deref().unwrap_or_default()
                || crate::mc_version_profile::ModLoader::parse(&t.loader) != p.profile.loader
        }) {
            self.project(p);
        }
    }
    pub fn project(&mut self, p: &Project) {
        let target = p.snapshot.as_ref().map(|_| Target {
            game: p.prism_game.as_ref().unwrap_or(&p.source).clone(),
            mc: p.minecraft.clone().unwrap_or_default(),
            loader: match p.profile.loader {
                crate::mc_version_profile::ModLoader::Unknown => String::new(),
                l => format!("{l:?}").to_lowercase(),
            },
        });
        let changed = self.target != target;
        if changed {
            self.open = false;
            self.result = None;
            self.local = None;
            self.scan = None;
            self.target = target;
        }
        self.fabric_missing = p.profile.loader == crate::mc_version_profile::ModLoader::Fabric
            && !project::has_mod(p, "fabric-api")
            && !project::has_mod(p, "fabric");
        if self.target.is_some() && self.job.is_none() {
            self.rescan();
            if (changed || self.network.is_none())
                && self
                    .cache
                    .as_ref()
                    .is_none_or(|(time, _)| time.elapsed() > Duration::from_secs(900))
            {
                self.check()
            }
        }
    }
    fn rescan(&mut self) {
        let Some(t) = self.target.clone() else { return };
        self.confirm = false;
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send((dumper::scan(&t), dumper::dump(&t)));
        });
    }
    fn check(&mut self) {
        if self.request.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        self.network = None;
        std::thread::spawn(move || {
            let _ = tx.send(releases::fetch());
        });
    }
    fn start(&mut self, t: Target, old: Option<Installed>, build: Option<Build>) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.result = None;
        self.confirm = false;
        self.progress = build.as_ref().map(|_| 0.);
        std::thread::spawn(move || {
            let run = || {
                if let Some(b) = build {
                    let (tmp, sums) = releases::download(&t, &b, |p| {
                        let _ = tx.send(Event::Progress(p));
                    })?;
                    dumper::change(&t, old.as_ref(), Some((&b, tmp.path(), &sums)))?;
                    Ok(D::Success)
                } else {
                    dumper::change(&t, old.as_ref(), None)?;
                    Ok(D::Removed)
                }
            };
            let result = run();
            let _ = tx.send(Event::Done(t, result));
        });
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.scan
            && let Ok(local) = rx.try_recv()
        {
            self.local = Some(local);
            self.scan = None
        }
        if let Some(rx) = &self.request
            && let Ok(result) = rx.try_recv()
        {
            self.request = None;
            match result {
                Ok(rows) => self.cache = Some((Instant::now(), rows)),
                Err(e) => self.network = Some(e),
            }
        }
        while let Some(rx) = &self.job
            && let Ok(event) = rx.try_recv()
        {
            match event {
                Event::Progress(p) => self.progress = Some(p),
                Event::Done(t, r) => {
                    self.job = None;
                    self.result = (self.target.as_ref() == Some(&t)).then_some(r);
                    self.local = None;
                    self.rescan();
                }
            }
        }
        if self.busy() || self.scan.is_some() || self.request.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80))
        }
    }
    fn build(&self, t: &Target) -> Option<Build> {
        releases::latest(&self.cache.as_ref()?.1, t)
    }
    fn status(&self, t: &Target, b: Option<&Build>) -> D {
        if self.busy() {
            return match self.progress {
                None => D::Removing,
                Some(p) if p < 0. => D::Verifying,
                _ => D::Downloading,
            };
        }
        match &self.local {
            None => D::Scanning,
            Some((Err(e), _)) => message(*e),
            Some((Ok(None), _)) => D::Missing,
            Some((Ok(Some(m)), _)) => {
                if m.disabled {
                    D::Disabled
                } else if t.mc.is_empty() || t.loader.is_empty() {
                    D::Unknown
                } else if !m.compatible {
                    D::Incompatible
                } else if let Some(b) = b {
                    if b.version > m.version {
                        D::Available
                    } else if b.version == m.version {
                        D::Current
                    } else {
                        D::Installed
                    }
                } else {
                    D::Installed
                }
            }
        }
    }
    pub fn sidebar(&mut self, ui: &mut egui::Ui, text: &Text) {
        let Some(t) = &self.target else { return };
        let status = self.status(t, self.build(t).as_ref());
        ui.add_space(6.);
        if ui
            .add_sized(
                [ui.available_width(), 30.],
                mc_theme::mc_button("Modklin Dumper"),
            )
            .on_hover_text(text.dumper(D::Intro))
            .clicked()
        {
            self.open = true;
            if !self.busy() {
                self.rescan()
            }
        }
        ui.add(egui::Label::new(egui::RichText::new(text.dumper(status)).small()).truncate());
    }
    pub fn show(&mut self, ctx: &egui::Context, text: &Text, blocked: bool) {
        if !self.open {
            return;
        }
        let Some(t) = self.target.clone() else { return };
        let mut open = true;
        egui::Window::new("Modklin Dumper")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(430.)
            .max_height((ctx.content_rect().height() - 90.).max(180.))
            .vscroll(true)
            .show(ctx, |ui| {
                self.panel(ui, text, &t, blocked);
            });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
            self.confirm = false
        }
    }
    fn panel(&mut self, ui: &mut egui::Ui, text: &Text, t: &Target, blocked: bool) {
        let tr = |d| text.dumper(d);
        let b = self.build(t);
        let status = self.status(t, b.as_ref());
        let old = self
            .local
            .as_ref()
            .and_then(|(r, _)| r.as_ref().ok())
            .cloned()
            .flatten();
        let unknown = t.mc.is_empty() || t.loader.is_empty();
        ui.label(tr(D::Intro));
        mc_theme::mc_panel_frame(ui).show(ui, |ui| {
            if !unknown {
                ui.strong(format!(
                    "Minecraft {} · {:?}",
                    t.mc,
                    crate::mc_version_profile::ModLoader::parse(&t.loader)
                ));
            }
            ui.label(tr(status));
            if let Some(m) = &old {
                ui.label(format!("{}  {}", tr(D::Installed), m.version));
                ui.add(
                    egui::Label::new(m.path.file_name().unwrap_or_default().to_string_lossy())
                        .truncate(),
                )
                .on_hover_text(m.path.display().to_string());
            }
            if unknown {
                ui.label(tr(D::Unknown));
            } else if self.request.is_some() {
                ui.spinner();
                ui.label(tr(D::Checking));
            } else if let Some(b) = &b {
                ui.label(format!(
                    "{}  {}",
                    tr(if self.network.is_some() {
                        D::Cached
                    } else {
                        D::Latest
                    }),
                    b.version
                ));
            } else if self.network.is_none() {
                ui.label(tr(D::Unsupported));
            }
            if self.fabric_missing {
                ui.colored_label(ui.visuals().warn_fg_color, tr(D::Fabric));
            }
            if let Some(e) = self.network {
                ui.label(tr(message(e)));
            }
            if let Some((_, dump)) = &self.local {
                ui.label(tr(match dump {
                    dumper::Dump::Present => D::Dump,
                    dumper::Dump::Missing => D::NoDump,
                    dumper::Dump::Refresh => D::Refresh,
                }));
            }
        });
        if let Some(result) = self.result {
            match result {
                Ok(d) => {
                    ui.strong(tr(d));
                }
                Err(e) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("{} · {}", tr(D::Failed), tr(message(e))),
                    );
                }
            }
        }
        if self.busy() {
            if let Some(p) = self.progress.filter(|p| *p >= 0.) {
                ui.add(egui::ProgressBar::new(p).show_percentage());
            } else {
                ui.spinner();
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                let writable = !blocked && self.scan.is_none();
                if self.confirm {
                    ui.label(tr(D::Confirm));
                    if ui
                        .add_enabled(writable, mc_theme::mc_button(tr(D::Remove)))
                        .clicked()
                    {
                        self.start(t.clone(), old.clone(), None)
                    }
                    if ui.add(mc_theme::mc_button(tr(D::Cancel))).clicked() {
                        self.confirm = false
                    }
                    return;
                }
                if matches!(status, D::Missing | D::Available)
                    && b.is_some()
                    && !unknown
                    && ui
                        .add_enabled(
                            writable && self.request.is_none(),
                            mc_theme::mc_button(tr(if old.is_some() {
                                D::Update
                            } else {
                                D::Install
                            })),
                        )
                        .clicked()
                {
                    self.start(t.clone(), old.clone(), b.clone())
                }
                if ui
                    .add_enabled(self.request.is_none(), mc_theme::mc_button(tr(D::Check)))
                    .clicked()
                {
                    self.result = None;
                    self.check();
                    self.rescan()
                }
                if ui.add(mc_theme::mc_button("GitHub")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(
                        b.as_ref()
                            .map_or_else(|| releases::HOME.into(), Build::page),
                    ))
                }
                if old.is_some()
                    && ui
                        .add_enabled(writable, mc_theme::mc_button(tr(D::Remove)))
                        .clicked()
                {
                    self.confirm = true
                }
            });
        }
        ui.separator();
        ui.label(tr(D::Guide));
        for (cmd, key) in [
            ("/modklin dump", D::Full),
            ("/modklin dump icons", D::Icons),
        ] {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(mc_theme::mc_button(cmd))
                    .on_hover_text(tr(D::Copy))
                    .clicked()
                {
                    ui.ctx().copy_text(cmd.into());
                    self.copied = Some((cmd, Instant::now()));
                    ui.ctx().request_repaint_after(Duration::from_secs(2))
                }
                ui.label(tr(
                    if self.copied.is_some_and(|(s, time)| {
                        s == cmd && time.elapsed() < Duration::from_secs(2)
                    }) {
                        D::Copied
                    } else {
                        key
                    },
                ));
            });
        }
    }
}
