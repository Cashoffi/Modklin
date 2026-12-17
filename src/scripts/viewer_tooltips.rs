use crate::pack_lang::{self, Entries, LocalizedText, Settings};
use crate::{
    mc_version_profile::{ModLoader, VersionProfile},
    pack_lang::{fingerprint, read},
    recipe_dump::{Tags, parse},
    recipes::valid_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
};
pub const CONFIG: &str = ".modklin/viewer_tooltips.json";
const VIEWER: &str = "kubejs/client_scripts/modklin-viewer.js";
pub const TIPS: &str = "kubejs/client_scripts/modklin-tooltips.js";
const INDEX: &str = "kubejs/assets/emi/index/stacks/modklin_viewer.json";
#[cfg(test)]
const LANG: &str = "kubejs/assets/modklin/lang/en_us.json";
const PREFIX: &str = "modklin.viewer.info.";
fn page(i: usize) -> String {
    let suffix = if i == 0 {
        String::new()
    } else {
        format!("_{i}")
    };
    format!("kubejs/assets/emi/recipe/additions/modklin_viewer_info{suffix}.json")
}
macro_rules! options {
    ($name:ident, $first:ident $(, $other:ident)*) => {
        #[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            #[default]
            $first,
            $($other),*
        }
        impl $name {
            pub const ALL: &'static [Self] = &[Self::$first, $(Self::$other),*];
        }
    };
}
options!(Kind, Item, Fluid, Category);
options!(Mode, Id, Tag, Mod, Regex);
options!(Modifier, Always, Shift, Alt, Ctrl);
options!(
    McTextColor,
    White,
    Gray,
    DarkGray,
    Gold,
    Yellow,
    Green,
    DarkGreen,
    Aqua,
    DarkAqua,
    Blue,
    Red,
    DarkRed,
    LightPurple,
    DarkPurple
);
impl Kind {
    fn name(self) -> &'static str {
        ["item", "fluid", "category"][self as usize]
    }
}
impl McTextColor {
    pub fn method(self) -> &'static str {
        [
            "white",
            "gray",
            "darkGray",
            "gold",
            "yellow",
            "green",
            "darkGreen",
            "aqua",
            "darkAqua",
            "blue",
            "red",
            "darkRed",
            "lightPurple",
            "darkPurple",
        ][self as usize]
    }
}
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TooltipLine {
    pub text: LocalizedText,
    pub color: McTextColor,
    pub bold: bool,
    pub italic: bool,
}
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct HideEntryRule {
    pub kind: Kind,
    pub target_mode: Mode,
    pub target: String,
    pub completely: bool,
    pub enabled: bool,
    pub note: String,
}
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct InfoPageRule {
    pub kind: Kind,
    pub targets: Vec<String>,
    pub title: LocalizedText,
    pub lines: Vec<TooltipLine>,
    pub enabled: bool,
}
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TooltipRule {
    pub targets: Vec<String>,
    pub modifier: Modifier,
    #[serde(default)]
    pub require_not_pressed: bool,
    pub lines: Vec<TooltipLine>,
    pub clear_existing: bool,
    pub remove_lines: Vec<usize>,
    pub enabled: bool,
}
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    pub hide: Vec<HideEntryRule>,
    pub info: Vec<InfoPageRule>,
    pub tooltips: Vec<TooltipRule>,
}
#[derive(Default)]
pub struct Catalog {
    pub tags: Tags,
    pub fluid_tags: Tags,
    pub fluids: BTreeSet<String>,
    pub items: BTreeSet<String>,
}
impl Catalog {
    pub fn load(root: &Path) -> Self {
        let mut c = Self::default();
        let dir = root.join(".modklin/dump");
        let mut budget = 128 * 1024 * 1024;
        for (file, tags, ids) in [
            ("tags.json", &mut c.tags, &mut c.items),
            ("fluid_tags.json", &mut c.fluid_tags, &mut c.fluids),
        ] {
            if let Ok(data) = parse::<Tags>(&dir.join(file), &mut budget) {
                for (tag, mut members) in data {
                    members.retain(|id| valid_id(id));
                    ids.extend(members.iter().cloned());
                    tags.insert(format!("#{}", tag.trim_start_matches('#')), members);
                }
            }
        }
        #[derive(Deserialize)]
        struct Reg {
            fluids: Value,
        }
        if let Ok(reg) = parse::<Reg>(&dir.join("registries.json"), &mut budget) {
            if let Some(arr) = reg.fluids.as_array() {
                for f in arr {
                    if let Some(id) = f
                        .as_str()
                        .or_else(|| f["id"].as_str())
                        .filter(|s| valid_id(s))
                    {
                        c.fluids.insert(id.into());
                    }
                }
            } else if let Some(map) = reg.fluids.as_object() {
                c.fluids.extend(map.keys().filter(|s| valid_id(s)).cloned());
            }
        }
        c
    }
    fn expand(&self, r: &HideEntryRule) -> Vec<String> {
        let (ids, tags) = if r.kind == Kind::Fluid {
            (&self.fluids, &self.fluid_tags)
        } else {
            (&self.items, &self.tags)
        };
        let s = &r.target;
        match r.target_mode {
            Mode::Id => vec![s.clone()],
            Mode::Tag => tags.get(s).cloned().unwrap_or_default(),
            Mode::Mod => ids
                .iter()
                .filter(|id| id.split(':').next() == s.strip_prefix('@'))
                .cloned()
                .collect(),
            Mode::Regex => {
                let re = regex_automata::meta::Regex::new(&s[1..s.len() - 1]).unwrap();
                ids.iter()
                    .filter(|id| re.is_match(id.as_bytes()))
                    .cloned()
                    .collect()
            }
        }
    }
}
fn mode(s: &str) -> Option<Mode> {
    if valid_id(s) {
        Some(Mode::Id)
    } else if s.strip_prefix('#').is_some_and(valid_id) {
        Some(Mode::Tag)
    } else if let Some(m) = s.strip_prefix('@')
        && valid_id(&format!("{m}:x"))
    {
        Some(Mode::Mod)
    } else if let Some(p) = s.strip_prefix('/').and_then(|s| s.strip_suffix('/'))
        && !p.trim().is_empty()
        && p.len() <= 512
        && !p.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
        && !p.chars().any(char::is_control)
        && regex_automata::meta::Regex::new(p).is_ok()
    {
        let mut escaped = false;
        for ch in p.chars() {
            if !escaped && ch == '/' {
                return None;
            }
            escaped = !escaped && ch == '\\';
        }
        Some(Mode::Regex)
    } else {
        None
    }
}
fn quote(s: &str) -> String {
    format!(
        "'{}'",
        s.chars()
            .map(|c| match c {
                '\\' => "\\\\".into(),
                '\'' => "\\'".into(),
                '\n' => "\\n".into(),
                '\r' => "\\r".into(),
                c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') =>
                    format!("\\u{:04x}", c as u32),
                c => c.to_string(),
            })
            .collect::<String>()
    )
}
fn target(s: &str) -> String {
    if s.starts_with('/') {
        s.into()
    } else {
        quote(s)
    }
}
fn info_key(i: usize) -> String {
    format!("{PREFIX}{}", i + 1)
}
fn tip_key(i: usize) -> String {
    format!("modklin.tooltip.{}", i + 1)
}
fn keyed<'a>(
    base: &'a str,
    lines: &'a [TooltipLine],
) -> impl Iterator<Item = (String, &'a TooltipLine)> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.text.is_empty())
        .map(move |(i, l)| (format!("{base}.line.{}", i + 1), l))
}
fn components(base: &str, lines: &[TooltipLine]) -> Vec<String> {
    keyed(base, lines)
        .map(|(key, l)| {
            format!(
                "Text.translatable('{key}').{}(){}{}",
                l.color.method(),
                if l.bold { ".bold()" } else { "" },
                if l.italic { ".italic()" } else { "" }
            )
        })
        .collect()
}
fn wrap(js: String) -> String {
    if js.is_empty() {
        js
    } else {
        format!("(() => {{\n{js}}})();\n")
    }
}
fn guard(id: &str, event: &str, body: String) -> String {
    if body.is_empty() {
        body
    } else {
        format!("if (Platform.isLoaded('{id}') && typeof {event} !== 'undefined') {{\n{body}}}\n")
    }
}
#[derive(Default)]
pub struct Scripts {
    pub viewer: String,
    pub tips: String,
    pub removed: BTreeSet<String>,
    pub pages: Vec<Value>,
}
#[derive(Debug, PartialEq)]
pub struct Invalid(pub usize, pub usize);
impl Document {
    pub fn load(game: &Path) -> Result<Self, String> {
        pack_lang::decode(game, CONFIG).map_err(|e| e.to_string())
    }
    pub fn entries(&self) -> Entries {
        let mut out = Entries::new();
        for (i, r) in self.info.iter().enumerate().filter(|(_, r)| r.enabled) {
            let base = info_key(i);
            if !r.title.is_empty() {
                out.insert(format!("{base}.title"), r.title.clone());
            }
            out.extend(keyed(&base, &r.lines).map(|(k, l)| (k, l.text.clone())));
        }
        for (i, r) in self.tooltips.iter().enumerate().filter(|(_, r)| r.enabled) {
            out.extend(keyed(&tip_key(i), &r.lines).map(|(k, l)| (k, l.text.clone())));
        }
        out
    }
    pub fn needs_fluid_dump(&self, p: VersionProfile, c: &Catalog) -> bool {
        !p.ct()
            && p.version == crate::mc_version_profile::McVersion(1, 20, 1)
            && self.hide.iter().any(|r| {
                r.enabled
                    && r.kind == Kind::Fluid
                    && match r.target_mode {
                        Mode::Id => false,
                        Mode::Tag => c.fluid_tags.is_empty(),
                        _ => c.fluids.is_empty(),
                    }
            })
    }
    pub fn generate(&self, p: VersionProfile, c: &Catalog) -> Result<Scripts, Invalid> {
        if p.disabled() {
            return Ok(Scripts::default());
        }
        if p.ct() {
            return self.zen(p, c);
        }
        let legacy = matches!(p.kube, Some(5 | 6));
        let mut out = Scripts::default();
        let mut modern = String::new();
        let mut jei = String::new();
        let mut rei = String::new();
        let mut categories = vec![];
        for (i, r) in self.hide.iter().enumerate().filter(|(_, r)| r.enabled) {
            if mode(&r.target) != Some(r.target_mode)
                || r.kind == Kind::Category && r.target_mode != Mode::Id
            {
                return Err(Invalid(0, i));
            }
            if r.kind == Kind::Category {
                categories.push(quote(&r.target));
                continue;
            }
            let k = r.kind.name();
            let arg = if r.kind == Kind::Fluid {
                quote(&r.target)
            } else {
                target(&r.target)
            };
            if legacy {
                let ids = c.expand(r);
                if ids.is_empty() && r.kind == Kind::Fluid {
                    return Err(Invalid(0, i));
                }
                for id in ids {
                    out.removed.insert(format!("{k}:{id}"));
                    if r.kind == Kind::Fluid {
                        jei += &format!(
                            "JEIEvents.hideFluids(event => {{ event.hide(Fluid.of('{id}')) }})\n"
                        );
                        rei += &format!(
                            "REIEvents.hide('minecraft:fluid', event => {{ event.hide(Fluid.of('{id}')) }})\n"
                        );
                    }
                }
                if r.kind == Kind::Item {
                    jei += &format!("JEIEvents.hideItems(event => {{ event.hide({arg}) }})\n");
                    rei += &format!(
                        "REIEvents.hide('minecraft:item', event => {{ event.hide({arg}) }})\n"
                    );
                }
            } else {
                let suffix = if r.completely { "Completely" } else { "" };
                modern += &format!(
                    "RecipeViewerEvents.removeEntries{suffix}('{k}', event => {{ event.remove({arg}) }})\n"
                );
            }
        }
        if !categories.is_empty() {
            modern += &format!(
                "RecipeViewerEvents.removeCategories(event => {{ event.remove([{}]) }})\n",
                categories.join(", ")
            );
            for id in categories {
                jei += &format!("JEIEvents.removeCategories(event => {{ event.remove({id}) }})\n");
                rei += &format!("REIEvents.removeCategories(event => {{ event.remove({id}) }})\n");
            }
        }
        for (i, r) in self.info.iter().enumerate().filter(|(_, r)| r.enabled) {
            if r.kind == Kind::Category
                || r.targets.is_empty()
                || r.lines.iter().all(|l| l.text.is_empty())
                || legacy && p.capabilities.supports_rei && r.title.is_empty()
                || r.targets.iter().any(|s| {
                    !valid_id(s)
                        && !(r.kind == Kind::Item && s.strip_prefix('#').is_some_and(valid_id))
                })
            {
                return Err(Invalid(1, i));
            }
            let k = r.kind.name();
            let base = info_key(i);
            let title = format!("Text.translatable('{base}.title')");
            let mut parts = components(&base, &r.lines);
            if !legacy && !r.title.is_empty() {
                parts.insert(0, title.clone())
            }
            let text = if p.legacy_js() {
                keyed(&base, &r.lines)
                    .map(|(k, _)| {
                        if p.kubejs == crate::mc_version_profile::KubeJsDialect::Legacy16 {
                            quote(&k)
                        } else {
                            format!("Text.translate('{k}')")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                parts.join(", ")
            };
            let mut stacks = BTreeSet::new();
            for s in &r.targets {
                let arg = quote(s);
                if legacy {
                    let (method, arg) = if r.kind == Kind::Fluid {
                        ("addFluid", format!("Fluid.of({arg})"))
                    } else {
                        ("addItem", arg)
                    };
                    jei += &format!(
                        "JEIEvents.information(event => {{ event.{method}({arg}, [{text}]) }})\n"
                    );
                    rei += &format!(
                        "REIEvents.information(event => {{ event.{method}({arg}, {}, [{text}]) }})\n",
                        title
                    );
                    if s.starts_with('#') {
                        if let Some(ids) = c.tags.get(s) {
                            stacks.extend(ids.iter().map(|id| format!("item:{id}")));
                        }
                    } else {
                        stacks.insert(format!("{k}:{s}"));
                    }
                } else {
                    modern += &format!(
                        "RecipeViewerEvents.addInformation('{k}', event => {{ event.add({arg}, [{text}]) }})\n"
                    );
                }
            }
            if !stacks.is_empty() {
                let keys = std::iter::once(format!("{base}.title"))
                    .chain(keyed(&base, &r.lines).map(|(k, _)| k))
                    .collect::<Vec<_>>();
                out.pages
                    .push(json!({"type":"emi:info","stacks":stacks,"text":keys}));
            }
        }
        out.viewer = wrap(if legacy {
            if p.legacy_js() {
                let mut events = String::new();
                if p.capabilities.supports_jei {
                    events += &jei
                        .replace("JEIEvents.hideItems(", "onEvent('jei.hide.items', ")
                        .replace("JEIEvents.information(", "onEvent('jei.information', ")
                }
                if p.capabilities.supports_rei {
                    events += &rei
                        .replace(
                            "REIEvents.hide('minecraft:item',",
                            "onEvent('rei.hide.items',",
                        )
                        .replace("REIEvents.information(", "onEvent('rei.information', ")
                }
                out.pages.clear();
                out.removed.clear();
                events
                    .lines()
                    .filter(|s| s.starts_with("onEvent"))
                    .map(|s| format!("{s}\n"))
                    .collect()
            } else {
                let mut body = guard("roughlyenoughitems", "REIEvents", rei);
                if p.loader == ModLoader::Forge {
                    body += &guard("jei", "JEIEvents", jei)
                }
                body
            }
        } else {
            modern
        });
        let mut body = String::new();
        for (i, r) in self.tooltips.iter().enumerate().filter(|(_, r)| r.enabled) {
            if r.targets.is_empty()
                || r.targets.iter().any(|id| mode(id).is_none())
                || r.lines.iter().all(|l| l.text.is_empty())
                    && !r.clear_existing
                    && r.remove_lines.is_empty()
                || r.remove_lines.iter().any(|i| *i > i32::MAX as usize)
            {
                return Err(Invalid(2, i));
            }
            let lines = components(&tip_key(i), &r.lines);
            let text = lines.join(", ");
            let key = ["", "shift", "alt", "ctrl"][r.modifier as usize];
            let req = if key.is_empty() {
                String::new()
            } else {
                format!("{{ {key}: {} }}, ", !r.require_not_pressed)
            };
            let mut remove = r.remove_lines.clone();
            remove.sort_unstable();
            remove.dedup();
            remove.reverse();
            let edit = r.clear_existing || !remove.is_empty();
            let targets = r.targets.iter().map(|id| target(id)).collect::<Vec<_>>();
            let arg = if targets.len() == 1 {
                targets[0].clone()
            } else {
                format!("[{}]", targets.join(", "))
            };
            if legacy && (edit || !key.is_empty()) {
                body += &format!("  event.addAdvanced({arg}, (stack, advanced, text) => {{\n");
                if !key.is_empty() {
                    let test = ["", "isShift", "isAlt", "isCtrl"][r.modifier as usize];
                    let neg = if r.require_not_pressed { "!" } else { "" };
                    body += &format!("    if ({neg}event.{test}()) {{\n");
                }
                if r.clear_existing {
                    body += "      text.clear()\n"
                } else {
                    for n in remove {
                        body += &format!("      if (text.size() > {n}) text.remove({n})\n")
                    }
                }
                for line in lines {
                    body += &format!("      text.add({line})\n")
                }
                if !key.is_empty() {
                    body += "    }\n"
                }
                body += "  })\n";
            } else if edit {
                body += &format!("  event.modify({arg}, {req}tip => {{\n");
                if r.clear_existing {
                    body += "    tip.clear()\n"
                } else {
                    for n in remove {
                        body += &format!("    tip.removeLine({n})\n")
                    }
                }
                if !lines.is_empty() {
                    body += &format!("    tip.add([{text}])\n")
                }
                body += "  })\n";
            } else {
                body += &format!("  event.add({arg}, {req}[{text}])\n")
            }
        }
        if !body.is_empty() {
            let method = if legacy { "tooltip" } else { "modifyTooltips" };
            out.tips = wrap(format!("ItemEvents.{method}(event => {{\n{body}}})\n"))
        }
        if p.legacy_js() {
            out.tips = out
                .tips
                .replace("ItemEvents.tooltip(", "onEvent('item.tooltip', ")
                .replace("Text.translatable(", "Text.translate(");
            out.viewer = out.viewer.replace("Text.translatable(", "Text.translate(")
        }
        Ok(out)
    }
    fn zen(&self, p: VersionProfile, c: &Catalog) -> Result<Scripts, Invalid> {
        use crate::{
            crafttweaker_gen::{jei, stack},
            mc_version_profile::CraftTweakerDialect::*,
        };
        let mut out = Scripts::default();
        let old = p.crafttweaker == Ct4Legacy;
        let (import, method) = match p.crafttweaker {
            Ct4Legacy => ("", "game.localize"),
            Ct7_16 => (
                "import crafttweaker.api.util.text.MCTextComponent;\n",
                "MCTextComponent.createTranslationTextComponent",
            ),
            Ct9_18 => (
                "import crafttweaker.api.text.TranslatableComponent;\n",
                "new TranslatableComponent",
            ),
            _ => (
                "import crafttweaker.api.text.Component;\n",
                "Component.translatable",
            ),
        };
        let tr = |k: &str| format!("{method}(\"{k}\")");
        for (i, r) in self.tooltips.iter().enumerate().filter(|(_, r)| r.enabled) {
            for target in &r.targets {
                let m = mode(target).ok_or(Invalid(2, i))?;
                for id in c.expand(&HideEntryRule {
                    target: target.clone(),
                    target_mode: m,
                    ..Default::default()
                }) {
                    let item = stack(&id, old).ok_or(Invalid(2, i))?;
                    for (key, _) in keyed(&tip_key(i), &r.lines) {
                        let text = tr(&key);
                        if old {
                            let add = if r.modifier == Modifier::Shift {
                                "addShiftTooltip"
                            } else {
                                "addAdvancedTooltip"
                            };
                            out.tips +=
                                &format!("{item}.{add}(function(stack) {{ return {text}; }});\n")
                        } else {
                            let add = if r.modifier == Modifier::Shift {
                                "addShiftTooltip"
                            } else {
                                "addTooltip"
                            };
                            out.tips += &format!("{item}.{add}({text});\n")
                        }
                    }
                }
            }
        }
        if !out.tips.is_empty() {
            out.tips.insert_str(0, import)
        }
        if !p.capabilities.supports_jei {
            return Ok(out);
        }
        let (header, api) = jei(p);
        for (i, r) in self.hide.iter().enumerate().filter(|(_, r)| r.enabled) {
            if mode(&r.target) != Some(r.target_mode) {
                return Err(Invalid(0, i));
            }
            if r.kind == Kind::Category {
                if !valid_id(&r.target) {
                    return Err(Invalid(0, i));
                }
                let category = if old {
                    format!("\"{}\"", r.target)
                } else {
                    format!("<resource:{}>", r.target)
                };
                out.viewer += &format!("{api}.hideCategory({category});\n");
                continue;
            }
            for id in c.expand(r) {
                let arg = if r.kind == Kind::Fluid && !old && valid_id(&id) {
                    format!("<fluid:{id}>")
                } else {
                    stack(&id, old).ok_or(Invalid(0, i))?
                };
                let hide = if !old {
                    "hideIngredient"
                } else if r.completely {
                    "removeAndHide"
                } else {
                    "hide"
                };
                out.viewer += &format!("{api}.{hide}({arg});\n")
            }
        }
        for (i, r) in self.info.iter().enumerate().filter(|(_, r)| r.enabled) {
            let base = info_key(i);
            let mut lines = vec![];
            if !r.title.is_empty() {
                lines.push(tr(&format!("{base}.title")))
            }
            lines.extend(keyed(&base, &r.lines).map(|(k, _)| tr(&k)));
            if lines.is_empty() {
                return Err(Invalid(1, i));
            }
            let add = if api == "Jei" {
                "addIngredientInformation"
            } else {
                "addDescription"
            };
            for target in &r.targets {
                for id in c.expand(&HideEntryRule {
                    target: target.clone(),
                    target_mode: mode(target).ok_or(Invalid(1, i))?,
                    kind: r.kind,
                    ..Default::default()
                }) {
                    let arg = if r.kind == Kind::Fluid && !old && valid_id(&id) {
                        format!("<fluid:{id}>")
                    } else {
                        stack(&id, old).ok_or(Invalid(1, i))?
                    };
                    out.viewer += &format!("{api}.{add}({arg}, [{}]);\n", lines.join(", "))
                }
            }
        }
        if !out.viewer.is_empty() {
            out.viewer.insert_str(0, header);
            if out.viewer.contains(method) {
                out.viewer.insert_str(0, import)
            }
        }
        Ok(out)
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Generated {
    files: BTreeMap<String, u64>,
    #[serde(default)]
    translations: BTreeMap<String, u64>,
    #[serde(default)]
    pages: usize,
}
impl Document {
    #[cfg(test)]
    pub fn save(&self, game: &Path, p: VersionProfile, c: &Catalog) -> io::Result<()> {
        self.save_with(&Settings::load(game)?, game, p, c)
    }
    pub fn save_with(
        &self,
        settings: &Settings,
        game: &Path,
        p: VersionProfile,
        c: &Catalog,
    ) -> io::Result<()> {
        if p.disabled() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let out = self
            .generate(p, c)
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut files = BTreeMap::<String, Vec<u8>>::new();
        let old = read(game, CONFIG)?;
        #[derive(Deserialize, Default)]
        struct Saved {
            #[serde(default)]
            generated: Generated,
        }
        let previous: Saved = old
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()?
            .unwrap_or_default();
        let previous = previous.generated;
        let mut generated = Generated::default();
        let migrating;
        if p.ct() {
            migrating = false;
            files.insert("scripts/modklin/jei.zs".into(), out.viewer.into_bytes());
            files.insert("scripts/modklin/tooltips.zs".into(), out.tips.into_bytes());
        } else {
            let old_tips = read(game, TIPS)?;
            if let Some(raw) = old_tips {
                if crate::tooltips::is_legacy_notes(&raw) {
                    if read(game, crate::tooltips::SCRIPT_REL)?.is_some() {
                        return Err(io::ErrorKind::AlreadyExists.into());
                    }
                    files.insert(crate::tooltips::SCRIPT_REL.into(), raw);
                }
            }
            migrating = files.contains_key(crate::tooltips::SCRIPT_REL);
            files.insert(VIEWER.into(), out.viewer.into_bytes());
            files.insert(TIPS.into(), out.tips.into_bytes());
            if !out.removed.is_empty() || previous.files.contains_key(INDEX) {
                files.insert(
                    INDEX.into(),
                    if out.removed.is_empty() {
                        vec![]
                    } else {
                        serde_json::to_vec_pretty(&json!({"removed":out.removed}))?
                    },
                );
            }
            for i in 0..previous
                .pages
                .max(previous.translations.len())
                .max(out.pages.len())
            {
                files.insert(
                    page(i),
                    out.pages
                        .get(i)
                        .map(serde_json::to_vec_pretty)
                        .transpose()?
                        .unwrap_or_default(),
                );
            }
            generated.pages = out.pages.len();
        }
        for (name, hash) in &previous.files {
            if !files.contains_key(name) {
                generated.files.insert(name.clone(), *hash);
            }
        }
        let mut changes = vec![];
        for (name, bytes) in files {
            let prior = read(game, &name)?;
            if name != crate::tooltips::SCRIPT_REL {
                if let Some(raw) = &prior
                    && !(migrating && name == TIPS)
                    && previous.files.get(&name) != Some(&fingerprint(raw))
                {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                if !bytes.is_empty() {
                    generated.files.insert(name.clone(), fingerprint(&bytes));
                }
            }
            if prior.as_deref().unwrap_or_default() == bytes {
                continue;
            }
            if bytes.len() > 16 * 1024 * 1024 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            changes.push((game.join(name), bytes, prior));
        }
        let mut config = serde_json::to_value(self)?;
        config["generated"] = serde_json::to_value(generated)?;
        let data = serde_json::to_vec_pretty(&config)?;
        if data.len() > 16 * 1024 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        changes.push((game.join(CONFIG), data, old));
        pack_lang::sync_modklin_lang_files(
            game,
            settings,
            pack_lang::Export {
                profile: Some(p),
                viewer: Some(self.entries()),
                changes,
                legacy_en: previous
                    .translations
                    .into_iter()
                    .filter(|(k, _)| {
                        k.strip_prefix(PREFIX)
                            .is_some_and(|suffix| suffix.parse::<usize>().is_ok())
                    })
                    .collect(),
                ..Default::default()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loot_rules::write_file;
    use std::fs;
    fn sample() -> Document {
        let line = TooltipLine {
            text: "It's \\ gold".into(),
            color: McTextColor::Gold,
            ..Default::default()
        };
        Document {
            hide: [
                (Kind::Item, "minecraft:dirt"),
                (Kind::Item, "@demo"),
                (Kind::Fluid, "minecraft:water"),
                (Kind::Fluid, "minecraft:lava"),
                (Kind::Category, "emi:crafting"),
                (Kind::Category, "emi:smelting"),
            ]
            .into_iter()
            .map(|(kind, id)| HideEntryRule {
                kind,
                target_mode: mode(id).unwrap(),
                target: id.into(),
                enabled: true,
                completely: id == "@demo",
                ..Default::default()
            })
            .collect(),
            info: vec![InfoPageRule {
                kind: Kind::Item,
                title: "About".into(),
                targets: vec!["minecraft:dirt".into()],
                lines: vec![line.clone()],
                enabled: true,
            }],
            tooltips: vec![TooltipRule {
                modifier: Modifier::Shift,
                targets: vec!["#c:ingots/steel".into()],
                lines: vec![line],
                enabled: true,
                ..Default::default()
            }],
        }
    }
    #[test]
    fn modern_and_empty_filters() {
        let mut d = sample();
        let c = Catalog::default();
        for version in ["1.21.1", "26.1.2"] {
            let s = d
                .generate(VersionProfile::detect(Some(version), Some("NeoForge")), &c)
                .unwrap();
            assert!(s.viewer.starts_with("(() => {") && s.viewer.ends_with("})();\n"));
            for fragment in [
                "RecipeViewerEvents.removeEntries('item'",
                "removeEntriesCompletely('item'",
                "removeCategories(event => { event.remove(['emi:crafting', 'emi:smelting'])",
                "addInformation('item'",
                "event.remove('minecraft:water')",
                "event.remove('minecraft:lava')",
            ] {
                assert!(s.viewer.contains(fragment), "{fragment}")
            }
            assert!(!s.viewer.contains("hideItems"));
            assert!(s.viewer.contains("[Text.translatable('modklin.viewer.info.1.title'), Text.translatable('modklin.viewer.info.1.line.1').gold()]"));
            assert!(
                s.tips.contains("ItemEvents.modifyTooltips")
                    && s.tips.contains(
                        "{ shift: true }, [Text.translatable('modklin.tooltip.1.line.1').gold()]"
                    )
            );
        }
        let t = &mut d.tooltips[0];
        t.require_not_pressed = true;
        t.remove_lines = vec![0, 3, 3];
        t.lines[0].bold = true;
        t.lines[0].italic = true;
        let js = d.generate(Default::default(), &c).unwrap().tips;
        assert!(
            js.contains("{ shift: false }, tip =>")
                && js.contains(".bold().italic()")
                && js.find("removeLine(3)") < js.find("removeLine(0)")
        );
        for targets in [
            vec![],
            vec!["".into()],
            vec![" ".into()],
            vec!["//".into()],
            vec!["/foo/); bad(); //".into()],
            vec!["minecraft:dirt".into(), "#".into()],
        ] {
            d.tooltips[0].targets = targets;
            assert!(matches!(
                d.generate(Default::default(), &c),
                Err(Invalid(2, 0))
            ));
        }
        d.tooltips[0].enabled = false;
        assert!(d.generate(Default::default(), &c).unwrap().tips.is_empty());
    }
    #[test]
    fn legacy_export_and_roundtrip() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let d = sample();
        let c = Catalog::default();
        write_file(&root.join(LANG), br#"{"other.key":"other"}"#)?;
        let p = VersionProfile::detect(Some("1.20.1"), Some("Forge"));
        let s = d.generate(p, &c).unwrap();
        for f in [
            "JEIEvents.hideItems",
            "JEIEvents.hideFluids",
            "Fluid.of('minecraft:water')",
            "REIEvents.hide('minecraft:item'",
            "REIEvents.hide('minecraft:fluid'",
            "event.addItem('minecraft:dirt', Text.translatable('modklin.viewer.info.1.title'),",
        ] {
            assert!(s.viewer.contains(f), "{f}")
        }
        assert!(
            s.tips.contains("ItemEvents.tooltip")
                && s.tips.contains("event.addAdvanced")
                && s.tips.contains("if (event.isShift())")
        );
        let fabric = d
            .generate(VersionProfile::detect(Some("1.20.1"), Some("Fabric")), &c)
            .unwrap();
        assert!(!fabric.viewer.contains("JEIEvents") && fabric.viewer.contains("REIEvents"));
        d.save(root, p, &c)?;
        assert_eq!(Document::load(root).unwrap(), d);
        assert!(fs::read_to_string(root.join(INDEX))?.contains("fluid:minecraft:water"));
        assert_eq!(
            s.pages[0]["text"],
            json!([
                "modklin.viewer.info.1.title",
                "modklin.viewer.info.1.line.1"
            ])
        );
        assert!(fs::read_to_string(root.join(LANG))?.contains(PREFIX));
        Document::default().save(root, p, &c)?;
        for name in [VIEWER, TIPS, INDEX, &page(0)] {
            assert!(!root.join(name).exists())
        }
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(root.join(LANG))?)?,
            json!({"other.key":"other"})
        );
        Ok(())
    }
    #[test]
    fn fluid_filters_and_manual_changes() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path();
        write_file(
            &game.join(".modklin/dump/registries.json"),
            br#"{"fluids":["demo:oil",{"id":"demo:water"}]}"#,
        )?;
        let catalog = Catalog::load(game);
        let mut d = sample();
        d.hide.push(HideEntryRule {
            kind: Kind::Fluid,
            target_mode: Mode::Regex,
            target: "/^demo:.*$/".into(),
            enabled: true,
            ..Default::default()
        });
        assert!(
            d.generate(Default::default(), &catalog)
                .unwrap()
                .viewer
                .contains("event.remove('/^demo:.*$/')")
        );
        let p = VersionProfile::detect(Some("1.20.1"), Some("Forge"));
        assert!(d.needs_fluid_dump(p, &Catalog::default()));
        assert!(!d.needs_fluid_dump(p, &catalog));
        assert!(!d.needs_fluid_dump(
            VersionProfile::detect(Some("1.21.1"), None),
            &Catalog::default()
        ));
        assert!(!sample().needs_fluid_dump(p, &Catalog::default()));
        let js = d.generate(p, &catalog).unwrap();
        assert!(js.removed.contains("fluid:demo:water") && js.removed.contains("fluid:demo:oil"));
        d.save(game, p, &catalog)?;
        write_file(&game.join(VIEWER), b"manual edit")?;
        assert!(Document::default().save(game, p, &catalog).is_err());
        assert_eq!(fs::read(game.join(VIEWER))?, b"manual edit");
        assert_eq!(Document::load(game).unwrap(), d);
        Ok(())
    }
    #[test]
    fn preserve_gameplay_notes_and_foreign_files() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let old = r#"// Generated by Modklin
var MODKLIN_NOTES = [{"id":"demo:test","tooltip":["old"],"info":[]}];
// Preserve the original script verbatim.
"#;
        write_file(&root.join(TIPS), b"other code")?;
        let d = sample();
        assert!(
            d.save(root, Default::default(), &Catalog::default())
                .is_err()
        );
        assert_eq!(fs::read(root.join(TIPS))?, b"other code");
        write_file(&root.join(TIPS), old.as_bytes())?;
        assert_eq!(fs::read_to_string(root.join(TIPS))?, old);
        d.save(root, Default::default(), &Catalog::default())?;
        assert_eq!(
            fs::read_to_string(root.join(crate::tooltips::SCRIPT_REL))?,
            old
        );
        assert!(fs::read_to_string(root.join(TIPS))?.contains("modifyTooltips"));
        Ok(())
    }

    #[test]
    fn language_pack_and_viewers() -> io::Result<()> {
        use crate::mc_version_profile::{ModLoader::*, ScriptBackend::*, parse_version};
        let mut doc = sample();
        doc.hide.retain(|r| r.kind != Kind::Fluid);
        doc.tooltips[0].targets = vec!["demo:test".into()];
        doc.tooltips[0].lines[0].text.set("ru_ru", "Привет".into());
        let c = Catalog::default();
        for (v, format, translation) in [
            ("1.12.2", 3, "game.localize"),
            (
                "1.16.5",
                6,
                "MCTextComponent.createTranslationTextComponent",
            ),
            ("1.18.2", 8, "new TranslatableComponent"),
            ("1.19.2", 9, "Component.translatable"),
            ("1.20.1", 15, "Component.translatable"),
            ("1.21.1", 34, "Component.translatable"),
        ] {
            let version = parse_version(v).unwrap();
            let p = VersionProfile::new(
                version,
                if format == 34 { NeoForge } else { Forge },
                Some(CraftTweaker),
            );
            let tmp = tempfile::tempdir()?;
            let root = tmp.path();
            doc.save(root, p, &c)?;
            doc.save(root, p, &c)?;
            assert!(!root.join("kubejs").exists());
            let zs = fs::read_to_string(root.join("scripts/modklin/tooltips.zs"))?;
            assert!(zs.contains(translation) && !zs.starts_with('\u{feff}'));
            let jei = fs::read_to_string(root.join("scripts/modklin/jei.zs"))?;
            assert!(jei.contains(if format == 3 {
                "mods.jei.JEI.hide("
            } else if format <= 8 {
                "JEI.hideIngredient"
            } else {
                "Jei.hideIngredient"
            }));
            let pack = root.join("resourcepacks/modklin_lang");
            let meta: Value = serde_json::from_slice(&fs::read(pack.join("pack.mcmeta"))?)?;
            assert_eq!(meta["pack"]["pack_format"], format);
            for code in ["en_us", "ru_ru"] {
                let ext = if format == 3 { "lang" } else { "json" };
                let s = fs::read_to_string(pack.join(format!("assets/modklin/lang/{code}.{ext}")))?;
                assert!(s.contains(if code == "ru_ru" {
                    "Привет"
                } else {
                    "gold"
                }));
                if format == 3 {
                    assert!(s.contains('=') && !s.starts_with('\u{feff}'))
                } else {
                    serde_json::from_str::<Value>(&s)?;
                }
            }
            for l in [Forge, Fabric] {
                let js = VersionProfile::new(version, l, Some(KubeJS));
                if js.legacy_js() {
                    let out = doc.generate(js, &c).unwrap();
                    assert!(
                        out.tips.contains("onEvent('item.tooltip'")
                            && out.tips.contains("Text.translate(")
                    );
                    assert_eq!(out.viewer.contains("onEvent('jei.information'"), l == Forge);
                    assert_eq!(
                        out.viewer.contains("onEvent('rei.hide.items'"),
                        format == 8 || l == Fabric
                    );
                    assert_eq!(out.viewer.contains("[Text.translate("), format == 8);
                }
            }
        }
        Ok(())
    }
}
