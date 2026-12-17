use crate::loot_rules::write_file;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};
pub(crate) fn read(root: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    let Some(path) = crate::tooltips::existing_safe_path(root, name)? else {
        return Ok(None);
    };
    if path.metadata()?.len() > 16 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::read(path).map(Some)
}
// Stable FNV-1a checksums detect manual edits between exports.
pub(crate) fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}

const CONFIG: &str = ".modklin/pack_lang.json";
const EN: &str = "en_us";
pub type Entries = BTreeMap<String, LocalizedText>;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub locales: Vec<String>,
    pub active_locale: String,
    pub fallback_locale: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    generated: BTreeMap<String, BTreeMap<String, u64>>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            locales: vec!["ru_ru".into(), EN.into()],
            active_locale: "ru_ru".into(),
            fallback_locale: EN.into(),
            generated: Default::default(),
        }
    }
}
pub(crate) fn valid(code: &str) -> bool {
    let Some((a, b)) = code.split_once('_') else {
        return false;
    };
    (2..=3).contains(&a.len())
        && (2..=3).contains(&b.len())
        && a.bytes().all(|c| c.is_ascii_lowercase())
        && b.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}
impl Settings {
    pub fn include(&mut self, code: &str) {
        if valid(code) && !self.locales.iter().any(|c| c == code) {
            self.locales.push(code.into())
        }
    }
    pub(crate) fn stage_settings(&self, root: &Path, changes: &mut Changes) -> io::Result<()> {
        let mut saved = self.clone();
        saved.generated = Self::load(root)?.generated;
        changes.push((
            root.join(CONFIG),
            serde_json::to_vec_pretty(&saved)?,
            read(root, CONFIG)?,
        ));
        Ok(())
    }
    pub fn save_settings(&self, root: &Path) -> io::Result<()> {
        let mut saved = self.clone();
        saved.generated = Self::load(root)?.generated;
        write_file(&root.join(CONFIG), &serde_json::to_vec_pretty(&saved)?)
    }
    pub fn load(root: &Path) -> io::Result<Self> {
        let mut s: Self = read(root, CONFIG)?
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()?
            .unwrap_or_default();
        for code in s
            .locales
            .iter_mut()
            .chain([&mut s.active_locale, &mut s.fallback_locale])
        {
            code.make_ascii_lowercase();
            if !valid(code) {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        for code in [
            s.active_locale.clone(),
            s.fallback_locale.clone(),
            EN.into(),
        ] {
            if !s.locales.contains(&code) {
                s.locales.push(code)
            }
        }
        Ok(s)
    }
    pub fn display<'a>(&self, v: &'a LocalizedText) -> &'a str {
        v.first_non_empty(&[&self.active_locale, &self.fallback_locale, EN])
            .map_or("", |(_, s)| s)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct LocalizedText(BTreeMap<String, String>);
// Each background loader resolves legacy strings against its own pack.
thread_local! {static ACTIVE:std::cell::RefCell<String>=std::cell::RefCell::new("ru_ru".into());}
pub fn decode<T: serde::de::DeserializeOwned + Default>(root: &Path, path: &str) -> io::Result<T> {
    let Some(bytes) = read(root, path)? else {
        return Ok(T::default());
    };
    let old = ACTIVE.replace(Settings::load(root)?.active_locale);
    let result = serde_json::from_slice(&bytes);
    ACTIVE.replace(old);
    Ok(result?)
}
impl From<&str> for LocalizedText {
    fn from(s: &str) -> Self {
        let mut v = Self::default();
        v.set(EN, s.into());
        ACTIVE.with_borrow(|code| v.set(code, s.into()));
        v
    }
}
impl<'de> Deserialize<'de> for LocalizedText {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Input {
            Old(String),
            Map(BTreeMap<String, String>),
        }
        Ok(match Input::deserialize(d)? {
            Input::Old(s) => s.as_str().into(),
            Input::Map(m) => Self(
                m.into_iter()
                    .map(|(k, v)| (k.to_ascii_lowercase(), v))
                    .collect(),
            ),
        })
    }
}
impl LocalizedText {
    pub fn get(&self, code: &str) -> &str {
        self.0.get(code).map_or("", String::as_str)
    }
    pub fn set(&mut self, code: &str, s: String) {
        let key = code.to_ascii_lowercase();
        if s.is_empty() {
            self.0.remove(&key);
        } else {
            self.0.insert(key, s);
        }
    }
    pub fn has_locale(&self, code: &str) -> bool {
        !self.get(code).trim().is_empty()
    }
    pub fn is_empty(&self) -> bool {
        self.0.values().all(|v| v.trim().is_empty())
    }
    pub fn first_non_empty(&self, order: &[&str]) -> Option<(&str, &str)> {
        order
            .iter()
            .filter_map(|k| self.0.get_key_value(*k))
            .chain(self.0.iter())
            .find(|(_, s)| !s.trim().is_empty())
            .map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

pub type Changes = Vec<(PathBuf, Vec<u8>, Option<Vec<u8>>)>;
pub(crate) fn commit(changes: Changes) -> io::Result<()> {
    if changes.iter().any(|(_, b, _)| b.len() > 16 * 1024 * 1024) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    for (i, (path, data, _)) in changes.iter().enumerate() {
        let result = if data.is_empty() {
            fs::remove_file(path)
        } else {
            write_file(path, data)
        };
        if let Err(e) = result {
            for (path, _, prior) in changes[..i].iter().rev() {
                if let Some(bytes) = prior {
                    write_file(path, bytes)?
                } else {
                    fs::remove_file(path)?
                }
            }
            return Err(e);
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct Export {
    pub advancements: Option<Entries>,
    pub profile: Option<crate::mc_version_profile::VersionProfile>,
    pub content: Option<Entries>,
    pub viewer: Option<Entries>,
    pub stages: Option<Entries>,
    pub extra: Entries,
    pub ftb: Option<Entries>,
    pub legacy_en: BTreeMap<String, u64>,
    pub changes: Changes,
}
// The saving editor supplies its draft. Other editors contribute only persisted rules.
// Commit languages alongside the module files so any failed write rolls back both.
pub fn sync_modklin_lang_files(root: &Path, settings: &Settings, export: Export) -> io::Result<()> {
    use crate::mc_version_profile::{
        CraftTweakerDialect::{Ct4Legacy, Ct7_16, Ct9_18, Ct10_19, Ct14_20, Ct21_21},
        LangFormat,
    };
    if let Some(p) = export.profile.filter(|p| p.ct()) {
        let format = match p.crafttweaker {
            Ct4Legacy => 3,
            Ct7_16 => 6,
            Ct9_18 => 8,
            Ct10_19 => 9,
            Ct14_20 => 15,
            Ct21_21 => 34,
            _ => return Err(io::ErrorKind::Unsupported.into()),
        };
        let mut changes = export.changes;
        let mut entries = export.viewer.unwrap_or(
            crate::viewer_tooltips::Document::load(root)
                .map_err(io::Error::other)?
                .entries(),
        );
        entries.extend(
            export
                .content
                .unwrap_or(crate::startup_content::Content::load(root)?.entries()),
        );
        let order = settings
            .locales
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let mut add = |path: String, bytes: Vec<u8>| -> io::Result<()> {
            let old = read(root, &path)?;
            if old.is_some() || !bytes.is_empty() {
                changes.push((root.join(path), bytes, old))
            }
            Ok(())
        };
        add(
            "resourcepacks/modklin_lang/pack.mcmeta".into(),
            serde_json::to_vec_pretty(
                &serde_json::json!({"pack":{"pack_format":format,"description":"Modklin"}}),
            )?,
        )?;
        let legacy = p.lang_format == LangFormat::LegacyLang;
        let mut locales = settings.locales.clone();
        locales.extend([EN.into(), "ru_ru".into()]);
        locales.sort();
        locales.dedup();
        for code in locales {
            if !valid(&code) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let mut map = BTreeMap::new();
            for (key, t) in &entries {
                let v = if t.has_locale(&code) {
                    t.get(&code)
                } else if code == EN
                    && let Some((_, s)) = t.first_non_empty(&order)
                {
                    s
                } else {
                    continue;
                };
                map.insert(key, v);
            }
            let (ext, bytes) = if legacy {
                (
                    "lang",
                    if map.is_empty() {
                        String::from("\n")
                    } else {
                        map.iter()
                            .map(|(k, v)| {
                                format!("{k}={}\n", v.replace('\r', "").replace('\n', "\\n"))
                            })
                            .collect::<String>()
                    }
                    .into_bytes(),
                )
            } else {
                ("json", serde_json::to_vec_pretty(&map)?)
            };
            add(
                format!("resourcepacks/modklin_lang/assets/modklin/lang/{code}.{ext}"),
                bytes,
            )?;
        }
        let mut saved = settings.clone();
        saved.generated = Settings::load(root)?.generated;
        add(CONFIG.into(), serde_json::to_vec_pretty(&saved)?)?;
        return commit(changes);
    }
    let mut entries = export.extra;
    entries.extend(match export.advancements {
        Some(entries) => entries,
        None => crate::advancements::saved_texts(root)?,
    });
    entries.extend(match export.content {
        Some(entries) => entries,
        None => crate::startup_content::Content::load(root)?.entries(),
    });
    let keep_ftb = export.ftb.is_none();
    entries.extend(export.ftb.unwrap_or_default());
    entries.extend(match export.viewer {
        Some(v) => v,
        None => crate::viewer_tooltips::Document::load(root)
            .map_err(io::Error::other)?
            .entries(),
    });
    entries.extend(match export.stages {
        Some(v) => v,
        None => crate::astages::StageProject::load(root)?.entries(),
    });
    let old = read(root, CONFIG)?;
    if !valid(&settings.active_locale) || !valid(&settings.fallback_locale) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut saved = settings.clone();
    saved.generated = Settings::load(root)?.generated;
    let mut changes = export.changes;
    if !export.legacy_en.is_empty() {
        saved
            .generated
            .entry(EN.into())
            .or_default()
            .extend(export.legacy_en);
    }
    let mut codes = settings.locales.clone();
    codes.push(EN.into());
    codes.extend(saved.generated.keys().cloned());
    codes.sort();
    codes.dedup();
    let order = settings
        .locales
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    for code in codes {
        if !valid(&code) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = format!("kubejs/assets/modklin/lang/{code}.json");
        let prior = read(root, &name)?;
        let mut lang: BTreeMap<String, serde_json::Value> = prior
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()?
            .unwrap_or_default();
        let before = lang.clone();
        for (key, hash) in saved.generated.remove(&code).unwrap_or_default() {
            if keep_ftb && key.starts_with("modklin.ftb.") {
                saved
                    .generated
                    .entry(code.clone())
                    .or_default()
                    .insert(key, hash);
                continue;
            }
            if (key.starts_with("modklin.")
                || key.starts_with("item.modklin.")
                || key.starts_with("block.modklin."))
                && lang
                    .get(&key)
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| fingerprint(s.as_bytes()) == hash)
            {
                lang.remove(&key);
            }
        }
        if code == EN || settings.locales.contains(&code) {
            for (key, text) in &entries {
                let value = if text.has_locale(&code) {
                    text.get(&code)
                } else if code == EN
                    && let Some((_, s)) = text.first_non_empty(&order)
                {
                    s
                } else {
                    continue;
                };
                if lang.insert(key.clone(), value.into()).is_some() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                saved
                    .generated
                    .entry(code.clone())
                    .or_default()
                    .insert(key.clone(), fingerprint(value.as_bytes()));
            }
        }
        if before != lang {
            let bytes = if lang.is_empty() {
                vec![]
            } else {
                serde_json::to_vec_pretty(&lang)?
            };
            changes.push((root.join(name), bytes, prior))
        }
    }
    changes.push((root.join(CONFIG), serde_json::to_vec_pretty(&saved)?, old));
    commit(changes)
}

use eframe::egui::{self, TextEdit, Ui};
#[derive(Default)]
pub struct Panel {
    root: Option<PathBuf>,
    settings: Settings,
    code: String,
    pub dirty: bool,
}
impl Panel {
    pub fn merge(&mut self, root: &Path, settings: &Settings) {
        if self.root.as_deref() != Some(root) {
            *self = Self {
                root: Some(root.into()),
                settings: settings.clone(),
                ..Default::default()
            };
            self.settings.generated.clear();
        }
        for code in &settings.locales {
            self.settings.include(code)
        }
    }
    pub fn select(&mut self, code: &str) {
        if self.settings.active_locale != code && valid(code) {
            self.settings.include(code);
            self.settings.active_locale = code.into();
            self.dirty = true;
        }
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &crate::locale::Text,
        root: &Path,
        missing: impl FnOnce(&str) -> usize,
    ) -> Option<Settings> {
        if self.root.as_deref() != Some(root) {
            match Settings::load(root) {
                Ok(mut settings) => {
                    settings.generated.clear();
                    *self = Self {
                        root: Some(root.into()),
                        settings,
                        ..Default::default()
                    };
                }
                Err(e) => {
                    ui.colored_label(egui::Color32::GOLD, e.to_string());
                    return None;
                }
            }
        }
        let [label, count, add] = t.pack_language();
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            self.choices(ui, false);
            ui.menu_button("+", |ui| self.add_menu(ui, add));
            ui.weak(format!("{count} {}", missing(&self.settings.active_locale)));
        });
        Some(self.settings.clone())
    }
    fn choices(&mut self, ui: &mut Ui, reveal: bool) {
        let s = &mut self.settings;
        for code in &s.locales {
            let response =
                crate::ui::mc_theme::choice(ui, &mut s.active_locale, code.clone(), code);
            self.dirty |= response.changed();
            if reveal && *code == s.active_locale {
                response.scroll_to_me(Some(egui::Align::Center));
            }
        }
    }
    fn add_menu(&mut self, ui: &mut Ui, add: &str) {
        let s = &mut self.settings;
        for code in [
            "ru_ru", "en_us", "uk_ua", "de_de", "fr_fr", "es_es", "pt_br", "pl_pl", "zh_cn",
            "ja_jp", "ko_kr", "it_it",
        ] {
            if !s.locales.iter().any(|v| v == code) && ui.button(code).clicked() {
                self.code.clear();
                s.locales.push(code.into());
                s.active_locale = code.into();
                self.dirty = true;
                ui.close();
            }
        }
        ui.add(
            TextEdit::singleline(&mut self.code)
                .hint_text("xx_yy")
                .desired_width(80.),
        );
        self.code.make_ascii_lowercase();
        if ui
            .add_enabled(
                valid(&self.code) && !s.locales.contains(&self.code),
                egui::Button::new(add),
            )
            .clicked()
        {
            s.locales.push(self.code.clone());
            s.active_locale = std::mem::take(&mut self.code);
            self.dirty = true;
            ui.close();
        }
    }
    /// Compact variant for the quest canvas. Keep add and count visible during horizontal scrolling.
    pub fn compact(
        &mut self,
        ui: &mut Ui,
        t: &crate::locale::Text,
        missing: impl FnOnce(&str) -> usize,
    ) -> Settings {
        let [label, count, add] = t.pack_language();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if ui.available_width() > 550. {
                ui.label(label);
            }
            let width = (ui.available_width() - 166.).max(60.);
            let id = ui.id().with("last_locale");
            let reveal = ui.data_mut(|d| {
                let changed =
                    d.get_temp::<String>(id).as_ref() != Some(&self.settings.active_locale);
                if changed {
                    d.insert_temp(id, self.settings.active_locale.clone());
                }
                changed
            });
            egui::ScrollArea::horizontal()
                .id_salt("locales")
                .max_width(width)
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| self.choices(ui, reveal));
                });
            let button = ui
                .add(crate::ui::mc_theme::mc_button("+").emerald())
                .on_hover_text(add);
            egui::Popup::menu(&button)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| self.add_menu(ui, add));
            let n = missing(&self.settings.active_locale);
            ui.label(
                egui::RichText::new(format!("{count} {n}"))
                    .size(13.)
                    .color(if n == 0 {
                        egui::Color32::LIGHT_GREEN
                    } else {
                        crate::ui::mc_theme::GOLD
                    }),
            );
        });
        self.settings.clone()
    }
}
impl Settings {
    pub fn edit(&self, ui: &mut Ui, v: &mut LocalizedText, multi: bool) {
        self.edit_rows(ui, v, if multi { 1 } else { 0 });
    }
    pub fn edit_rows(&self, ui: &mut Ui, v: &mut LocalizedText, rows: usize) {
        let mut text = v.get(&self.active_locale).to_owned();
        let hint = v
            .first_non_empty(&[&self.fallback_locale, EN])
            .map(|(k, s)| format!("[{k}] {s}"))
            .unwrap_or_default();
        ui.push_id((ui.next_auto_id(), &self.active_locale), |ui| {
            let edit = if rows > 0 {
                TextEdit::multiline(&mut text).desired_rows(rows)
            } else {
                TextEdit::singleline(&mut text)
            };
            if ui
                .add(edit.desired_width(f32::INFINITY).hint_text(hint))
                .changed()
            {
                v.set(&self.active_locale, text)
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        astages::{RestrictionKind, StageDef, StageProject},
        viewer_tooltips::{Catalog, Document, TooltipLine, TooltipRule},
    };
    use serde_json::{Value, json};
    fn lang(root: &Path, code: &str) -> io::Result<Value> {
        let bytes = fs::read(root.join(format!("kubejs/assets/modklin/lang/{code}.json")))?;
        assert!(!bytes.starts_with(&[0xef, 0xbb, 0xbf]));
        Ok(serde_json::from_str(std::str::from_utf8(&bytes).unwrap())?)
    }
    #[test]
    fn utf8_fallback_and_cleanup() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut ru = LocalizedText::default();
        ru.set("RU_RU", "Медь".into());
        ru.set(EN, " ".into());
        let mut en = LocalizedText::default();
        en.set(EN, "Iron".into());
        let settings = Settings::default();
        let entries = Entries::from([("modklin.copper".into(), ru), ("modklin.iron".into(), en)]);
        sync_modklin_lang_files(
            root,
            &settings,
            Export {
                extra: entries,
                ..Default::default()
            },
        )?;
        assert_eq!(
            lang(root, EN)?,
            json!({"modklin.copper":"Медь","modklin.iron":"Iron"})
        );
        assert_eq!(lang(root, "ru_ru")?, json!({"modklin.copper":"Медь"}));
        sync_modklin_lang_files(root, &settings, Export::default())?;
        assert_eq!(
            fs::read_dir(root.join("kubejs/assets/modklin/lang"))?.count(),
            0
        );
        Ok(())
    }
    #[test]
    fn legacy_strings_use_pack_language() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        write_file(&root.join(CONFIG), br#"{"active_locale":"uk_ua"}"#)?;
        write_file(&root.join(".modklin/astages.json"),br#"{"stages":[{"id":"gate","note":"","restrictions":[{"hidden_name":"Locked","pickup_message":"Stop"}]}]}"#)?;
        write_file(&root.join(".modklin/viewer_tooltips.json"),br#"{"info":[{"kind":"item","targets":[],"enabled":true,"title":"About","lines":[{"text":"Body","color":"gold","bold":false,"italic":false}]}]}"#)?;
        let stages = StageProject::load(root)?;
        let doc = Document::load(root).unwrap();
        let r = &stages.stages[0].restrictions[0];
        for (v, value) in [
            (r.hidden_name.as_ref().unwrap(), "Locked"),
            (r.pickup_message.as_ref().unwrap(), "Stop"),
            (&doc.info[0].title, "About"),
            (&doc.info[0].lines[0].text, "Body"),
        ] {
            assert_eq!(v.get("uk_ua"), value);
            assert_eq!(v.get(EN), value);
            assert!(!v.has_locale("ru_ru"));
        }
        Ok(())
    }
    #[test]
    fn editors_share_translations() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut viewer = Document::default();
        viewer.tooltips.push(TooltipRule {
            enabled: true,
            targets: vec!["minecraft:stone".into()],
            lines: vec![TooltipLine {
                text: "Stone".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let catalog = Catalog::default();
        viewer.save(root, Default::default(), &catalog)?;
        let mut stages = StageProject {
            stages: vec![StageDef {
                id: "gate".into(),
                ..Default::default()
            }],
        };
        stages.add(0, RestrictionKind::Item);
        let r = &mut stages.stages[0].restrictions[0];
        r.targets.push("minecraft:stone".into());
        r.hidden_name = Some("Locked".into());
        stages.save(root)?;
        let expected = json!({"modklin.tooltip.1.line.1":"Stone","modklin.astages.modklin.gate_1.hidden_name":"Locked"});
        assert_eq!(lang(root, EN)?, expected);
        viewer.save(root, Default::default(), &catalog)?;
        assert_eq!(lang(root, "ru_ru")?, expected);
        StageProject::default().save(root)?;
        assert_eq!(lang(root, EN)?, json!({"modklin.tooltip.1.line.1":"Stone"}));
        Ok(())
    }
}
