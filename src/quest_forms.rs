use super::*;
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
fn shape_picker(ui: &mut Ui, l: &L, name: &mut String) {
    ui.horizontal_wrapped(|ui| {
        for shape in canvas::SHAPES {
            let (r, response) = ui.allocate_exact_size(Vec2::splat(30.), Sense::click());
            let active = name == shape || name.is_empty() && shape == "default";
            if active {
                ui.painter().rect_filled(r, 5, ACCENT);
            }
            if shape == "none" {
                ui.painter().line_segment(
                    [r.left_bottom(), r.right_top()],
                    Stroke::new(1_f32, Color32::GRAY),
                );
            } else {
                canvas::shape(ui.painter(), r.shrink(4.), shape, false)
            }
            if response.on_hover_text(shape).clicked() {
                *name = shape.into()
            }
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
            Dialog::Delete => l.remove,
            Dialog::None => return None,
        };
        let w = (area.width() - 48.).min(if matches!(d, Dialog::Quest(_)) {
            1000.
        } else {
            470.
        });
        let h = (area.height() - 82.).min(760.);
        let start = pos2(area.center().x - w * 0.5 - 8., area.top() + 8.);
        Window::new(caption)
            .enabled(ui.is_enabled())
            .id(Id::new("ftb_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(start)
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
                        Dialog::Quest(id) => {
                            if let Some(q) = doc
                                .chapters
                                .get_mut(&self.chapter)
                                .and_then(|c| c.quests.iter_mut().find(|q| q.id == *id))
                            {
                                self.quest(ui, res, q, &mut doc.lang)
                            }
                        }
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
                                ui.label(l.group);
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(&mut c.group, String::new(), l.ungrouped);
                                    for g in &doc.groups.chapter_groups {
                                        ui.selectable_value(
                                            &mut c.group,
                                            g.id.clone(),
                                            label(
                                                &doc.lang,
                                                &self.locale,
                                                "chapter_group",
                                                &g.id,
                                                &g.title,
                                            ),
                                        );
                                    }
                                });
                                shape_picker(ui, l, &mut c.default_quest_shape);
                                tri(ui, l, l.lines, &mut c.default_hide_dependency_lines)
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
                            if issues.is_empty() {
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
    fn quest(&mut self, ui: &mut Ui, res: &mut Resources, q: &mut Quest, lang: &mut Lang) {
        let l = res.l;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.properties, false, l.content);
            ui.selectable_value(&mut self.properties, true, l.props);
            ui.weak(&q.id);
        });
        ui.separator();
        if self.properties {
            shape_picker(ui, l, &mut q.shape);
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
                    if *id != q.id && !q.dependencies.contains(id) && ui.button(name).clicked() {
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
            return;
        }
        self.icon_row(ui, res, &q.id, q.icon.as_ref());
        title(
            ui,
            l.name,
            "quest",
            &q.id,
            &mut q.title,
            lang,
            &self.locale,
            res.profile,
        );
        title(
            ui,
            l.sub,
            "quest_subtitle",
            &q.id,
            &mut q.subtitle,
            lang,
            &self.locale,
            res.profile,
        );
        ui.separator();
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.spacing_mut().text_edit_width = ui.available_width().min(120.);
            ui.heading(l.tasks);
            ui.menu_button(format!("+ {}", l.task), |ui| {
                for (kind, name) in tasks(l) {
                    if ui.button(name).clicked() {
                        q.tasks.push(Task {
                            id: res.id(),
                            kind,
                            ..Default::default()
                        });
                        ui.close()
                    }
                }
            });
            let mut remove = None;
            for (i, t) in q.tasks.iter_mut().enumerate() {
                ui.push_id(("task", i), |ui| {
                    card().show(ui, |ui| {
                        let name = tasks(l)
                            .into_iter()
                            .find(|(k, _)| *k == t.kind)
                            .map(|(_, n)| n)
                            .unwrap_or_else(|| match &t.kind {
                                TaskKind::Unknown(s) => s,
                                _ => "custom",
                            });
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(name);
                            if ui.small_button(l.remove).clicked() {
                                remove = Some(i)
                            }
                        });
                        self.task(ui, res, t);
                    });
                });
            }
            if let Some(i) = remove {
                q.tasks.remove(i);
            }
            ui.heading(l.rewards);
            self.rewards(ui, res, &mut q.rewards, None);
            self.description_ui(&mut cols[1], res, q, lang)
        });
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
        self.slot(ui, res, target, item.clone().map(QuestIcon::Item).as_ref());
        if field(ui, "ID", &mut id) {
            item.get_or_insert_with(|| QuestItemStack::new("")).id = id
        }
    }
    fn task(&mut self, ui: &mut Ui, res: &mut Resources, t: &mut Task) {
        use TaskKind::*;
        let l = res.l;
        let regs = res.regs;
        match t.kind {
            Item => {
                self.item_form(ui, res, Target::Item(t.id.clone()), &mut t.item);
                count(ui, l, &mut t.count);
                tri(ui, l, l.consume, &mut t.consume_items);
                tri(ui, l, l.craft, &mut t.only_from_crafting);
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
        use RewardKind::*;
        let l = res.l;
        let options = [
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
        ];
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
                    let name = options
                        .iter()
                        .find(|(k, _)| *k == r.kind)
                        .map(|(_, n)| *n)
                        .unwrap_or_else(|| match &r.kind {
                            Unknown(s) => s,
                            Custom => "custom",
                            _ => "currency",
                        });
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
                    match r.kind {
                        Item => {
                            let target = if empty.is_some() {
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
                });
            });
        }
        if let Some(i) = remove {
            self.target = None;
            rewards.remove(i);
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
        ui.heading(l.description);
        ui.horizontal_wrapped(|ui| {
            for (i, name) in [l.editor, l.preview, l.both].iter().enumerate() {
                ui.selectable_value(&mut self.preview, i, *name);
            }
        });
        let mut text = description(q, lang, &self.locale, res.profile);
        if self.preview != 1 {
            let id = ui.make_persistent_id(("description", &q.id, &self.locale));
            let mut insert = None;
            ui.horizontal_wrapped(|ui| {
                for s in ["&a", "&b", "&e", "&c", "&6", "&7", "&l", "&o", "&r"] {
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
            });
            if let Some(s) = insert {
                let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                let at = state
                    .cursor
                    .char_range()
                    .map_or(text.chars().count(), |r| r.primary.index);
                let byte = text.char_indices().nth(at).map_or(text.len(), |(n, _)| n);
                text.insert_str(byte, s);
                state
                    .cursor
                    .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(
                        at + s.chars().count(),
                    ))));
                state.store(ui.ctx(), id);
            }
            let response = ui.add(
                TextEdit::multiline(&mut text)
                    .id(id)
                    .desired_width(f32::INFINITY)
                    .desired_rows(6),
            );
            if insert.is_some() {
                response.request_focus();
            }
            if response.changed() || insert.is_some() {
                set_description(q, lang, &self.locale, res.profile, &text)
            }
        }
        if self.preview != 0 {
            let pages: Vec<_> = text.split("{@pagebreak}").collect();
            self.page = self.page.min(pages.len() - 1);
            ui.horizontal_wrapped(|ui| {
                if page_button(ui, false, self.page > 0) {
                    self.page -= 1
                }
                ui.label(format!("{} {}/{}", l.page, self.page + 1, pages.len()));
                if page_button(ui, true, self.page + 1 < pages.len()) {
                    self.page += 1
                }
            });
            card().show(ui, |ui| {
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
