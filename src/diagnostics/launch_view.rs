use crate::ui::mc_theme::mc_button;
use crate::{launch_tuner::*, locale::Text, project::Project};
use eframe::egui::*;
use std::sync::mpsc::{self, Receiver};

#[derive(Default)]
pub struct View {
    job: Option<Receiver<Report>>,
    data: Option<Report>,
    audit: Audit,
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
const ACCENT: Color32 = crate::design::ACCENT;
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

fn heap_slider(ui: &mut Ui, heap: &mut u32, cap: u32, need: u32, mode: usize) {
    // Let egui handle pointer, keyboard and accessibility. The zero-width
    // native handle maps the entire inner rail to the value range.
    let response = Frame::new()
        .inner_margin(Margin::symmetric(10, 0))
        .show(ui, |ui| {
            ui.set_opacity(0.);
            ui.spacing_mut().slider_width = ui.available_width();
            ui.spacing_mut().interact_size.y = 24.;
            ui.add(
                Slider::new(heap, 1024..=cap)
                    .handle_shape(style::HandleShape::Rect { aspect_ratio: 0. })
                    .step_by(256.)
                    .show_value(false),
            )
        })
        .inner;
    let color = if *heap < need || excessive_heap(*heap, mode) {
        ui.visuals().warn_fg_color
    } else {
        green(ui)
    };
    let fraction = if cap == 1024 {
        1.
    } else {
        (*heap - 1024) as f32 / (cap - 1024) as f32
    };
    crate::design::paint_heap_slider(ui, &response, fraction, color);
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
                            crate::ui::mc_theme::choice(ui, quality, n, *title);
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
                ui.label(l.tips[i]);
            });
        }
    } else {
        card(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(if max >= 1024 {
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
                        .fill(ACCENT.gamma_multiply(0.23))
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
    fn hardware(&mut self, ui: &mut Ui, t: &Text, refresh: &mut bool) {
        let l = t.launch();
        let pc = &self.data.as_ref().unwrap().pc;
        let gb = |mb: u32| {
            if mb == 0 {
                "—".to_owned()
            } else {
                let number = format!("{:.1}", mb as f64 / 1024.);
                format!(
                    "{} {}",
                    if t.russian {
                        number.replace('.', ",")
                    } else {
                        number
                    },
                    l.gb
                )
            }
        };
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(l.resolution);
            combo(ui, "resolution", &mut self.res, &["1080p", "1440p", "4K"]);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                *refresh = ui.add(mc_button(t.logs().refresh)).clicked();
            });
        });
        ui.separator();
        ui.columns(3, |cols| {
            let [cpu, gpu, ram] = cols else {
                unreachable!()
            };
            cpu.strong("CPU");
            cpu.label(if pc.cpu.is_empty() { "—" } else { &pc.cpu });
            cpu.label(format!(
                "{}  {} / {}",
                l.cores,
                value(pc.cores),
                value(pc.threads)
            ));
            cpu.label(format!("{}  {}", l.freq, value(pc.base)));
            gpu.strong("GPU");
            gpu.label(if pc.gpu.is_empty() { "—" } else { &pc.gpu });
            gpu.label(format!("VRAM  {}", gb(pc.vram)));
            ram.strong(l.ram);
            ram.label(gb(pc.ram));
            ram.label(format!("{}  {}", l.free, gb(pc.free)));
            if pc.disk != 0 {
                ram.label(l.disk[pc.disk]);
            }
        });
    }
    fn settings(&mut self, ui: &mut Ui, l: &crate::locale::LaunchText, p: &Project, idle: bool) {
        let data = self.data.as_mut().unwrap();
        let a = &self.audit;
        let pc = &data.pc;
        ui.set_min_width(ui.available_width());
        ui.strong(l.launch);
        let j = p.minecraft.as_deref().and_then(java);
        let current = data.current.as_ref().map(|jvm| jvm.major);
        ui.label(format!("{}  {}", l.required, value(j.unwrap_or_default())));
        if let Some(active) = &data.current {
            ui.label(format!("{}  {}", l.current, active.version));
            ui.add(Label::new(&active.path).wrap());
        } else if let Some(path) = &data.unresolved {
            ui.add(Label::new(path).wrap());
        }
        if j.is_none() || current.is_none() {
            ui.weak(l.none);
        } else if j != current {
            ui.colored_label(ui.visuals().warn_fg_color, l.wrong);
        }
        let compatible = data.jvms.iter().position(|v| Some(v.major) == j);
        if j.is_some() && compatible.is_none() {
            ui.label(l.nojava);
        }
        if !data.jvms.is_empty() {
            let previous = self.pick;
            if data.cfg.is_some()
                && current != j
                && let Some(i) = compatible
            {
                let mut update = self.pick.is_some();
                if ui.checkbox(&mut update, l.choose).changed() {
                    self.pick = update.then_some(i);
                }
                if self.pick.is_none() {
                    let candidate = &data.jvms[i];
                    ui.add(
                        Label::new(format!("Java {} · {}", candidate.version, candidate.path))
                            .wrap(),
                    );
                }
            }
            ui.collapsing(l.installed, |ui| {
                for (i, jvm) in data.jvms.iter().enumerate() {
                    let label = format!("Java {} · {}", jvm.version, jvm.path);
                    if data.cfg.is_some() && j == Some(jvm.major) {
                        let mut picked = self.pick == Some(i);
                        if ui.checkbox(&mut picked, label).changed() {
                            self.pick = picked.then_some(i);
                        }
                    } else {
                        ui.add(Label::new(label).wrap());
                    }
                }
            });
            if previous != self.pick {
                self.status = None;
            }
            if let Some(i) = self.pick {
                let selected = &data.jvms[i];
                ui.strong(format!("{} {}", l.selected, selected.version));
                ui.add(Label::new(&selected.path).wrap());
            }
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
            initial_heap(recommended),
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
        heap_slider(ui, &mut heap, cap, need, self.mode);
        if heap != max {
            self.status = None;
            self.heap = Some(heap);
        }
        ui.label(format!(
            "Xms {} MB    Xmx {} / {} MB",
            initial_heap(heap),
            heap,
            cap
        ));
        ui.separator();
        let ver = if self.pick.is_some() {
            j
        } else {
            current.or(j)
        }
        .unwrap_or_default();
        let zgc = flags(1, ver, max).is_some() && j.is_none_or(|v| v >= 21);
        let previous_mode = self.mode;
        if !zgc && self.mode == 1 {
            self.mode = 0
        }
        ui.vertical(|ui| {
            for (i, name) in l.modes.iter().enumerate() {
                ui.add_enabled_ui(i != 1 || zgc, |ui| {
                    crate::ui::mc_theme::choice(ui, &mut self.mode, i, *name);
                });
            }
        });
        if self.mode != previous_mode {
            self.status = None;
        }
        if !zgc {
            ui.weak(l.zgc);
        }
        if excessive_heap(max, self.mode) {
            ui.colored_label(ui.visuals().warn_fg_color, l.excess);
        }
        let args = flags(self.mode, ver, max).unwrap();
        let path = self.pick.map(|i| data.jvms[i].path.as_str());
        let values = changes(max, args, path);
        ui.add(Label::new(RichText::new(args).monospace()).wrap());
        ui.horizontal_wrapped(|ui| {
            if ui.add(mc_button(l.copy)).clicked() {
                ui.ctx()
                    .copy_text(format!("-Xms{}M -Xmx{max}M {args}", values[1].1));
            }
        });
        if let Some(cfg) = &mut data.cfg {
            ui.separator();
            ui.strong(format!("instance.cfg · {} -> {}", l.before, l.after));
            ui.colored_label(ui.visuals().warn_fg_color, l.close_prism);
            for (k, v) in &values {
                ui.monospace(format!("{k}    {} -> {v}", cfg.old(k)));
            }
            if ui
                .add_enabled(
                    idle && heap == max
                        && (self.mode != 1 || path.is_some() || current == Some(ver)),
                    mc_button(l.apply)
                        .emerald()
                        .min_size(vec2(ui.available_width(), 34.)),
                )
                .clicked()
            {
                let ok = cfg.save(&values).is_ok();
                if ok && let Some(i) = self.pick.take() {
                    data.current = Some(data.jvms[i].clone());
                    data.unresolved = None;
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
        for font in ui.style_mut().text_styles.values_mut() {
            font.size = font.size.max(13.);
        }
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
                card(ui).show(ui, |ui| self.hardware(ui, t, &mut refresh));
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
                                self.settings(ui, &l, p, idle);
                            });
                        },
                    );
                    let right = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(right, 0.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(right);
                            let pc = &self.data.as_ref().unwrap().pc;
                            let (need, cap) = self.audit.memory(pc.ram, self.shader);
                            forecast(
                                ui,
                                &l,
                                &self.audit,
                                pc,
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
fn heap_handle_tracks_the_filled_rail() {
    for light in [true, false] {
        let ctx = Context::default();
        crate::design::apply_theme(&ctx, light);
        let mut heap = 8192;
        let render = |events, heap: &mut u32| {
            let output = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 100.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| heap_slider(ui, heap, 22784, 8192, 0));
                },
            );
            let handle = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Circle(c) if c.radius >= 7. && c.fill != Color32::TRANSPARENT => Some(c),
                    _ => None,
                })
                .unwrap();
            let lines: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::LineSegment { points, stroke } if stroke.width == 6. => Some(points),
                    _ => None,
                })
                .collect();
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[1][1], handle.center);
            assert_eq!(lines[0][0].y, handle.center.y);
            lines[0][0].lerp(lines[0][1], 0.5)
        };
        let pos = render(vec![], &mut heap);
        render(
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut heap,
        );
        assert!(heap.abs_diff(11904) <= 128);
    }
}

#[test]
fn launch_tab_in_both_languages() {
    use crate::locale::Language;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("mods")).unwrap();
    let mut p = crate::project::open(dir.path().to_owned()).unwrap();
    p.minecraft = Some("1.21.1".into());
    std::fs::write(
        dir.path().join("instance.cfg"),
        "name=Test\r\nMaxMemAlloc=4096\r\n",
    )
    .unwrap();
    for lang in [Language::Russian, Language::English] {
        let t = lang.text();
        for size in [vec2(1200., 740.), vec2(1920., 1080.)] {
            let ctx = Context::default();
            crate::design::apply_theme(&ctx, false);
            let mut v = View {
                data: Some(Report {
                    pc: test_pc(),
                    current: Some(Jvm {
                        major: 17,
                        version: "17.0.12".into(),
                        path: "C:/Java/17/bin/javaw.exe".into(),
                    }),
                    jvms: vec![Jvm {
                        major: 21,
                        version: "21.0.5".into(),
                        path: "C:/Java/21/bin/java.exe".into(),
                    }],
                    cfg: Config::load(dir.path()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            v.audit.opt.insert("sodium".into());
            v.audit.missing.push("lithium");
            let mut shapes = Vec::new();
            for frame in 0..6 {
                if frame == 1 {
                    v.pick = Some(0);
                }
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
                            if (1..=4).contains(&frame) {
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
                for shape in &output.shapes {
                    if let Shape::Text(txt) = &shape.shape {
                        assert!(
                            txt.galley.job.sections.iter().all(|section| section
                                .format
                                .font_id
                                .size
                                >= 13.),
                            "small text: {}",
                            txt.galley.text()
                        );
                    }
                }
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
                l.choose,
                l.selected,
                "OverrideJavaLocation",
                "JavaPath",
                l.wrong,
                "17.0.12",
                "21.0.5",
                "C:/Java/21/bin/java.exe",
                l.resolution,
                l.gb,
                l.apply,
                l.close_prism,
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
