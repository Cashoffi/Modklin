use crate::{
    crash_analyzer::*,
    locale::Text,
    prism::{Action, Edit},
    project::Project,
};
use eframe::egui::*;
use std::{
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
};

#[derive(Default)]
pub struct View {
    pub active: bool,
    logs: Vec<Log>,
    scan: Option<Receiver<Update>>,
    started: bool,
    job: Option<Receiver<io::Result<CrashReportAnalysis>>>,
    report: Option<CrashReportAnalysis>,
    selected: Option<PathBuf>,
    paste: bool,
    error: Option<String>,
    confirm: Option<String>,
    page: usize,
    query: String,
    filtered: Vec<usize>,
    issue: usize,
}
enum Update {
    List(io::Result<Vec<Log>>),
    Count(usize, Option<usize>),
}

impl View {
    pub fn reset(&mut self) {
        self.started = false;
        self.confirm = None;
    }
    fn scan(&mut self, p: &Project, ctx: Context) {
        self.started = true;
        let root = p.source.clone();
        let game = p.prism_game.clone().unwrap_or_else(|| root.clone());
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        std::thread::spawn(move || {
            let logs = discover(&root, &game);
            let paths: Vec<_> = logs.iter().flatten().map(|l| l.path.clone()).collect();
            if tx.send(Update::List(logs)).is_err() {
                return;
            }
            ctx.request_repaint();
            for (i, path) in paths.iter().enumerate() {
                let count = read(path).ok().map(|(raw, cut)| {
                    analyze(
                        raw,
                        cut,
                        path.file_name()
                            .unwrap_or_default()
                            .to_str()
                            .unwrap_or_default(),
                        &Mods::new(),
                    )
                    .errors
                });
                if tx.send(Update::Count(i, count)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }
    fn load(&mut self, p: &Project, ctx: Context, path: Option<PathBuf>, paste: String) {
        self.selected = path.clone();
        self.report = None;
        self.error = None;
        self.confirm = None;
        self.issue = 0;
        self.query.clear();
        self.page = 0;
        self.paste = false;
        let mods = index(p);
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let result = match path {
                Some(path) => read(&path).map(|(s, cut)| {
                    analyze(
                        s,
                        cut,
                        path.file_name()
                            .unwrap_or_default()
                            .to_str()
                            .unwrap_or_default(),
                        &mods,
                    )
                }),
                None => Ok(analyze(paste, false, "", &mods)),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn poll(&mut self, p: &Project, ctx: &Context) {
        if !self.started {
            self.scan(p, ctx.clone())
        }
        while let Some(rx) = &self.scan {
            match rx.try_recv() {
                Ok(Update::List(Ok(logs))) => {
                    if self.selected.as_ref().is_some_and(|path| {
                        self.logs.iter().any(|x| x.path == *path)
                            && !logs.iter().any(|x| x.path == *path)
                    }) {
                        self.selected = None;
                        self.report = None;
                        self.job = None;
                    }
                    self.logs = logs;
                    if let Some(path) = self.selected.clone().or_else(|| {
                        self.logs
                            .first()
                            .map(|l| l.path.clone())
                            .filter(|_| self.report.is_none() && self.job.is_none())
                    }) {
                        self.load(p, ctx.clone(), Some(path), String::new())
                    } else if let Some(r) = self.report.take() {
                        let cut = r.truncated;
                        let mods = index(p);
                        let (tx, rx) = mpsc::channel();
                        self.job = Some(rx);
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(Ok(analyze(r.raw, cut, "", &mods)));
                            ctx.request_repaint();
                        });
                        self.issue = 0;
                    }
                }
                Ok(Update::List(Err(e))) => self.error = Some(e.to_string()),
                Ok(Update::Count(i, n)) => self.logs[i].count = n,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.scan = None;
                    break;
                }
            }
        }
        if let Some(rx) = &self.job
            && let Ok(result) = rx.try_recv()
        {
            self.job = None;
            match result {
                Ok(r) => {
                    self.report = Some(r);
                    self.filter()
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if self.paste
            && let Some(s) = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Paste(s) = e {
                        Some(s.clone())
                    } else {
                        None
                    }
                })
            })
        {
            self.load(p, ctx.clone(), None, s)
        }
    }
    fn filter(&mut self) {
        let Some(r) = &self.report else { return };
        let q = self.query.to_lowercase();
        self.filtered = match self.page {
            0 => r.keys.clone(),
            1 => r.stack.clone(),
            _ => (0..r.lines.len().saturating_sub(1)).collect(),
        };
        if !q.is_empty() {
            self.filtered
                .retain(|&i| r.line(i).to_lowercase().contains(&q))
        }
    }
    pub fn show(&mut self, ui: &mut Ui, t: &Text, p: &Project, idle: bool) -> Option<Edit> {
        let l = t.logs();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.active, false, l.checks);
            ui.selectable_value(&mut self.active, true, l.tab);
        });
        if !self.active {
            return None;
        }
        self.poll(p, ui.ctx());
        ui.add_space(6.);
        let area = ui.available_rect_before_wrap();
        let (left, right) = area.split_left_right_at_x(area.left() + 272.);
        let mut pick = None;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(left.shrink2(vec2(4., 0.)))
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(left));
                for label in [l.refresh, l.open, l.paste] {
                    if ui
                        .add_sized([ui.available_width(), 29.], Button::new(label))
                        .clicked()
                    {
                        if label == l.refresh {
                            self.reset()
                        } else if label == l.open {
                            pick = rfd::FileDialog::new().pick_file()
                        } else {
                            self.paste = true;
                            ui.ctx().memory_mut(|m| m.stop_text_input());
                            ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste)
                        }
                    }
                }
                ui.separator();
                if self.scan.is_some() {
                    ui.spinner();
                }
                ScrollArea::vertical().id_salt("log_list").show_rows(
                    ui,
                    54.,
                    self.logs.len(),
                    |ui, range| {
                        for i in range {
                            let log = &self.logs[i];
                            let (tag, color) = match log.kind {
                                Kind::Crash => (l.crash, Color32::LIGHT_RED),
                                Kind::Kube => ("KubeJS", Color32::GOLD),
                                Kind::Jvm => ("JVM", Color32::LIGHT_BLUE),
                                Kind::Latest => ("Latest", Color32::LIGHT_GREEN),
                            };
                            let (rect, res) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 54.),
                                Sense::click(),
                            );
                            if res.clicked() {
                                pick = Some(log.path.clone())
                            }
                            if self.selected.as_ref() == Some(&log.path) || res.hovered() {
                                ui.painter()
                                    .rect_filled(rect, 5., ui.visuals().selection.bg_fill);
                            }
                            let painter = ui.painter_at(rect.shrink(4.));
                            let pos = rect.left_top() + vec2(6., 7.);
                            painter.text(
                                pos,
                                Align2::LEFT_TOP,
                                tag,
                                FontId::proportional(13.),
                                if ui.visuals().dark_mode {
                                    color
                                } else {
                                    color.gamma_multiply(0.55)
                                },
                            );
                            painter.text(
                                pos + vec2(54., 0.),
                                Align2::LEFT_TOP,
                                log.path.file_name().unwrap_or_default().to_string_lossy(),
                                FontId::proportional(13.),
                                ui.visuals().text_color(),
                            );
                            painter.text(
                                pos + vec2(0., 22.),
                                Align2::LEFT_TOP,
                                &log.date,
                                FontId::proportional(12.),
                                ui.visuals().weak_text_color(),
                            );
                            let count = log.count.map_or(
                                if self.scan.is_some() { "…" } else { "!" }.to_string(),
                                |n| n.to_string(),
                            );
                            painter.text(
                                rect.right_bottom() - vec2(8., 9.),
                                Align2::RIGHT_BOTTOM,
                                count,
                                FontId::monospace(13.),
                                ui.visuals().error_fg_color,
                            );
                            res.on_hover_text(format!("{}\n{}", log.path.display(), l.errors));
                        }
                    },
                );
            },
        );
        if let Some(path) = pick {
            self.load(p, ui.ctx().clone(), Some(path), String::new())
        }
        let mut edit = None;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(right.shrink2(vec2(6., 0.)))
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(right));
                ui.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
                if let Some(e) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, format!("{} {e}", l.failed));
                }
                if self.job.is_some() {
                    ui.spinner();
                    return;
                }
                let Some(r) = &self.report else {
                    ui.weak(l.empty);
                    return;
                };
                ui.horizontal(|ui| {
                    if ui.button(l.copy).clicked() {
                        ui.ctx().copy_text(r.format_markdown_summary(t))
                    }
                    ui.add(
                        Label::new(
                            self.selected
                                .as_ref()
                                .and_then(|p| p.file_name()?.to_str())
                                .unwrap_or(l.clipboard),
                        )
                        .truncate(),
                    );
                });
                if r.truncated {
                    ui.colored_label(ui.visuals().warn_fg_color, l.cut);
                }
                ScrollArea::vertical()
                    .id_salt("verdict")
                    .max_height(ui.available_height() * 0.55)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        Frame::group(ui.style())
                            .fill(if ui.visuals().dark_mode {
                                Color32::from_rgb(27, 30, 38)
                            } else {
                                ui.visuals().faint_bg_color
                            })
                            .stroke(Stroke::new(1_f32, Color32::from_rgb(99, 102, 241)))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if r.issues.len() > 1 {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add_enabled(self.issue > 0, Button::new("−"))
                                            .clicked()
                                        {
                                            self.issue -= 1;
                                            self.confirm = None
                                        }
                                        ui.label(format!("{}/{}", self.issue + 1, r.issues.len()));
                                        if ui
                                            .add_enabled(
                                                self.issue + 1 < r.issues.len(),
                                                Button::new("+"),
                                            )
                                            .clicked()
                                        {
                                            self.issue += 1;
                                            self.confirm = None
                                        }
                                    });
                                }
                                if !r.meta.is_empty() {
                                    ui.weak(r.meta.join(" · "));
                                }
                                let Some(x) = r.issues.get(self.issue) else {
                                    ui.label(l.none);
                                    return;
                                };
                                let (title, why, steps) = t.verdict(x.cause);
                                ui.heading(format!("{title} {}", x.detail));
                                ui.colored_label(
                                    ui.visuals().error_fg_color,
                                    if x.fatal { l.fatal } else { l.issue },
                                );
                                ui.monospace(&x.evidence);
                                ui.label(why);
                                ui.label(steps);
                                if let Some(js) = &x.script {
                                    ui.label(js.location());
                                    if ui.button(l.script).clicked()
                                        && let Err(e) =
                                            js.open(p.prism_game.as_ref().unwrap_or(&p.source))
                                    {
                                        self.error = Some(e.to_string())
                                    }
                                }
                                for m in &x.suspects {
                                    ui.horizontal_wrapped(|ui| {
                                        Frame::new()
                                            .fill(ui.visuals().selection.bg_fill)
                                            .inner_margin(3.)
                                            .corner_radius(4.)
                                            .show(ui, |ui| ui.label(t.confidence(m.confidence)));
                                        ui.strong(&m.id);
                                        if let Some(path) = &m.jar {
                                            ui.monospace(path);
                                            if m.confidence != Confidence::Indirect
                                                && p.prism_game.is_some()
                                                && p.files
                                                    .iter()
                                                    .any(|f| f.editable && f.path == *path)
                                            {
                                                let restore = path.ends_with(".disabled");
                                                let action =
                                                    if restore { l.restore } else { l.disable };
                                                if self.confirm.as_ref() == Some(path) {
                                                    ui.label(format!("{action}?"));
                                                    if ui
                                                        .add_enabled(idle, Button::new(l.confirm))
                                                        .clicked()
                                                    {
                                                        edit = Some(Edit {
                                                            action: Action::SetEnabled(restore),
                                                            paths: vec![path.clone()],
                                                        });
                                                        self.confirm = None
                                                    }
                                                    if ui.button(t.cancel).clicked() {
                                                        self.confirm = None
                                                    }
                                                } else if ui
                                                    .add_enabled(idle, Button::new(action))
                                                    .clicked()
                                                {
                                                    self.confirm = Some(path.clone())
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                    });
                let old = self.page;
                ui.horizontal_wrapped(|ui| {
                    for (i, label) in l.views.iter().enumerate() {
                        ui.selectable_value(&mut self.page, i, *label);
                    }
                });
                if ui
                    .add(
                        TextEdit::singleline(&mut self.query)
                            .hint_text(t.search)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                    || old != self.page
                {
                    self.filter()
                }
                let r = self.report.as_ref().unwrap();
                ScrollArea::both()
                    .id_salt(("log_lines", self.page, &self.selected))
                    .auto_shrink([false, false])
                    .show_rows(
                        ui,
                        ui.text_style_height(&TextStyle::Monospace),
                        self.filtered.len(),
                        |ui, range| {
                            for &i in &self.filtered[range] {
                                let mut text = RichText::new(r.line(i)).monospace();
                                if r.keys.binary_search(&i).is_ok() {
                                    text = text.color(ui.visuals().error_fg_color)
                                }
                                ui.add(Label::new(text).extend());
                            }
                        },
                    );
            },
        );
        edit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Language, project};
    #[test]
    fn crash_tab_and_verdict_fit_both_languages() {
        let d = tempfile::tempdir().unwrap();
        let p = project::open(d.path().to_owned()).unwrap();
        for lang in [Language::Russian, Language::English] {
            let t = lang.text();
            for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
                let ctx = Context::default();
                let mut v = View {
                    active: true,
                    started: true,
                    report: Some(analyze(
                        format!(
                            "java.lang.OutOfMemoryError: Java heap space\n at org.{}",
                            "x".repeat(300)
                        ),
                        false,
                        "",
                        &Mods::new(),
                    )),
                    ..Default::default()
                };
                v.filter();
                let mut output = vec![];
                for _ in 0..2 {
                    output = ctx
                        .run(
                            RawInput {
                                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                                ..Default::default()
                            },
                            |ctx| {
                                SidePanel::left("nav").exact_width(232.).show(ctx, |_| {});
                                CentralPanel::default().show(ctx, |ui| {
                                    ui.add_space(140.);
                                    let bounds = ui.available_rect_before_wrap();
                                    v.show(ui, t, &p, true);
                                    assert!(
                                        ui.min_rect().right() <= bounds.right() + 1.,
                                        "{:?} {:?}",
                                        ui.min_rect(),
                                        bounds
                                    );
                                });
                            },
                        )
                        .shapes;
                }
                for expected in [
                    t.logs().tab,
                    t.logs().copy,
                    t.verdict(Cause::Heap).0,
                    t.logs().views[0],
                    t.logs().refresh,
                ] {
                    assert!(output.iter().any(|shape|matches!(&shape.shape,Shape::Text(txt) if txt.galley.text().contains(expected)&&shape.clip_rect.intersects(txt.visual_bounding_rect()))),"missing {expected}");
                }
            }
        }
    }
}
