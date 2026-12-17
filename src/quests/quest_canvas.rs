use super::*;
use crate::ui::mc_theme::mc_button;
use std::f32::consts::{PI, TAU};
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Quest(usize),
    Link(usize),
    Image(usize),
    Resize(usize),
}

// Index within the current chapter, so even legacy images without IDs are distinct.
// Insertion appends, removal and chapter switches reset all sets.
#[derive(Default)]
struct Selection {
    selected_quests: HashSet<usize>,
    selected_links: HashSet<usize>,
    selected_images: HashSet<usize>,
}
impl Selection {
    fn len(&self) -> usize {
        self.selected_quests.len() + self.selected_links.len() + self.selected_images.len()
    }
    fn contains(&self, h: Hit) -> bool {
        match h {
            Hit::Quest(i) => self.selected_quests.contains(&i),
            Hit::Link(i) => self.selected_links.contains(&i),
            Hit::Image(i) | Hit::Resize(i) => self.selected_images.contains(&i),
        }
    }
    fn select(&mut self, h: Hit, toggle: bool) {
        let (set, key) = match h {
            Hit::Quest(i) => (&mut self.selected_quests, i),
            Hit::Link(i) => (&mut self.selected_links, i),
            Hit::Image(i) | Hit::Resize(i) => (&mut self.selected_images, i),
        };
        if !toggle || !set.remove(&key) {
            set.insert(key);
        }
    }
    fn members(&self, c: &Chapter) -> Vec<(Hit, [f64; 2])> {
        c.quests
            .iter()
            .enumerate()
            .map(|(i, q)| (Hit::Quest(i), [q.x, q.y]))
            .chain(
                c.quest_links
                    .iter()
                    .enumerate()
                    .map(|(i, q)| (Hit::Link(i), [q.x, q.y])),
            )
            .chain(
                c.images
                    .iter()
                    .enumerate()
                    .map(|(i, q)| (Hit::Image(i), [q.x, q.y])),
            )
            .filter(|(h, _)| self.contains(*h))
            .collect()
    }
    fn align(&self, c: &mut Chapter, axis: usize) {
        let nodes = self.members(c);
        let value = nodes.iter().map(|(_, xy)| xy[axis]).sum::<f64>() / nodes.len().max(1) as f64;
        for (h, mut xy) in nodes {
            xy[axis] = value;
            place(c, h, xy)
        }
    }
    fn delete(&mut self, c: &mut Chapter) {
        fn remove<T>(items: &mut Vec<T>, selected: &HashSet<usize>) {
            let mut index = 0;
            items.retain(|_| {
                let keep = !selected.contains(&index);
                index += 1;
                keep
            });
        }
        remove(&mut c.quests, &self.selected_quests);
        remove(&mut c.quest_links, &self.selected_links);
        remove(&mut c.images, &self.selected_images);
        *self = Self::default()
    }
}
fn place(c: &mut Chapter, h: Hit, [x, y]: [f64; 2]) {
    match h {
        Hit::Quest(i) => {
            c.quests[i].x = x;
            c.quests[i].y = y
        }
        Hit::Link(i) => {
            c.quest_links[i].x = x;
            c.quest_links[i].y = y
        }
        Hit::Image(i) if !c.images[i].position_locked => {
            c.images[i].x = x;
            c.images[i].y = y
        }
        _ => {}
    }
}
enum Gesture {
    Box(Pos2, bool),
    Move {
        origin: Pos2,
        anchor: [f64; 2],
        nodes: Vec<(Hit, [f64; 2])>,
    },
    Resize(usize, Pos2, [f64; 2]),
    Pan(Pos2, Vec2),
}
pub(super) struct Camera {
    pub pan: Vec2,
    pub zoom: f32,
    pub snap: usize,
    pub linking: bool,
    pub parent: Option<String>,
    selection: Selection,
    drag: Option<Gesture>,
    secondary: Option<(Pos2, Vec2)>,
    suppress_menu: bool,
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
            selection: Selection::default(),
            secondary: None,
            suppress_menu: false,
            drag: None,
            menu: None,
        }
    }
}
impl Camera {
    pub(super) fn clear(&mut self) {
        self.selection = Selection::default()
    }
    pub(super) fn select_image(&mut self, index: usize) {
        self.clear();
        self.selection.selected_images.insert(index);
    }
    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.selection.len()
    }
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
            _ => place(c, hit, [x, y]),
        }
    }
}
pub(super) const SHAPES: [&str; 11] = [
    "default", "circle", "square", "rsquare", "diamond", "pentagon", "hexagon", "octagon", "gear",
    "heart", "none",
];
pub(super) fn grid(p: &Painter, r: Rect, origin: Pos2, step: f32) {
    p.rect_filled(r, 0, CARD);
    let stroke = Stroke::new(1_f32, Color32::from_rgb(43, 46, 52));
    let mut x = r.left() + (origin.x - r.left()).rem_euclid(step);
    while x < r.right() {
        p.vline(x, r.y_range(), stroke);
        x += step
    }
    let mut y = r.top() + (origin.y - r.top()).rem_euclid(step);
    while y < r.bottom() {
        p.hline(r.x_range(), y, stroke);
        y += step
    }
}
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
        self.camera.clear();
        self.camera.selection.selected_quests.insert(c.quests.len());
        c.quests.push(Quest {
            id,
            x,
            y,
            ..Default::default()
        });
    }

    fn duplicate(&mut self, doc: &mut FtbQuests, res: &mut Resources) {
        let c = doc.chapters.get_mut(&self.chapter).unwrap();
        let sel = &mut self.camera.selection;
        let mut quests: Vec<_> = c
            .quests
            .iter()
            .enumerate()
            .filter(|(i, _)| sel.selected_quests.contains(i))
            .map(|(_, q)| q.clone())
            .collect();
        let mut links: Vec<_> = c
            .quest_links
            .iter()
            .enumerate()
            .filter(|(i, _)| sel.selected_links.contains(i))
            .map(|(_, q)| q.clone())
            .collect();
        let mut images: Vec<_> = c
            .images
            .iter()
            .enumerate()
            .filter(|(i, _)| sel.selected_images.contains(i))
            .map(|(_, q)| q.clone())
            .collect();
        sel.selected_quests = (c.quests.len()..c.quests.len() + quests.len()).collect();
        sel.selected_links = (c.quest_links.len()..c.quest_links.len() + links.len()).collect();
        sel.selected_images = (c.images.len()..c.images.len() + images.len()).collect();
        let mut copies = HashMap::new();
        let mut renew = |kind: &str, id: &mut String| {
            let new = res.id();
            let source = canonical(&format!("{kind}.{id}.title"));
            copies.insert(
                source.trim_end_matches(".title").to_owned(),
                format!("{kind}.{new}"),
            );
            std::mem::replace(id, new)
        };
        let mut remap = HashMap::new();
        for q in &mut quests {
            let old = renew("quest", &mut q.id);
            if !old.is_empty() {
                remap.insert(old, q.id.clone());
            }
            q.x += 1.;
            q.y += 1.;
            for t in &mut q.tasks {
                renew("task", &mut t.id);
            }
            for r in &mut q.rewards {
                renew("reward", &mut r.id);
            }
        }
        let redirect = |id: &mut String| {
            if let Some(new) = remap.get(id) {
                id.clone_from(new)
            }
        };
        for q in &mut quests {
            for id in &mut q.dependencies {
                redirect(id)
            }
        }
        for a in &mut links {
            renew("quest_link", &mut a.id);
            a.x += 1.;
            a.y += 1.;
            redirect(&mut a.linked_quest);
        }
        for im in &mut images {
            renew("image", &mut im.id);
            im.x += 1.;
            im.y += 1.;
            redirect(&mut im.dependency);
            if let Some(V::String(action)) = &mut im.click_action
                && let Some(id) = action.strip_prefix("open_quest:")
                && let Some(new) = remap.get(id)
            {
                *action = format!("open_quest:{new}")
            }
        }
        for fields in doc.lang.values_mut() {
            let translated: Vec<_> = fields
                .iter()
                .filter_map(|(k, v)| {
                    let (prefix, field) = k.rsplit_once('.')?;
                    Some((format!("{}.{field}", copies.get(prefix)?), v.clone()))
                })
                .collect();
            fields.extend(translated);
        }
        c.quests.extend(quests);
        c.quest_links.extend(links);
        c.images.extend(images);
    }
    pub(super) fn canvas(&mut self, ui: &mut Ui, doc: &mut FtbQuests, res: &mut Resources) {
        let l = res.l;
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let p = ui.painter_at(rect);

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
        let ftb = self.assets.enabled;
        grid(
            &p,
            rect,
            origin,
            if s < 32. {
                s * 0.5
            } else if s > 96. {
                s / 8.
            } else {
                s / 4.
            },
        );
        let mut hit = None;
        let mut targets = Vec::new();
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
            targets.push((Hit::Image(i), Rect::from_points(&pts)));
            if self.camera.selection.selected_images.contains(&i) {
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
            .enumerate()
            .map(|(i, q)| (q.id.as_str(), (pos(q.x, q.y), Hit::Quest(i))))
            .chain(
                c.quest_links
                    .iter()
                    .enumerate()
                    .map(|(i, a)| (a.linked_quest.as_str(), (pos(a.x, a.y), Hit::Link(i)))),
            )
            .collect();
        for (i, q) in c.quests.iter().enumerate() {
            if q.hide_dependency_lines
                .or(c.default_hide_dependency_lines)
                .or(doc.data.default_hide_dependency_lines)
                == Some(true)
            {
                continue;
            }
            let end = pos(q.x, q.y);
            for id in &q.dependencies {
                if let Some((start, node)) = positions.get(id.as_str()) {
                    let active = self.camera.selection.contains(Hit::Quest(i))
                        || self.camera.selection.contains(*node);
                    let color = if ftb {
                        self.assets
                            .color(if self.camera.selection.contains(Hit::Quest(i)) {
                                "dependency_line_requires_color"
                            } else if active {
                                "dependency_line_required_for_color"
                            } else {
                                "dependency_line_uncompleted_color"
                            })
                    } else if active {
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
            let r = Rect::from_center_size(at, Vec2::splat((size as f32 * s * 0.75).max(8.)));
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
            let active = self.camera.selection.contains(h);
            let selected = active || self.camera.parent.as_ref() == Some(id);
            let highlight = if selected {
                Some(ACCENT)
            } else if response.hover_pos().is_some_and(|pt| r.contains(pt)) && ftb {
                Some(self.assets.color("hover_text_color"))
            } else {
                None
            };
            let bare = name == "none";
            let sprite = ftb && !bare && self.sprite(&p, r, name, highlight);
            if bare && selected {
                p.extend(Shape::dashed_line(
                    &[
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                        r.left_top(),
                    ],
                    Stroke::new(1.5_f32, ACCENT),
                    4.,
                    3.,
                ));
            } else if !bare && !sprite {
                shape(&p, r, name, selected);
            }
            targets.push((h, r));
            if active && !sprite && !bare {
                p.rect_stroke(
                    r.expand(3.),
                    7,
                    Stroke::new(2_f32, ACCENT),
                    StrokeKind::Outside,
                );
            }
            if self.camera.zoom >= 0.75
                && let Some(q) = q
            {
                let title = label(&doc.lang, &self.locale, "quest", &q.id, &q.title);
                if title != q.id {
                    let mut job = text::LayoutJob::simple_singleline(
                        title.replace('\n', " "),
                        FontId::proportional(11.),
                        if active {
                            Color32::WHITE
                        } else {
                            Color32::LIGHT_GRAY
                        },
                    );
                    job.wrap.max_width = (s - 4.).clamp(44., 145.);
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    let galley = p.layout_job(job);
                    let at = r.center_bottom() + vec2(-galley.size().x / 2., 5.);
                    p.rect_filled(Rect::from_min_size(at, galley.size()).expand(1.), 3, CARD);
                    p.galley(at, galley, Color32::WHITE);
                }
            }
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
        let cam = &mut self.camera;
        let shift = ui.input(|i| i.modifiers.shift);
        let pointer = ui.input(|i| i.pointer.latest_pos()).unwrap_or(point);
        if response.hovered() && ui.input(|i| i.pointer.button_pressed(PointerButton::Secondary)) {
            cam.secondary = Some((pointer, cam.pan));
            cam.suppress_menu = false;
        }
        if let Some((press, pan)) = cam.secondary {
            let delta = pointer - press;
            if delta.length() > 4. || cam.suppress_menu {
                cam.suppress_menu = true;
                cam.pan = pan + delta
            }
            if !ui.input(|i| i.pointer.secondary_down()) {
                cam.secondary = None
            }
        }
        if response.dragged_by(PointerButton::Middle) {
            cam.pan += response.drag_delta()
        }
        if response.drag_started_by(PointerButton::Primary) {
            let press = hit_point;
            cam.drag = Some(if ui.input(|i| i.key_down(Key::Space)) {
                Gesture::Pan(press, cam.pan)
            } else if let Some(Hit::Resize(i)) = hit {
                let im = &c.images[i];
                Gesture::Resize(i, press, [im.width, im.height])
            } else if let Some(h) = hit {
                if !cam.selection.contains(h) {
                    if !shift {
                        cam.clear()
                    }
                    cam.selection.select(h, false)
                }
                let nodes = cam.selection.members(c);
                let anchor = nodes.iter().find(|(k, _)| *k == h).unwrap().1;
                Gesture::Move {
                    origin: press,
                    anchor,
                    nodes,
                }
            } else {
                Gesture::Box(press, shift)
            });
        }
        let released = !ui.input(|i| i.pointer.primary_down());
        if let Some(gesture) = &cam.drag {
            match gesture {
                Gesture::Pan(start, pan) => cam.pan = *pan + (pointer - *start),
                Gesture::Box(start, additive) => {
                    let region = Rect::from_two_pos(*start, rect.clamp(pointer));
                    p.rect(
                        region,
                        2,
                        crate::design::ACCENT.gamma_multiply(0.15),
                        Stroke::new(1.5_f32, ACCENT),
                        StrokeKind::Inside,
                    );
                    if released {
                        if !additive {
                            cam.selection = Selection::default()
                        }
                        for (h, bounds) in targets {
                            if region.intersects(bounds) {
                                cam.selection.select(h, false)
                            }
                        }
                    }
                }
                Gesture::Resize(i, start, size) => {
                    cam.move_node(c, Hit::Resize(*i), *size, pointer - *start, shift)
                }
                Gesture::Move {
                    origin,
                    anchor,
                    nodes,
                } => {
                    let [dx, dy] = cam.world(pointer - *origin);
                    let dx = cam.round(anchor[0] + dx) - anchor[0];
                    let dy = cam.round(anchor[1] + dy) - anchor[1];
                    for &(h, [x, y]) in nodes {
                        place(c, h, [x + dx, y + dy])
                    }
                }
            }
            ui.ctx().request_repaint();
            if released {
                cam.drag = None
            }
        }
        if response.clicked() && !ui.input(|i| i.key_down(Key::Space)) {
            if !shift {
                cam.clear()
            }
            if let Some(h) = hit {
                cam.selection.select(h, shift)
            }
            if !shift {
                match hit {
                    Some(Hit::Quest(i)) => {
                        let q = &mut c.quests[i];
                        if cam.linking {
                            if let Some(id) = cam.parent.take() {
                                toggle(q, &id)
                            } else {
                                cam.parent = Some(q.id.clone())
                            }
                        } else if response.double_clicked() {
                            self.edit(Dialog::Quest(q.id.clone()))
                        }
                    }
                    Some(Hit::Image(i)) => self.edit(Dialog::Image(c.images[i].id.clone())),
                    _ => {}
                }
            }
        }
        let cam = &mut self.camera;
        if self.creating.is_none()
            && self.dialog == Dialog::None
            && ui.is_enabled()
            && !ui.ctx().wants_keyboard_input()
            && !response.context_menu_opened()
        {
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                cam.clear();
                cam.drag = None;
                cam.parent = None;
                cam.linking = false
            }
            if cam.drag.is_none() {
                if ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::A)) {
                    cam.selection.selected_quests = (0..c.quests.len()).collect();
                    cam.selection.selected_links = (0..c.quest_links.len()).collect();
                    cam.selection.selected_images = (0..c.images.len()).collect();
                }
                if ui.input(|i| i.key_pressed(Key::Delete)) {
                    cam.selection.delete(c);
                    cam.parent = None;
                }
            }
        }
        if response.secondary_clicked() && !cam.suppress_menu {
            if let Some(h) = hit
                && !cam.selection.contains(h)
            {
                cam.clear();
                cam.selection.select(h, false)
            }
            cam.menu = Some((hit, cam.world(point - origin)));
        }
        if cam.suppress_menu {
            return;
        }
        let mut duplicate = false;
        let mut create = None;
        let mut task = None;
        response.context_menu(|ui| {
            let Some((hit, at)) = self.camera.menu else {
                return;
            };
            if hit.is_some() && self.camera.selection.len() > 1 {
                let sel = &mut self.camera.selection;
                if ui.add(mc_button(l.align_y)).clicked() {
                    sel.align(c, 1);
                    ui.close()
                }
                if ui.add(mc_button(l.align_x)).clicked() {
                    sel.align(c, 0);
                    ui.close()
                }
                if ui.add(mc_button(l.duplicate_group)).clicked() {
                    duplicate = true;
                    ui.close()
                }
                if ui.add(mc_button(l.delete_group).red()).clicked() {
                    sel.delete(c);
                    ui.close()
                }
                return;
            }
            match hit {
                None => {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ScrollArea::vertical()
                        .max_height((ui.ctx().content_rect().height() - 48.).min(480.))
                        .show(ui, |ui| {
                            for (kind, name) in forms::tasks(l) {
                                let paint: Paint = match kind {
                                    TaskKind::Checkmark => design::paint_check,
                                    TaskKind::Item => design::paint_diamond,
                                    TaskKind::Energy | TaskKind::Xp => design::paint_bolt,
                                    TaskKind::Fluid => design::paint_bucket,
                                    TaskKind::Observation => design::paint_search,
                                    TaskKind::Kill => design::paint_clear,
                                    TaskKind::Advancement => design::paint_book,
                                    TaskKind::Custom => design::paint_gear,
                                    TaskKind::Location => design::paint_pin,
                                    TaskKind::Stat => design::paint_grid,
                                    _ => design::paint_folder,
                                };
                                let color = match kind {
                                    TaskKind::Energy | TaskKind::Kill => RED,
                                    TaskKind::Xp | TaskKind::Checkmark => ACCENT,
                                    TaskKind::Fluid | TaskKind::Item => Color32::LIGHT_BLUE,
                                    _ => Color32::GOLD,
                                };
                                let icon = self.gui_icon(kind.name());
                                if menu_row(ui, name, color, |p, r, c| {
                                    if let Some(texture) = icon {
                                        p.image(texture, r, UV, Color32::WHITE);
                                    } else {
                                        paint(p, r, c)
                                    }
                                })
                                .clicked()
                                {
                                    create = Some(at);
                                    task = Some(kind);
                                    ui.close_kind(UiKind::Menu)
                                }
                            }
                            if ui
                                .add_enabled_ui(res.writable, |ui| {
                                    menu_row(
                                        ui,
                                        l.image,
                                        Color32::LIGHT_BLUE,
                                        design::paint_archive,
                                    )
                                    .on_hover_text(l.insert)
                                })
                                .inner
                                .clicked()
                            {
                                self.png = Some(Target::Insert(at));
                                ui.close_kind(UiKind::Menu)
                            }
                            ui.separator();
                            if add(ui, l.here) {
                                create = Some(at);
                                ui.close()
                            }
                        });
                    if add(ui, l.link) {
                        self.edit(Dialog::Links(at));
                        ui.close()
                    }
                }
                Some(Hit::Quest(i)) if i < c.quests.len() => {
                    let id = c.quests[i].id.clone();
                    menu_title(
                        ui,
                        &label(&doc.lang, &self.locale, "quest", &id, &c.quests[i].title),
                        &id,
                        l,
                    );
                    if menu_row(ui, l.open, Color32::WHITE, design::paint_pencil).clicked() {
                        self.edit(Dialog::Quest(id.clone()));
                        ui.close()
                    }
                    if ui.add(mc_button(l.dep)).clicked() {
                        self.camera.linking = true;
                        self.camera.parent = Some(id);
                        ui.close()
                    }
                    if ui.add(mc_button(l.copy)).clicked() {
                        duplicate = true;
                        ui.close()
                    }
                    if ui.add(mc_button(l.remove).red()).clicked() {
                        self.camera.selection.delete(c);
                        ui.close()
                    }
                }
                Some(Hit::Link(i)) if i < c.quest_links.len() => {
                    if ui.add(mc_button(l.remove).red()).clicked() {
                        self.camera.selection.delete(c);
                        ui.close()
                    }
                }
                Some(Hit::Image(i) | Hit::Resize(i)) if i < c.images.len() => {
                    if ui.add(mc_button(l.inspect)).clicked() {
                        self.edit(Dialog::Image(c.images[i].id.clone()));
                        ui.close()
                    }
                    if ui.add(mc_button(l.front)).clicked() {
                        c.images[i].order = c
                            .images
                            .iter()
                            .map(|im| im.order)
                            .max()
                            .unwrap_or(0)
                            .saturating_add(1);
                        ui.close()
                    }
                    if ui.add(mc_button(l.back)).clicked() {
                        c.images[i].order = c
                            .images
                            .iter()
                            .map(|im| im.order)
                            .min()
                            .unwrap_or(0)
                            .saturating_sub(1);
                        ui.close()
                    }
                    if ui.add(mc_button(l.remove).red()).clicked() {
                        self.camera.selection.delete(c);
                        ui.close()
                    }
                }
                _ => {}
            }
        });
        if duplicate {
            self.duplicate(doc, res)
        }
        if let Some(at) = create {
            self.new_quest(doc, res, at);
            if let Some(kind) = task {
                let q = doc
                    .chapters
                    .get_mut(&self.chapter)
                    .unwrap()
                    .quests
                    .last_mut()
                    .unwrap();
                q.tasks.push(Task {
                    id: res.id(),
                    kind,
                    ..Default::default()
                });
                self.edit(Dialog::Quest(q.id.clone()));
                self.tile = Some(forms::Tile::Task(0));
            }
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
#[test]
fn legacy_selection_is_local_and_preserves_offsets() {
    let mut c = Chapter::default();
    c.images = vec![QuestImage::default(), QuestImage::default()];
    c.quests.push(Quest {
        x: 2.,
        y: 4.,
        ..Default::default()
    });
    let mut selection = Selection::default();
    selection.select(Hit::Image(1), false);
    selection.select(Hit::Quest(0), false);
    selection.align(&mut c, 0);
    selection.align(&mut c, 1);
    assert_eq!((c.images[1].x, c.images[1].y), (1., 2.));
    assert_eq!((c.images[0].x, c.images[0].y), (0., 0.));
    selection.delete(&mut c);
    assert_eq!(c.images.len(), 1);
    assert!(c.quests.is_empty());
}
