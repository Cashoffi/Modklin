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
    pub height: i32,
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
    pub game: std::path::PathBuf,
    pub notes: Vec<String>,
    pub viewer: String,
    pub categories: Vec<Category>,
    pub tags: Tags,
}
fn read(path: &Path, budget: &mut u64) -> std::io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > *budget {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::new();
    file.take(*budget + 1).read_to_end(&mut bytes)?;
    *budget = budget
        .checked_sub(bytes.len() as u64)
        .ok_or(std::io::ErrorKind::FileTooLarge)?;
    Ok(bytes)
}
fn parse<T: serde::de::DeserializeOwned>(path: &Path, budget: &mut u64) -> Result<T, String> {
    let bytes = read(path, budget).map_err(|e| format!("{} — {e}", path.display()))?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .map_err(|e| format!("{} — {e}", path.display()))
}
pub fn load(source: &Path) -> Result<Dump, String> {
    let mut failures: Vec<(bool, String)> = Vec::new();
    let mut candidates = vec![source.join("minecraft"), source.to_owned()];
    if matches!(
        source.file_name().and_then(|n| n.to_str()),
        Some("minecraft" | ".minecraft")
    ) {
        candidates.swap(0, 1);
    }
    let legacy = source.join(".minecraft");
    if legacy.is_dir() {
        candidates.push(legacy);
    }
    for game in candidates {
        match load_at(&game) {
            Ok(mut dump) => {
                dump.notes.extend(
                    failures
                        .into_iter()
                        .filter_map(|(found, reason)| found.then_some(reason)),
                );
                return Ok(dump);
            }
            Err(e) => failures.push((
                game.join(".modklin")
                    .join("dump")
                    .join("meta.json")
                    .try_exists()
                    .unwrap_or(true),
                e,
            )),
        }
    }
    Err(failures
        .into_iter()
        .map(|(_, reason)| reason)
        .collect::<Vec<_>>()
        .join("\n"))
}
fn load_at(game: &Path) -> Result<Dump, String> {
    let root = game.join(".modklin").join("dump");
    let mut budget = 128 * 1024 * 1024;
    let meta: serde_json::Value = parse(&root.join("meta.json"), &mut budget)?;
    let viewer = meta["viewer"].as_str().unwrap_or("EMI").to_uppercase();
    let mut categories: Vec<Category> = parse(&root.join("categories.json"), &mut budget)?;
    let mut notes = Vec::new();
    let tags = parse(&root.join("tags.json"), &mut budget).unwrap_or_else(|error| {
        notes.push(error);
        Tags::new()
    });
    let combined = root.join("recipes.json");
    let mut paths = vec![combined.clone()];
    if !combined
        .try_exists()
        .map_err(|e| format!("{} — {e}", combined.display()))?
    {
        let dir = root.join("recipes");
        paths = fs::read_dir(&dir)
            .map_err(|e| format!("{} / {} — {e}", combined.display(), dir.display()))?
            .map(|entry| entry.map(|e| e.path()))
            .filter(|p| {
                p.as_ref()
                    .map_or(true, |p| p.extension().is_some_and(|s| s == "json"))
            })
            .take(50000)
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|e| format!("{} — {e}", dir.display()))?;
        paths.sort();
    }
    let index: HashMap<_, _> = categories
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.clone(), i))
        .collect();
    for path in paths {
        let bytes = read(&path, &mut budget).map_err(|e| format!("{} — {e}", path.display()))?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let recipes: Vec<Recipe> = if bytes.trim_ascii_start().starts_with(b"{") {
            serde_json::from_slice(bytes).map(|r| vec![r])
        } else {
            serde_json::from_slice(bytes)
        }
        .map_err(|e| format!("{} — {e}", path.display()))?;
        for mut r in recipes {
            if let Some(&i) = index.get(&r.category_id) {
                for s in &mut r.slots {
                    s.chance = s.chance.clamp(0., 1.);
                }
                // EMI Loot reports negative heights for empty drops. Keep the visible slot bounds.
                if r.height <= 0 {
                    r.height = r
                        .slots
                        .iter()
                        .map(|s| s.y.saturating_add_unsigned(s.height))
                        .max()
                        .unwrap_or(0)
                        .max(0);
                }
                categories[i].recipes.push(r)
            }
        }
    }
    if !categories.iter().any(|c| !c.recipes.is_empty()) {
        return Err(format!(
            "{} — recipes ↔ categories.json = 0",
            root.display()
        ));
    }
    Ok(Dump {
        game: game.to_owned(),
        notes,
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
        &game
            .join(".modklin")
            .join("dump")
            .join("backgrounds")
            .join(file),
        &mut (8 * 1024 * 1024),
    )
    .ok()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(game: &Path) -> std::io::Result<()> {
        let root = game.join(".modklin").join("dump");
        fs::create_dir_all(&root)?;
        fs::write(root.join("meta.json"), r#"{"viewer":"emi"}"#)?;
        fs::write(root.join("tags.json"), "{}")?;
        fs::write(
            root.join("categories.json"),
            r#"[{"id":"demo:drops","title":"Drops","width":160,"height":18}]"#,
        )?;
        fs::write(
            root.join("recipes.json"),
            r#"[{"id":"demo:empty","category_id":"demo:drops","height":-6,"slots":[{"x":0,"y":0,"width":18,"height":18,"role":"input","kind":"item","entries":["minecraft:air"]}]},{"id":"demo:other","category_id":"demo:drops","slots":[]}]"#,
        )
    }
    #[test]
    fn prism_dump_keeps_negative_height_recipes() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path().join("minecraft");
        fixture(&game)?;
        for path in [tmp.path(), game.as_path()] {
            let dump = load(path).unwrap();
            assert_eq!(dump.game, game);
            assert!(dump.notes.is_empty());
            assert_eq!(dump.categories[0].recipes.len(), 2);
            assert_eq!(dump.categories[0].recipes[0].height, 18);
        }
        Ok(())
    }
    #[test]
    fn malformed_prism_dump_reports_path_and_tries_root() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path().join("minecraft");
        fixture(&game)?;
        let broken = game.join(".modklin").join("dump").join("recipes.json");
        fs::write(&broken, "[{}]")?;
        let error = load(tmp.path()).err().unwrap();
        assert!(
            error.contains(&broken.display().to_string())
                && error.contains("missing field")
                && error.contains("column"),
            "{error}"
        );
        assert!(
            error.contains(
                &tmp.path()
                    .join(".modklin")
                    .join("dump")
                    .join("meta.json")
                    .display()
                    .to_string()
            )
        );
        fixture(tmp.path())?;
        let dump = load(tmp.path()).unwrap();
        assert_eq!(dump.game, tmp.path());
        assert!(dump.notes[0].contains("recipes.json"));
        Ok(())
    }
}
