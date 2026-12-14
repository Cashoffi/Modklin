use super::*;
use std::f32::consts::{PI, TAU};
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Quest(usize),
    Link(usize),
    Image(usize),
    Resize(usize),
}
pub(super) struct Camera {
    pub pan: Vec2,
    pub zoom: f32,
    pub snap: usize,
    pub linking: bool,
    pub parent: Option<String>,
    pub selected: String,
    drag: Option<(Hit, Pos2, [f64; 2])>,
    menu: Option<(Option<Hit>, [f64; 2])>,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.,
            snap: 0,
            linking: false,
            parent: None,
            selected: String::new(),
            drag: None,
            menu: None,
        }
    }
}
impl Camera {
    fn scale(&self) -> f32 {
        64. * self.zoom
    }
    pub fn center(&self) -> [f64; 2] {
        self.world(-self.pan)
    }
    fn world(&self, v: Vec2) -> [f64; 2] {
        [
            v.x as f64 / self.scale() as f64,
            v.y as f64 / self.scale() as f64,
        ]
    }
    fn round(&self, x: f64) -> f64 {
        let step = [0.5, 1., 0.][self.snap];
        if step == 0. {
            x
        } else {
            (x / step).round() * step
        }
    }
    fn move_node(&self, c: &mut Chapter, hit: Hit, start: [f64; 2], delta: Vec2, aspect: bool) {
        let [dx, dy] = self.world(delta);
        let (x, y) = (self.round(start[0] + dx), self.round(start[1] + dy));
        match hit {
            Hit::Quest(i) => {
                c.quests[i].x = x;
                c.quests[i].y = y
            }
            Hit::Link(i) => {
                c.quest_links[i].x = x;
                c.quest_links[i].y = y
            }
            Hit::Image(i) => {
                let im = &mut c.images[i];
                if !im.position_locked {
                    im.x = x;
                    im.y = y
                }
            }
            Hit::Resize(i) => {
                let im = &mut c.images[i];
                if im.position_locked {
                    return;
                }
                let [dx, dy] =
                    self.world(emath::Rot2::from_angle(-(im.rotation as f32).to_radians()) * delta);
                let factor = if im.corner { 1. } else { 2. };
                im.width = self.round(start[0] + dx * factor).max(0.1);
                im.height = if aspect {
                    im.width * start[1] / start[0].max(0.01)
                } else {
                    self.round(start[1] + dy * factor).max(0.1)
                }
            }
        }
    }
}
pub(super) const SHAPES: [&str; 11] = [
    "default", "circle", "square", "rsquare", "diamond", "pentagon", "hexagon", "octagon", "gear",
    "heart", "none",
];
pub(super) fn shape(p: &Painter, r: Rect, name: &str, active: bool) {
    let stroke = Stroke::new(
        if active { 3. } else { 1.5_f32 },
        if active {
            ACCENT
        } else {
            Color32::from_rgb(149, 158, 192)
        },
    );
    let fill = Color32::from_rgb(41, 46, 63);
    let center = r.center();
    let radius = r.width() / 2.;
    match name {
        "none" => {
            if active {
                p.rect_stroke(r, 3, stroke, StrokeKind::Inside);
            }
        }
        "square" | "rsquare" => {
            p.rect(
                r,
                if name == "square" { 0. } else { radius * 0.35 },
                fill,
                stroke,
                StrokeKind::Inside,
            );
        }
        "circle" | "default" | "" => {
            p.circle(center, radius, fill, stroke);
        }
        _ => {
            let n = match name {
                "diamond" => 4,
                "pentagon" => 5,
                "hexagon" => 6,
                "octagon" => 8,
                "gear" => 40,
                "heart" => 48,
                _ => {
                    design::paint_diamond(p, r, stroke.color);
                    return;
                }
            };
            let mut pts = vec![];
            for i in 0..n {
                let a = TAU * i as f32 / n as f32;
                let v = if name == "heart" {
                    vec2(
                        a.sin().powi(3),
                        -(13. * a.cos()
                            - 5. * (2. * a).cos()
                            - 2. * (3. * a).cos()
                            - (4. * a).cos())
                            / 17.,
                    )
                } else {
                    Vec2::angled(a - PI / 2.)
                        * if name == "gear" && i % 4 < 2 {
                            0.78
                        } else {
                            1.
                        }
                };
                pts.push(center + v * radius)
            }
            let mut mesh = Mesh::default();
            mesh.colored_vertex(center, fill);
            for v in &pts {
                mesh.colored_vertex(*v, fill)
            }
            for i in 0..n {
                mesh.add_triangle(0, i + 1, (i + 1) % n + 1)
            }
            p.add(mesh);
            p.add(Shape::closed_line(pts, stroke));
        }
    }
}
fn toggle(q: &mut Quest, parent: &str) {
    if q.id == parent {
        return;
    }
    if q.dependencies.iter().any(|id| id == parent) {
        q.dependencies.retain(|id| id != parent)
    } else {
        q.dependencies.push(parent.into())
    }
}
fn image_rect(im: &QuestImage, at: Pos2, s: f32) -> Rect {
    let size = vec2(im.width as f32, im.height as f32) * s;
    if im.corner {
        Rect::from_min_size(at, size)
    } else {
        Rect::from_center_size(at, size)
    }
}
impl Editor {
    pub(super) fn new_quest(&mut self, doc: &mut FtbQuests, res: &mut Resources, at: [f64; 2]) {
        let Some(c) = doc.chapters.get_mut(&self.chapter) else {
            return;
        };
        let mut x = self.camera.round(at[0]);
        let y = self.camera.round(at[1]);
        while c
            .quests
            .iter()
            .any(|q| (q.x - x).abs() < 0.8 && (q.y - y).abs() < 0.8)
        {
            x += 1.
        }
        let id = res.id();
        self.camera.selected = id.clone();
        c.quests.push(Quest {
            id,
            x,
            y,
            ..Default::default()
        });
    }
    fn duplicate(&mut self, doc: &mut FtbQuests, res: &mut Resources, i: usize) {
        let c = doc.chapters.get_mut(&self.chapter).unwrap();
        let mut q = c.quests[i].clone();
        q.x += 1.;
        q.y += 1.;
        let mut renew = |kind: &str, id: &mut String| {
            let old = format!("{kind}.{id}.");
            *id = res.id();
            for fields in doc.lang.values_mut() {
                let copies: Vec<_> = fields
                    .iter()
                    .filter_map(|(k, v)| {
                        k.strip_prefix(&old)
                            .map(|key| (format!("{kind}.{id}.{key}"), v.clone()))
                    })
                    .collect();
                fields.extend(copies);
            }
        };
        renew("quest", &mut q.id);
        for t in &mut q.tasks {
            renew("task", &mut t.id)
        }
        for r in &mut q.rewards {
            renew("reward", &mut r.id)
        }
        self.camera.selected = q.id.clone();
        c.quests.push(q);
    }
    pub(super) fn canvas(&mut self, ui: &mut Ui, doc: &mut FtbQuests, res: &mut Resources) {
        let l = res.l;
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 8, CARD);
        let point = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos())
            .unwrap_or(rect.center());
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0. {
                let old = self.camera.zoom;
                let new = (old * (scroll * 0.003).exp()).clamp(0.2, 4.);
                let diff = point - rect.center();
                self.camera.pan = diff - (diff - self.camera.pan) * (new / old);
                self.camera.zoom = new;
            }
        }
        let hit_point = if response.drag_started_by(PointerButton::Primary) {
            ui.input(|i| i.pointer.press_origin()).unwrap_or(point)
        } else {
            point
        };
        let c = &doc.chapters[&self.chapter];
        let origin = rect.center() + self.camera.pan;
        let s = self.camera.scale();
        let pos = |x: f64, y: f64| origin + vec2(x as f32, y as f32) * s;
        let step = if s >= 42. { s * 0.5 } else { s };
        let mut x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
        while x < rect.right() {
            p.vline(x, rect.y_range(), Stroke::new(0.65_f32, LINE));
            x += step
        }
        let mut y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
        while y < rect.bottom() {
            p.hline(rect.x_range(), y, Stroke::new(0.65_f32, LINE));
            y += step
        }
        let mut hit = None;
        let mut hover = String::new();
        let mut order: Vec<_> = (0..c.images.len()).collect();
        order.sort_by_key(|i| c.images[*i].order);
        for i in order {
            let im = &c.images[i];
            let r = image_rect(im, pos(im.x, im.y), s);
            let rot = emath::Rot2::from_angle((im.rotation as f32).to_radians());
            let center = r.center();
            let rotate = |v: Pos2| center + rot * (v - center);
            let pts = [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ]
            .map(rotate);
            if !Rect::from_points(&pts).expand(10.).intersects(rect) {
                continue;
            }
            if let Some(texture) = self.texture(&im.image) {
                let [_, red, green, blue] = im.color.to_be_bytes();
                let mut mesh = Mesh::with_texture(texture);
                mesh.add_rect_with_uv(
                    r,
                    UV,
                    Color32::from_rgba_unmultiplied(red, green, blue, im.alpha.clamp(0, 255) as u8),
                );
                mesh.rotate(rot, center);
                p.add(mesh);
            } else {
                p.add(Shape::closed_line(
                    pts.to_vec(),
                    Stroke::new(1_f32, Color32::GRAY),
                ));
                p.with_clip_rect(r.intersect(rect)).text(
                    center,
                    Align2::CENTER_CENTER,
                    &im.image,
                    FontId::monospace(11.),
                    Color32::GRAY,
                );
            }
            if r.contains(center + rot.inverse() * (hit_point - center)) {
                hit = Some(Hit::Image(i))
            }
            if self.camera.selected == im.id {
                p.add(Shape::closed_line(pts.to_vec(), Stroke::new(2_f32, ACCENT)));
                if !im.position_locked {
                    let handle = Rect::from_center_size(pts[2], Vec2::splat(13.));
                    p.rect_filled(handle, 2, ACCENT);
                    if handle.expand(3.).contains(hit_point) {
                        hit = Some(Hit::Resize(i))
                    }
                }
            }
        }
        let positions: HashMap<_, _> = c
            .quests
            .iter()
            .map(|q| (q.id.as_str(), pos(q.x, q.y)))
            .chain(
                c.quest_links
                    .iter()
                    .map(|a| (a.linked_quest.as_str(), pos(a.x, a.y))),
            )
            .collect();
        for q in &c.quests {
            if q.hide_dependency_lines
                .or(c.default_hide_dependency_lines)
                .or(doc.data.default_hide_dependency_lines)
                == Some(true)
            {
                continue;
            }
            let end = pos(q.x, q.y);
            for id in &q.dependencies {
                if let Some(start) = positions.get(id.as_str()) {
                    let active = self.camera.selected == q.id || self.camera.selected == *id;
                    let color = if active {
                        Color32::from_rgb(155, 164, 255)
                    } else {
                        Color32::from_gray(128)
                    };
                    let line = Stroke::new(if active { 3. } else { 1.6_f32 }, color);
                    p.line_segment([*start, end], line);
                    let dir = (end - *start).normalized();
                    let tip = end - dir * s * q.size as f32 * 0.4;
                    for sign in [-1., 1.] {
                        p.line_segment([tip, tip - dir * 10. + dir.rot90() * 5. * sign], line);
                    }
                }
            }
        }
        let lookup: HashMap<_, _> = doc
            .chapters
            .iter()
            .filter(|(k, _)| **k != self.chapter)
            .flat_map(|(_, a)| &a.quests)
            .map(|q| (q.id.as_str(), q))
            .collect();
        for (h, id, at, size, name, q) in c
            .quests
            .iter()
            .enumerate()
            .map(|(i, q)| {
                (
                    Hit::Quest(i),
                    &q.id,
                    pos(q.x, q.y),
                    q.size,
                    &q.shape,
                    Some(q),
                )
            })
            .chain(c.quest_links.iter().enumerate().map(|(i, a)| {
                (
                    Hit::Link(i),
                    &a.id,
                    pos(a.x, a.y),
                    a.size,
                    &a.shape,
                    c.quests
                        .iter()
                        .find(|q| q.id == a.linked_quest)
                        .or_else(|| lookup.get(a.linked_quest.as_str()).copied()),
                )
            }))
        {
            let r = Rect::from_center_size(at, Vec2::splat((size as f32 * s * 0.76).max(8.)));
            if !r.intersects(rect) {
                continue;
            }
            let name = [
                name.as_str(),
                q.map_or("", |q| &q.shape),
                &c.default_quest_shape,
                &doc.data.default_quest_shape,
            ]
            .into_iter()
            .find(|s| !s.is_empty() && *s != "default")
            .unwrap_or("circle");
            shape(
                &p,
                r,
                name,
                self.camera.selected == *id || self.camera.parent.as_ref() == Some(id),
            );
            let icon = r.shrink(r.width() * 0.22);
            if let Some(q) = q {
                if q.icon.is_none()
                    && let Some(item) = q.tasks.iter().find_map(|t| t.item.as_ref())
                {
                    res.item(&p, icon, &item.id)
                } else {
                    self.icon(res, &p, icon, q.icon.as_ref())
                }
            }
            if matches!(h, Hit::Link(_)) {
                design::paint_copy(
                    &p,
                    Rect::from_center_size(r.right_bottom(), Vec2::splat(15.)),
                    Color32::WHITE,
                )
            }
            if r.contains(hit_point) {
                hit = Some(h);
                hover = q
                    .map(|q| label(&doc.lang, &self.locale, "quest", &q.id, &q.title))
                    .unwrap_or_else(|| id.clone())
            }
        }
        if !hover.is_empty() {
            response.clone().on_hover_text(hover);
        }
        let c = doc.chapters.get_mut(&self.chapter).unwrap();
        if response.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(point);
            let start = match hit {
                Some(Hit::Quest(i)) => {
                    let q = &c.quests[i];
                    Some(([q.x, q.y], &q.id))
                }
                Some(Hit::Link(i)) => {
                    let q = &c.quest_links[i];
                    Some(([q.x, q.y], &q.id))
                }
                Some(Hit::Image(i)) => {
                    let q = &c.images[i];
                    Some(([q.x, q.y], &q.id))
                }
                Some(Hit::Resize(i)) => {
                    let q = &c.images[i];
                    Some(([q.width, q.height], &q.id))
                }
                None => None,
            };
            if let Some((xy, id)) = start {
                self.camera.selected = id.clone();
                self.camera.drag = Some((hit.unwrap(), origin, xy))
            }
        }
        if response.dragged_by(PointerButton::Middle)
            || response.dragged_by(PointerButton::Secondary)
        {
            self.camera.pan += response.drag_delta()
        }
        if let Some((h, origin, start)) = self.camera.drag {
            if response.dragged_by(PointerButton::Primary) {
                self.camera
                    .move_node(c, h, start, point - origin, ui.input(|i| i.modifiers.shift))
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.camera.drag = None
            }
        }
        if response.clicked() {
            match hit {
                Some(Hit::Quest(i)) => {
                    let q = &mut c.quests[i];
                    self.camera.selected = q.id.clone();
                    if self.camera.linking {
                        if let Some(id) = self.camera.parent.take() {
                            toggle(q, &id)
                        } else {
                            self.camera.parent = Some(q.id.clone())
                        }
                    } else if response.double_clicked() {
                        self.edit(Dialog::Quest(q.id.clone()))
                    }
                }
                Some(Hit::Link(i)) => self.camera.selected = c.quest_links[i].id.clone(),
                Some(Hit::Image(i)) => {
                    self.camera.selected = c.images[i].id.clone();
                    self.edit(Dialog::Image(c.images[i].id.clone()))
                }
                _ => self.camera.selected.clear(),
            }
        }
        if response.secondary_clicked() {
            self.camera.menu = Some((hit, self.camera.world(point - origin)))
        }
        let mut duplicate = None;
        let mut create = None;
        response.context_menu(|ui| {
            let Some((hit, at)) = self.camera.menu else {
                return;
            };
            match hit {
                None => {
                    if add(ui, l.here) {
                        create = Some(at);
                        ui.close()
                    }
                    if ui
                        .add_enabled(res.writable, Button::new(l.insert))
                        .clicked()
                    {
                        self.png = Some(Target::Insert(at));
                        ui.close()
                    }
                    if add(ui, l.link) {
                        self.edit(Dialog::Links(at));
                        ui.close()
                    }
                }
                Some(Hit::Quest(i)) if i < c.quests.len() => {
                    let id = c.quests[i].id.clone();
                    if ui.button(l.open).clicked() {
                        self.edit(Dialog::Quest(id.clone()));
                        ui.close()
                    }
                    if ui.button(l.dep).clicked() {
                        self.camera.linking = true;
                        self.camera.parent = Some(id);
                        ui.close()
                    }
                    if ui.button(l.copy).clicked() {
                        duplicate = Some(i);
                        ui.close()
                    }
                    if ui.button(l.remove).clicked() {
                        c.quests.remove(i);
                        ui.close()
                    }
                }
                Some(Hit::Link(i)) if i < c.quest_links.len() => {
                    if ui.button(l.remove).clicked() {
                        c.quest_links.remove(i);
                        ui.close()
                    }
                }
                Some(Hit::Image(i) | Hit::Resize(i)) if i < c.images.len() => {
                    if ui.button(l.inspect).clicked() {
                        self.edit(Dialog::Image(c.images[i].id.clone()));
                        ui.close()
                    }
                    if ui.button(l.front).clicked() {
                        c.images[i].order = c
                            .images
                            .iter()
                            .map(|im| im.order)
                            .max()
                            .unwrap_or(0)
                            .saturating_add(1);
                        ui.close()
                    }
                    if ui.button(l.back).clicked() {
                        c.images[i].order = c
                            .images
                            .iter()
                            .map(|im| im.order)
                            .min()
                            .unwrap_or(0)
                            .saturating_sub(1);
                        ui.close()
                    }
                    if ui.button(l.remove).clicked() {
                        c.images.remove(i);
                        ui.close()
                    }
                }
                _ => {}
            }
        });
        if let Some(i) = duplicate {
            self.duplicate(doc, res, i)
        }
        if let Some(at) = create {
            self.new_quest(doc, res, at)
        }
    }
}
#[test]
fn snapped_movement_and_resize() {
    let cam = Camera::default();
    let mut c = Chapter::default();
    c.quests.push(Quest::default());
    c.quest_links.push(QuestLink::default());
    c.images.push(QuestImage {
        width: 4.,
        height: 2.,
        ..Default::default()
    });
    for hit in [Hit::Quest(0), Hit::Link(0), Hit::Image(0)] {
        cam.move_node(&mut c, hit, [0., 0.], vec2(30., -60.), false);
    }
    assert_eq!((c.quests[0].x, c.quests[0].y), (0.5, -1.));
    assert_eq!((c.quest_links[0].x, c.quest_links[0].y), (0.5, -1.));
    assert_eq!((c.images[0].x, c.images[0].y), (0.5, -1.));
    cam.move_node(&mut c, Hit::Resize(0), [4., 2.], vec2(32., 80.), true);
    assert_eq!((c.images[0].width, c.images[0].height), (5., 2.5));
    c.images[0].position_locked = true;
    cam.move_node(&mut c, Hit::Image(0), [0.5, -1.], vec2(64., 64.), false);
    assert_eq!((c.images[0].x, c.images[0].y), (0.5, -1.));
    let q = &mut c.quests[0];
    toggle(q, "p");
    assert_eq!(q.dependencies, vec!["p"]);
    toggle(q, "p");
    assert!(q.dependencies.is_empty());
}
