use crate::{
    mc_version_profile::{
        CraftTweakerDialect::{Ct4Legacy, Ct7_16, Ct9_18, Ct14_20, Ct21_21},
        VersionProfile as Profile,
    },
    recipes::valid_id,
    startup_content::Content,
    tags::Changes,
    unifier::Scan,
};
use std::io;
pub fn ore(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub fn stack(id: &str, old: bool) -> Option<String> {
    if valid_id(id) {
        return Some(if old {
            format!("<{id}>")
        } else {
            format!("<item:{id}>")
        });
    }
    if old
        && let Some((base, m)) = id.rsplit_once(':')
        && valid_id(base)
        && (m == "*" || m.parse::<u16>().is_ok())
    {
        return Some(match m {
            "0" => format!("<{base}>"),
            "32767" => format!("<{base}:*>"),
            _ => format!("<{id}>"),
        });
    }
    None
}
pub fn tag(p: Profile, kind: &str, id: &str) -> Option<String> {
    if p.crafttweaker == Ct4Legacy {
        return (kind == "item" && ore(id)).then(|| format!("<ore:{id}>"));
    }
    let suffix = if p.crafttweaker == Ct21_21 { "" } else { "s" };
    (valid_id(id) && matches!(kind, "item" | "block" | "fluid"))
        .then(|| format!("<tag:{kind}{suffix}:{id}>"))
}
fn mutation(p: Profile, kind: &str, target: &str, op: &str, id: &str) -> Option<String> {
    let arg = match p.crafttweaker {
        Ct4Legacy => stack(id, true)?,
        Ct7_16 if kind == "item" => format!("{}.definition", stack(id, false)?),
        Ct7_16 if valid_id(id) => format!("<{kind}:{id}>"),
        _ if valid_id(id) => return Some(format!("{target}.{op}Id(<resource:{id}>);\n")),
        _ => return None,
    };
    Some(format!("{target}.{op}({arg});\n"))
}
pub fn tags(p: Profile, c: &Changes) -> io::Result<String> {
    let mut out = String::new();
    for (kind, set) in c {
        for (id, r) in &set.0 {
            let t = tag(p, kind, id).ok_or(io::ErrorKind::InvalidInput)?;
            if r.clear {
                if matches!(p.crafttweaker, Ct4Legacy | Ct7_16) {
                    return Err(io::ErrorKind::Unsupported.into());
                }
                out += &format!("{t}.clear();\n")
            }
            for (op, list) in [("remove", &r.remove), ("add", &r.add)] {
                for e in list {
                    out += &mutation(p, kind, &t, op, e).ok_or(io::ErrorKind::Unsupported)?
                }
            }
        }
    }
    Ok(out)
}
pub fn jei(p: Profile) -> (&'static str, &'static str) {
    match p.crafttweaker {
        Ct4Legacy => ("", "mods.jei.JEI"),
        Ct7_16 | Ct9_18 => ("import mods.jei.JEI;\n", "JEI"),
        _ => ("import mods.jeitweaker.Jei;\n", "Jei"),
    }
}

pub fn unify(s: &Scan) -> String {
    let p = s.profile;
    let old = p.crafttweaker == Ct4Legacy;
    let mut body = String::new();
    let mut imports = std::collections::BTreeSet::new();
    for g in s.config.groups.iter().filter(|g| g.enabled) {
        let Some(t) = tag(p, "item", &g.tag_id) else {
            continue;
        };
        let Some(to) = stack(&g.canonical_item, old) else {
            continue;
        };
        if g.clean_tags {
            body += &mutation(p, "item", &t, "add", &g.canonical_item).unwrap()
        }
        for id in &g.duplicates {
            let Some(from) = stack(id, old) else { continue };
            if g.clean_tags {
                body += &mutation(p, "item", &t, "remove", id).unwrap()
            }
            if g.replace_inputs {
                match p.crafttweaker {
                    Ct4Legacy => body += &format!("recipes.replaceAllOccurrences({from}, {to});\n"),
                    Ct7_16 | Ct9_18 => {
                        imports.insert("import crafttweaker.api.recipe.Replacer;\n");
                        body += &format!(
                            "Replacer.forEverything().replaceFully({from}, {to}).execute();\n"
                        )
                    }
                    _ => {
                        imports.insert("import crafttweaker.api.recipe.replacement.Replacer;\n");
                        imports.insert("import crafttweaker.api.ingredient.IIngredient;\n");
                        body += &format!(
                            "Replacer.create().replace<IIngredient>(<recipecomponent:crafttweaker:input/ingredients>, {from}, {to}).execute();\n"
                        )
                    }
                }
            }
            if g.replace_outputs && p.capabilities.supports_recipe_output_replacement {
                imports.insert("import crafttweaker.api.item.IItemStack;\n");
                imports.insert("import crafttweaker.api.recipe.replacement.Replacer;\n");
                body += &format!(
                    "Replacer.create().replace<IItemStack>(<recipecomponent:crafttweaker:output/items>, {from}, {to}).execute();\n"
                )
            }
            if g.hide_duplicates && p.capabilities.supports_jei {
                let (import, api) = jei(p);
                imports.insert(import);
                let method = if old { "hide" } else { "hideIngredient" };
                body += &format!("{api}.{method}({from});\n")
            }
        }
    }
    imports.into_iter().collect::<String>() + &body
}
pub fn properties(p: Profile, c: &Content) -> io::Result<String> {
    let d = p.crafttweaker;
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    for r in c.item_modifications.iter().filter(|r| r.enabled) {
        for id in &r.targets {
            let item = stack(id, d == Ct4Legacy).ok_or(io::ErrorKind::Unsupported)?;
            let obj = if d == Ct21_21 {
                format!("{item}.definition")
            } else {
                item.clone()
            };
            for (k, v) in [
                ("maxStackSize", r.max_stack_size),
                ("maxDamage", r.max_damage),
            ] {
                if let Some(v) = v {
                    out += &format!("{obj}.{k} = {v};\n")
                }
            }
            if let Some(v) = r.burn_time {
                if d == Ct4Legacy {
                    out += &format!("furnace.setFuel({item}, {v});\n")
                } else {
                    out += &format!("{item}.burnTime = {v};\n")
                }
            }
            if let Some(f) = &r.food
                && d != Ct4Legacy
            {
                let ctor = if d == Ct7_16 {
                    imports.insert("import crafttweaker.api.food.MCFood;\n");
                    "new MCFood"
                } else {
                    imports.insert("import crafttweaker.api.food.FoodProperties;\n");
                    "FoodProperties.create"
                };
                out += &format!(
                    "{obj}.food = {ctor}({}, {:?} as float);\n",
                    f.nutrition, f.saturation
                )
            }
            if matches!(d, Ct14_20 | Ct21_21) {
                if let Some(v) = r.fire_resistant {
                    out += &format!("{obj}.fireResistant = {v};\n")
                }
                if let Some(v) = r.rarity {
                    imports.insert("import crafttweaker.api.item.property.Rarity;\n");
                    out += &format!(
                        "{obj}.rarity = Rarity.{};\n",
                        format!("{v:?}").to_uppercase()
                    )
                }
            }
        }
    }
    for r in c.block_modifications.iter().filter(|r| r.enabled) {
        for id in &r.targets {
            let block = format!("<block:{id}>");
            let state = format!("<blockstate:{id}>");
            let (h, b) = match d {
                Ct4Legacy => (
                    format!("{state}.block.definition.hardness"),
                    format!("{state}.block.definition.resistance"),
                ),
                Ct7_16 => (
                    format!("{state}.hardness"),
                    format!("{block}.blastResistance"),
                ),
                _ => (
                    format!("{block}.defaultState.destroySpeed"),
                    format!("{block}.explosionResistance"),
                ),
            };
            for (k, v) in [(h, r.destroy_speed), (b, r.explosion_resistance)] {
                if let Some(v) = v {
                    out += &format!("{k} = {v:?} as float;\n")
                }
            }
            if d == Ct4Legacy
                && let Some(v) = r.light_emission
            {
                out += &format!(
                    "{state}.block.definition.lightLevel = {:?} as float;\n",
                    v as f32 / 15.
                )
            }
        }
    }
    Ok(imports.into_iter().collect::<String>() + &out)
}

#[test]
fn tags_and_replacements() -> io::Result<()> {
    use crate::{
        mc_version_profile::{ModLoader::*, ScriptBackend::*, parse_version},
        tags::{self, Patch, TagPatchset},
        unifier::UnifyGroupRule,
    };
    for v in [
        "1.12.2", "1.16.5", "1.18.2", "1.19.2", "1.20.1", "1.21.1", "26.1.2",
    ] {
        let version = parse_version(v).unwrap();
        for backend in [CraftTweaker, KubeJS, DatapackOnly] {
            let p = Profile::new(
                version,
                if version.1 == 21 || version.0 == 26 {
                    NeoForge
                } else {
                    Forge
                },
                Some(backend),
            );
            if p.script_backend != backend {
                continue;
            }
            let old = version.1 == 12;
            let id = if old { "ingotIron" } else { "c:ingots/iron" };
            let mut scan = Scan {
                profile: p,
                ..Default::default()
            };
            scan.items.insert("b:iron".into(), Default::default());
            scan.config.groups.push(UnifyGroupRule {
                tag_id: id.into(),
                deepslate: false,
                enabled: true,
                canonical_item: "a:iron".into(),
                duplicates: vec!["b:iron".into()],
                replace_inputs: true,
                replace_outputs: true,
                clean_tags: true,
                hide_duplicates: true,
            });
            let root = tempfile::tempdir()?;
            let root = root.path();
            let patch = Patch {
                add: ["a:iron".into()].into(),
                remove: ["b:iron".into()].into(),
                ..Default::default()
            };
            let c = Changes::from([("item".into(), TagPatchset([(id.into(), patch)].into()))]);
            if p.disabled() {
                assert!(tags::generate(p, &c).is_err() && scan.save(root).is_err());
                assert!(scan.generate().server.is_empty());
                continue;
            }
            let code = tags::generate(p, &c)?;
            tags::save_for(root, p, None, code.clone(), &c)?;
            assert_eq!(tags::load_for(root, p)?.changes, c);
            scan.save(root)?;
            let s = scan.generate().server;
            if p.ct() {
                assert!(!root.join("kubejs").exists());
                assert_eq!(
                    std::fs::read_to_string(root.join("scripts/modklin/unify.zs"))?,
                    s
                );
                assert!(code.contains(match version.1 {
                    12 => "<ore:ingotIron>.add(<a:iron>)",
                    16 => ".add(<item:a:iron>.definition)",
                    21 => "<tag:item:c:ingots/iron>.addId",
                    _ => "<tag:items:c:ingots/iron>.addId",
                }));
                assert!(s.contains(match version.1 {
                    12 => "recipes.replaceAllOccurrences",
                    16 | 18 => "Replacer.forEverything().replaceFully",
                    _ => "Replacer.create().replace<IIngredient>",
                }));
                assert_eq!(s.contains("output/items"), version.1 >= 19);
            } else {
                assert!(!root.join("scripts").exists());
                assert_eq!(code.contains("onEvent('item.tags'"), p.legacy_js());
                assert_eq!(s.contains(", true)"), p.legacy_js());
                assert_eq!(s.contains("onEvent('recipes'"), p.legacy_js());
            }
        }
    }
    Ok(())
}
