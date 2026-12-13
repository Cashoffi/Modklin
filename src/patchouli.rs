use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookLang {
    #[default]
    EnUs,
    RuRu,
}

impl BookLang {
    pub const ALL: [Self; 2] = [Self::EnUs, Self::RuRu];

    pub fn code(self) -> &'static str {
        match self {
            Self::EnUs => "en_us",
            Self::RuRu => "ru_ru",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookColor {
    #[default]
    Brown,
    Blue,
    Red,
    Green,
    Purple,
    Cyan,
}

impl BookColor {
    pub const ALL: [Self; 6] = [
        Self::Brown,
        Self::Blue,
        Self::Red,
        Self::Green,
        Self::Purple,
        Self::Cyan,
    ];

    pub fn texture(self) -> &'static str {
        match self {
            Self::Brown => "patchouli:textures/gui/book_brown.png",
            Self::Blue => "patchouli:textures/gui/book_blue.png",
            Self::Red => "patchouli:textures/gui/book_red.png",
            Self::Green => "patchouli:textures/gui/book_green.png",
            Self::Purple => "patchouli:textures/gui/book_purple.png",
            Self::Cyan => "patchouli:textures/gui/book_cyan.png",
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            Self::Brown => "patchouli:book_brown",
            Self::Blue => "patchouli:book_blue",
            Self::Red => "patchouli:book_red",
            Self::Green => "patchouli:book_green",
            Self::Purple => "patchouli:book_purple",
            Self::Cyan => "patchouli:book_cyan",
        }
    }

    pub fn from_texture(s: &str) -> Self {
        let lower = s.to_ascii_lowercase();
        if lower.contains("blue") {
            Self::Blue
        } else if lower.contains("red") {
            Self::Red
        } else if lower.contains("green") {
            Self::Green
        } else if lower.contains("purple") {
            Self::Purple
        } else if lower.contains("cyan") {
            Self::Cyan
        } else {
            Self::Brown
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageKind {
    #[default]
    Text,
    Crafting,
    Smelting,
    Image,
    Entity,
    Empty,
}

impl PageKind {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Crafting,
        Self::Smelting,
        Self::Image,
        Self::Entity,
        Self::Empty,
    ];

    pub fn mc_type(self) -> &'static str {
        match self {
            Self::Text => "patchouli:text",
            Self::Crafting => "patchouli:crafting",
            Self::Smelting => "patchouli:smelting",
            Self::Image => "patchouli:image",
            Self::Entity => "patchouli:entity",
            Self::Empty => "patchouli:empty",
        }
    }

    pub fn from_mc_type(s: &str) -> Self {
        match s {
            "patchouli:crafting" | "crafting" => Self::Crafting,
            "patchouli:smelting" | "smelting" => Self::Smelting,
            "patchouli:image" | "image" => Self::Image,
            "patchouli:entity" | "entity" => Self::Entity,
            "patchouli:empty" | "empty" => Self::Empty,
            _ => Self::Text,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BookPage {
    pub kind: PageKind,
    pub title: String,
    pub text: String,
    pub recipe: String,
    pub image: String,
    pub entity: String,
    pub extra: Map<String, Value>,
}

impl BookPage {
    pub fn to_json(&self) -> Value {
        let mut obj = self.extra.clone();
        obj.insert("type".into(), Value::String(self.kind.mc_type().into()));
        if !self.title.trim().is_empty() {
            obj.insert("title".into(), Value::String(self.title.clone()));
        } else {
            obj.remove("title");
        }
        match self.kind {
            PageKind::Text => {
                obj.insert("text".into(), Value::String(self.text.clone()));
            }
            PageKind::Crafting | PageKind::Smelting => {
                obj.insert("recipe".into(), Value::String(self.recipe.clone()));
                if !self.text.trim().is_empty() {
                    obj.insert("text".into(), Value::String(self.text.clone()));
                } else {
                    obj.remove("text");
                }
            }
            PageKind::Image => {
                let imgs: Vec<Value> = self
                    .image
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| Value::String(s.to_string()))
                    .collect();
                obj.insert("images".into(), Value::Array(imgs));
                if !self.text.trim().is_empty() {
                    obj.insert("text".into(), Value::String(self.text.clone()));
                } else {
                    obj.remove("text");
                }
            }
            PageKind::Entity => {
                obj.insert("entity".into(), Value::String(self.entity.clone()));
                if !self.text.trim().is_empty() {
                    obj.insert("text".into(), Value::String(self.text.clone()));
                } else {
                    obj.remove("text");
                }
            }
            PageKind::Empty => {}
        }
        Value::Object(obj)
    }

    pub fn from_json(val: &Value) -> Self {
        let Some(obj) = val.as_object() else {
            return Self::default();
        };
        let mut extra = obj.clone();
        let kind = obj
            .get("type")
            .and_then(Value::as_str)
            .map(PageKind::from_mc_type)
            .unwrap_or(PageKind::Text);
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let text = obj
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let recipe = obj
            .get("recipe")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let image = obj
            .get("images")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        let entity = obj
            .get("entity")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        for k in ["type", "title", "text", "recipe", "images", "entity"] {
            extra.remove(k);
        }
        Self {
            kind,
            title,
            text,
            recipe,
            image,
            entity,
            extra,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub icon: String,
    pub sortnum: i32,
    pub pages: Vec<BookPage>,
    pub extra: Map<String, Value>,
}

impl BookEntry {
    pub fn to_json(&self) -> Value {
        let mut obj = self.extra.clone();
        obj.insert("name".into(), Value::String(self.name.clone()));
        obj.insert("category".into(), Value::String(self.category.clone()));
        obj.insert("icon".into(), Value::String(self.icon.clone()));
        obj.insert("sortnum".into(), json!(self.sortnum));
        obj.insert(
            "pages".into(),
            Value::Array(self.pages.iter().map(BookPage::to_json).collect()),
        );
        Value::Object(obj)
    }

    pub fn from_json(id: String, val: &Value) -> Option<Self> {
        let obj = val.as_object()?;
        let mut extra = obj.clone();
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_string();
        let category = obj
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let icon = obj
            .get("icon")
            .and_then(Value::as_str)
            .unwrap_or("minecraft:paper")
            .to_string();
        let sortnum = obj.get("sortnum").and_then(Value::as_i64).unwrap_or(0) as i32;
        let pages = obj
            .get("pages")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(BookPage::from_json).collect())
            .unwrap_or_default();
        for k in ["name", "category", "icon", "sortnum", "pages"] {
            extra.remove(k);
        }
        Some(Self {
            id,
            name,
            category,
            icon,
            sortnum,
            pages,
            extra,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookCategory {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub sortnum: i32,
    pub extra: Map<String, Value>,
}

impl BookCategory {
    pub fn to_json(&self) -> Value {
        let mut obj = self.extra.clone();
        obj.insert("name".into(), Value::String(self.name.clone()));
        obj.insert(
            "description".into(),
            Value::String(self.description.clone()),
        );
        obj.insert("icon".into(), Value::String(self.icon.clone()));
        obj.insert("sortnum".into(), json!(self.sortnum));
        Value::Object(obj)
    }

    pub fn from_json(id: String, val: &Value) -> Option<Self> {
        let obj = val.as_object()?;
        let mut extra = obj.clone();
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_string();
        let description = obj
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let icon = obj
            .get("icon")
            .and_then(Value::as_str)
            .unwrap_or("minecraft:book")
            .to_string();
        let sortnum = obj.get("sortnum").and_then(Value::as_i64).unwrap_or(0) as i32;
        for k in ["name", "description", "icon", "sortnum"] {
            extra.remove(k);
        }
        Some(Self {
            id,
            name,
            description,
            icon,
            sortnum,
            extra,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LangContent {
    pub categories: Vec<BookCategory>,
    pub entries: Vec<BookEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchouliBook {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub landing_text: String,
    pub color: BookColor,
    pub show_progress: bool,
    pub pause_game: bool,
    pub extra: Map<String, Value>,
    pub langs: BTreeMap<String, LangContent>,
}

impl PatchouliBook {
    pub fn new(id: String, name: String) -> Self {
        let mut extra = Map::new();
        extra.insert("version".into(), json!(1));
        Self {
            id,
            name,
            subtitle: String::new(),
            landing_text: String::new(),
            color: BookColor::Brown,
            show_progress: true,
            pause_game: false,
            extra,
            langs: BTreeMap::new(),
        }
    }

    pub fn book_json_value(&self) -> Value {
        let mut obj = self.extra.clone();
        obj.insert("name".into(), Value::String(self.name.clone()));
        if !self.subtitle.trim().is_empty() {
            obj.insert("subtitle".into(), Value::String(self.subtitle.clone()));
        } else {
            obj.remove("subtitle");
        }
        obj.insert(
            "landing_text".into(),
            Value::String(self.landing_text.clone()),
        );
        obj.insert(
            "book_texture".into(),
            Value::String(self.color.texture().into()),
        );
        obj.insert("model".into(), Value::String(self.color.model().into()));
        obj.insert("show_progress".into(), Value::Bool(self.show_progress));
        obj.insert("pause_game".into(), Value::Bool(self.pause_game));
        if !obj.contains_key("version") {
            obj.insert("version".into(), json!(1));
        }
        Value::Object(obj)
    }

    pub fn lang_mut(&mut self, lang: BookLang) -> &mut LangContent {
        self.langs.entry(lang.code().to_string()).or_default()
    }

    pub fn lang(&self, lang: BookLang) -> Option<&LangContent> {
        self.langs.get(lang.code())
    }
}

pub fn sanitize_id(raw: &str) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            last_sep = false;
        } else if (lower == '_' || lower == '-' || lower.is_whitespace())
            && !out.is_empty()
            && !last_sep
        {
            out.push('_');
            last_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "guide".to_string()
    } else {
        out
    }
}

pub fn give_command(book_id: &str, minecraft: &str) -> String {
    if crate::loot_tables::loot_folder(Some(minecraft)) == "loot_table" {
        format!(r#"/give @p patchouli:guide_book[patchouli:book="patchouli:{book_id}"]"#)
    } else {
        format!(r#"/give @p patchouli:guide_book{{"patchouli:book":"patchouli:{book_id}"}}"#)
    }
}

pub fn starter_item_id(book_id: &str, minecraft: &str) -> String {
    if crate::loot_tables::loot_folder(Some(minecraft)) == "loot_table" {
        format!(r#"patchouli:guide_book[patchouli:book="patchouli:{book_id}"]"#)
    } else {
        format!(r#"patchouli:guide_book{{"patchouli:book":"patchouli:{book_id}"}}"#)
    }
}

fn books_root(project_root: &Path) -> PathBuf {
    project_root.join("patchouli_books")
}

pub fn load_all(project_root: &Path) -> io::Result<Vec<PatchouliBook>> {
    let root = books_root(project_root);
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut books = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let book_json = path.join("book.json");
        if !book_json.is_file() {
            continue;
        }
        let Some(id) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let raw = fs::read_to_string(&book_json)?;
        let Ok(Value::Object(mut obj)) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_string();
        let subtitle = obj
            .get("subtitle")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let landing_text = obj
            .get("landing_text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let color = obj
            .get("book_texture")
            .and_then(Value::as_str)
            .map(BookColor::from_texture)
            .unwrap_or(BookColor::Brown);
        let show_progress = obj
            .get("show_progress")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let pause_game = obj
            .get("pause_game")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        for k in [
            "name",
            "subtitle",
            "landing_text",
            "book_texture",
            "model",
            "show_progress",
            "pause_game",
        ] {
            obj.remove(k);
        }

        let mut langs = BTreeMap::new();
        for lang_entry in fs::read_dir(&path)? {
            let lang_entry = lang_entry?;
            let lang_path = lang_entry.path();
            if !lang_path.is_dir() {
                continue;
            }
            let Some(lang_code) = lang_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let mut content = LangContent::default();
            let cat_dir = lang_path.join("categories");
            if cat_dir.is_dir() {
                for cat_file in fs::read_dir(&cat_dir)? {
                    let cat_file = cat_file?;
                    let p = cat_file.path();
                    if p.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let Some(cat_id) = p.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    if let Ok(raw) = fs::read_to_string(&p)
                        && let Ok(val) = serde_json::from_str::<Value>(&raw)
                        && let Some(cat) = BookCategory::from_json(cat_id.to_string(), &val)
                    {
                        content.categories.push(cat);
                    }
                }
            }
            content
                .categories
                .sort_by(|a, b| (a.sortnum, &a.id).cmp(&(b.sortnum, &b.id)));

            let entry_dir = lang_path.join("entries");
            if entry_dir.is_dir() {
                collect_entries(&entry_dir, &mut content.entries)?;
            }
            content
                .entries
                .sort_by(|a, b| (a.sortnum, &a.id).cmp(&(b.sortnum, &b.id)));
            langs.insert(lang_code.to_string(), content);
        }

        books.push(PatchouliBook {
            id: id.to_string(),
            name,
            subtitle,
            landing_text,
            color,
            show_progress,
            pause_game,
            extra: obj,
            langs,
        });
    }
    books.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(books)
}

fn collect_entries(dir: &Path, out: &mut Vec<BookEntry>) -> io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let p = item.path();
        if p.is_dir() {
            collect_entries(&p, out)?;
        } else if p.extension().and_then(|e| e.to_str()) == Some("json")
            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
            && let Ok(raw) = fs::read_to_string(&p)
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
            && let Some(entry) = BookEntry::from_json(stem.to_string(), &val)
        {
            out.push(entry);
        }
    }
    Ok(())
}

pub fn save_all(project_root: &Path, books: &[PatchouliBook]) -> io::Result<()> {
    let root = books_root(project_root);
    let existing_ids: Vec<String> = if root.is_dir() {
        fs::read_dir(&root)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir() && e.path().join("book.json").is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect()
    } else {
        Vec::new()
    };

    for old_id in existing_ids {
        if !books.iter().any(|b| b.id == old_id) {
            let dir = root.join(&old_id);
            if dir.is_dir() {
                fs::remove_dir_all(dir)?;
            }
        }
    }

    if books.is_empty() {
        return Ok(());
    }

    fs::create_dir_all(&root)?;
    for book in books {
        let book_dir = root.join(&book.id);
        fs::create_dir_all(&book_dir)?;
        let book_json = serde_json::to_string_pretty(&book.book_json_value())
            .map_err(|e| io::Error::other(e.to_string()))?;
        fs::write(book_dir.join("book.json"), book_json)?;

        for (lang_code, content) in &book.langs {
            let lang_dir = book_dir.join(lang_code);
            let cat_dir = lang_dir.join("categories");
            let entry_dir = lang_dir.join("entries");
            if cat_dir.is_dir() {
                fs::remove_dir_all(&cat_dir)?;
            }
            if entry_dir.is_dir() {
                fs::remove_dir_all(&entry_dir)?;
            }
            if content.categories.is_empty() && content.entries.is_empty() {
                continue;
            }
            fs::create_dir_all(&cat_dir)?;
            fs::create_dir_all(&entry_dir)?;
            for cat in &content.categories {
                let body = serde_json::to_string_pretty(&cat.to_json())
                    .map_err(|e| io::Error::other(e.to_string()))?;
                fs::write(cat_dir.join(format!("{}.json", cat.id)), body)?;
            }
            for entry in &content.entries {
                let body = serde_json::to_string_pretty(&entry.to_json())
                    .map_err(|e| io::Error::other(e.to_string()))?;
                fs::write(entry_dir.join(format!("{}.json", entry.id)), body)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_deletes_patchouli_books() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();

        let mut book = PatchouliBook::new("123".into(), "Guide".into());
        book.subtitle = "Sub".into();
        book.landing_text = "$(l)Welcome$()".into();
        book.color = BookColor::Blue;
        book.pause_game = true;

        let lang = book.lang_mut(BookLang::EnUs);
        lang.categories.push(BookCategory {
            id: "basics".into(),
            name: "Basics".into(),
            description: "Start here".into(),
            icon: "minecraft:book".into(),
            sortnum: 0,
            extra: Map::new(),
        });
        lang.entries.push(BookEntry {
            id: "welcome".into(),
            name: "Welcome".into(),
            category: "patchouli:basics".into(),
            icon: "minecraft:paper".into(),
            sortnum: 0,
            pages: vec![BookPage {
                kind: PageKind::Text,
                title: "Intro".into(),
                text: "Hello world".into(),
                ..Default::default()
            }],
            extra: Map::new(),
        });

        save_all(root, &[book.clone()])?;
        assert!(root.join("patchouli_books/123/book.json").is_file());
        assert!(
            root.join("patchouli_books/123/en_us/categories/basics.json")
                .is_file()
        );
        assert!(
            root.join("patchouli_books/123/en_us/entries/welcome.json")
                .is_file()
        );

        let loaded = load_all(root)?;
        assert_eq!(loaded, vec![book]);

        save_all(root, &[])?;
        assert!(!root.join("patchouli_books/123").exists());
        Ok(())
    }
}
