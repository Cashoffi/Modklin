use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Tile {
    Task(usize),
    Reward(usize),
}
#[cfg(test)]
pub(super) struct TestLayout {
    pub bounds: Rect,
    pub add_task: Pos2,
    pub add_reward: Pos2,
    pub description: Rect,
    pub first_task: Option<Pos2>,
    pub first_reward: Option<Pos2>,
}
fn reward_types(l: &L) -> [(RewardKind, &str); 11] {
    use RewardKind::*;
    [
        (Item, l.item),
        (Xp, l.xp),
        (XpLevels, l.levels),
        (Choice, l.choice),
        (Random, l.random),
        (Loot, l.drop),
        (AllTable, l.all),
        (Command, l.command),
        (Advancement, l.advancement),
        (Gamestage, "GameStage"),
        (Toast, l.toast),
    ]
}
fn tile(
    editor: &mut Editor,
    kind: &str,
    ui: &mut Ui,
    res: &mut Resources,
    selected: bool,
    item: Option<&QuestItemStack>,
    name: &str,
    count: Option<i64>,
    paint: fn(&Painter, Rect, Color32),
) -> Response {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(42.), Sense::click());
    let p = ui.painter();
    p.rect(
        r,
        6,
        if selected {
            Color32::from_rgb(46, 45, 79)
        } else {
            Color32::from_rgb(18, 21, 29)
        },
        Stroke::new(
            if selected { 2_f32 } else { 1. },
            if selected || response.hovered() {
                ACCENT
            } else {
                LINE
            },
        ),
        StrokeKind::Inside,
    );
    if editor.assets.enabled {
        editor.surface(p, r.shrink(2.), "container_slot", 1.);
    }
    if let Some(item) = item {
        res.item(p, r.shrink(5.), &item.id)
    } else if let Some(id) = editor.gui_icon(kind) {
        p.image(id, r.shrink(5.), UV, Color32::WHITE);
    } else {
        paint(
            p,
            r.shrink(10.),
            if selected {
                Color32::WHITE
            } else {
                Color32::from_rgb(179, 185, 217)
            },
        )
    }
    if let Some(n) = count {
        let label = if n > 9999 {
            format!("{}k", n / 1000)
        } else {
            n.to_string()
        };
        let galley = p.layout_no_wrap(label, FontId::proportional(11.), Color32::WHITE);
        let at = r.right_bottom() - galley.size() - vec2(4., 2.);
        p.rect_filled(
            Rect::from_min_size(at, galley.size()).expand(1.),
            3,
            Color32::from_black_alpha(205),
        );
        p.galley(at, galley, Color32::WHITE);
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(name)
}
fn plus(p: &Painter, r: Rect, color: Color32) {
    p.hline(r.x_range(), r.center().y, Stroke::new(2_f32, color));
    p.vline(r.center().x, r.y_range(), Stroke::new(2_f32, color));
}
fn task_label<'a>(l: &'a L, t: &'a Task) -> &'a str {
    tasks(l)
        .into_iter()
        .find(|(k, _)| *k == t.kind)
        .map(|(_, n)| n)
        .unwrap_or_else(|| match &t.kind {
            TaskKind::Unknown(s) => s,
            _ => "custom",
        })
}
fn reward_label<'a>(l: &'a L, r: &'a Reward) -> &'a str {
    reward_types(l)
        .into_iter()
        .find(|(k, _)| *k == r.kind)
        .map(|(_, name)| name)
        .unwrap_or_else(|| match &r.kind {
            RewardKind::Unknown(s) => s,
            RewardKind::Custom => "custom",
            _ => "currency",
        })
}
use QuestValidationIssue as Issue;
fn string(v: Option<&V>) -> String {
    match v {
        Some(V::String(s)) => s.clone(),
        Some(V::List(lines)) => lines
            .iter()
            .filter_map(|v| {
                if let V::String(s) = v {
                    Some(s.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}
fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}
fn list(text: &str) -> V {
    V::List(lines(text).into_iter().map(V::String).collect())
}
#[allow(clippy::too_many_arguments)]
pub(super) fn title(
    ui: &mut Ui,
    name: &str,
    kind: &str,
    id: &str,
    inline: &mut Option<String>,
    lang: &mut Lang,
    locale: &str,
    p: Profile,
) {
    let key = if kind == "quest_subtitle" {
        format!("quest.{id}.quest_subtitle")
    } else {
        format!("{kind}.{id}.title")
    };
    let mut s = if p == Profile::V2001 {
        inline.clone().unwrap_or_default()
    } else {
        string(localized(lang, locale, &key))
    };
    if field(ui, name, &mut s) {
        if p == Profile::V2001 {
            *inline = Some(s)
        } else {
            translate(lang, locale, key, V::String(s))
        }
    }
}
pub(super) fn description(q: &Quest, lang: &Lang, locale: &str, p: Profile) -> String {
    if p == Profile::V2001 {
        q.description.as_deref().unwrap_or_default().join("\n")
    } else {
        string(localized(
            lang,
            locale,
            &format!("quest.{}.quest_desc", q.id),
        ))
    }
}
pub(super) fn set_description(
    q: &mut Quest,
    lang: &mut Lang,
    locale: &str,
    p: Profile,
    text: &str,
) {
    if p == Profile::V2001 {
        q.description = Some(lines(text))
    } else {
        translate(
            lang,
            locale,
            format!("quest.{}.quest_desc", q.id),
            list(text),
        )
    }
}
fn issue(l: &L, v: Issue) -> String {
    match v {
        Issue::DuplicateId(id) => format!("{} · {id}", l.duplicate),
        Issue::MissingDependency(id, target) => format!("{} · {id} / {target}", l.broken),
        Issue::MissingLinkedQuest(id, target) => format!("{} · {id} / {target}", l.brokenlink),
        Issue::MissingTable(id, target) => format!("{} · {id} / {target:X}", l.brokentable),
        Issue::DependencyLimit(id, n) => format!("{} · {id} / {n}", l.limit),
    }
}
fn quest_combo(ui: &mut Ui, res: &Resources, id: &mut String, except: &str) {
    let name = res
        .quests
        .iter()
        .find(|q| q.0 == *id)
        .map_or(id.as_str(), |q| &q.1);
    ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(if name.is_empty() { res.l.none } else { name })
        .width(ui.available_width().min(250.))
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(id, String::new(), res.l.none);
            for (key, title) in &res.quests {
                if key != except {
                    ui.selectable_value(id, key.clone(), title)
                        .on_hover_text(key);
                }
            }
        });
}
fn shape_picker(editor: &mut Editor, ui: &mut Ui, l: &L, name: &mut String) {
    let mut names: Vec<_> = canvas::SHAPES.iter().map(|s| s.to_string()).collect();
    names.extend(
        editor
            .assets
            .shapes
            .keys()
            .filter(|n| !canvas::SHAPES.contains(&n.as_str()))
            .cloned(),
    );
    ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(if name.is_empty() {
            "default"
        } else {
            name.as_str()
        })
        .show_ui(ui, |ui| {
            for shape in names {
                ui.horizontal(|ui| {
                    let (r, click) = ui.allocate_exact_size(Vec2::splat(24.), Sense::click());
                    if ui.is_rect_visible(r)
                        && shape != "none"
                        && !editor.sprite(ui.painter(), r, &shape, None)
                    {
                        canvas::shape(ui.painter(), r, &shape, false);
                    }
                    if ui
                        .selectable_label(
                            *name == shape || name.is_empty() && shape == "default",
                            &shape,
                        )
                        .clicked()
                        || click.clicked()
                    {
                        *name = shape;
                        ui.close();
                    }
                });
            }
        });
    field(ui, l.shape, name);
}
impl Editor {
    pub(super) fn window(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        doc: &mut FtbQuests,
        res: &mut Resources,
    ) -> Option<usize> {
        let l = res.l;

        if let Dialog::Quest(id) = &self.dialog {
            let id = id.clone();
            let Some(q) = doc
                .chapters
                .get_mut(&self.chapter)
                .and_then(|c| c.quests.iter_mut().find(|q| q.id == id))
            else {
                self.edit(Dialog::None);
                return None;
            };
            let max = (area.size() - Vec2::splat(28.)).max(vec2(300., 320.));
            let size = vec2(718., 558.).min(max);
            let mut close = false;
            Window::new(l.quest)
                .id(Id::new(("ftb_quest", self.picker)))
                .title_bar(false)
                .enabled(ui.is_enabled())
                .collapsible(false)
                .resizable(true)
                .frame(if self.assets.enabled {
                    card()
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(2_f32, self.assets.color("quest_view_border")))
                } else {
                    card()
                })
                .default_pos(area.center() - size * 0.5 - Vec2::splat(10.))
                .default_size(size)
                .min_size(vec2(510., 420.).min(max))
                .max_size(max)
                .constrain_to(area)
                .show(ui.ctx(), |ui| {
                    let bounds = ui.available_rect_before_wrap().intersect(area);
                    if self.assets.enabled {
                        self.surface(ui.painter(), bounds.expand(9.), "quest_view_background", 1.);
                        ui.visuals_mut().override_text_color =
                            Some(self.assets.color("text_color"));
                    }
                    ui.allocate_rect(bounds, Sense::hover());
                    close = self.quest(ui, bounds, res, q, &mut doc.lang)
                        || (ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Escape)));
                });
            if close {
                self.edit(Dialog::None)
            }
            return None;
        }
        let mut open = true;
        let mut done = false;
        let mut reset = None;
        let d = self.dialog.clone();
        let caption = match &d {
            Dialog::Quest(_) => l.quest,
            Dialog::Chapter => l.settings,
            Dialog::Image(_) => l.inspect,
            Dialog::Links(_) => l.link,
            Dialog::Issues => l.check,
            Dialog::Language => l.newlang,
            Dialog::Reload(_) => l.profile,
            Dialog::Delete => l.delete_chapter,
            Dialog::None => return None,
        };
        let w = (area.width() - 48.).min(470.);
        let h = (area.height() - 82.).min(760.);
        let start = pos2(area.center().x - w * 0.5 - 8., area.top() + 8.);
        Window::new(caption)
            .enabled(ui.is_enabled())
            .id(Id::new("ftb_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(start)
            .fixed_size(vec2(w, h))
            .constrain_to(area)
            .show(ui.ctx(), |ui| {
                if ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    done = true
                }
                ui.set_width(w);
                ui.spacing_mut().text_edit_width = w.min(180.);
                ScrollArea::vertical()
                    .id_salt(format!("{d:?}"))
                    .max_height(h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match &d {
                        Dialog::Quest(_) => unreachable!(),
                        Dialog::Chapter => {
                            if let Some(c) = doc.chapters.get_mut(&self.chapter) {
                                self.icon_row(ui, res, &c.id, c.icon.as_ref());
                                title(
                                    ui,
                                    l.name,
                                    "chapter",
                                    &c.id,
                                    &mut c.title,
                                    &mut doc.lang,
                                    &self.locale,
                                    res.profile,
                                );
                                let key = format!("chapter.{}.chapter_subtitle", c.id);
                                let mut sub = if res.profile == Profile::V2001 {
                                    c.subtitle.as_deref().unwrap_or_default().join("\n")
                                } else {
                                    string(localized(&doc.lang, &self.locale, &key))
                                };
                                ui.weak(l.sub);
                                if ui
                                    .add(
                                        TextEdit::multiline(&mut sub)
                                            .desired_rows(2)
                                            .desired_width(f32::INFINITY),
                                    )
                                    .changed()
                                {
                                    if res.profile == Profile::V2001 {
                                        c.subtitle = Some(lines(&sub))
                                    } else {
                                        translate(&mut doc.lang, &self.locale, key, list(&sub))
                                    }
                                }
                                let mut group = c.group.clone();
                                let choices = group_choices(
                                    &doc.groups.chapter_groups,
                                    &doc.lang,
                                    &self.locale,
                                    l,
                                );
                                ComboBox::from_label(l.group)
                                    .selected_text(
                                        choices
                                            .iter()
                                            .find(|(id, _)| id == &group)
                                            .map_or(l.ungrouped, |(_, name)| name.as_str()),
                                    )
                                    .show_ui(ui, |ui| {
                                        for (id, name) in choices {
                                            ui.selectable_value(&mut group, id, name);
                                        }
                                    });
                                shape_picker(self, ui, l, &mut c.default_quest_shape);
                                tri(ui, l, l.lines, &mut c.default_hide_dependency_lines);
                                self.collapsed.remove(&group);
                                doc.move_chapter(&self.chapter, group);
                            }
                        }
                        Dialog::Links(at) => {
                            for (id, name) in &res.quests {
                                if ui.button(name).on_hover_text(id).clicked() {
                                    let link = QuestLink {
                                        id: snbt::new_id(&mut res.ids),
                                        linked_quest: id.clone(),
                                        x: at[0],
                                        y: at[1],
                                        ..Default::default()
                                    };
                                    if let Some(c) = doc.chapters.get_mut(&self.chapter) {
                                        c.quest_links.push(link)
                                    }
                                    done = true
                                }
                            }
                        }
                        Dialog::Issues => {
                            let issues = doc.validate();
                            for path in &self.assets.missing {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    format!("{} · {path}", l.missing_texture),
                                );
                            }
                            if issues.is_empty() && self.assets.missing.is_empty() {
                                ui.label(l.ok);
                            }
                            for v in issues {
                                ui.label(issue(l, v));
                            }
                        }
                        Dialog::Image(id) => {
                            if let Some(im) = doc
                                .chapters
                                .get_mut(&self.chapter)
                                .and_then(|c| c.images.iter_mut().find(|im| im.id == *id))
                            {
                                self.image_form(ui, res, im, &mut doc.lang)
                            }
                        }
                        Dialog::Language => {
                            field(ui, l.language, &mut self.new_locale);
                            let valid = !self.new_locale.is_empty()
                                && self.new_locale.bytes().all(|b| {
                                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
                                });
                            if ui.add_enabled(valid, Button::new(l.newlang)).clicked() {
                                self.locale = std::mem::take(&mut self.new_locale);
                                doc.lang.entry(self.locale.clone()).or_default();
                                done = true
                            }
                        }
                        Dialog::Reload(i) => {
                            if ui.button(l.reload).clicked() {
                                reset = Some(*i);
                                done = true
                            }
                            if ui.button(l.cancel).clicked() {
                                done = true
                            }
                        }
                        Dialog::Delete => {
                            if ui.button(l.confirm).clicked() {
                                doc.chapters.remove(&self.chapter);
                                doc.reindex();
                                self.chapter =
                                    doc.chapters.keys().next().cloned().unwrap_or_default();
                                self.camera = Default::default();
                                done = true
                            }
                            if ui.button(l.cancel).clicked() {
                                done = true
                            }
                        }
                        Dialog::None => {}
                    });
            });
        if done || !open {
            self.edit(Dialog::None)
        }
        reset
    }
    fn icon_row(&mut self, ui: &mut Ui, res: &mut Resources, id: &str, icon: Option<&QuestIcon>) {
        ui.horizontal_wrapped(|ui| {
            self.slot(ui, res, Target::Icon(id.into()), icon);
            if ui
                .add_enabled(res.writable, Button::new(format!("{} PNG…", res.l.icon)))
                .clicked()
            {
                self.png = Some(Target::Icon(id.into()))
            }
            if res.profile == Profile::V2101 {
                for (key, label) in [("ru_ru", "RU"), ("en_us", "EN")] {
                    ui.selectable_value(&mut self.locale, key.into(), label);
                }
            }
            ui.weak(&self.locale);
        });
    }

    fn quest(
        &mut self,
        ui: &mut Ui,
        bounds: Rect,
        res: &mut Resources,
        q: &mut Quest,
        lang: &mut Lang,
    ) -> bool {
        let l = res.l;
        let mut close = false;
        // Leave drag handling to Window so text selection and resizing stay independent.
        let grip = bounds.with_max_y(bounds.top() + 16.);
        let handle = ui.interact(grip, ui.id().with("quest_grip"), Sense::hover());
        let color = if handle.contains_pointer() {
            handle.on_hover_cursor(CursorIcon::Grab);
            ACCENT
        } else {
            ui.visuals().weak_text_color()
        };
        ui.painter().rect_filled(
            Rect::from_center_size(grip.center(), vec2(56., 4.)),
            2,
            color,
        );
        let mut header = child(
            ui,
            "quest_header",
            bounds
                .with_min_y(grip.bottom())
                .with_max_y(grip.bottom() + 58.),
        );
        if self.assets.enabled {
            header.visuals_mut().override_text_color = Some(self.assets.color("quest_view_title"));
        }
        header.horizontal_centered(|ui| {
            let (r, icon) = ui.allocate_exact_size(Vec2::splat(44.), Sense::click());
            if self.assets.enabled {
                self.surface(ui.painter(), r, "widget_background", 1.);
            }
            ui.painter().rect(
                r,
                7,
                if self.assets.enabled {
                    Color32::TRANSPARENT
                } else {
                    Color32::from_gray(18)
                },
                Stroke::new(
                    1_f32,
                    if icon.hovered() {
                        ACCENT
                    } else if self.assets.enabled {
                        self.assets.color("widget_border")
                    } else {
                        LINE
                    },
                ),
                StrokeKind::Inside,
            );
            self.icon(res, ui.painter(), r.shrink(5.), q.icon.as_ref());
            Popup::menu(&icon.on_hover_text(l.icon)).show(|ui| {
                if ui.button(l.item).clicked() {
                    self.picker = true;
                    self.target = Some(Target::Icon(q.id.clone()));
                    ui.close()
                }
                if ui.add_enabled(res.writable, Button::new("PNG…")).clicked() {
                    self.png = Some(Target::Icon(q.id.clone()));
                    ui.close()
                }
            });
            let width = (ui.available_width()
                - if res.profile == Profile::V2101 {
                    224.
                } else {
                    146.
                })
            .max(100.);
            ui.allocate_ui_with_layout(vec2(width, 54.), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                for (field, inline, hint, size) in [
                    ("title", &mut q.title, l.quest_title, 20.),
                    ("quest_subtitle", &mut q.subtitle, l.sub, 14.),
                ] {
                    let key = format!("quest.{}.{field}", q.id);
                    let mut s = if res.profile == Profile::V2001 {
                        inline.clone().unwrap_or_default()
                    } else {
                        string(localized(lang, &self.locale, &key))
                    };
                    if ui
                        .add(
                            TextEdit::singleline(&mut s)
                                .id_salt((&q.id, &self.locale, field))
                                .font(FontId::proportional(size))
                                .hint_text(hint)
                                .frame(false)
                                .desired_width(width - 10.),
                        )
                        .changed()
                    {
                        if res.profile == Profile::V2001 {
                            *inline = Some(s)
                        } else {
                            translate(lang, &self.locale, key, V::String(s))
                        }
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (r, response) = ui.allocate_exact_size(Vec2::splat(24.), Sense::click());
                design::paint_clear(
                    ui.painter(),
                    r.shrink(3.),
                    if response.hovered() {
                        Color32::WHITE
                    } else {
                        Color32::LIGHT_GRAY
                    },
                );
                close = response.on_hover_text(l.close).clicked();
                if ui.selectable_label(self.properties, l.properties).clicked() {
                    self.properties = !self.properties
                }
                if res.profile == Profile::V2101 {
                    ui.selectable_value(&mut self.locale, "en_us".into(), "EN");
                    ui.selectable_value(&mut self.locale, "ru_ru".into(), "RU");
                }
            });
        });
        let body = bounds.with_min_y(grip.bottom() + 64.);
        ui.painter()
            .hline(bounds.x_range(), body.top() - 4., Stroke::new(1_f32, LINE));
        if self.properties {
            let mut pane = child(ui, "quest_props", body);
            ScrollArea::vertical().show(&mut pane, |ui| {
                ui.heading(l.props);
                ui.horizontal(|ui| {
                    ui.monospace(&q.id);
                    if ui.button(l.copy_id).clicked() {
                        ui.ctx().copy_text(q.id.clone())
                    }
                });
                shape_picker(self, ui, l, &mut q.shape);
                ui.horizontal_wrapped(|ui| {
                    ui.label(l.size);
                    ui.add(DragValue::new(&mut q.size).speed(0.1).range(0.1..=64.));
                    num(ui, "X", &mut q.x);
                    num(ui, "Y", &mut q.y);
                });
                ui.heading(l.deps);
                q.dependencies.retain_mut(|id| {
                    ui.horizontal_wrapped(|ui| {
                        quest_combo(ui, res, id, &q.id);
                        !ui.button(l.remove).clicked()
                    })
                    .inner
                        && !id.is_empty()
                });
                ui.menu_button(l.dep, |ui| {
                    for (id, name) in &res.quests {
                        if *id != q.id && !q.dependencies.contains(id) && ui.button(name).clicked()
                        {
                            q.dependencies.push(id.clone());
                            ui.close()
                        }
                    }
                });
                select(
                    ui,
                    l.requirement,
                    &mut q.dependency_requirement,
                    &[
                        "all_completed",
                        "one_completed",
                        "one_started",
                        "all_started",
                    ],
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(l.minimum);
                    ui.add(DragValue::new(&mut q.min_required_dependencies).range(0..=127));
                });
                for (label, v) in [
                    (l.lines, &mut q.hide_dependency_lines),
                    (l.hidden, &mut q.hide_until_deps_complete),
                    (l.visible, &mut q.hide_until_deps_visible),
                    (l.repeat, &mut q.can_repeat),
                    (l.optional, &mut q.optional),
                    (l.invisible, &mut q.invisible),
                ] {
                    tri(ui, l, label, v)
                }
                if q.can_repeat == Some(true) {
                    let mut n = q.repeat_cooldown.unwrap_or(0);
                    if num(ui, l.cooldown, &mut n) {
                        q.repeat_cooldown = Some(n.max(0))
                    }
                }
            });
            return close;
        }
        let split = bounds.bottom() - bounds.height() * 0.47;
        let upper = body.with_max_y(split - 6.);
        let desc = body.with_min_y(split + 7.);
        ui.painter()
            .hline(bounds.x_range(), split, Stroke::new(1_f32, LINE));
        let rows = upper.with_max_y(upper.top() + 76.);
        ui.painter()
            .vline(rows.center().x, rows.y_range(), Stroke::new(1_f32, LINE));
        #[cfg(test)]
        {
            self.layout = Some(TestLayout {
                bounds,
                description: desc,
                add_task: Pos2::ZERO,
                add_reward: Pos2::ZERO,
                first_task: None,
                first_reward: None,
            });
        }
        for reward in [false, true] {
            let rect = if reward {
                rows.with_min_x(rows.center().x + 10.)
            } else {
                rows.with_max_x(rows.center().x - 10.)
            };
            let mut row = child(ui, if reward { "reward_tiles" } else { "task_tiles" }, rect);
            let label = if reward { l.rewards } else { l.tasks };
            if self.assets.enabled {
                row.colored_label(
                    self.assets.color(if reward {
                        "rewards_text_color"
                    } else {
                        "tasks_text_color"
                    }),
                    label,
                );
            } else {
                row.strong(label);
            }
            ScrollArea::horizontal()
                .id_salt(("tiles", reward))
                .show(&mut row, |ui| {
                    ui.horizontal(|ui| {
                        if reward {
                            for (i, r) in q.rewards.iter().enumerate() {
                                let key = Tile::Reward(i);
                                let paint = match r.kind {
                                    RewardKind::Xp | RewardKind::XpLevels => design::paint_bolt,
                                    RewardKind::Command => design::paint_pencil,
                                    RewardKind::Item => design::paint_diamond,
                                    _ => design::paint_archive,
                                };
                                let response = tile(
                                    self,
                                    r.kind.name(),
                                    ui,
                                    res,
                                    self.tile == Some(key),
                                    r.item.as_ref(),
                                    reward_label(l, r),
                                    r.count.or(r.xp.or(r.levels).map(i64::from)).or_else(|| {
                                        (r.kind == RewardKind::Item).then_some(
                                            r.item.as_ref().map_or(1, |s| i64::from(s.count)),
                                        )
                                    }),
                                    paint,
                                );
                                #[cfg(test)]
                                if i == 0 {
                                    self.layout.as_mut().unwrap().first_reward =
                                        Some(response.rect.center())
                                }
                                if response.clicked() {
                                    self.tile = Some(key);
                                    self.target = None
                                }
                            }
                        } else {
                            for (i, t) in q.tasks.iter().enumerate() {
                                let key = Tile::Task(i);
                                let paint = match t.kind {
                                    TaskKind::Xp => design::paint_bolt,
                                    TaskKind::Item => design::paint_diamond,
                                    TaskKind::Kill => design::paint_clear,
                                    TaskKind::Observation => design::paint_search,
                                    TaskKind::Fluid => design::paint_bucket,
                                    TaskKind::Location => design::paint_folder,
                                    _ => design::paint_book,
                                };
                                let response = tile(
                                    self,
                                    t.kind.name(),
                                    ui,
                                    res,
                                    self.tile == Some(key),
                                    t.item.as_ref(),
                                    task_label(l, t),
                                    t.count
                                        .or(t.value)
                                        .or(t.amount)
                                        .or_else(|| (t.kind == TaskKind::Item).then_some(1)),
                                    paint,
                                );
                                #[cfg(test)]
                                if i == 0 {
                                    self.layout.as_mut().unwrap().first_task =
                                        Some(response.rect.center())
                                }
                                if response.clicked() {
                                    self.tile = Some(key);
                                    self.target = None
                                }
                            }
                        }
                        let plus = tile(
                            self,
                            "",
                            ui,
                            res,
                            false,
                            None,
                            if reward { l.reward } else { l.task },
                            None,
                            plus,
                        );
                        #[cfg(test)]
                        if reward {
                            self.layout.as_mut().unwrap().add_reward = plus.rect.center()
                        } else {
                            self.layout.as_mut().unwrap().add_task = plus.rect.center()
                        }
                        Popup::menu(&plus).show(|ui| {
                            if reward {
                                if ui.button(res.stage_text.preset).clicked() {
                                    let mut r = Reward {
                                        id: res.id(),
                                        ..Default::default()
                                    };
                                    StageCommand {
                                        stage: res
                                            .stages
                                            .first()
                                            .cloned()
                                            .unwrap_or_else(|| "stage_1".into()),
                                        remove: false,
                                        silent: false,
                                    }
                                    .apply(
                                        &mut r,
                                        res.profile,
                                        res.stage_text.reward_title,
                                    );
                                    self.tile = Some(Tile::Reward(q.rewards.len()));
                                    q.rewards.push(r);
                                    self.target = None;
                                    ui.close();
                                }
                                for (kind, name) in reward_types(l) {
                                    if ui.button(name).clicked() {
                                        self.tile = Some(Tile::Reward(q.rewards.len()));
                                        q.rewards.push(Reward {
                                            id: res.id(),
                                            kind,
                                            ..Default::default()
                                        });
                                        self.target = None;
                                        ui.close()
                                    }
                                }
                            } else {
                                for (kind, name) in tasks(l) {
                                    if ui.button(name).clicked() {
                                        self.tile = Some(Tile::Task(q.tasks.len()));
                                        q.tasks.push(Task {
                                            id: res.id(),
                                            kind,
                                            ..Default::default()
                                        });
                                        self.target = None;
                                        ui.close()
                                    }
                                }
                            }
                        });
                    });
                });
        }
        if let Some(selected) = self.tile {
            let mut pane = child(ui, "tile_properties", upper.with_min_y(rows.bottom() + 4.));
            let mut remove = false;
            ScrollArea::vertical()
                .id_salt((&q.id, selected))
                .auto_shrink([false, true])
                .show(&mut pane, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(match selected {
                            Tile::Task(i) => task_label(l, &q.tasks[i]),
                            Tile::Reward(i) => reward_label(l, &q.rewards[i]),
                        });
                        if ui.small_button(l.remove).clicked() {
                            remove = true
                        }
                    });
                    ui.push_id(selected, |ui| match selected {
                        Tile::Task(i) => self.task(ui, res, &mut q.tasks[i]),
                        Tile::Reward(i) => {
                            let r = &mut q.rewards[i];
                            self.reward_fields(ui, res, r, None);
                            if res.profile == Profile::V2101
                                && r.kind == RewardKind::Command
                                && StageCommand::parse(&r.command).is_some()
                                && let Some(title) = r.title.take()
                            {
                                translate(
                                    lang,
                                    &self.locale,
                                    format!("reward.{}.title", r.id),
                                    V::String(title),
                                );
                            }
                        }
                    });
                });
            if remove {
                match selected {
                    Tile::Task(i) => {
                        q.tasks.remove(i);
                    }
                    Tile::Reward(i) => {
                        q.rewards.remove(i);
                    }
                }
                self.tile = None;
                self.target = None
            }
        }
        let mut lower = child(ui, "description", desc);
        self.description_ui(&mut lower, res, q, lang);
        close
    }
    fn image_form(
        &mut self,
        ui: &mut Ui,
        res: &mut Resources,
        im: &mut QuestImage,
        lang: &mut Lang,
    ) {
        let l = res.l;
        self.thumbnail(ui, &im.image);
        if ui
            .add_enabled(res.writable, Button::new(l.replace))
            .clicked()
        {
            self.png = Some(Target::Picture(im.id.clone()))
        }
        title(
            ui,
            l.name,
            "image",
            &im.id,
            &mut im.title,
            lang,
            &self.locale,
            res.profile,
        );
        ui.horizontal(|ui| {
            num(ui, "X", &mut im.x);
            num(ui, "Y", &mut im.y);
        });
        let ratio = im.width.max(0.01) / im.height.max(0.01);
        if num(ui, l.width, &mut im.width) {
            im.width = im.width.max(0.01);
            if self.aspect {
                im.height = im.width / ratio
            }
        }
        if num(ui, l.height, &mut im.height) {
            im.height = im.height.max(0.01);
            if self.aspect {
                im.width = im.height * ratio
            }
        }
        ui.checkbox(&mut self.aspect, l.lock);
        num(ui, l.rotation, &mut im.rotation);
        num(ui, l.layer, &mut im.order);
        ui.add(Slider::new(&mut im.alpha, 0..=255).text(l.alpha));
        let [_, r, g, b] = im.color.to_be_bytes();
        let mut rgb = [r, g, b];
        ui.horizontal(|ui| {
            ui.label(l.color);
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                im.color = i32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]])
            }
        });
        ui.label(l.deps);
        quest_combo(ui, res, &mut im.dependency, "");
        let old = string(im.click_action.as_ref());
        let (kind, data) = old.split_once(':').unwrap_or((&old, ""));
        let mut action = if kind.is_empty() {
            "none".to_owned()
        } else {
            kind.into()
        };
        let before = action.clone();
        select(
            ui,
            l.action,
            &mut action,
            &[
                "none",
                "open_uri",
                "open_quest",
                "run_command",
                "show_recipe",
            ],
        );
        let mut argument = if before == action {
            data.to_owned()
        } else {
            String::new()
        };
        let mut changed = action != before;
        if action != "none" {
            if action == "open_quest" {
                let previous = argument.clone();
                quest_combo(ui, res, &mut argument, "");
                changed |= previous != argument;
            }
            changed |= field(ui, l.argument, &mut argument);
        }
        if changed {
            im.click_action = if action == "none" {
                None
            } else {
                Some(V::String(format!("{action}:{argument}")))
            }
        }
        for (s, v) in [
            (l.text, &mut im.text_on_image),
            (l.corner, &mut im.corner),
            (l.dev, &mut im.dev),
            (l.locked, &mut im.position_locked),
        ] {
            ui.checkbox(v, s);
        }
    }

    fn item_form(
        &mut self,
        ui: &mut Ui,
        res: &mut Resources,
        target: Target,
        item: &mut Option<QuestItemStack>,
    ) {
        let mut id = item.as_ref().map(|s| s.id.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            self.slot(ui, res, target, item.clone().map(QuestIcon::Item).as_ref());
            if ui
                .add(
                    TextEdit::singleline(&mut id)
                        .hint_text("ID")
                        .desired_width(ui.available_width().min(330.)),
                )
                .changed()
            {
                item.get_or_insert_with(|| QuestItemStack::new("")).id = id
            }
        });
    }
    fn task(&mut self, ui: &mut Ui, res: &mut Resources, t: &mut Task) {
        use TaskKind::*;
        let l = res.l;
        let regs = res.regs;
        match t.kind {
            Item => {
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    self.item_form(ui, res, Target::Item(t.id.clone()), &mut t.item);
                    count(ui, l, &mut t.count);
                    ui.label(l.matching);
                    ui.horizontal_wrapped(|ui| {
                        for (v, s) in [
                            (MatchComponents::None, "none"),
                            (MatchComponents::Fuzzy, "fuzzy"),
                            (MatchComponents::Strict, "strict"),
                        ] {
                            ui.selectable_value(&mut t.match_components, Some(v), s);
                        }
                    });
                    tri(&mut cols[1], l, l.consume, &mut t.consume_items);
                    tri(&mut cols[1], l, l.craft, &mut t.only_from_crafting);
                });
            }
            Kill => {
                suggest(
                    ui,
                    l.kill,
                    &mut t.entity,
                    regs.into_iter()
                        .flat_map(|r| r.entities.iter().map(|v| v.id.as_str())),
                );
                suggest(
                    ui,
                    "entityTypeTag",
                    &mut t.entity_type_tag,
                    regs.into_iter()
                        .flat_map(|r| r.entity_tags.keys().map(|v| v.as_str())),
                );
                count(ui, l, &mut t.value)
            }
            Biome => suggest(
                ui,
                l.biome,
                &mut t.biome,
                regs.into_iter()
                    .flat_map(|r| r.biomes.iter().map(|v| v.id.as_str())),
            ),
            Dimension => suggest(
                ui,
                l.dimension,
                &mut t.dimension,
                regs.into_iter()
                    .flat_map(|r| r.dimensions.iter().map(|v| v.as_str())),
            ),
            Structure => suggest(
                ui,
                l.structure,
                &mut t.structure,
                regs.into_iter()
                    .flat_map(|r| r.structures.iter().map(|v| v.as_str())),
            ),
            Advancement => advancement(ui, res, &mut t.advancement),
            Xp => {
                count(ui, l, &mut t.value);
                let mut b = t.points.unwrap_or(false);
                if ui.checkbox(&mut b, l.points).changed() {
                    t.points = Some(b)
                }
            }
            Fluid => {
                use crate::ftb_quests::Fluid as Liquid;
                let mut name = std::string::String::new();
                let mut amount = t.amount.unwrap_or(1000);
                match &t.fluid {
                    Some(Liquid::Legacy(id)) => name = id.clone(),
                    Some(Liquid::Stack(fields)) => {
                        for (k, v) in fields {
                            match (k.as_str(), v) {
                                ("id", V::String(s)) => name = s.clone(),
                                ("amount", V::Int(n)) => amount = *n as i64,
                                ("amount", V::Long(n)) => amount = *n,
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                let changed = field(ui, l.fluid, &mut name);
                if num(ui, l.count, &mut amount) || changed {
                    if res.profile == Profile::V2001 {
                        t.fluid = Some(Liquid::Legacy(name));
                        t.amount = Some(amount)
                    } else {
                        let mut fields = match t.fluid.take() {
                            Some(Liquid::Stack(f)) => f,
                            _ => vec![],
                        };
                        fields.retain(|(k, _)| k != "id" && k != "amount");
                        fields.push(("id".into(), V::String(name)));
                        fields.push((
                            "amount".into(),
                            V::Int(amount.clamp(1, i32::MAX as i64) as i32),
                        ));
                        t.fluid = Some(Liquid::Stack(fields))
                    }
                }
            }
            Location => {
                suggest(
                    ui,
                    l.dimension,
                    &mut t.dimension,
                    regs.into_iter()
                        .flat_map(|r| r.dimensions.iter().map(|v| v.as_str())),
                );
                let coords = if t.location.is_some() {
                    &mut t.location
                } else {
                    &mut t.position
                };
                let mut a = coords.unwrap_or_default();
                for (i, k) in ["X", "Y", "Z"].iter().enumerate() {
                    if num(ui, k, &mut a[i]) {
                        *coords = Some(a)
                    }
                }
            }
            Observation => {
                if res.profile == Profile::V2101 {
                    field(ui, l.type_label, &mut t.observation_type);
                } else {
                    field(ui, l.type_label, &mut t.observe_type);
                }
                field(ui, l.observe, &mut t.observe);
            }
            Interaction => {
                field(ui, l.interact, &mut t.block);
            }
            Stat => {
                field(ui, l.type_label, &mut t.stat_type);
                field(ui, l.stat, &mut t.stat);
                count(ui, l, &mut t.value)
            }
            Gamestage => {
                field(ui, "GameStage", &mut t.stage);
            }
            _ => {}
        }
    }
    pub(super) fn table_editor(&mut self, ui: &mut Ui, doc: &mut FtbQuests, res: &mut Resources) {
        let l = res.l;
        if !doc.reward_tables.contains_key(&self.table) {
            self.table = doc.reward_tables.keys().next().cloned().unwrap_or_default()
        }
        let Some(t) = doc.reward_tables.get_mut(&self.table) else {
            ui.weak(l.tables);
            return;
        };
        ScrollArea::vertical()
            .id_salt("table_editor")
            .show(ui, |ui| {
                ui.heading(l.table);
                ui.weak(&t.id);
                title(
                    ui,
                    l.name,
                    "reward_table",
                    &t.id,
                    &mut t.title,
                    &mut doc.lang,
                    &self.locale,
                    res.profile,
                );
                let mut n = t.loot_size.unwrap_or(1);
                if num(ui, l.loot, &mut n) {
                    t.loot_size = Some(n.max(1))
                }
                let mut empty = t.empty_weight.unwrap_or(0.);
                if num(ui, l.empty, &mut empty) {
                    t.empty_weight = Some(empty.max(0.))
                }
                for (name, v) in [
                    (l.use_title, &mut t.use_title),
                    (l.hide, &mut t.hide_tooltip),
                ] {
                    let mut b = v.unwrap_or(false);
                    if ui.checkbox(&mut b, name).changed() {
                        *v = Some(b)
                    }
                }
                self.rewards(ui, res, &mut t.rewards, Some(empty));
            });
    }
    fn rewards(
        &mut self,
        ui: &mut Ui,
        res: &mut Resources,
        rewards: &mut Vec<Reward>,
        empty: Option<f32>,
    ) {
        let l = res.l;
        let options = reward_types(l);
        ui.menu_button(format!("+ {}", l.reward), |ui| {
            for (kind, name) in &options {
                if ui.button(*name).clicked() {
                    rewards.push(Reward {
                        id: res.id(),
                        kind: kind.clone(),
                        ..Default::default()
                    });
                    ui.close()
                }
            }
        });
        let total = empty.unwrap_or(0.) + rewards.iter().map(|r| r.weight).sum::<f32>();
        let mut remove = None;
        for (i, r) in rewards.iter_mut().enumerate() {
            ui.push_id(("reward", i), |ui| {
                card().show(ui, |ui| {
                    let name = reward_label(l, r);
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(name);
                        if ui.small_button(l.remove).clicked() {
                            remove = Some(i)
                        }
                    });
                    if empty.is_some() {
                        ui.horizontal_wrapped(|ui| {
                            num(ui, l.weight, &mut r.weight);
                            r.weight = r.weight.max(0.);
                            ui.colored_label(
                                Color32::LIGHT_BLUE,
                                format!("{:.1} %", 100. * r.weight / total.max(f32::EPSILON)),
                            );
                        });
                    }
                    self.reward_fields(ui, res, r, empty.map(|_| i));
                });
            });
        }
        if let Some(i) = remove {
            self.target = None;
            rewards.remove(i);
        }
    }
    fn reward_fields(
        &mut self,
        ui: &mut Ui,
        res: &mut Resources,
        r: &mut Reward,
        table: Option<usize>,
    ) {
        use RewardKind::*;
        let l = res.l;
        match r.kind {
            Item => {
                let target = if let Some(i) = table {
                    Target::TableItem(self.table.clone(), i)
                } else {
                    Target::Item(r.id.clone())
                };
                self.item_form(ui, res, target, &mut r.item);
                count(ui, l, &mut r.count)
            }
            Xp | XpLevels => {
                let value = if r.kind == Xp {
                    &mut r.xp
                } else {
                    &mut r.levels
                };
                let mut n = value.unwrap_or(1);
                if num(ui, l.count, &mut n) {
                    *value = Some(n)
                }
            }
            Choice | Random | Loot | AllTable => {
                let name = res
                    .tables
                    .iter()
                    .find(|(id, _)| Some(*id) == r.table_id)
                    .map_or(l.table, |(_, n)| n.as_str());
                ComboBox::from_id_salt("table")
                    .selected_text(name)
                    .truncate()
                    .width(ui.available_width().min(250.))
                    .show_ui(ui, |ui| {
                        for (id, name) in &res.tables {
                            ui.selectable_value(&mut r.table_id, Some(*id), name);
                        }
                    });
            }
            Command => {
                let labels = &res.stage_text;
                let raw_id = ui.make_persistent_id(("stage_raw", &r.id));
                let mut raw = ui.data(|d| d.get_temp::<bool>(raw_id).unwrap_or(false));
                if let Some((mut cmd, suffix)) = StageCommand::parse(&r.command) {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut raw, false, labels.preset);
                        ui.selectable_value(&mut raw, true, labels.raw);
                    });
                    ui.data_mut(|d| d.insert_temp(raw_id, raw));
                    if !raw {
                        if !suffix.is_empty() {
                            ui.monospace(&r.command);
                        }
                        let before = cmd.clone();
                        let draft_id = raw_id.with("draft");
                        if let Some(draft) = ui.data(|d| d.get_temp::<String>(draft_id)) {
                            cmd.stage = draft
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(&mut cmd.remove, false, labels.grant);
                            ui.selectable_value(&mut cmd.remove, true, labels.revoke);
                            ui.checkbox(&mut cmd.silent, labels.quiet);
                        });
                        super::super::astages_view::stage_selector(
                            ui,
                            labels,
                            res.stages,
                            &mut cmd.stage,
                        );
                        if !crate::astages::valid_stage(&cmd.stage) {
                            ui.colored_label(Color32::LIGHT_RED, labels.errors[0]);
                            ui.data_mut(|d| d.insert_temp(draft_id, cmd.stage));
                        } else {
                            ui.data_mut(|d| d.remove::<String>(draft_id));
                            if cmd != before {
                                let retained = if cmd.silent == before.silent {
                                    suffix.to_owned()
                                } else {
                                    String::new()
                                };
                                cmd.apply(r, res.profile, labels.reward_title);
                                r.command.push_str(&retained);
                            }
                        }
                        return;
                    }
                    ui.data_mut(|d| d.remove::<String>(raw_id.with("draft")));
                }
                field(ui, l.command, &mut r.command);
            }
            Advancement => advancement(ui, res, &mut r.advancement),
            Gamestage => {
                field(ui, "GameStage", &mut r.stage);
            }
            Toast => {
                field(ui, l.toast, &mut r.message);
            }
            _ => {}
        }
    }
    fn thumbnail(&mut self, ui: &mut Ui, path: &str) {
        if let Some(tex) = self.texture(path) {
            let size = self.textures[path].as_ref().unwrap().size_vec2();
            let scale = (ui.available_width() / size.x).min(135. / size.y);
            ui.image((tex, size * scale));
        } else {
            ui.weak(path);
        }
    }
    fn description_ui(&mut self, ui: &mut Ui, res: &Resources, q: &mut Quest, lang: &mut Lang) {
        let l = res.l;

        let mut text = description(q, lang, &self.locale, res.profile);
        let mut insert = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 3.);
            for (i, name) in [(1, l.preview), (0, l.editor), (2, l.both)] {
                ui.selectable_value(&mut self.preview, i, name);
            }
            if self.preview != 1 {
                for s in [
                    "&a", "&b", "&c", "&d", "&e", "&f", "&6", "&7", "&l", "&o", "&n", "&m", "&r",
                ] {
                    if ui
                        .small_button(
                            RichText::new(s)
                                .color(mc_color(s.as_bytes()[1] as char).unwrap_or(Color32::WHITE)),
                        )
                        .clicked()
                    {
                        insert = Some(s)
                    }
                }
                if ui
                    .add_enabled(res.writable, Button::new(format!("+ {}", l.embed)))
                    .clicked()
                {
                    self.png = Some(Target::Description(q.id.clone(), self.locale.clone()))
                }
                if add(ui, l.pagebreak) {
                    insert = Some("\n{@pagebreak}\n")
                }
            }
        });
        let area = ui.available_rect_before_wrap();
        let bottom = if self.preview == 0 {
            area.bottom()
        } else {
            area.bottom() - 29.
        };
        let region = area.with_max_y(bottom);
        if self.preview != 1 {
            let id = ui.make_persistent_id(("description", &q.id, &self.locale));
            let edit = if self.preview == 2 {
                region.with_max_y(region.center().y - 3.)
            } else {
                region
            };
            let mut top = child(ui, "description_edit", edit);
            ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .show(&mut top, |ui| {
                    if let Some(s) = insert {
                        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                        let at = state
                            .cursor
                            .char_range()
                            .map_or(text.chars().count(), |r| r.primary.index);
                        let byte = text.char_indices().nth(at).map_or(text.len(), |(n, _)| n);
                        text.insert_str(byte, s);
                        state.cursor.set_char_range(Some(text::CCursorRange::one(
                            text::CCursor::new(at + s.chars().count()),
                        )));
                        state.store(ui.ctx(), id);
                    }
                    let response = ui.add(
                        TextEdit::multiline(&mut text)
                            .hint_text(l.description)
                            .id(id)
                            .desired_width(f32::INFINITY)
                            .desired_rows(1)
                            .min_size(vec2(
                                ui.available_width() - 10.,
                                (edit.height() - 10.).max(20.),
                            )),
                    );
                    #[cfg(test)]
                    assert!(
                        response.rect.width() >= edit.width() - 28.,
                        "{:?} {:?}",
                        response.rect,
                        edit
                    );
                    if insert.is_some() {
                        response.request_focus();
                    }
                    if response.changed() || insert.is_some() {
                        set_description(q, lang, &self.locale, res.profile, &text)
                    }
                });
        }
        if self.preview != 0 {
            let pages: Vec<_> = text.split("{@pagebreak}").collect();
            self.page = self.page.min(pages.len() - 1);

            let preview = if self.preview == 2 {
                region.with_min_y(region.center().y + 3.)
            } else {
                region
            };
            let mut pane = child(ui, "description_preview", preview);
            ScrollArea::vertical()
                .id_salt((&q.id, &self.locale, self.page))
                .auto_shrink([false, false])
                .show(&mut pane, |ui| {
                    let mut rest = pages[self.page];
                    while let Some((before, after)) = rest.split_once("{image:") {
                        let Some((path, tail)) = after.split_once('}') else {
                            break;
                        };
                        preview_text(ui, before);
                        self.thumbnail(ui, path.trim());
                        rest = tail;
                    }
                    preview_text(ui, rest);
                });
            let mut footer = child(ui, "description_pages", area.with_min_y(bottom + 4.));
            footer.horizontal_centered(|ui| {
                ui.add_space((area.width() * 0.5 - 62.).max(0.));
                if page_button(ui, false, self.page > 0) {
                    self.page -= 1
                }
                ui.label(format!("{} / {}", self.page + 1, pages.len()))
                    .on_hover_text(l.page);
                if page_button(ui, true, self.page + 1 < pages.len()) {
                    self.page += 1
                }
            });
        }
    }
}
fn tasks(l: &L) -> [(TaskKind, &str); 14] {
    use TaskKind::*;
    [
        (Item, l.item),
        (Checkmark, l.mark),
        (Kill, l.kill),
        (Biome, l.biome),
        (Dimension, l.dimension),
        (Structure, l.structure),
        (Advancement, l.advancement),
        (Xp, l.xp),
        (Fluid, l.fluid),
        (Location, l.location),
        (Observation, l.observe),
        (Interaction, l.interact),
        (Stat, l.stat),
        (Gamestage, "GameStage"),
    ]
}
fn count(ui: &mut Ui, l: &L, value: &mut Option<i64>) {
    let mut n = value.unwrap_or(1);
    if num(ui, l.count, &mut n) {
        *value = Some(n.max(1))
    }
}
fn advancement(ui: &mut Ui, res: &Resources, s: &mut String) {
    suggest(
        ui,
        res.l.advancement,
        s,
        res.regs
            .into_iter()
            .flat_map(|r| r.advancements.iter().map(|v| v.id.as_str())),
    )
}
fn suggest<'a>(ui: &mut Ui, name: &str, s: &mut String, choices: impl Iterator<Item = &'a str>) {
    ui.weak(name);
    let r = ui.add(TextEdit::singleline(s).desired_width(f32::INFINITY));
    Popup::from_response(&r)
        .open(r.has_focus() || r.clicked())
        .show(|ui| {
            let query = s.to_ascii_lowercase();
            for id in choices.filter(|id| id.contains(&query)).take(10) {
                if ui.button(id).clicked() {
                    *s = id.into();
                    ui.close()
                }
            }
        });
}
fn mc_color(c: char) -> Option<Color32> {
    let n = c.to_digit(16)? as u8;
    let offset = if n >= 8 { 85 } else { 0 };
    let channel = |mask| if n & mask != 0 { 170 + offset } else { offset };
    Some(Color32::from_rgb(
        if n == 6 { 255 } else { channel(4) },
        channel(2),
        channel(1),
    ))
}
// The bundled egui font has no bold face. Overprint only the bold runs,
// preserving the exact same wrapping and positions as in the main galley.
fn preview_text(ui: &mut Ui, s: &str) {
    let mut job = formatted(s);
    job.wrap.max_width = ui.available_width();
    let bold = job
        .sections
        .iter()
        .any(|run| run.format.extra_letter_spacing > 0.);
    let galley = ui.painter().layout_job(job.clone());
    let (r, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(r.min, galley, Color32::WHITE);
    if bold {
        for run in &mut job.sections {
            if run.format.extra_letter_spacing == 0. {
                run.format.color = Color32::TRANSPARENT;
            }
            run.format.underline = Stroke::NONE;
            run.format.strikethrough = Stroke::NONE;
        }
        ui.painter().galley(
            r.min + vec2(1., 0.),
            ui.painter().layout_job(job),
            Color32::WHITE,
        );
    }
}
fn formatted(s: &str) -> text::LayoutJob {
    let mut out = text::LayoutJob::default();
    let mut chars = s.chars().peekable();
    let mut buf = String::new();
    let base = TextFormat {
        font_id: FontId::proportional(15.),
        color: Color32::WHITE,
        ..Default::default()
    };
    let mut fmt = base.clone();
    while let Some(c) = chars.next() {
        if c == '&'
            && let Some(code) = chars.peek().map(char::to_ascii_lowercase)
            && "0123456789abcdeflonmr".contains(code)
        {
            chars.next();
            if !buf.is_empty() {
                out.append(&buf, 0., fmt.clone());
                buf.clear()
            }
            match code {
                'l' => {
                    fmt.font_id.size = 16.;
                    fmt.extra_letter_spacing = 0.7
                }
                'o' => fmt.italics = true,
                'n' => fmt.underline = Stroke::new(1_f32, fmt.color),
                'm' => fmt.strikethrough = Stroke::new(1_f32, fmt.color),
                'r' => fmt = base.clone(),
                _ => {
                    fmt = base.clone();
                    fmt.color = mc_color(code).unwrap()
                }
            }
        } else {
            buf.push(c)
        }
    }
    if !buf.is_empty() {
        out.append(&buf, 0., fmt)
    }
    out
}
fn page_button(ui: &mut Ui, right: bool, enabled: bool) -> bool {
    let r = ui.add_enabled(enabled, Button::new("").min_size(Vec2::splat(22.)));
    design::paint_chevron(
        ui.painter(),
        r.rect.shrink(4.),
        right,
        if enabled {
            Color32::WHITE
        } else {
            Color32::GRAY
        },
    );
    r.clicked()
}

#[test]
fn minecraft_styles() {
    let job = formatted("&6Gold&lB&oI&nU&mS&r plain");
    assert_eq!(job.text, "GoldBIUS plain");
    let sections = &job.sections;
    assert_eq!(sections[0].format.color, Color32::from_rgb(255, 170, 0));
    assert!(sections[1].format.extra_letter_spacing > 0.);
    assert!(sections[2].format.italics);
    assert!(!sections[3].format.underline.is_empty());
    assert!(!sections[4].format.strikethrough.is_empty());
    assert_eq!(sections[5].format.color, Color32::WHITE);
    assert!(!sections[5].format.italics);
}
