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
            Kind::Smithing if ingredients.len() != 3 => return Err(Error::Ingredient),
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
        if !kube && ct && p.capabilities.supports_crafttweaker {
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
        if self == DatapackOnly {
            return Err(Error::Unsupported);
        }
        if self == CraftTweaker {
            return zen(d, p, id);
        }
        if !p.smithing_has_template && d.kind == Kind::Smithing {
            return Err(Error::Unsupported);
        }
        let fragment = KubeJsCoreExporter(p).export(&vec![RecipePatch::from_draft(d)])?;
        Ok(self.wrap(fragment))
    }
    pub fn entry_fragment(self, e: &CustomRecipeEntry, p: VersionProfile) -> Option<String> {
        self.render(&[e], p).ok()
    }

    fn render(self, entries: &[&CustomRecipeEntry], p: VersionProfile) -> Result<String, Error> {
        if self == DatapackOnly {
            return Err(Error::Unsupported);
        }
        if self == CraftTweaker {
            return entries
                .iter()
                .map(|e| match e.kind {
                    CustomRecipeKind::Remove => remove(
                        e.remove_filter.as_ref().ok_or(Error::Id)?,
                        p.format == Format::Ore,
                    )
                    .ok_or(Error::Unsupported),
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
        if self == DatapackOnly {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut files = BTreeMap::<String, Vec<&CustomRecipeEntry>>::new();
        let target = |name: &str| -> io::Result<String> {
            if self == CraftTweaker {
                return Ok("scripts/modklin_recipes.zs".into());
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
            &["scripts"]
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
fn remove(f: &RemoveFilter, old: bool) -> Option<String> {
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
    let raw = if d.kind == Kind::Smelting {
        d.fragment()?;
        serde_json::json!({"type":"smelting","ingredient":d.ingredients[0],"result":{"item":d.output,"count":d.count},"experience":d.experience,"cookingtime":d.ticks})
    } else {
        let v = p.version;
        let json = d
            .recipe_json(Some(&format!("{}.{}.{}", v.0, v.1, v.2)))
            .ok_or(Error::Unsupported)?;
        serde_json::from_str(&json).map_err(|_| Error::Custom)?
    };
    let ir = UniversalRecipe::parse(id.into(), raw);
    let xp = ir.raw_json["experience"]
        .as_f64()
        .map(|n| n as f32)
        .unwrap_or(d.experience);
    let ticks = ir.raw_json["cookingtime"]
        .as_u64()
        .unwrap_or(d.ticks as u64);
    let name = id.replace([':', '/', '.', '-'], "_");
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
        args.push(bracket(&slot.value, old).ok_or(Error::Unsupported)?)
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
                old,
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
        "minecraft:smelting" => format!(
            "furnace.addRecipe(\"{name}\", {result}, {}, {}, {});",
            args[0], xp, ticks
        ),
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
        assert!(remove(&f, true).is_none());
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
        let p = VersionProfile::detect(Some("1.12.2"), None);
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
        let path = root.join("scripts/modklin_recipes.zs");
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
            VersionProfile::detect(Some("1.18.2"), None),
        )?;
        let js = std::fs::read_to_string(root.join("kubejs/server_scripts/modklin-recipes.js"))?;
        assert!(js.contains("onEvent('recipes'") && !js.contains("stale"));
        Ok(())
    }
}
