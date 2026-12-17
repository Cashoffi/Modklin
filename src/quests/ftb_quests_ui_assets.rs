use super::*;
use serde::Deserialize;
use std::{fs, path::Path, sync::Arc};
type Paths = BTreeMap<String, String>;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Manifest {
    ftb_quests_present: bool,
    theme_defaults: BTreeMap<String, serde_json::Value>,
    theme_sections: serde_json::Value,
    shapes: BTreeMap<String, Paths>,
    gui_textures: Paths,
    referenced_textures: Paths,
    missing_textures: Vec<String>,
}

fn color(s: &str) -> Option<Color32> {
    let s = s.trim();
    let h = s
        .strip_prefix('#')
        .or_else(|| s.strip_prefix("0x"))
        .or_else(|| s.strip_prefix("0X"))?;
    if !matches!(h.len(), 6 | 8) || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let [a, r, g, b] = u32::from_str_radix(h, 16).ok()?.to_be_bytes();
    Some(Color32::from_rgba_unmultiplied(
        r,
        g,
        b,
        if h.len() == 6 { 255 } else { a },
    ))
}
#[derive(Clone)]
struct Brush {
    color: Color32,
    path: Option<String>,
    tile: Option<f32>,
}
impl Brush {
    fn parse(s: &str, default: u32) -> Self {
        let mut parts = s.split(';').map(str::trim);
        let base = parts.next().unwrap_or_default();
        let path = (base.contains(':') && base.ends_with(".png")).then(|| base.to_owned());
        let [_, r, g, b] = default.to_be_bytes();
        let mut tint = color(base).unwrap_or(if path.is_some() {
            Color32::WHITE
        } else {
            Color32::from_rgb(r, g, b)
        });
        let mut tile = None;
        for part in parts {
            if let Some((key, value)) = part.split_once('=') {
                match key.trim() {
                    "color" => tint = color(value).unwrap_or(tint),
                    "tile_size" => {
                        tile = value
                            .trim()
                            .parse::<f32>()
                            .ok()
                            .filter(|v| v.is_finite() && *v > 0.)
                    }
                    _ => {}
                }
            }
        }
        Self {
            color: tint,
            path,
            tile,
        }
    }
}

#[derive(Default)]
pub(super) struct Assets {
    pub enabled: bool,
    pub paths: Arc<Paths>,
    pub shapes: BTreeMap<String, [Option<String>; 3]>,
    pub missing: Vec<String>,
    _sections: serde_json::Value,
    brushes: BTreeMap<&'static str, Brush>,
    gui: Paths,
}
impl Assets {
    pub fn loaded(&self) -> bool {
        !self.brushes.is_empty()
    }
    pub fn load(game: &Path) -> Option<Self> {
        let file = game.join(".modklin/dump/ftbquests_ui.json");
        if fs::metadata(&file).ok()?.len() > 8 * 1024 * 1024 {
            return None;
        }
        let m: Manifest = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        if !m.ftb_quests_present {
            return None;
        }
        let mut brushes = BTreeMap::new();
        for (key, default) in [
            ("background", 0x202020),
            ("quest_view_background", 0x303030),
            ("quest_view_border", 0x808080),
            ("quest_view_title", 0xffffff),
            ("widget_border", 0x707070),
            ("widget_background", 0x404040),
            ("container_slot", 0x202020),
            ("text_color", 0xffffff),
            ("hover_text_color", 0xffff55),
            ("tasks_text_color", 0xffffff),
            ("rewards_text_color", 0xffffff),
            ("quest_completed_color", 0x55ff55),
            ("quest_started_color", 0xffff55),
            ("quest_not_started_color", 0xffffff),
            ("quest_locked_color", 0x808080),
            ("dependency_line_completed_color", 0x55ff55),
            ("dependency_line_uncompleted_color", 0x808080),
            ("dependency_line_requires_color", 0xff5555),
            ("dependency_line_required_for_color", 0x55ff55),
        ] {
            let value = m
                .theme_defaults
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            brushes.insert(key, Brush::parse(value, default));
        }
        let mut gui = Paths::new();
        for id in m.gui_textures.keys() {
            if let Some(stem) = id.rsplit('/').next().and_then(|n| n.strip_suffix(".png")) {
                gui.insert(stem.to_owned(), id.clone());
            }
        }
        let mut paths = m.gui_textures;
        paths.extend(m.referenced_textures);
        let mut shapes = BTreeMap::new();
        for (name, layers) in m.shapes {
            let ids = ["background", "outline", "shape"].map(|layer| {
                let path = layers.get(layer)?;
                let id = format!("ftbquests:textures/shapes/{name}/{layer}.png");
                paths.insert(id.clone(), path.clone());
                Some(id)
            });
            shapes.insert(name, ids);
        }
        Some(Self {
            enabled: true,
            paths: Arc::new(paths),
            shapes,
            missing: m.missing_textures,
            _sections: m.theme_sections,
            brushes,
            gui,
        })
    }
    pub fn color(&self, key: &str) -> Color32 {
        self.brushes[key].color
    }
    fn gui_icon(&self, kind: &str) -> Option<&String> {
        let aliases: &[&str] = match kind {
            "checkmark" => &["check", "accept", "tick", "completed"],
            "xp_levels" => &["xp", "experience", "level"],
            "xp" => &["experience", "xp_orb", "star"],
            "kill" => &["skull", "sword", "entity"],
            "biome" => &["tree", "grass", "world"],
            "dimension" => &["portal", "world"],
            "structure" => &["house", "building", "home"],
            "advancement" => &["trophy", "award", "star"],
            "command" => &["command_block", "terminal", "console"],
            "all_table" | "loot" | "random" | "choice" => {
                &["reward_table", "rewards", "chest", "gift"]
            }
            "location" => &["map", "pin"],
            "observation" => &["eye", "search"],
            "fluid" => &["bucket", "water"],
            "interaction" => &["hand"],
            "stat" => &["chart"],
            "gamestage" => &["flag"],
            "toast" => &["notification"],
            "currency" => &["coin"],
            _ => &[],
        };
        self.gui
            .get(kind)
            .or_else(|| self.gui.get(&format!("task_{kind}")))
            .or_else(|| self.gui.get(&format!("reward_{kind}")))
            .or_else(|| aliases.iter().find_map(|k| self.gui.get(*k)))
    }
}

pub(super) fn resolve(game: &Path, paths: &Paths, id: &str) -> Option<image::RgbaImage> {
    texture(game, id).or_else(|| {
        let path = paths.get(id)?;
        if !path.ends_with(".png")
            || path.split('/').any(|p| {
                p.is_empty()
                    || p == "."
                    || p == ".."
                    || !p
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return None;
        }
        let root = game.join(".modklin/dump").canonicalize().ok()?;
        let file = root.join(path).canonicalize().ok()?;
        if !file.starts_with(root) {
            return None;
        }
        read_png(file)
    })
}

impl Editor {
    pub(super) fn gui_icon(&mut self, kind: &str) -> Option<TextureId> {
        if !self.assets.enabled {
            return None;
        }
        let id = self.assets.gui_icon(kind)?.clone();
        self.texture(&id)
    }
    pub(super) fn surface(&mut self, p: &Painter, r: Rect, key: &str, zoom: f32) {
        let brush = self.assets.brushes[key].clone();
        let Some(id) = brush.path.as_deref().and_then(|path| self.texture(path)) else {
            p.rect_filled(
                r,
                0,
                if brush.path.is_some() {
                    CARD
                } else {
                    brush.color
                },
            );
            return;
        };
        if let Some(tile) = brush.tile.or((key == "background").then_some(64.)) {
            let step = (tile * zoom).clamp(16., 2048.);
            let p = p.with_clip_rect(r.intersect(p.clip_rect()));
            let mut mesh = Mesh::with_texture(id);
            let mut y = r.top();
            while y < r.bottom() {
                let mut x = r.left();
                while x < r.right() {
                    mesh.add_rect_with_uv(
                        Rect::from_min_size(pos2(x, y), Vec2::splat(step)),
                        UV,
                        brush.color,
                    );
                    x += step;
                }
                y += step;
            }
            p.add(mesh);
        } else {
            p.image(id, r, UV, brush.color);
        }
    }
    pub(super) fn sprite(
        &mut self,
        p: &Painter,
        r: Rect,
        name: &str,
        highlight: Option<Color32>,
    ) -> bool {
        let Some(ids) = self.assets.shapes.get(name).cloned() else {
            return false;
        };
        let [bg, outline, mask] = ids.map(|id| id.and_then(|id| self.texture(&id)));
        let Some(base) = bg.or(mask).or(outline) else {
            return false;
        };
        let tint = self.assets.color("quest_not_started_color");
        p.image(base, r, UV, Color32::WHITE.lerp_to_gamma(tint, 0.3));
        if let Some(id) = outline.or(highlight.map(|_| base)) {
            p.image(id, r, UV, highlight.unwrap_or(tint));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        assert!(Assets::load(game).is_none());
        let dir = game.join(".modklin/dump");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("ftbquests_ui.json"),
            r#"{"ftb_quests_present":false}"#,
        )
        .unwrap();
        assert!(Assets::load(game).is_none());
    }
    #[test]
    fn theme_and_local_overrides() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let dir = game.join(".modklin/dump");
        fs::create_dir_all(dir.join("ftbquests_assets")).unwrap();
        fs::write(dir.join("ftbquests_ui.json"),r##"{
"ftb_quests_present":true,
"theme_sections":{"chapter":{"x":"y"}},
"theme_defaults":{"background":"demo:textures/bg.png; border=4; color=#80123456; tile_size=32;unknown=1","text_color":"#abcdef","widget_background":"0xFF010203"},
"gui_textures":{"ftblibrary:textures/icons/check.png":"ftbquests_assets/bg.png"},
"referenced_textures":{"demo:textures/bg.png":"ftbquests_assets/bg.png","bad":"../outside.png"}
}"##).unwrap();
        let a = Assets::load(game).unwrap();
        assert_eq!(a._sections["chapter"]["x"], "y");
        assert_eq!(a.color("text_color"), Color32::from_rgb(171, 205, 239));
        assert_eq!(a.color("widget_background"), Color32::from_rgb(1, 2, 3));
        let bg = &a.brushes["background"];
        assert_eq!(bg.color, Color32::from_rgba_unmultiplied(18, 52, 86, 128));
        assert_eq!(bg.tile, Some(32.));
        let id = bg.path.as_deref().unwrap();
        assert_eq!(id, "demo:textures/bg.png");
        for (file, n) in [
            (dir.join("ftbquests_assets/bg.png"), 1),
            (
                game.join("resourcepacks/demo/assets/demo/textures/bg.png"),
                2,
            ),
            (game.join("kubejs/assets/demo/textures/bg.png"), 3),
        ] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            image::RgbaImage::new(n, 1).save(file).unwrap();
            assert_eq!(resolve(game, &a.paths, id).unwrap().width(), n);
        }
        assert_eq!(
            resolve(game, &a.paths, a.gui_icon("checkmark").unwrap())
                .unwrap()
                .width(),
            1
        );
        image::RgbaImage::new(1, 1)
            .save(dir.join("../outside.png"))
            .unwrap();
        assert!(resolve(game, &a.paths, "bad").is_none());
    }
}
