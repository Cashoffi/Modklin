use crate::config_files::regular;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};

pub const SCRIPT_REL: &str = "kubejs/startup_scripts/modklin-custom.js";
const MAX_SCRIPT_BYTES: u64 = 512 * 1024;
const MAX_PNG_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CustomKind {
    #[default]
    Item,
    Food,
    Block,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    pub const ALL: [Self; 4] = [Self::Common, Self::Uncommon, Self::Rare, Self::Epic];
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SoundKind {
    #[default]
    Stone,
    Wood,
    Gravel,
    Metal,
    Glass,
    Sand,
}

impl SoundKind {
    pub const ALL: [Self; 6] = [
        Self::Stone,
        Self::Wood,
        Self::Gravel,
        Self::Metal,
        Self::Glass,
        Self::Sand,
    ];
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MiningTool {
    #[default]
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
    None,
}

impl MiningTool {
    pub const ALL: [Self; 5] = [
        Self::Pickaxe,
        Self::Axe,
        Self::Shovel,
        Self::Hoe,
        Self::None,
    ];
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HarvestLevel {
    #[default]
    Any,
    Wood,
    Stone,
    Iron,
    Diamond,
    Netherite,
}

impl HarvestLevel {
    pub const ALL: [Self; 6] = [
        Self::Any,
        Self::Wood,
        Self::Stone,
        Self::Iron,
        Self::Diamond,
        Self::Netherite,
    ];
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CustomEntry {
    pub kind: CustomKind,
    pub id: String,
    pub name: String,
    pub stack_size: i64,
    pub rarity: Rarity,
    pub glow: bool,
    pub nutrition: i64,
    pub saturation: f64,
    pub always_edible: bool,
    pub hardness: f64,
    pub resistance: f64,
    pub sound: SoundKind,
    pub tool: MiningTool,
    pub harvest_level: HarvestLevel,
    pub light_level: i64,
    #[serde(skip)]
    pub texture: PixelCanvas,
}

impl CustomEntry {
    pub fn new(kind: CustomKind, id: String, name: String) -> Self {
        Self {
            kind,
            id,
            name,
            stack_size: 64,
            rarity: Rarity::Common,
            glow: false,
            nutrition: 4,
            saturation: 0.3,
            always_edible: false,
            hardness: 1.5,
            resistance: 6.0,
            sound: SoundKind::Stone,
            tool: MiningTool::Pickaxe,
            harvest_level: HarvestLevel::Any,
            light_level: 0,
            texture: PixelCanvas::new(16),
        }
    }

    pub fn texture_rel(&self) -> String {
        let folder = match self.kind {
            CustomKind::Item | CustomKind::Food => "item",
            CustomKind::Block => "block",
        };
        format!("kubejs/assets/kubejs/textures/{folder}/{}.png", self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelCanvas {
    pub size: usize,
    pub pixels: Vec<[u8; 4]>,
}

impl Default for PixelCanvas {
    fn default() -> Self {
        Self::new(16)
    }
}

impl PixelCanvas {
    pub fn new(size: usize) -> Self {
        let size = if size == 32 { 32 } else { 16 };
        Self {
            size,
            pixels: vec![[0, 0, 0, 0]; size * size],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pixels.iter().all(|px| px[3] == 0)
    }

    pub fn clear(&mut self) {
        self.pixels.fill([0, 0, 0, 0]);
    }

    pub fn resize(&mut self, new_size: usize) {
        let new_size = if new_size == 32 { 32 } else { 16 };
        if self.size == new_size {
            return;
        }
        let img = self.to_rgba_image();
        let resized =
            image::imageops::resize(&img, new_size as u32, new_size as u32, FilterType::Nearest);
        *self = Self::from_rgba_image(&resized, new_size);
    }

    pub fn get(&self, x: usize, y: usize) -> [u8; 4] {
        self.pixels
            .get(y * self.size + x)
            .copied()
            .unwrap_or([0, 0, 0, 0])
    }

    pub fn set(&mut self, x: usize, y: usize, color: [u8; 4]) {
        if x < self.size && y < self.size {
            self.pixels[y * self.size + x] = color;
        }
    }

    pub fn flood_fill(&mut self, start_x: usize, start_y: usize, replacement: [u8; 4]) {
        if start_x >= self.size || start_y >= self.size {
            return;
        }
        let target = self.get(start_x, start_y);
        if target == replacement {
            return;
        }
        let mut stack = vec![(start_x, start_y)];
        while let Some((x, y)) = stack.pop() {
            if self.get(x, y) != target {
                continue;
            }
            self.set(x, y, replacement);
            if x > 0 {
                stack.push((x - 1, y));
            }
            if x + 1 < self.size {
                stack.push((x + 1, y));
            }
            if y > 0 {
                stack.push((x, y - 1));
            }
            if y + 1 < self.size {
                stack.push((x, y + 1));
            }
        }
    }

    pub fn to_rgba_image(&self) -> RgbaImage {
        let mut img = RgbaImage::new(self.size as u32, self.size as u32);
        for (i, &px) in self.pixels.iter().enumerate() {
            let x = (i % self.size) as u32;
            let y = (i / self.size) as u32;
            img.put_pixel(x, y, Rgba(px));
        }
        img
    }

    pub fn from_rgba_image(img: &RgbaImage, size: usize) -> Self {
        let size = if size == 32 { 32 } else { 16 };
        let mut canvas = Self::new(size);
        for y in 0..size {
            for x in 0..size {
                canvas.set(x, y, img.get_pixel(x as u32, y as u32).0);
            }
        }
        canvas
    }
}

pub fn load_png_file(path: &Path, target_size: usize) -> io::Result<PixelCanvas> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_PNG_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let reader = BufReader::new(file.take(MAX_PNG_BYTES));
    let decoded = image::load(reader, ImageFormat::Png)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let size = if target_size == 32 || (decoded.width() >= 24 && decoded.height() >= 24) {
        32
    } else {
        16
    };
    let rgba = DynamicImage::ImageRgba8(decoded.to_rgba8())
        .resize_exact(size as u32, size as u32, FilterType::Nearest)
        .to_rgba8();
    Ok(PixelCanvas::from_rgba_image(&rgba, size))
}

pub fn valid_item_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn next_free_id(entries: &[CustomEntry], base: &str) -> String {
    if !entries.iter().any(|e| e.id == base) {
        return base.to_owned();
    }
    for idx in 2..1000 {
        let candidate = format!("{base}_{idx}");
        if !entries.iter().any(|e| e.id == candidate) {
            return candidate;
        }
    }
    format!("{base}_custom")
}

pub fn load(root: &Path) -> io::Result<Vec<CustomEntry>> {
    let Some(path) = existing_safe_path(root, SCRIPT_REL)? else {
        return Ok(Vec::new());
    };
    let file = File::open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_SCRIPT_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut raw = String::new();
    file.take(MAX_SCRIPT_BYTES + 1).read_to_string(&mut raw)?;
    if raw.len() as u64 > MAX_SCRIPT_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut entries = parse_script(&raw)?;
    for entry in &mut entries {
        let rel = entry.texture_rel();
        if let Ok(Some(tex_path)) = existing_safe_path(root, &rel)
            && let Ok(canvas) = load_png_file(&tex_path, 16)
        {
            entry.texture = canvas;
        }
    }
    Ok(entries)
}

pub fn parse_script(content: &str) -> io::Result<Vec<CustomEntry>> {
    let marker = "MODKLIN_CUSTOM";
    let Some(marker_pos) = content.find(marker) else {
        return Ok(Vec::new());
    };
    let rest = &content[marker_pos + marker.len()..];
    let Some(eq_pos) = rest.find('=') else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let after_eq = rest[eq_pos + 1..].trim_start();
    let mut de = serde_json::Deserializer::from_str(after_eq);
    let stored = Vec::<CustomEntry>::deserialize(&mut de)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut seen = BTreeSet::new();
    Ok(stored
        .into_iter()
        .filter(|e| valid_item_id(&e.id) && seen.insert(e.id.clone()))
        .collect())
}

pub fn script_preview(entries: &[CustomEntry]) -> String {
    let valid: Vec<CustomEntry> = entries
        .iter()
        .filter(|e| valid_item_id(&e.id))
        .cloned()
        .collect();
    let json = serde_json::to_string_pretty(&valid).unwrap_or_else(|_| "[]".to_owned());
    format!(
        "// Generated by Modklin — Custom items, food & blocks\n\
         var MODKLIN_CUSTOM = {json};\n\n\
         StartupEvents.registry('item', function (event) {{\n  \
           MODKLIN_CUSTOM.forEach(function (entry) {{\n    \
             if (entry.kind === 'block') return;\n    \
             var item = event.create(entry.id);\n    \
             if (entry.name) item.displayName(entry.name);\n    \
             item.maxStackSize(Math.min(64, Math.max(1, entry.stack_size | 0)));\n    \
             if (entry.rarity) item.rarity(entry.rarity);\n    \
             if (entry.glow) item.glow(true);\n    \
             if (entry.kind === 'food') {{\n      \
               item.food(function (food) {{\n        \
                 if (typeof food.nutrition === 'function') food.nutrition(entry.nutrition | 0);\n        \
                 else if (typeof food.hunger === 'function') food.hunger(entry.nutrition | 0);\n        \
                 if (typeof food.saturation === 'function') food.saturation(entry.saturation);\n        \
                 if (entry.always_edible && typeof food.alwaysEdible === 'function') food.alwaysEdible(true);\n      \
               }});\n    \
             }}\n  \
           }});\n\
         }});\n\n\
         StartupEvents.registry('block', function (event) {{\n  \
           MODKLIN_CUSTOM.forEach(function (entry) {{\n    \
             if (entry.kind !== 'block') return;\n    \
             var block = event.create(entry.id);\n    \
             if (entry.name) block.displayName(entry.name);\n    \
             block.hardness(Math.max(0, entry.hardness));\n    \
             block.resistance(Math.max(0, entry.resistance));\n    \
             if (entry.sound) block.soundType(entry.sound);\n    \
             if (entry.light_level > 0) block.lightLevel(Math.min(1, entry.light_level / 15));\n    \
             var toolTag = entry.tool === 'pickaxe' ? 'minecraft:mineable/pickaxe'\n      \
               : entry.tool === 'axe' ? 'minecraft:mineable/axe'\n      \
               : entry.tool === 'shovel' ? 'minecraft:mineable/shovel'\n      \
               : entry.tool === 'hoe' ? 'minecraft:mineable/hoe' : null;\n    \
             if (toolTag) block.tagBlock(toolTag);\n    \
             var tierTag = entry.harvest_level === 'wood' ? 'minecraft:needs_wooden_tool'\n      \
               : entry.harvest_level === 'stone' ? 'minecraft:needs_stone_tool'\n      \
               : entry.harvest_level === 'iron' ? 'minecraft:needs_iron_tool'\n      \
               : entry.harvest_level === 'diamond' ? 'minecraft:needs_diamond_tool'\n      \
               : entry.harvest_level === 'netherite' ? 'minecraft:needs_netherite_tool' : null;\n    \
             if (tierTag) {{\n      \
               block.requiresTool(true);\n      \
               block.tagBlock(tierTag);\n    \
             }}\n  \
           }});\n\
         }});\n"
    )
}

pub fn save(root: &Path, entries: &[CustomEntry]) -> io::Result<Option<String>> {
    let valid: Vec<CustomEntry> = entries
        .iter()
        .filter(|e| valid_item_id(&e.id))
        .cloned()
        .collect();
    if valid.is_empty() {
        if let Some(existing) = existing_safe_path(root, SCRIPT_REL)? {
            fs::remove_file(existing)?;
        }
        return Ok(None);
    }
    let script = script_preview(&valid);
    let target = prepare_safe_path(root, SCRIPT_REL)?;
    let mut file = File::create(target)?;
    file.write_all(script.as_bytes())?;

    for entry in &valid {
        let rel = entry.texture_rel();
        if entry.texture.is_empty() {
            if let Some(existing) = existing_safe_path(root, &rel)? {
                let _ = fs::remove_file(existing);
            }
        } else {
            let tex_path = prepare_safe_path(root, &rel)?;
            let img = entry.texture.to_rgba_image();
            img.save_with_format(tex_path, ImageFormat::Png)
                .map_err(io::Error::other)?;
        }
    }
    Ok(Some(SCRIPT_REL.to_owned()))
}

fn existing_safe_path(root: &Path, relative: &str) -> io::Result<Option<PathBuf>> {
    let mut current = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || matches!(part, "." | "..") || part.contains(['\\', ':']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        current.push(part);
        match current.symlink_metadata() {
            Ok(meta) => {
                if !regular(&meta) {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
    }
    Ok(Some(current))
}

fn prepare_safe_path(root: &Path, relative: &str) -> io::Result<PathBuf> {
    let mut current = root.to_path_buf();
    let parts: Vec<_> = relative.split('/').collect();
    let Some((file_name, dirs)) = parts.split_last() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    for dir in dirs {
        if dir.is_empty() || matches!(*dir, "." | "..") || dir.contains(['\\', ':']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        current.push(dir);
        match current.symlink_metadata() {
            Ok(meta) => {
                if !regular(&meta) || !meta.is_dir() {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
            }
            Err(error) => return Err(error),
        }
    }
    if file_name.is_empty() || matches!(*file_name, "." | "..") || file_name.contains(['\\', ':']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    current.push(file_name);
    if let Ok(meta) = current.symlink_metadata()
        && (!regular(&meta) || meta.is_dir())
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_textures_and_startup_script() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();

        let mut food =
            CustomEntry::new(CustomKind::Food, "magic_berry".into(), "Magic Berry".into());
        food.rarity = Rarity::Rare;
        food.glow = true;
        food.always_edible = true;
        food.texture.set(2, 3, [255, 80, 40, 255]);

        let mut block =
            CustomEntry::new(CustomKind::Block, "dark_brick".into(), "Dark Brick".into());
        block.harvest_level = HarvestLevel::Iron;
        block.light_level = 12;

        let entries = vec![food.clone(), block];
        assert_eq!(save(root, &entries)?.as_deref(), Some(SCRIPT_REL));
        let script = fs::read_to_string(root.join(SCRIPT_REL))?;
        assert!(script.contains("StartupEvents.registry('item'"));
        assert!(script.contains("StartupEvents.registry('block'"));
        assert!(script.contains("magic_berry"));
        assert!(script.contains("dark_brick"));
        assert!(root.join(food.texture_rel()).exists());

        let loaded = load(root)?;
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, "magic_berry");
        assert_eq!(loaded[0].texture.get(2, 3), [255, 80, 40, 255]);
        assert_eq!(loaded[1].harvest_level, HarvestLevel::Iron);

        assert_eq!(save(root, &[])?, None);
        assert!(!root.join(SCRIPT_REL).exists());
        Ok(())
    }
}
