use crate::{
    config_files,
    mc_version_profile::{Format, VersionProfile},
    recipe_ir::{Ingredient, UniversalRecipe},
    recipes::*,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io, path::Path};

use crate::recipe_patch::{RecipePatch, RecipePatchset};
pub trait RecipeExporter {
    fn export(&self, changes: &RecipePatchset<'_>) -> Result<String, Error>;
}
#[derive(Default)]
pub struct KubeJsCoreExporter(VersionProfile);
impl RecipeExporter for KubeJsCoreExporter {
    fn export(&self, changes: &RecipePatchset<'_>) -> Result<String, Error> {
        let mut lines = Vec::new();
        for change in changes {
            let (id, remove, draft) = match *change {
                RecipePatch::Remove { id } => (Some(id), true, None),
                RecipePatch::Replace {
                    original_id,
                    recipe,
                } => (Some(original_id), true, Some(recipe)),
                RecipePatch::Add { id, recipe } => (id, false, Some(recipe)),
            };
            if let Some(id) = id {
                if !crate::recipe_dump::exact_id(id) {
                    return Err(Error::Id);
                }
                if remove {
                    lines.push(format!("  event.remove({{ id: {} }})", json!(id)));
                }
            }
            if let Some(draft) = draft {
                let mut line = core_recipe(draft, self.0)?;
                if let Some(id) = id {
                    line.push_str(&format!(".id({})", json!(id)));
                }
                lines.push(line);
            }
        }
        Ok(lines.join("\n"))
    }
}
pub fn core_fragment(draft: &Draft) -> Result<String, Error> {
    KubeJsCoreExporter::default().export(&vec![RecipePatch::from_draft(draft)])
}
fn core_recipe(draft: &Draft, profile: VersionProfile) -> Result<String, Error> {
    let args = if draft.kind == Kind::Custom {
        let value: Value = serde_json::from_str(&draft.custom).map_err(|_| Error::Custom)?;
        if !value
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|s| valid_id(&crate::recipe_ir::normalize(s)))
        {
            return Err(Error::Custom);
        }
        if let Some(error) = crate::recipe_patch::missing_assembly_field(&value) {
            return Err(error);
        }
        // JSON.parse preserves literal keys such as "__proto__" in the template.
        format!("JSON.parse({})", json!(value.to_string()))
    } else {
        let output = draft
            .output
            .as_deref()
            .filter(|id| valid_id(id))
            .ok_or(Error::Output)?;
        if !(1..=64).contains(&draft.count) {
            return Err(Error::Output);
        }
        let output = json!(if draft.count == 1 {
            output.to_owned()
        } else {
            format!("{}x {output}", draft.count)
        });
        let inputs = draft.inputs();
        let ingredients: Vec<_> = inputs.iter().filter_map(Option::as_deref).collect();
        if ingredients.is_empty()
            || ingredients
                .iter()
                .any(|id| !valid_id(id.strip_prefix('#').unwrap_or(id)))
        {
            return Err(Error::Ingredient);
        }
        match draft.kind {
            Kind::Shaped => {
                let (pattern, keys) = shaped(inputs);
                format!("{output}, {}, {keys}", json!(pattern))
            }
            Kind::Shapeless => format!("{output}, {}", json!(ingredients)),
            Kind::Smithing => {
                if ingredients.len() != if profile.smithing_has_template { 3 } else { 2 } {
                    return Err(Error::Ingredient);
                }
                format!(
                    "{output}, {}",
                    ingredients
                        .iter()
                        .map(|s| json!(s).to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            kind if kind.cooking()
                && (draft.ticks == 0 || !draft.experience.is_finite() || draft.experience < 0.) =>
            {
                return Err(Error::Cooking);
            }
            _ => {
                let raw = draft.template_json(profile).ok_or(Error::Unsupported)?;
                let value: Value = serde_json::from_str(&raw).map_err(|_| Error::Custom)?;
                return Ok(format!(
                    "  event.custom(JSON.parse({}))",
                    json!(value.to_string())
                ));
            }
        }
    };

    Ok(format!("  event.{}({args})", draft.kind.method()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RecipeExportBackend {
    #[default]
    KubeJsV7,
    KubeJsV6,
    KubeJsLegacy,
    CraftTweaker,
    DatapackOnly,
}
use RecipeExportBackend::*;
impl RecipeExportBackend {
    pub fn detect(p: VersionProfile, kube: bool, ct: bool) -> Self {
        if p.disabled() {
            return DatapackOnly;
        }
        if p.ct() || !kube && ct && p.capabilities.supports_crafttweaker {
            return CraftTweaker;
        }
        match p.kube {
            Some(7) => KubeJsV7,
            Some(6) => KubeJsV6,
            Some(5) => KubeJsLegacy,
            _ if p.capabilities.supports_crafttweaker => CraftTweaker,
            _ => DatapackOnly,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            KubeJsV7 => "KubeJS 1.21+",
            KubeJsV6 => "KubeJS 1.19.2–1.20.4",
            KubeJsLegacy => "KubeJS 1.16.5–1.18.2",
            CraftTweaker => "CraftTweaker",
            DatapackOnly => "DatapackOnly",
        }
    }
    fn wrap(self, body: String) -> String {
        match self {
            CraftTweaker => body,
            KubeJsLegacy => format!("onEvent('recipes', event => {{\n{body}\n}})\n"),
            _ => format!("ServerEvents.recipes(event => {{\n{body}\n}})\n"),
        }
    }
    pub fn preview(self, d: &Draft, p: VersionProfile, id: &str) -> Result<String, Error> {
        if self == DatapackOnly || p.disabled() {
            return Err(Error::Unsupported);
        }
        if self == CraftTweaker {
            return zen(d, p, id);
        }

        let fragment = KubeJsCoreExporter(p).export(&vec![RecipePatch::from_draft(d)])?;
        Ok(self.wrap(fragment))
    }
    pub fn entry_fragment(self, e: &CustomRecipeEntry, p: VersionProfile) -> Option<String> {
        self.render(&[e], p).ok()
    }

    fn render(self, entries: &[&CustomRecipeEntry], p: VersionProfile) -> Result<String, Error> {
        if self == DatapackOnly || p.disabled() {
            return Err(Error::Unsupported);
        }
        if self == CraftTweaker {
            return entries
                .iter()
                .map(|e| match e.kind {
                    CustomRecipeKind::Remove => {
                        remove(e.remove_filter.as_ref().ok_or(Error::Id)?, p)
                            .ok_or(Error::Unsupported)
                    }
                    CustomRecipeKind::Add => zen(
                        &e.payload.as_ref().ok_or(Error::Custom)?.to_draft(),
                        p,
                        &e.id,
                    ),
                })
                .collect::<Result<Vec<_>, _>>()
                .map(|lines| lines.join("\n"));
        }
        let drafts: Vec<_> = entries
            .iter()
            .map(|e| e.payload.as_ref().map(RecipePayload::to_draft))
            .collect();
        let exporter = KubeJsCoreExporter(p);
        let mut changes = RecipePatchset::new();
        let mut lines = Vec::new();
        for (entry, draft) in entries.iter().zip(&drafts) {
            match entry.kind {
                CustomRecipeKind::Remove => changes.push(RecipePatch::Remove {
                    id: entry
                        .remove_filter
                        .as_ref()
                        .and_then(RemoveFilter::exact_id)
                        .ok_or(Error::Id)?,
                }),
                CustomRecipeKind::Add => {
                    if let Some(draft) = draft {
                        changes.push(RecipePatch::from_draft(draft));
                    } else if !entry.kubejs_fragment.is_empty() {
                        // Pre-payload projects may contain only a saved script fragment.
                        if !changes.is_empty() {
                            lines.push(exporter.export(&changes)?);
                            changes.clear();
                        }
                        lines.push(entry.kubejs_fragment.clone());
                    } else {
                        return Err(Error::Custom);
                    }
                }
            }
        }
        if !changes.is_empty() {
            lines.push(exporter.export(&changes)?);
        }
        Ok(lines.join("\n"))
    }

    pub fn sync_scripts(
        self,
        root: &Path,
        entries: &[CustomRecipeEntry],
        affected: &[String],
        p: VersionProfile,
    ) -> io::Result<Option<(String, config_files::Document)>> {
        if self == DatapackOnly || p.disabled() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut files = BTreeMap::<String, Vec<&CustomRecipeEntry>>::new();
        let target = |name: &str| -> io::Result<String> {
            if self == CraftTweaker {
                return Ok("scripts/modklin/recipes.zs".into());
            }
            let name = name.trim();
            if name.contains(['/', '\\', ':']) || name.contains("..") || !name.ends_with(".js") {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            Ok(format!("kubejs/server_scripts/{name}"))
        };
        for f in affected {
            files.entry(target(f)?).or_default();
        }
        for e in entries {
            let list = files.entry(target(&e.target_file)?).or_default();
            if !e.enabled {
                continue;
            }
            list.push(e);
        }
        // Render every target before touching any project files.
        let files = files
            .into_iter()
            .map(|(path, entries)| {
                let body = self.render(&entries, p).map_err(|error| {
                    io::Error::new(
                        io::ErrorKind::Unsupported,
                        format!("{} · {path} · {error:?}", self.name()),
                    )
                })?;
                Ok((path, self.wrap(body)))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let folders: &[&str] = if self == CraftTweaker {
            &["scripts", "scripts/modklin"]
        } else {
            &["kubejs", "kubejs/server_scripts"]
        };
        for folder in folders {
            if let Err(e) = config_files::create_folder(root, folder)
                && e.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(e);
            }
        }
        let mut last = None;
        for (path, script) in files {
            let text = format!("// Generated by Modklin\n{}\n", script);
            let doc = config_files::save(root, &path, config_files::read(root, &path).ok(), text)?;
            last = Some((path, doc))
        }
        save_custom_recipes(root, entries)?;
        Ok(last)
    }
}
fn bracket(i: &Ingredient, old: bool) -> Option<String> {
    match i {
        Ingredient::Item(s, m) if valid_id(s) => Some(match (old, m) {
            (true, Some(32767)) => format!("<{s}:*>"),
            (true, Some(m)) => format!("<{s}:{m}>"),
            (true, None) => format!("<{s}>"),
            (false, None) => format!("<item:{s}>"),
            _ => return None,
        }),
        Ingredient::OreDict(s)
            if old
                && !s.is_empty()
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
        {
            Some(format!("<ore:{s}>"))
        }
        Ingredient::Tag(s) if !old && valid_id(s) => Some(format!("<tag:items:{s}>")),
        _ => None,
    }
}
fn remove(f: &RemoveFilter, p: VersionProfile) -> Option<String> {
    let old = p.format == Format::Ore;
    let seven = p.crafttweaker == crate::mc_version_profile::CraftTweakerDialect::Ct7_16;
    let manager = if f.furnace {
        "furnace"
    } else if old {
        "recipes"
    } else {
        "craftingTable"
    };
    if f.recipe_type.is_some() {
        return None;
    }
    if f.recipe_id.is_none() {
        let arg = |s: &str| crate::crafttweaker_gen::stack(s, old);
        let (method, args) = match (&f.output, &f.input, &f.mod_id) {
            (Some(o), Some(i), None) if old && f.furnace => {
                ("remove", format!("{}, {}", arg(o)?, arg(i)?))
            }
            (Some(o), None, None) => (if seven { "removeRecipe" } else { "remove" }, arg(o)?),
            (None, Some(i), None) if !old => (
                if seven {
                    "removeRecipeByInput"
                } else {
                    "removeByInput"
                },
                arg(i)?,
            ),
            (None, None, Some(m)) if valid_id(&format!("{m}:x")) => (
                if old { "removeByMod" } else { "removeByModid" },
                json!(m).to_string(),
            ),
            _ => return None,
        };
        return Some(format!("{manager}.{method}({args});"));
    }
    if let Some(re) = f
        .recipe_id
        .as_deref()?
        .strip_prefix('/')
        .and_then(|s| s.strip_suffix('/'))
        && !re.is_empty()
        && f.output.is_none()
        && f.input.is_none()
        && f.mod_id.is_none()
    {
        return Some(format!("{manager}.removeByRegex({});", json!(re)));
    }

    let id = f.exact_id()?;
    if f.furnace {
        return (!old).then(|| format!(r#"furnace.removeByName("{id}");"#));
    }
    Some(if old {
        format!("recipes.removeByRecipeName(\"{id}\");")
    } else {
        format!("craftingTable.removeByName(\"{id}\");")
    })
}
fn zen(d: &Draft, p: VersionProfile, id: &str) -> Result<String, Error> {
    let old = p.format == Format::Ore;
    let mut name = id.replace([':', '/', '.', '-'], "_");
    if !crate::crafttweaker_gen::ore(&name) {
        return Err(Error::Id);
    }
    if !name.starts_with("modklin_") {
        name.insert_str(0, "modklin_")
    }
    let prefix = |manager: &str| -> Result<String, Error> {
        if !d.replaces {
            return Ok(String::new());
        }
        if !crate::recipe_dump::exact_id(&d.id) {
            return Err(Error::Id);
        }
        Ok(format!("{manager}.removeByName({});\n", json!(d.id)))
    };
    if !old && d.kind == Kind::Custom {
        let raw: Value = serde_json::from_str(&d.custom).map_err(|_| Error::Custom)?;
        if let Some(error) = crate::recipe_patch::missing_assembly_field(&raw) {
            return Err(error);
        }
        let ty = crate::recipe_ir::normalize(raw["type"].as_str().ok_or(Error::Custom)?);
        if !valid_id(&ty) {
            return Err(Error::Custom);
        }
        let manager = format!("<recipetype:{ty}>");
        let method = if p.crafttweaker == crate::mc_version_profile::CraftTweakerDialect::Ct7_16 {
            "addJSONRecipe"
        } else {
            "addJsonRecipe"
        };
        return Ok(format!(
            "{}{manager}.{method}(\"{name}\", {raw});",
            prefix(&manager)?
        ));
    }
    if d.kind.cooking() || matches!(d.kind, Kind::Stonecutting | Kind::Smithing) {
        let manager = match d.kind {
            Kind::Smelting => "furnace",
            _ if old => return Err(Error::Unsupported),
            Kind::Blasting => "blastFurnace",
            Kind::Smoking => "smoker",
            Kind::Campfire => "campfire",
            Kind::Stonecutting => "stoneCutter",
            _ => "smithing",
        };
        let mut out =
            crate::crafttweaker_gen::stack(d.output.as_deref().ok_or(Error::Output)?, old)
                .ok_or(Error::Output)?;
        if !(1..=64).contains(&d.count) {
            return Err(Error::Output);
        }
        if d.count > 1 {
            out += &format!(" * {}", d.count)
        }
        let inputs = d
            .inputs()
            .iter()
            .flatten()
            .map(|s| {
                if let Some(t) = s.strip_prefix('#') {
                    crate::crafttweaker_gen::tag(p, "item", t)
                } else {
                    crate::crafttweaker_gen::stack(s, old)
                }
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(Error::Ingredient)?;
        if inputs.len()
            != if d.kind == Kind::Smithing {
                2 + usize::from(p.smithing_has_template)
            } else {
                1
            }
        {
            return Err(Error::Ingredient);
        }
        let args = inputs.join(", ");
        if d.kind.cooking() && (!d.experience.is_finite() || d.experience < 0. || d.ticks == 0) {
            return Err(Error::Cooking);
        }
        if old {
            let prefix = if d.replaces {
                let filter = d
                    .original_furnace
                    .as_ref()
                    .filter(|f| {
                        f.furnace
                            && f.input.is_some()
                            && f.output.is_some()
                            && f.recipe_id.is_none()
                    })
                    .ok_or(Error::Unsupported)?;
                remove(filter, p).ok_or(Error::Ingredient)? + "\n"
            } else {
                String::new()
            };
            return Ok(format!(
                "{prefix}furnace.addRecipe({out}, {args}, {:?});",
                d.experience
            ));
        }
        let method = if d.kind == Kind::Smithing && p.smithing_has_template {
            "addTransformRecipe"
        } else {
            "addRecipe"
        };
        let tail = if d.kind.cooking() {
            format!(", {:?} as float, {}", d.experience, d.ticks)
        } else {
            String::new()
        };
        return Ok(format!(
            "{}{manager}.{method}(\"{name}\", {out}, {args}{tail});",
            prefix(manager)?
        ));
    }
    if d.kind != Kind::Custom {
        let mut result =
            crate::crafttweaker_gen::stack(d.output.as_deref().ok_or(Error::Output)?, old)
                .ok_or(Error::Output)?;
        if !(1..=64).contains(&d.count) {
            return Err(Error::Output);
        }
        if d.count > 1 {
            result += &format!(" * {}", d.count)
        }
        let mut grid = vec![vec!["null".to_owned(); 3]; 3];
        let mut args = vec![];
        let (mut w, mut h) = (0, 0);
        for (i, entry) in d.inputs().iter().enumerate() {
            if let Some(id) = entry {
                let arg = if let Some(t) = id.strip_prefix('#') {
                    crate::crafttweaker_gen::tag(p, "item", t)
                } else {
                    crate::crafttweaker_gen::stack(id, old)
                }
                .ok_or(Error::Ingredient)?;
                grid[i / 3][i % 3] = arg.clone();
                args.push(arg);
                w = w.max(i % 3 + 1);
                h = h.max(i / 3 + 1)
            }
        }
        if args.is_empty() {
            return Err(Error::Ingredient);
        }
        let table = if old { "recipes" } else { "craftingTable" };
        let mut code = if old && d.replaces {
            remove(
                &RemoveFilter {
                    recipe_id: Some(d.id.clone()),
                    ..Default::default()
                },
                p,
            )
            .ok_or(Error::Id)?
                + "\n"
        } else {
            prefix(table)?
        };
        let (method, items) = if d.kind == Kind::Shapeless {
            ("addShapeless", args.join(", "))
        } else {
            (
                "addShaped",
                grid[..h]
                    .iter()
                    .map(|r| format!("[{}]", r[..w].join(", ")))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        };
        code += &format!("{table}.{method}(\"{name}\", {result}, [{items}]);");
        return Ok(code);
    }
    let raw: Value = serde_json::from_str(&d.custom).map_err(|_| Error::Custom)?;
    let ir = UniversalRecipe::parse(id.into(), raw);
    let xp = ir.raw_json["experience"]
        .as_f64()
        .map(|n| n as f32)
        .unwrap_or(d.experience);

    if !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || ir.outputs.len() != 1
        || ir.inputs.is_empty()
        || ir.inputs.len() > 9
        || ir.inputs.iter().any(|s| s.count != 1)
        || ir.outputs[0].chance != 1.
        || ir.raw_json.get("conditions").is_some()
        || ir.raw_json.get("neoforge:conditions").is_some()
        || ir.raw_json.get("fabric:load_conditions").is_some()
        || ir.raw_json["result"].get("components").is_some()
        || ir.raw_json["result"].get("nbt").is_some()
    {
        return Err(Error::Unsupported);
    }
    let out = &ir.outputs[0];
    let mut result = bracket(&out.value, old).ok_or(Error::Unsupported)?;
    if out.count != 1 {
        result.push_str(&format!(" * {}", out.count))
    }
    let mut args = vec![];
    for slot in &ir.inputs {
        args.push(
            match &slot.value {
                Ingredient::Tag(t) => crate::crafttweaker_gen::tag(p, "item", t),
                other => bracket(other, old),
            }
            .ok_or(Error::Unsupported)?,
        )
    }
    let table = if old { "recipes" } else { "craftingTable" };
    let mut code = String::new();
    if d.replaces {
        if !crate::recipe_dump::exact_id(&d.id) {
            return Err(Error::Unsupported);
        }
        if ir.recipe_type == "minecraft:smelting" {
            if old {
                return Err(Error::Unsupported);
            }
            code = format!("furnace.removeByName(\"{}\");\n", d.id);
        } else {
            code = remove(
                &RemoveFilter {
                    recipe_id: Some(d.id.clone()),
                    ..Default::default()
                },
                p,
            )
            .ok_or(Error::Unsupported)?;
            code.push('\n')
        }
    }
    code += &match ir.recipe_type.as_str() {
        "minecraft:crafting_shaped" => {
            let mut rows = vec![vec!["null".to_owned(); 3]; 3];
            let (mut w, mut h) = (0, 0);
            for (slot, arg) in ir.inputs.iter().zip(args) {
                let (x, y) = slot.grid_pos.ok_or(Error::Ingredient)?;
                if x >= 3 || y >= 3 {
                    return Err(Error::Ingredient);
                }
                rows[y][x] = arg;
                w = w.max(x + 1);
                h = h.max(y + 1)
            }
            let grid = rows[..h]
                .iter()
                .map(|r| format!("[{}]", r[..w].join(", ")))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{table}.addShaped(\"{name}\", {result}, [{grid}]);")
        }
        "minecraft:crafting_shapeless" => format!(
            "{table}.addShapeless(\"{name}\", {result}, [{}]);",
            args.join(", ")
        ),
        "minecraft:smelting" if old => format!("furnace.addRecipe({result}, {}, {});", args[0], xp),
        _ => return Err(Error::Unsupported),
    };
    Ok(code)
}

pub fn installed(files: &[crate::project::ProjectFile], id: &str) -> bool {
    files.iter().any(|file| {
        file.enabled == Some(true)
            && file.path.starts_with("mods/")
            && (file.mods.iter().any(|m| m.id.eq_ignore_ascii_case(id))
                || file.path.rsplit(['/', '\\']).next().is_some_and(|s| {
                    let s = s.to_ascii_lowercase();
                    s.ends_with(".jar")
                        && (s == format!("{id}.jar")
                            || id == "crafttweaker" && s.starts_with("crafttweaker2-")
                            || s.strip_prefix(id)
                                .and_then(|n| n.strip_prefix('-'))
                                .is_some_and(|n| {
                                    n.starts_with(|c: char| c.is_ascii_digit())
                                        || n.starts_with("forge-")
                                        || n.starts_with("neoforge-")
                                        || n.starts_with("fabric-")
                                }))
                }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn core_patchset_preserves_exact_ids_and_raw_data() {
        let recipe=Draft{kind:Kind::Custom,custom:json!({"type":"create:pressing","result":{"id":"demo:out","components":{"demo:data":1}}}).to_string(),..Default::default()};
        let changes = vec![
            RecipePatch::Remove { id: "demo:gone" },
            RecipePatch::Replace {
                original_id: "demo:path/old",
                recipe: &recipe,
            },
            RecipePatch::Add {
                id: Some("demo:new"),
                recipe: &recipe,
            },
            RecipePatch::Add {
                id: None,
                recipe: &recipe,
            },
        ];
        let body = KubeJsCoreExporter::default().export(&changes).unwrap();
        let lines = body.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], r#"  event.remove({ id: "demo:gone" })"#);
        assert_eq!(lines[1], r#"  event.remove({ id: "demo:path/old" })"#);
        assert!(lines[2].ends_with(r#".id("demo:path/old")"#));
        assert!(lines[3].ends_with(r#".id("demo:new")"#));
        assert_eq!(
            lines[4],
            format!("  event.custom(JSON.parse({}))", json!(recipe.custom))
        );
        assert_eq!(
            KubeJsCoreExporter::default().export(&vec![RecipePatch::Remove { id: "emi:group" }]),
            Err(Error::Id)
        );
    }
    #[test]
    fn modern_and_legacy_scripts() {
        let mut d = Draft {
            kind: Kind::Shapeless,
            output: Some("demo:b".into()),
            ..Default::default()
        };
        d.ingredients[0] = Some("demo:a".into());
        let modern = VersionProfile::default();
        let old = VersionProfile::detect(Some("1.12.2"), Some("forge"));
        let zs = CraftTweaker.preview(&d, modern, "demo:r").unwrap();
        assert!(zs.contains("craftingTable.addShapeless") && zs.contains("<item:demo:a>"));
        for b in [KubeJsV6, KubeJsV7] {
            assert!(
                b.preview(&d, modern, "demo:r")
                    .unwrap()
                    .starts_with("ServerEvents.recipes")
            )
        }
        d.id = "demo:original".into();
        d.replaces = true;
        assert!(
            CraftTweaker
                .preview(&d, modern, "demo:new")
                .unwrap()
                .contains(r#"craftingTable.removeByName("demo:original")"#)
        );
        assert!(
            KubeJsV7
                .preview(&d, modern, "demo:new")
                .unwrap()
                .contains(r#"event.remove({ id: "demo:original" })"#)
        );
        d.id = "emi:group".into();
        assert!(KubeJsV7.preview(&d, modern, "demo:new").is_err());
        d.id.clear();
        d.replaces = false;
        d.kind = Kind::Smelting;
        assert!(
            CraftTweaker
                .preview(&d, old, "demo:r")
                .unwrap()
                .contains("furnace.addRecipe(<demo:b>, <demo:a>")
        );
        let f = RemoveFilter {
            output: Some("demo:b".into()),
            ..Default::default()
        };
        assert_eq!(remove(&f, old).unwrap(), "recipes.remove(<demo:b>);");
    }
    #[test]
    fn profile_choices() {
        for (v, b) in [
            ("1.12.2", CraftTweaker),
            ("1.16.5", KubeJsLegacy),
            ("1.18.2", KubeJsLegacy),
            ("1.19.2", KubeJsV6),
            ("1.20.1", KubeJsV6),
        ] {
            let p = VersionProfile::detect(Some(v), Some("Forge"));
            assert_eq!(RecipeExportBackend::detect(p, true, true), b);
            assert_eq!(RecipeExportBackend::detect(p, false, true), CraftTweaker);
        }
        for v in ["1.20.4", "1.22", "26.4"] {
            assert_eq!(
                RecipeExportBackend::detect(
                    VersionProfile::detect(Some(v), Some("Forge")),
                    true,
                    true
                ),
                DatapackOnly
            )
        }
        assert_eq!(
            RecipeExportBackend::detect(VersionProfile::default(), true, true),
            KubeJsV7
        );
        let p = VersionProfile::detect(Some("1.20.5"), Some("Fabric"));
        assert_eq!(p.paths()[0], ("data", "recipe"));
        assert_eq!(p.loader, crate::mc_version_profile::ModLoader::Fabric);
    }
    #[test]
    fn legacy_and_zen_rebuild() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let p = VersionProfile::detect(Some("1.12.2"), Some("Forge"));
        let d=Draft{kind:Kind::Custom,custom:serde_json::json!({"type":"forge:ore_shaped","pattern":["A B"],"key":{"A":{"ore":"ingotIron","type":"forge:ore_dict"},"B":{"item":"minecraft:wool","data":32767}},"result":{"item":"minecraft:wool","data":5,"count":3}}).to_string(),..Default::default()};
        let mut entries = vec![CustomRecipeEntry {
            id: "test:r".into(),
            kind: CustomRecipeKind::Add,
            enabled: true,
            station: String::new(),
            result_item: None,
            title: String::new(),
            target_file: "modklin-recipes.js".into(),
            payload: Some(RecipePayload::from_draft(&d, None)),
            remove_filter: None,
            kubejs_fragment: "stale".into(),
        }];
        CraftTweaker.sync_scripts(root, &entries, &[], p)?;
        let path = root.join("scripts/modklin/recipes.zs");
        let code = std::fs::read_to_string(&path)?;
        assert!(code.contains("<ore:ingotIron>, null, <minecraft:wool:*>"));
        assert!(code.contains("<minecraft:wool:5> * 3"));
        assert_eq!(load_custom_recipes(root)?, entries);
        entries[0].enabled = false;
        CraftTweaker.sync_scripts(root, &entries, &[], p)?;
        assert!(!std::fs::read_to_string(path)?.contains("addShaped"));
        entries[0].enabled = true;
        KubeJsLegacy.sync_scripts(
            root,
            &entries,
            &[],
            VersionProfile::detect(Some("1.18.2"), Some("Forge")),
        )?;
        let js = std::fs::read_to_string(root.join("kubejs/server_scripts/modklin-recipes.js"))?;
        assert!(js.contains("onEvent('recipes'") && !js.contains("stale"));
        Ok(())
    }

    #[test]
    fn station_and_filter_dialects() {
        use crate::mc_version_profile::{ModLoader::*, ScriptBackend, parse_version};
        for v in [
            "1.12.2", "1.16.5", "1.18.2", "1.19.2", "1.20.1", "1.21.1", "26.1.2",
        ] {
            let version = parse_version(v).unwrap();
            let loader = if version.1 == 21 || version.0 == 26 {
                NeoForge
            } else {
                Forge
            };
            for backend in [ScriptBackend::CraftTweaker, ScriptBackend::KubeJS] {
                let p = VersionProfile::new(version, loader, Some(backend));
                if p.script_backend != backend {
                    continue;
                }
                let b = if p.ct() {
                    CraftTweaker
                } else {
                    RecipeExportBackend::detect(p, true, false)
                };
                let mut d = Draft {
                    kind: Kind::Smithing,
                    output: Some("demo:out".into()),
                    ..Default::default()
                };
                d.ingredients[0] = Some("demo:a".into());
                d.ingredients[1] = Some("demo:b".into());
                if p.smithing_has_template {
                    d.ingredients[2] = Some("demo:c".into())
                }
                let result = b.preview(&d, p, "test:r");
                if version.1 == 12 {
                    assert!(result.is_err())
                } else {
                    let s = result.unwrap();
                    assert!(s.contains(if !p.ct() {
                        "event.smithing("
                    } else if p.smithing_has_template {
                        "smithing.addTransformRecipe("
                    } else {
                        "smithing.addRecipe("
                    }));
                    assert_eq!(s.contains("demo:c"), p.smithing_has_template);
                }
                if !p.ct() {
                    continue;
                }
                for (kind, manager) in [
                    (Kind::Blasting, "blastFurnace"),
                    (Kind::Smoking, "smoker"),
                    (Kind::Campfire, "campfire"),
                    (Kind::Stonecutting, "stoneCutter"),
                ] {
                    d.kind = kind;
                    let result = b.preview(&d, p, "test:r");
                    if version.1 == 12 {
                        assert!(result.is_err())
                    } else {
                        assert!(result.unwrap().contains(&format!("{manager}.addRecipe(")))
                    }
                }
                let f = RemoveFilter {
                    output: Some("demo:out".into()),
                    ..Default::default()
                };
                assert!(remove(&f, p).unwrap().contains(if version.1 == 16 {
                    ".removeRecipe("
                } else {
                    ".remove("
                }));
                if version.1 != 12 {
                    d.kind = Kind::Custom;
                    d.custom = json!({"type":"demo:press","unknown":42}).to_string();
                    let s = b.preview(&d, p, "test:r").unwrap();
                    assert!(
                        s.contains(if version.1 == 16 {
                            "addJSONRecipe"
                        } else {
                            "addJsonRecipe"
                        }) && s.contains("unknown")
                    )
                } else {
                    d.kind = Kind::Shapeless;
                    d.ingredients[0] = Some("#ingotIron".into());
                    d.ingredients[1] = Some("minecraft:wool:14".into());
                    assert_eq!(
                        b.preview(&d, p, "demo:r").unwrap(),
                        "recipes.addShapeless(\"modklin_demo_r\", <demo:out>, [<ore:ingotIron>, <minecraft:wool:14>]);"
                    )
                }
            }
        }
    }
}
