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
    quality: usize,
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
const INDIGO: Color32 = Color32::from_rgb(99, 102, 241);
fn card(ui: &Ui) -> Frame {
    Frame::new()
        .inner_margin(10)
        .corner_radius(8)
        .fill(if ui.visuals().dark_mode {
            crate::design::BG_CARD
        } else {
            ui.visuals().faint_bg_color
        })
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
}
fn green(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(82, 211, 149)
    } else {
        Color32::from_rgb(14, 116, 76)
    }
}

fn forecast(
    ui: &mut Ui,
    l: &crate::locale::LaunchText,
    a: &Audit,
    pc: &Pc,
    res: usize,
    quality: &mut usize,
    max: u32,
) {
    ui.strong(l.estimate);
    ui.weak(l.hint);
    if let Some(estimates) = a.fps(pc, res, *quality, max) {
        for (i, e) in estimates.iter().enumerate() {
            card(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{}   {}", i + 1, l.stages[i]));
                    ui.label(
                        RichText::new(format!("{}–{} FPS", e.low, e.high))
                            .strong()
                            .color(if e.load >= 1. {
                                ui.visuals().warn_fg_color
                            } else {
                                green(ui)
                            }),
                    );
                });
                if i == 3 {
                    ui.horizontal_wrapped(|ui| {
                        for (n, title) in l.quality.iter().enumerate() {
                            ui.selectable_value(quality, n, *title);
                        }
                    });
                    if low_vram(pc.vram, *quality) {
                        ui.colored_label(ui.visuals().warn_fg_color, l.low_vram);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        ProgressBar::new(e.load)
                            .desired_width(96.)
                            .desired_height(7.)
                            .fill(if e.load >= 1. {
                                ui.visuals().error_fg_color
                            } else if e.load > 0.75 {
                                ui.visuals().warn_fg_color
                            } else {
                                green(ui)
                            }),
                    );
                    ui.label(l.limits[e.limit]);
                });
                ui.small(l.tips[i]);
            });
        }
    } else {
        card(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(if pc.c.is_none() || pc.g.is_none() {
                l.no_forecast
            } else {
                l.unknown
            });
        });
    }
    card(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.strong(l.audit);
        ui.horizontal_wrapped(|ui| {
            for (name, n) in l.counts.iter().zip([a.jars, a.hd, a.shaders]) {
                ui.label(format!("{name}  {n}"));
            }
        });
        if a.hd + a.shaders > 0 {
            ui.weak(l.packhint);
        }
        if !a.heavy.is_empty() {
            ui.label(format!(
                "{}  ·  {}",
                l.heavy,
                a.heavy.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        ui.strong(format!("{}  ·  {}", l.opt, a.opt.len()));
        ui.horizontal_wrapped(|ui| {
            for id in &a.opt {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                    crate::design::paint_check(ui.painter(), rect, green(ui));
                    ui.label(id);
                });
            }
        });
        if !a.missing.is_empty() {
            ui.label(l.missing);
            ui.horizontal_wrapped(|ui| {
                for id in &a.missing {
                    Frame::new()
                        .fill(INDIGO.gamma_multiply(0.23))
                        .inner_margin(Margin::symmetric(7, 3))
                        .corner_radius(5)
                        .show(ui, |ui| {
                            ui.label(*id);
                        });
                }
            });
        }
    });
}
impl View {
    fn hardware(&mut self, ui: &mut Ui, t: &Text, refresh: &mut bool) -> Pc {
        let l = t.launch();
        let data = self.data.as_ref().unwrap();
        ui.set_min_width(ui.available_width());
        let previous = self.profile;
        ui.horizontal_wrapped(|ui| {
            combo(ui, "pc", &mut self.profile, &l.profiles);
            combo(ui, "resolution", &mut self.res, &["1080p", "1440p", "4K"]);

            *refresh = ui.button(t.logs().refresh).clicked();
        });
        if previous != self.profile {
            self.heap = None;
            self.status = None
        }
        if self.profile == 4 {
            let m = &mut self.manual;
            ui.horizontal_wrapped(|ui| {
                ui.label("CPU");
                combo(ui, "cpu", m.c.get_or_insert(2), &l.classes);
                ui.label("GPU");
                combo(ui, "gpu", m.g.get_or_insert(2), &l.classes);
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
            ui.columns(3, |cols| {
                let [cpu, gpu, ram] = cols else {
                    unreachable!()
                };
                let class = |tier: Option<usize>| tier.map_or("—", |i| l.classes[i]);
                cpu.strong(format!("CPU  ·  {}", class(pc.c)));
                if !pc.cpu.is_empty() {
                    cpu.label(&pc.cpu);
                }
                cpu.small(format!(
                    "{}  {} / {}",
                    l.cores,
                    value(pc.cores),
                    value(pc.threads)
                ));
                if self.profile == 0 {
                    cpu.small(format!("{}  {}", l.freq, value(pc.base)));
                }
                gpu.strong(format!("GPU  ·  {}", class(pc.g)));
                gpu.label(&pc.gpu);
                gpu.small(format!("VRAM  {} MB", value(pc.vram)));
                ram.strong(format!("{}  {}", l.ram, value(pc.ram)));
                if self.profile == 0 {
                    ram.label(format!("{}  {}", l.free, value(pc.free)));
                }
                ram.small(l.disk[pc.disk]);
            });
            if pc.ram == 0 || pc.cores == 0 || pc.vram == 0 || pc.c.is_none() || pc.g.is_none() {
                ui.weak(l.unknown);
            }
        }
        pc
    }
    fn settings(
        &mut self,
        ui: &mut Ui,
        l: &crate::locale::LaunchText,
        p: &Project,
        idle: bool,
        pc: &Pc,
    ) {
        let data = self.data.as_mut().unwrap();
        let a = &self.audit;
        ui.set_min_width(ui.available_width());
        ui.strong(l.launch);
        let j = p.minecraft.as_deref().and_then(java);
        ui.vertical(|ui| {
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
        ui.separator();
        if ui.checkbox(&mut self.shader, l.shader).changed() {
            self.heap = None;
            self.status = None;
        }
        let (need, cap) = a.memory(pc.ram, self.shader);
        let recommended = need.min(cap);
        let max = self.heap.unwrap_or(recommended).min(cap);
        if need > max {
            ui.colored_label(ui.visuals().warn_fg_color, format!("{}  {need}", l.lack));
        }
        if cap < 1024 {
            return;
        }
        ui.strong(format!(
            "{}   Xms {} MB  ·  Xmx {} MB",
            l.recommended,
            (recommended / 2).min(2048),
            recommended
        ));
        let mut heap = max;
        ui.horizontal(|ui| {
            ui.label(l.heap);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    DragValue::new(&mut heap)
                        .range(1024..=cap)
                        .speed(256)
                        .suffix(" MB"),
                );
            });
        });
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = ui.available_width();
            ui.add(
                Slider::new(&mut heap, 1024..=cap)
                    .step_by(256.)
                    .show_value(false),
            );
        });
        if heap != max {
            self.status = None;
            self.heap = Some(heap);
        }
        let color = if heap < need || excessive_heap(heap, self.mode) {
            ui.visuals().warn_fg_color
        } else {
            green(ui)
        };
        ui.add(
            ProgressBar::new(heap as f32 / cap as f32)
                .desired_height(6.)
                .fill(color),
        );
        ui.small(format!(
            "Xms {} MB    Xmx {} / {} MB",
            (heap / 2).min(2048),
            heap,
            cap
        ));
        ui.separator();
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
        ui.vertical(|ui| {
            for (i, name) in l.modes.iter().enumerate() {
                ui.add_enabled_ui(i != 1 || zgc, |ui| {
                    ui.selectable_value(&mut self.mode, i, *name);
                });
            }
        });
        if !zgc {
            ui.weak(l.zgc);
        }
        if excessive_heap(max, self.mode) {
            ui.colored_label(ui.visuals().warn_fg_color, l.excess);
        }
        let args = flags(self.mode, ver, max).unwrap();
        let path = self.pick.map(|i| data.jvms[i].1.as_str());
        let values = changes(max, args, path);
        ui.add(Label::new(RichText::new(args).monospace()).wrap());
        ui.horizontal_wrapped(|ui| {
            if ui.button(l.copy).clicked() {
                ui.ctx()
                    .copy_text(format!("-Xms{}M -Xmx{max}M {args}", values[1].1));
            }
        });
        if let Some(cfg) = &mut data.cfg {
            ui.separator();
            ui.strong(format!("instance.cfg · {} -> {}", l.before, l.after));
            ui.weak("instance.cfg.bak");
            for (k, v) in &values {
                ui.monospace(format!("{k}    {} -> {v}", cfg.old(k)));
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
                    Button::new(RichText::new(l.apply).color(Color32::WHITE))
                        .fill(INDIGO)
                        .min_size(vec2(ui.available_width(), 34.)),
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
    }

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
        if self.data.is_none() {
            ui.spinner();
            ui.label(l.busy);
            return;
        }
        let mut refresh = false;
        ScrollArea::vertical()
            .id_salt("launch_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.);
                ui.visuals_mut().selection.bg_fill = INDIGO;
                let pc = card(ui)
                    .show(ui, |ui| self.hardware(ui, t, &mut refresh))
                    .inner;
                ui.add_space(6.);
                let width = ui.available_width() - ui.spacing().item_spacing.x;
                let left = (width * 0.46).floor();
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(left, 0.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(left);
                            card(ui).show(ui, |ui| {
                                self.settings(ui, &l, p, idle, &pc);
                            });
                        },
                    );
                    let right = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(right, 0.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(right);
                            let (need, cap) = self.audit.memory(pc.ram, self.shader);
                            forecast(
                                ui,
                                &l,
                                &self.audit,
                                &pc,
                                self.res,
                                &mut self.quality,
                                self.heap.unwrap_or(need).min(cap),
                            );
                        },
                    );
                });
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
    std::fs::write(
        dir.path().join("instance.cfg"),
        "name=Test\r\nMaxMemAlloc=4096\r\n",
    )
    .unwrap();
    for lang in [Language::Russian, Language::English] {
        let t = lang.text();
        for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
            let ctx = Context::default();
            let mut v = View {
                data: Some(Report {
                    pc: Pc::preset(2),
                    cfg: Config::load(dir.path()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            v.audit.opt.insert("sodium".into());
            v.audit.missing.push("lithium");
            let mut shapes = Vec::new();
            for frame in 0..4 {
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
                            if frame == 1 || frame == 2 {
                                let id = ui.make_persistent_id(Id::new("launch_scroll"));
                                let mut scroll = scroll_area::State::load(ctx, id).unwrap();
                                scroll.offset.y = 300. * frame as f32;
                                scroll.store(ctx, id);
                            }
                            v.show(ui, t, &p, true);
                            assert!(
                                ui.min_rect().right() <= bounds.right() + 1.,
                                "{:?} > {:?}",
                                ui.min_rect(),
                                bounds
                            );
                        });
                    },
                );
                shapes.extend(output.shapes);
            }
            let l = t.launch();
            for expected in [
                l.tab,
                l.launch,
                l.estimate,
                l.recommended,
                l.quality[2],
                l.audit,
                l.heap,
                l.apply,
                " -> ",
                "sodium",
                "lithium",
            ]
            .into_iter()
            .chain(l.stages)
            {
                assert!(shapes.iter().any(|s|matches!(&s.shape,Shape::Text(txt) if txt.galley.text().contains(expected)&&s.clip_rect.intersects(txt.visual_bounding_rect()))),"missing {expected}");
            }
            let missing = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        forecast(ui, &l, &v.audit, &Pc::default(), 1, &mut v.quality, 4096);
                    });
                },
            );
            assert!(
                missing.shapes.iter().any(
                    |s| matches!(&s.shape,Shape::Text(txt) if txt.galley.text()==l.no_forecast)
                )
            );
            assert!(!missing.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(txt) if txt.galley.text().ends_with(" FPS") && txt.galley.text().contains('–'))));
        }
    }
}
