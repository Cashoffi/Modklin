use crate::{launch_tuner::*, locale::Text, project::Project};
use eframe::egui::*;
use std::sync::mpsc::{self, Receiver};

#[derive(Default)]
pub struct View {
    job: Option<Receiver<Report>>,
    data: Option<Report>,
    audit: Audit,
    profile: usize,
    manual: Pc,
    res: usize,
    shader: bool,
    mode: usize,
    heap: Option<u32>,
    pick: Option<usize>,
    status: Option<bool>,
}
fn combo(ui: &mut Ui, id: &str, i: &mut usize, labels: &[&str]) {
    ComboBox::from_id_salt(id)
        .selected_text(labels[*i])
        .show_ui(ui, |ui| {
            for (n, s) in labels.iter().enumerate() {
                ui.selectable_value(i, n, *s);
            }
        });
}
fn value(n: u32) -> String {
    if n == 0 { "—".into() } else { n.to_string() }
}
impl View {
    pub fn show(&mut self, ui: &mut Ui, t: &Text, p: &Project, idle: bool) {
        let l = t.launch();
        if self.data.is_none() {
            if let Some(rx) = &self.job {
                match rx.try_recv() {
                    Ok(report) => {
                        self.audit = Audit::scan(p, report.folders);
                        self.data = Some(report);
                        self.job = None
                    }
                    Err(mpsc::TryRecvError::Disconnected) => self.data = Some(Report::default()),
                    _ => {}
                }
            } else {
                self.manual = Pc::preset(2);
                let height = ui.input(|i| {
                    i.viewport()
                        .monitor_size
                        .map(|s| s.y * i.viewport().native_pixels_per_point.unwrap_or(1.))
                        .unwrap_or(1080.)
                });
                self.res = usize::from(height >= 1300.) + usize::from(height >= 1950.);
                let (tx, rx) = mpsc::channel();
                self.job = Some(rx);
                let (source, game, ctx) =
                    (p.source.clone(), p.prism_game.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let _ = tx.send(probe(source, game));
                    ctx.request_repaint();
                });
            }
        }
        let Some(data) = &mut self.data else {
            ui.spinner();
            ui.label(l.busy);
            return;
        };
        let a = &self.audit;
        let mut refresh = false;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.);
                let previous = (self.profile, self.shader);
                ui.horizontal_wrapped(|ui| {
                    combo(ui, "pc", &mut self.profile, &l.profiles);
                    combo(ui, "resolution", &mut self.res, &["1080p", "1440p", "4K"]);
                    ui.checkbox(&mut self.shader, l.shader);
                    refresh = ui.button(t.logs().refresh).clicked();
                });
                if previous != (self.profile, self.shader) {
                    self.heap = None;
                    self.status = None
                }
                if self.profile == 4 {
                    let m = &mut self.manual;
                    ui.horizontal_wrapped(|ui| {
                        ui.label("CPU");
                        combo(ui, "cpu", &mut m.c, &l.classes);
                        ui.label("GPU");
                        combo(ui, "gpu", &mut m.g, &l.classes);
                        combo(ui, "disk", &mut m.disk, &l.disk);
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(l.cores);
                        ui.add(DragValue::new(&mut m.cores).range(1..=256));
                        ui.add(DragValue::new(&mut m.threads).range(m.cores..=512));
                        ui.label(l.ram);
                        if ui
                            .add(DragValue::new(&mut m.ram).range(1024..=1048576).speed(256))
                            .changed()
                        {
                            self.heap = None
                        }
                        ui.label("VRAM (MB)");
                        ui.add(DragValue::new(&mut m.vram).range(128..=131072).speed(128));
                    });
                }
                let pc = match self.profile {
                    0 => data.pc.clone(),
                    4 => self.manual.clone(),
                    n => Pc::preset(n),
                };
                if self.profile != 4 {
                    ui.label(format!(
                        "CPU  {} · {} · {}  {} / {}",
                        pc.cpu,
                        l.classes[pc.c],
                        l.cores,
                        value(pc.cores),
                        value(pc.threads)
                    ));
                    if self.profile == 0 {
                        ui.label(format!(
                            "{}  {} / {}   ·   {}  {}",
                            l.freq,
                            value(pc.base),
                            value(pc.boost),
                            l.free,
                            value(pc.free)
                        ));
                    }
                    ui.label(format!(
                        "GPU  {} · {} · VRAM {} MB   ·   {}  {}   ·   {}",
                        pc.gpu,
                        l.classes[pc.g],
                        value(pc.vram),
                        l.ram,
                        value(pc.ram),
                        l.disk[pc.disk]
                    ));
                    if pc.ram == 0 || pc.cores == 0 || pc.vram == 0 {
                        ui.weak(l.unknown);
                    }
                }
                ui.separator();
                ui.strong(l.audit);
                ui.horizontal_wrapped(|ui| {
                    for (name, n) in l.counts.iter().zip([a.jars, a.hd, a.shaders]) {
                        ui.label(format!("{name}  {n}    "));
                    }
                });
                if a.hd + a.shaders > 0 {
                    ui.weak(l.packhint);
                }
                for (name, set) in [(l.heavy, &a.heavy), (l.opt, &a.opt)] {
                    ui.label(format!(
                        "{name}  ·  {}",
                        if set.is_empty() {
                            "—".into()
                        } else {
                            set.iter().cloned().collect::<Vec<_>>().join(", ")
                        }
                    ));
                }
                if !a.missing.is_empty() {
                    ui.label(format!("{}  ·  {}", l.missing, a.missing.join(", ")));
                }
                let (need, cap) = a.memory(pc.ram, self.shader);
                let max = self.heap.unwrap_or(need).min(cap);
                ui.separator();
                ui.strong(l.estimate);
                ui.weak(l.hint);
                if max >= 1024 {
                    Grid::new("estimates")
                        .striped(true)
                        .spacing([16., 6.])
                        .show(ui, |ui| {
                            for (i, e) in a.fps(&pc, self.res, self.shader, max).iter().enumerate()
                            {
                                ui.label(l.stages[i]);
                                ui.strong(format!("{}–{} FPS", e.low, e.high));
                                ui.add(ProgressBar::new(e.load).desired_width(90.).fill(
                                    if e.load >= 1. {
                                        ui.visuals().warn_fg_color
                                    } else {
                                        ui.visuals().selection.bg_fill
                                    },
                                ));
                                ui.label(l.limits[e.limit]);
                                ui.end_row();
                            }
                        });
                } else {
                    ui.label(l.unknown);
                }
                ui.separator();
                ui.strong(l.launch);
                let j = p.minecraft.as_deref().and_then(java);
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{}  {}   ·   {}  {}",
                        l.required,
                        value(j.unwrap_or(0)),
                        l.current,
                        value(data.current.unwrap_or(0))
                    ));
                    if j.is_none() || data.current.is_none() {
                        ui.weak(l.none);
                    } else if j != data.current {
                        ui.colored_label(ui.visuals().warn_fg_color, l.wrong);
                    }
                });
                if j.is_some() && !data.jvms.iter().any(|e| Some(e.0) == j) {
                    ui.label(l.nojava);
                }
                if !data.jvms.is_empty() {
                    ui.collapsing(l.installed, |ui| {
                        for (i, (ver, path)) in data.jvms.iter().enumerate() {
                            ui.label(format!("Java {ver}  ·  {path}"));
                            if data.cfg.is_some() && j == Some(*ver) {
                                let mut picked = self.pick == Some(i);
                                if ui.checkbox(&mut picked, l.choose).changed() {
                                    self.pick = picked.then_some(i);
                                }
                            }
                        }
                    });
                }
                if need > max {
                    ui.colored_label(ui.visuals().warn_fg_color, format!("{}  {need}", l.lack));
                }
                if cap < 1024 {
                    return;
                }
                let mut heap = max;
                if ui
                    .add(
                        Slider::new(&mut heap, 1024..=cap)
                            .step_by(256.)
                            .text(l.heap),
                    )
                    .changed()
                {
                    self.heap = Some(heap);
                }
                let ver = if self.pick.is_some() {
                    j
                } else {
                    data.current.or(j)
                }
                .unwrap_or_default();
                let zgc = flags(1, ver, max).is_some() && j.is_none_or(|v| v >= 21);
                if !zgc && self.mode == 1 {
                    self.mode = 0
                }
                ui.horizontal_wrapped(|ui| {
                    for (i, name) in l.modes.iter().enumerate() {
                        ui.add_enabled_ui(i != 1 || zgc, |ui| {
                            ui.selectable_value(&mut self.mode, i, *name);
                        });
                    }
                });
                if !zgc {
                    ui.weak(l.zgc);
                }
                if max > 12288 && self.mode != 1 {
                    ui.colored_label(ui.visuals().warn_fg_color, l.excess);
                }
                let args = flags(self.mode, ver, max).unwrap();
                let path = self.pick.map(|i| data.jvms[i].1.as_str());
                let values = changes(max, args, path);
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(args);
                    if ui.button(l.copy).clicked() {
                        ui.ctx()
                            .copy_text(format!("-Xms{}M -Xmx{max}M {args}", values[1].1));
                    }
                });
                if let Some(cfg) = &mut data.cfg {
                    ui.strong(format!("instance.cfg    {} → {}", l.before, l.after));
                    for (k, v) in &values {
                        ui.monospace(format!("{k}    {} → {v}", cfg.old(k)));
                    }
                    let simulation = (1..=3).contains(&self.profile)
                        || (self.profile == 4
                            && data.pc.ram > 0
                            && max > a.memory(data.pc.ram, self.shader).1);
                    if simulation {
                        ui.weak(l.simulation);
                    }
                    if ui
                        .add_enabled(
                            idle && !simulation
                                && heap == max
                                && (self.mode != 1 || path.is_some() || data.current == Some(ver)),
                            Button::new(l.apply),
                        )
                        .clicked()
                    {
                        let ok = cfg.save(&values).is_ok();
                        if ok && path.is_some() {
                            data.current = j
                        }
                        self.status = Some(ok);
                    }
                } else if data.prism {
                    ui.label(l.failed);
                }
                if let Some(ok) = self.status {
                    ui.label(if ok { l.saved } else { l.failed });
                }
            });
        if refresh {
            *self = Default::default();
        }
    }
}

#[test]
fn launch_tab_in_both_languages() {
    use crate::locale::Language;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("mods")).unwrap();
    let p = crate::project::open(dir.path().to_owned()).unwrap();
    for lang in [Language::Russian, Language::English] {
        let t = lang.text();
        for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
            let ctx = Context::default();
            let mut v = View {
                data: Some(Report {
                    pc: Pc::preset(2),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    SidePanel::left("nav").exact_width(232.).show(ctx, |_| {});
                    CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(140.);
                        let bounds = ui.available_rect_before_wrap();
                        crate::workspace::diagnostic_tabs(ui, t, &mut 2);
                        v.show(ui, t, &p, true);
                        assert!(ui.min_rect().right() <= bounds.right() + 1.);
                    });
                },
            );
            for expected in [t.launch().tab, t.launch().audit, t.launch().stages[3]] {
                assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(txt) if txt.galley.text().contains(expected)&&s.clip_rect.intersects(txt.visual_bounding_rect()))),"missing {expected}");
            }
        }
    }
}
