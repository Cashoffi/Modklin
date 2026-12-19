//! Custom AvaritiaNeo JSON singularities (`.modklin/singularities.json` + datapack/lang export).
use crate::{
    mc_version_profile::{McVersion, VersionProfile},
    recipes::valid_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

const CONFIG: &str = ".modklin/singularities.json";
const MANIFEST: &str = ".modklin/singularities_manifest.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSingularity {
    /// Short snake_case slug, e.g. `steel_singularity`.
    pub id: String,
    pub enabled: bool,
    /// Outer / background layer RGB color (`[r, g, b]`).
    pub color_outer: [u8; 3],
    /// Inner / core layer RGB color (`[r, g, b]`).
    pub color_inner: [u8; 3],
    /// Item ID (`mod:item`) or tag (`#c:storage_blocks/steel`).
    pub ingredient: String,
    /// Required items for the Neutronium Compressor.
    pub cost: u64,
    /// Optional `neoforge:mod_loaded` / `forge:mod_loaded` mod ID condition.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mod_condition: String,
    /// Localized display names (`item.avaritia.<id>`).
    #[serde(default)]
    pub names: BTreeMap<String, String>,
}

impl Default for CustomSingularity {
    fn default() -> Self {
        Self {
            id: "custom_singularity".into(),
            enabled: true,
            color_outer: [0x28, 0x28, 0x28],
            color_inner: [0x78, 0x78, 0x78],
            ingredient: String::new(),
            cost: 200,
            mod_condition: String::new(),
            names: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SingularityProject {
    pub singularities: Vec<CustomSingularity>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Manifest {
    files: Vec<String>,
    lang_keys: Vec<String>,
}

pub fn valid_slug(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn rgb_to_argb_i32([r, g, b]: [u8; 3]) -> i32 {
    u32::from_be_bytes([0xFF, r, g, b]) as i32
}

#[allow(dead_code)]
pub fn argb_i32_to_rgb(argb: i32) -> [u8; 3] {
    let [_, r, g, b] = (argb as u32).to_be_bytes();
    [r, g, b]
}

/// Suggest a snake_case singularity slug from an item ID or `#tag`.
pub fn suggest_slug(ingredient: &str) -> String {
    let trimmed = ingredient.trim().trim_start_matches('#');
    let raw = trimmed
        .rsplit(['/', ':'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    let mut base = raw.as_str();
    for suffix in [
        "_ingot", "_block", "_gem", "_nugget", "_dust", "_plate", "_crystal", "_shard",
    ] {
        if let Some(stripped) = base.strip_suffix(suffix)
            && !stripped.is_empty()
        {
            base = stripped;
            break;
        }
    }
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = clean.trim_matches('_');
    if clean.is_empty() {
        "custom_singularity".into()
    } else if clean.ends_with("_singularity") {
        clean.to_owned()
    } else {
        format!("{clean}_singularity")
    }
}

fn has_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

fn title_from_id(item_id: &str) -> String {
    let trimmed = item_id.trim().trim_start_matches('#');
    let raw = trimmed
        .rsplit(['/', ':'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    let mut base = raw.as_str();
    for suffix in [
        "_ingot", "_block", "_gem", "_nugget", "_dust", "_plate", "_crystal", "_shard",
    ] {
        if let Some(stripped) = base.strip_suffix(suffix)
            && !stripped.is_empty()
        {
            base = stripped;
            break;
        }
    }
    base.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn to_ru_genitive_word(word: &str, adj: bool) -> String {
    let w = word.to_lowercase();
    if adj {
        if let Some(stem) = w.strip_suffix("ий") {
            return format!("{stem}его");
        }
        if let Some(stem) = w.strip_suffix("ый").or_else(|| w.strip_suffix("ой")) {
            return format!("{stem}ого");
        }
        return w;
    }
    match w.as_str() {
        "слиток" => return "слитка".into(),
        "самородок" => return "самородка".into(),
        "осколок" => return "осколка".into(),
        "уголь" => return "угля".into(),
        _ => {}
    }
    if let Some(stem) = w.strip_suffix('о') {
        format!("{stem}а")
    } else if let Some(stem) = w.strip_suffix('е') {
        format!("{stem}я")
    } else if let Some(stem) = w.strip_suffix('а') {
        let prev = stem.chars().last().unwrap_or(' ');
        if matches!(prev, 'г' | 'к' | 'х' | 'ж' | 'ч' | 'ш' | 'щ') {
            format!("{stem}и")
        } else {
            format!("{stem}ы")
        }
    } else if let Some(stem) = w.strip_suffix('я') {
        format!("{stem}и")
    } else if let Some(stem) = w.strip_suffix('ь') {
        format!("{stem}и")
    } else if let Some(stem) = w.strip_suffix('й') {
        format!("{stem}я")
    } else if matches!(
        w.chars().last(),
        Some('б'..='д' | 'ж' | 'з' | 'к'..='н' | 'п'..='т' | 'ф'..='щ')
    ) {
        format!("{w}а")
    } else {
        w
    }
}

fn to_ru_genitive_phrase(phrase: &str) -> String {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    if words.is_empty() {
        return String::new();
    }
    let last = words.len() - 1;
    words
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            let is_adj = i < last && (w.ends_with("ый") || w.ends_with("ий") || w.ends_with("ой"));
            if i == last || is_adj {
                to_ru_genitive_word(w, is_adj)
            } else {
                w.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Suggest localized singularity display names from the source item's ID and EN/RU names.
pub fn suggest_names(
    item_id: &str,
    en: Option<&str>,
    ru: Option<&str>,
) -> (Option<String>, Option<String>) {
    let en_candidate = en
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains(':') && !has_cyrillic(s));
    let en_base = en_candidate
        .map(|s| {
            let mut base = s;
            for suffix in [
                " Ingot", " Block", " Gem", " Dust", " Nugget", " Plate", " Crystal", " Shard",
            ] {
                if let Some(stripped) = base.strip_suffix(suffix)
                    && !stripped.trim().is_empty()
                {
                    base = stripped.trim();
                    break;
                }
            }
            base.to_owned()
        })
        .unwrap_or_else(|| title_from_id(item_id));
    let en_out = if en_base.is_empty() {
        None
    } else if en_base.to_ascii_lowercase().ends_with("singularity") {
        Some(en_base)
    } else {
        Some(format!("{en_base} Singularity"))
    };

    let ru_out = ru
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains(':'))
        .map(|s| {
            if s.to_lowercase().contains("сингулярност") {
                return s.to_owned();
            }
            for prefix in [
                "Слиток ",
                "Блок ",
                "Самородок ",
                "Пыль ",
                "Кристалл ",
                "Осколок ",
            ] {
                if let Some(stripped) = s.strip_prefix(prefix)
                    && !stripped.trim().is_empty()
                {
                    // Already in genitive case after these prefixes (e.g. "Слиток стали" -> "стали").
                    return format!("Сингулярность {}", stripped.trim().to_lowercase());
                }
            }
            format!("Сингулярность {}", to_ru_genitive_phrase(s))
        });
    (en_out, ru_out)
}

/// Extract `(color_outer, color_inner)` from an RGBA icon by preferring
/// saturated pixels (so e.g. beetroot soup picks its red soup instead of the
/// brown wooden bowl), then splitting into darker/brighter luminance bands.
pub fn sample_icon_colors(rgba: &[u8]) -> Option<([u8; 3], [u8; 3])> {
    let mut all: Vec<(f32, f32, [u8; 3])> = Vec::new();
    for px in rgba.chunks_exact(4) {
        let [r, g, b, a] = [px[0], px[1], px[2], px[3]];
        if a < 128 {
            continue;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c < 20 || min_c > 245 {
            continue;
        }
        let sat = if max_c == 0 {
            0.0
        } else {
            (max_c - min_c) as f32 / max_c as f32
        };
        let lum = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
        all.push((sat, lum, [r, g, b]));
    }
    if all.is_empty() {
        return None;
    }
    // Prefer the most saturated pixels when present (avoiding brown wooden
    // bowls/handles like beetroot_soup where even wood reaches ~0.55 saturation).
    let max_sat = all.iter().map(|&(sat, _, _)| sat).fold(0.0_f32, f32::max);
    let sat_floor = (max_sat * 0.75).max(0.45);
    let vivid: Vec<(f32, [u8; 3])> = all
        .iter()
        .filter(|&&(sat, lum, _)| sat >= sat_floor && lum >= 30.0)
        .map(|&(_, lum, rgb)| (lum, rgb))
        .collect();
    let mut pixels: Vec<(f32, [u8; 3])> = if vivid.len() * 100 >= all.len() * 10 {
        vivid
    } else {
        all.into_iter().map(|(_, lum, rgb)| (lum, rgb)).collect()
    };
    pixels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let avg = |slice: &[(f32, [u8; 3])]| -> [u8; 3] {
        let n = slice.len().max(1) as u32;
        let (mut rs, mut gs, mut bs) = (0u32, 0u32, 0u32);
        for &(_, [r, g, b]) in slice {
            rs += u32::from(r);
            gs += u32::from(g);
            bs += u32::from(b);
        }
        [(rs / n) as u8, (gs / n) as u8, (bs / n) as u8]
    };
    let len = pixels.len();
    let o0 = (len * 15) / 100;
    let o1 = ((len * 45) / 100).max(o0 + 1).min(len);
    let i0 = (len * 60) / 100;
    let i1 = ((len * 95) / 100).max(i0 + 1).min(len);
    Some((avg(&pixels[o0..o1]), avg(&pixels[i0..i1])))
}

fn ingredient_json(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if let Some(tag) = trimmed.strip_prefix('#') {
        valid_id(tag).then(|| json!({ "tag": tag }))
    } else {
        valid_id(trimmed).then(|| json!({ "item": trimmed }))
    }
}

fn is_modern(profile: VersionProfile) -> bool {
    profile.version >= McVersion(1, 21, 0)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        fs::write(path, bytes).map_err(|_| e)?;
    }
    Ok(())
}

impl CustomSingularity {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !valid_slug(&self.id) {
            return Err("id");
        }
        if ingredient_json(&self.ingredient).is_none() {
            return Err("ingredient");
        }
        if self.cost == 0 {
            return Err("cost");
        }
        if !self.mod_condition.is_empty()
            && !self
                .mod_condition
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        {
            return Err("mod_condition");
        }
        Ok(())
    }

    /// Generate `data/avaritia/singularities/<id>.json`.
    pub fn singularity_json(&self, profile: VersionProfile) -> Value {
        let mut obj = Map::new();
        obj.insert("id".into(), json!(self.id));
        obj.insert(
            "color".into(),
            json!([
                rgb_to_argb_i32(self.color_outer),
                rgb_to_argb_i32(self.color_inner)
            ]),
        );
        if !self.mod_condition.is_empty() {
            let key = if is_modern(profile) {
                "neoforge:conditions"
            } else {
                "forge:conditions"
            };
            let ty = if is_modern(profile) {
                "neoforge:mod_loaded"
            } else {
                "forge:mod_loaded"
            };
            obj.insert(
                key.into(),
                json!([{ "type": ty, "modid": self.mod_condition }]),
            );
        }
        Value::Object(obj)
    }

    /// Generate `data/avaritia/recipe/<id>.json` (1.21+) or `recipes/<id>.json` (1.20.1).
    pub fn recipe_json(&self, profile: VersionProfile) -> Option<Value> {
        let ing = ingredient_json(&self.ingredient)?;
        let mut obj = Map::new();
        obj.insert("type".into(), json!("avaritia:compressor"));
        if is_modern(profile) {
            obj.insert(
                "result".into(),
                json!({
                    "id": "avaritia:json_singularity",
                    "components": {
                        "avaritia:singularity_id": self.id
                    }
                }),
            );
        } else {
            obj.insert(
                "result".into(),
                json!({
                    "item": "avaritia:json_singularity",
                    "nbt": {
                        "singularity_id": self.id
                    }
                }),
            );
        }
        obj.insert("cost".into(), json!(self.cost));
        obj.insert("ingredients".into(), json!([ing]));
        if !self.mod_condition.is_empty() {
            let key = if is_modern(profile) {
                "neoforge:conditions"
            } else {
                "forge:conditions"
            };
            let ty = if is_modern(profile) {
                "neoforge:mod_loaded"
            } else {
                "forge:mod_loaded"
            };
            obj.insert(
                key.into(),
                json!([{ "type": ty, "modid": self.mod_condition }]),
            );
        }
        Some(Value::Object(obj))
    }

    pub fn lang_key(&self) -> String {
        format!("item.avaritia.{}", self.id)
    }
}

impl SingularityProject {
    pub fn load(game: &Path) -> io::Result<Self> {
        let path = game.join(CONFIG);
        if !path.is_file() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path)?;
        serde_json::from_str(&raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    pub fn plan_files(&self, profile: VersionProfile) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        let recipe_dir = if is_modern(profile) {
            "recipe"
        } else {
            "recipes"
        };
        for s in self.singularities.iter().filter(|s| s.enabled) {
            if s.validate().is_err() {
                continue;
            }
            let def_path = format!("kubejs/data/avaritia/singularities/{}.json", s.id);
            let rec_path = format!("kubejs/data/avaritia/{recipe_dir}/{}.json", s.id);
            if let Ok(text) = serde_json::to_string_pretty(&s.singularity_json(profile)) {
                files.insert(def_path, text);
            }
            if let Some(rec) = s.recipe_json(profile)
                && let Ok(text) = serde_json::to_string_pretty(&rec)
            {
                files.insert(rec_path, text);
            }
        }
        files
    }

    pub fn save(&self, game: &Path, profile: VersionProfile) -> io::Result<()> {
        let cfg_text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        let manifest_path = game.join(MANIFEST);
        let old_manifest: Manifest = if manifest_path.is_file() {
            fs::read_to_string(&manifest_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        } else {
            Manifest::default()
        };

        let files = self.plan_files(profile);
        let mut new_files = Vec::with_capacity(files.len());
        for (rel, body) in &files {
            write_atomic(&game.join(rel), body.as_bytes())?;
            new_files.push(rel.clone());
        }
        for old_rel in &old_manifest.files {
            if !files.contains_key(old_rel) {
                let p = game.join(old_rel);
                if p.is_file() {
                    fs::remove_file(p)?;
                }
            }
        }

        // Sync `item.avaritia.<id>` entries into `kubejs/assets/avaritia/lang/<locale>.json`.
        let mut by_locale: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut active_keys: BTreeSet<String> = BTreeSet::new();
        for s in self.singularities.iter().filter(|s| s.enabled) {
            if s.validate().is_err() {
                continue;
            }
            let key = s.lang_key();
            active_keys.insert(key.clone());
            let mut first_non_empty: Option<&str> = None;
            for (loc, val) in &s.names {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    if first_non_empty.is_none() {
                        first_non_empty = Some(trimmed);
                    }
                    by_locale
                        .entry(loc.clone())
                        .or_default()
                        .insert(key.clone(), trimmed.to_owned());
                }
            }
            if !by_locale.get("en_us").is_some_and(|m| m.contains_key(&key))
                && let Some(fallback) = first_non_empty
            {
                by_locale
                    .entry("en_us".into())
                    .or_default()
                    .insert(key, fallback.to_owned());
            }
        }

        let lang_dir = game.join("kubejs/assets/avaritia/lang");
        let mut touched_locales: BTreeSet<String> = by_locale.keys().cloned().collect();
        if lang_dir.is_dir() {
            for entry in fs::read_dir(&lang_dir)?.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("json")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    touched_locales.insert(stem.to_owned());
                }
            }
        }
        let stale_keys: BTreeSet<&str> = old_manifest
            .lang_keys
            .iter()
            .map(String::as_str)
            .filter(|k| !active_keys.contains(*k))
            .collect();
        for locale in touched_locales {
            let path = lang_dir.join(format!("{locale}.json"));
            let mut map: BTreeMap<String, String> = if path.is_file() {
                fs::read_to_string(&path)
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default()
            } else {
                BTreeMap::new()
            };
            let mut changed = false;
            for k in &stale_keys {
                if map.remove(*k).is_some() {
                    changed = true;
                }
            }
            if let Some(entries) = by_locale.get(&locale) {
                for (k, v) in entries {
                    if map.get(k) != Some(v) {
                        map.insert(k.clone(), v.clone());
                        changed = true;
                    }
                }
            }
            if changed {
                if map.is_empty() && path.is_file() {
                    fs::remove_file(&path)?;
                } else if !map.is_empty() {
                    let body = serde_json::to_string_pretty(&map).map_err(io::Error::other)?;
                    write_atomic(&path, body.as_bytes())?;
                }
            }
        }

        let manifest = Manifest {
            files: new_files,
            lang_keys: active_keys.into_iter().collect(),
        };
        write_atomic(
            &manifest_path,
            serde_json::to_string_pretty(&manifest)
                .map_err(io::Error::other)?
                .as_bytes(),
        )?;
        write_atomic(&game.join(CONFIG), cfg_text.as_bytes())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_color_matches_avaritianeo_format() {
        assert_eq!(rgb_to_argb_i32([0x28, 0x28, 0x28]), -14145496);
        assert_eq!(rgb_to_argb_i32([0x24, 0x24, 0x24]), -14408668);
        assert_eq!(argb_i32_to_rgb(-14145496), [0x28, 0x28, 0x28]);
    }

    #[test]
    fn generates_and_cleans_up_121_and_120_singularities() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let mut names = BTreeMap::new();
        names.insert("ru_ru".into(), "Сингулярность стали".into());
        let mut project = SingularityProject {
            singularities: vec![CustomSingularity {
                id: "steel_singularity".into(),
                enabled: true,
                color_outer: [0x28, 0x28, 0x28],
                color_inner: [0x88, 0x99, 0xAA],
                ingredient: "#c:storage_blocks/steel".into(),
                cost: 350,
                mod_condition: "mekanism".into(),
                names,
            }],
        };

        let p21 = VersionProfile::detect(Some("1.21.1"), Some("NeoForge"));
        project.save(game, p21).unwrap();

        let def: Value = serde_json::from_str(
            &fs::read_to_string(
                game.join("kubejs/data/avaritia/singularities/steel_singularity.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(def["id"], "steel_singularity");
        assert_eq!(def["color"][0], -14145496);
        assert_eq!(def["neoforge:conditions"][0]["modid"], "mekanism");

        let rec: Value = serde_json::from_str(
            &fs::read_to_string(game.join("kubejs/data/avaritia/recipe/steel_singularity.json"))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(rec["type"], "avaritia:compressor");
        assert_eq!(rec["cost"], 350);
        assert_eq!(rec["ingredients"][0]["tag"], "c:storage_blocks/steel");
        assert_eq!(
            rec["result"]["components"]["avaritia:singularity_id"],
            "steel_singularity"
        );

        let en: BTreeMap<String, String> = serde_json::from_str(
            &fs::read_to_string(game.join("kubejs/assets/avaritia/lang/en_us.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(en["item.avaritia.steel_singularity"], "Сингулярность стали");

        // Disabling removes stale datapack files and lang entries.
        project.singularities[0].enabled = false;
        project.save(game, p21).unwrap();
        assert!(
            !game
                .join("kubejs/data/avaritia/singularities/steel_singularity.json")
                .exists()
        );
        assert!(
            !game
                .join("kubejs/data/avaritia/recipe/steel_singularity.json")
                .exists()
        );
        assert!(!game.join("kubejs/assets/avaritia/lang/en_us.json").exists());

        // 1.20.1 uses `recipes/` plural and NBT.
        project.singularities[0].enabled = true;
        let p20 = VersionProfile::detect(Some("1.20.1"), Some("Forge"));
        let rec20 = project.singularities[0].recipe_json(p20).unwrap();
        assert_eq!(rec20["result"]["item"], "avaritia:json_singularity");
        assert_eq!(
            rec20["result"]["nbt"]["singularity_id"],
            "steel_singularity"
        );
        assert!(
            project
                .plan_files(p20)
                .contains_key("kubejs/data/avaritia/recipes/steel_singularity.json")
        );
    }

    #[test]
    fn auto_suggests_slug_names_and_colors() {
        assert_eq!(
            suggest_slug("draconicevolution:draconium_ingot"),
            "draconium_singularity"
        );
        assert_eq!(suggest_slug("#c:storage_blocks/steel"), "steel_singularity");
        let (en, ru) = suggest_names(
            "draconicevolution:draconium_ingot",
            Some("Дракониевый слиток"),
            Some("Дракониевый слиток"),
        );
        assert_eq!(en.as_deref(), Some("Draconium Singularity"));
        assert_eq!(ru.as_deref(), Some("Сингулярность дракониевого слитка"));

        let (_, ru_soup) = suggest_names(
            "minecraft:beetroot_soup",
            Some("Свекольный суп"),
            Some("Свекольный суп"),
        );
        assert_eq!(ru_soup.as_deref(), Some("Сингулярность свекольного супа"));

        let (_, ru_dia) = suggest_names("minecraft:diamond", Some("Алмаз"), Some("Алмаз"));
        assert_eq!(ru_dia.as_deref(), Some("Сингулярность алмаза"));

        let (_, ru_steel) = suggest_names(
            "mekanism:ingot_steel",
            Some("Слиток стали"),
            Some("Слиток стали"),
        );
        assert_eq!(ru_steel.as_deref(), Some("Сингулярность стали"));

        let mut rgba = Vec::new();
        // 8 muted brown bowl pixels + 2 vivid dark red + 2 vivid bright red soup pixels
        for _ in 0..8 {
            rgba.extend_from_slice(&[110, 75, 50, 255]);
        }
        for _ in 0..2 {
            rgba.extend_from_slice(&[150, 25, 35, 255]);
        }
        for _ in 0..2 {
            rgba.extend_from_slice(&[215, 45, 55, 255]);
        }
        let (outer, inner) = sample_icon_colors(&rgba).unwrap();
        assert_eq!(outer, [150, 25, 35]);
        assert_eq!(inner, [215, 45, 55]);
    }
}
