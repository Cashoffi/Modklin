use crate::recipes::{Draft, Kind};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashMap, fs, io::Read, path::Path};
pub type Tags = HashMap<String, Vec<String>>;
#[derive(Deserialize)]
pub struct Category {
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub icon_item: Option<String>,
    #[serde(default)]
    pub workstations: Vec<String>,
    pub background_png: Option<String>,
    #[serde(skip)]
    pub recipes: Vec<Recipe>,
}
#[derive(Deserialize)]
pub struct Recipe {
    pub id: String,
    pub category_id: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    pub slots: Vec<Slot>,
}
#[derive(Deserialize, Clone)]
pub struct Slot {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub role: String,
    pub kind: String,
    pub entries: Vec<String>,
    #[serde(default = "one")]
    pub count: u64,
    #[serde(default = "one")]
    pub chance: f64,
}
fn one<T: From<u8>>() -> T {
    1.into()
}
pub struct Dump {
    pub viewer: String,
    pub categories: Vec<Category>,
    pub tags: Tags,
}
fn read(path: &Path, budget: &mut u64) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > *budget {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(*budget + 1).read_to_end(&mut bytes).ok()?;
    *budget = budget.checked_sub(bytes.len() as u64)?;
    Some(bytes)
}
pub fn load(game: &Path) -> Option<Dump> {
    let root = game.join(".modklin/dump");
    let mut budget = 128 * 1024 * 1024;
    let meta: serde_json::Value =
        serde_json::from_slice(&read(&root.join("meta.json"), &mut budget)?).ok()?;
    let viewer = meta["viewer"].as_str().unwrap_or("EMI").to_uppercase();
    let mut categories: Vec<Category> =
        serde_json::from_slice(&read(&root.join("categories.json"), &mut budget)?).ok()?;
    let tags = read(&root.join("tags.json"), &mut budget)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut paths = vec![root.join("recipes.json")];
    if !paths[0].is_file() {
        paths = fs::read_dir(root.join("recipes"))
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s == "json"))
            .take(50000)
            .collect();
        paths.sort();
    }
    let index: HashMap<_, _> = categories
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.clone(), i))
        .collect();
    for path in paths {
        let Some(bytes) = read(&path, &mut budget) else {
            continue;
        };
        let recipes = serde_json::from_slice::<Vec<Recipe>>(&bytes)
            .or_else(|_| serde_json::from_slice(&bytes).map(|r| vec![r]))
            .ok()?;
        for mut r in recipes {
            if let Some(&i) = index.get(&r.category_id) {
                for s in &mut r.slots {
                    s.chance = s.chance.clamp(0., 1.);
                }
                categories[i].recipes.push(r)
            }
        }
    }
    categories
        .iter()
        .any(|c| !c.recipes.is_empty())
        .then_some(Dump {
            viewer,
            categories,
            tags,
        })
}
// The Create EMI adapter embeds the original namespace in a synthetic path.
pub fn source_id(id: &str) -> Option<String> {
    let id = if let Some(path) = id.strip_prefix("toomanyrecipeviewers:/") {
        let (namespace, path) = path.split_once('/')?;
        format!("{namespace}:{path}")
    } else {
        id.to_owned()
    };
    crate::recipes::valid_id(&id).then_some(id)
}
pub fn background(game: &Path, name: &str) -> Option<crate::recipe_assets::Icon> {
    let file = name.strip_prefix("backgrounds/").unwrap_or(name);
    if !file.ends_with(".png") || file.contains(['/', '\\', ':']) {
        return None;
    }
    let bytes = read(
        &game.join(".modklin/dump/backgrounds").join(file),
        &mut (8 * 1024 * 1024),
    )?;
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let (w, h) = reader.into_dimensions().ok()?;
    if w > 4096 || h > 4096 {
        return None;
    }
    let rgba = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8()
        .into_raw();
    Some(crate::recipe_assets::Icon {
        width: w as _,
        height: h as _,
        rgba,
    })
}
impl Slot {
    pub fn output(&self) -> bool {
        self.role == "output"
    }
    pub fn matches(&self, id: &str, tags: &Tags) -> bool {
        self.entries.iter().any(|e| {
            e == id
                || tags
                    .get(e)
                    .is_some_and(|items| items.iter().any(|i| i == id))
        })
    }
}
// Viewer slots describe a display, not a serializer. Keep inferred recipes as new drafts.
pub fn draft(category: &str, slots: &[Slot], modern: bool) -> Draft {
    let kind = match category {
        "minecraft:crafting" => Kind::Shaped,
        "minecraft:smelting" => Kind::Smelting,
        "minecraft:smoking" => Kind::Smoking,
        "minecraft:blasting" => Kind::Blasting,
        "minecraft:campfire_cooking" => Kind::Campfire,
        "minecraft:stonecutting" => Kind::Stonecutting,
        "minecraft:smithing" => Kind::Smithing,
        _ => Kind::Custom,
    };
    let mut draft = Draft {
        kind,
        ticks: kind.default_ticks(),
        ..Default::default()
    };
    let mut inputs = vec![];
    let mut results = vec![];
    for s in slots {
        let Some(id) = s.entries.first() else {
            continue;
        };
        let mut value = if s.kind == "fluid" {
            json!({"fluid":id,"amount":s.count})
        } else if s.output() {
            if modern {
                json!({"id":id,"count":s.count.max(1)})
            } else {
                json!({"item":id,"count":s.count.max(1)})
            }
        } else if let Some(tag) = id.strip_prefix('#') {
            json!({"tag":tag})
        } else {
            json!({"item":id})
        };
        if s.output() {
            if s.chance < 1. {
                value["chance"] = json!(s.chance)
            }
            if results.is_empty() {
                draft.output = Some(id.clone());
                draft.count = s.count.clamp(1, 64) as u8;
            }
            results.push(value);
        } else if s.role == "input" {
            if s.count > 1 && s.kind != "fluid" {
                value["count"] = json!(s.count)
            }
            let index = if kind == Kind::Shaped {
                (s.y.max(0) / 18 * 3 + s.x.max(0) / 18) as usize
            } else {
                inputs.len()
            };
            if let Some(slot) = draft.ingredients.get_mut(index) {
                *slot = Some(id.clone())
            }
            inputs.push(value);
        }
    }
    if kind == Kind::Custom {
        draft.custom = serde_json::to_string_pretty(
            &json!({"type":category,"ingredients":inputs,"results":results}),
        )
        .unwrap()
    }
    draft
}
