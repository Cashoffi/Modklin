use crate::{
    loot_rules::*,
    mc_version_profile::{McVersion, VersionProfile},
};
use std::{io, path::Path};

#[derive(Debug)]
pub struct LootExportWarning {
    pub rule_id: String,
    pub message: String,
}
#[derive(Default, Debug)]
pub struct LootExportOutput {
    pub ct: bool,
    disabled: bool,
    pub script: String,
    pub warnings: Vec<LootExportWarning>,
}
impl LootExportOutput {
    pub fn write_script(&self, game: &Path) -> io::Result<()> {
        if self.disabled {
            return Err(io::ErrorKind::Unsupported.into());
        }
        if self.ct && self.script.is_empty() && !game.join("scripts/modklin/loot.zs").exists() {
            return Ok(());
        }
        write_file(
            &game.join(if self.ct {
                "scripts/modklin/loot.zs"
            } else {
                "kubejs/server_scripts/modklin-loot.js"
            }),
            self.script.as_bytes(),
        )
    }
}
pub trait LootExporter {
    fn export(&self, project: &LootPatchset) -> LootExportOutput;
}
pub struct LootJsV3Exporter;
pub struct LootJsV2Exporter;
impl LootExporter for LootJsV3Exporter {
    fn export(&self, p: &LootPatchset) -> LootExportOutput {
        Version::V3.render(p)
    }
}
impl LootExporter for LootJsV2Exporter {
    fn export(&self, p: &LootPatchset) -> LootExportOutput {
        Version::V2.render(p)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Version {
    V2,
    V3,
}
pub struct Dispatcher(VersionProfile, Option<Version>);
pub fn exporter(profile: &VersionProfile, manual: Option<Version>) -> Dispatcher {
    Dispatcher(*profile, manual)
}
impl Dispatcher {
    pub fn export(&self, project: &LootPatchset) -> LootExportOutput {
        let Self(profile, manual) = self;
        if !profile.capabilities.supports_loot_scripts {
            return LootExportOutput {
                disabled: true,
                ..Default::default()
            };
        }
        if profile.ct() {
            return zen(*profile, project);
        }
        if profile.legacy_js() {
            let mut out = Version::V2.render(project);
            out.script = out
                .script
                .replace("LootJS.modifiers(", "onEvent('lootjs', ");
            return out;
        }
        js_exporter(profile, *manual).export(project)
    }
}
fn zen(p: VersionProfile, project: &LootPatchset) -> LootExportOutput {
    let mut out = LootExportOutput {
        ct: true,
        ..Default::default()
    };
    let seven = p.crafttweaker == crate::mc_version_profile::CraftTweakerDialect::Ct7_16;
    let mut imports = std::collections::BTreeSet::new();
    for (i, r) in project.rules.iter().enumerate().filter(|(_, r)| r.enabled) {
        let skip = |message: &str| LootExportWarning {
            rule_id: r.id.clone(),
            message: message.into(),
        };
        if p.capabilities.requires_loottweaker {
            out.warnings.push(skip("Requires LootTweaker"));
            continue;
        }
        let unsupported = skip("Unsupported CraftTweaker loot rule");
        let (ids, types): (&Vec<String>, &[&str]) = match &r.target {
            LootTarget::Table {
                ids,
                regex: None,
                mod_id: None,
                loot_types,
            } if loot_types.is_empty() && seven => (
                ids,
                &[
                    "conditions.LootConditionBuilder",
                    "conditions.vanilla.LootTableId",
                    "modifiers.CommonLootModifiers",
                ],
            ),
            LootTarget::Table {
                ids,
                regex: None,
                mod_id: None,
                loot_types,
            } if loot_types.is_empty() && p.capabilities.supports_loot_table_id_condition => {
                (ids, &["condition.LootTableIdLootCondition"])
            }
            LootTarget::Block {
                ids,
                tag: None,
                regex: None,
            } if !seven => (ids, &["condition.BlockStatePropertyLootCondition"]),
            LootTarget::Entity { ids, tag: None } if !seven => (
                ids,
                &["condition.EntityPropertyLootCondition", "EntityTarget"],
            ),
            _ => {
                out.warnings.push(unsupported);
                continue;
            }
        };
        let actions = r
            .actions
            .iter()
            .map(|a| zen_action(p, a))
            .collect::<Option<Vec<_>>>();
        let Some(actions) = actions.filter(|a| {
            !a.is_empty()
                && !ids.is_empty()
                && ids.iter().all(|s| crate::recipes::valid_id(s))
                && r.conditions.is_empty()
                && r.mode == LootMode::Modifier
        }) else {
            out.warnings.push(unsupported);
            continue;
        };
        for ty in types {
            imports.insert(format!("import crafttweaker.api.loot.{ty};\n"));
        }
        if !seven {
            imports.insert("import crafttweaker.api.loot.condition.LootConditions;\n".into());
            imports.insert("import crafttweaker.api.loot.modifier.CommonLootModifiers;\n".into());
        }
        for (k, id) in ids.iter().enumerate() {
            let cond = match r.target {
                LootTarget::Block { .. } => format!(
                    "LootConditions.only(BlockStatePropertyLootCondition.create(<block:{id}>))"
                ),
                LootTarget::Entity { .. } => {
                    imports.insert("import crafttweaker.api.predicate.EntityPredicate;\n".into());
                    format!(
                        "LootConditions.only(EntityPropertyLootCondition.create(EntityTarget.THIS, EntityPredicate.create(<entitytype:{id}>)))"
                    )
                }
                _ if seven => format!(
                    "LootConditionBuilder.create().add<LootTableId>(c => c.withTableId(<resource:{id}>))"
                ),
                _ => {
                    format!("LootConditions.only(LootTableIdLootCondition.create(<resource:{id}>))")
                }
            };
            for (j, action) in actions.iter().enumerate() {
                out.script += &format!(
                    "loot.modifiers.register(\"modklin_{i}_{j}_{k}\", {cond}, CommonLootModifiers.{action});\n"
                )
            }
        }
    }
    out.script
        .insert_str(0, &imports.into_iter().collect::<String>());
    out
}
fn zen_action(p: VersionProfile, a: &LootActionRule) -> Option<String> {
    use crate::crafttweaker_gen::{stack, tag};
    let item = |e: &LootEntrySpec| match e {
        LootEntrySpec::Item {
            id,
            count,
            chance: None,
            looting_bonus: None,
            ore_fortune: false,
        } if count.min == count.max && count.min > 0 => {
            Some(format!("{} * {}", stack(id, false)?, count.min))
        }
        _ => None,
    };
    let ingredient = |f: &ItemFilterSpec| match f {
        ItemFilterSpec::Id(id) => stack(id, false),
        ItemFilterSpec::Tag(id) => tag(p, "item", id.trim_start_matches('#')),
        _ => None,
    };
    Some(match a {
        LootActionRule::AddEntry(e) => format!("add({})", item(e)?),
        LootActionRule::RemoveLoot { filter } => format!("remove({})", ingredient(filter)?),
        LootActionRule::ReplaceLoot {
            filter,
            replacement,
            preserve_count: false,
        } => format!(
            "replaceWith({}, {})",
            ingredient(filter)?,
            item(replacement)?
        ),
        _ => return None,
    })
}
fn js_exporter(profile: &VersionProfile, manual: Option<Version>) -> &'static dyn LootExporter {
    match manual.unwrap_or(if profile.version >= McVersion(1, 21, 0) {
        Version::V3
    } else {
        Version::V2
    }) {
        Version::V2 => &LootJsV2Exporter,
        Version::V3 => &LootJsV3Exporter,
    }
}
type Js = Result<String, &'static str>;
fn require_id(id: &str) -> Result<(), &'static str> {
    if id.trim().trim_start_matches(['#', '@']).is_empty() {
        Err("Missing ID")
    } else {
        Ok(())
    }
}
fn quote(s: &str) -> String {
    let json = serde_json::to_string(s).unwrap();
    format!(
        "'{}'",
        json[1..json.len() - 1]
            .replace('\'', "\\'")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029")
    )
}
fn list(v: Vec<String>) -> Js {
    match v.len() {
        0 => Err("Empty selector"),
        1 => Ok(v[0].clone()),
        _ => Ok(format!("[{}]", v.join(", "))),
    }
}
fn strings(ids: &[String]) -> Vec<String> {
    ids.iter().map(|s| quote(s)).collect()
}
fn range(r: &NumberRange) -> Js {
    if r.min < 0 || r.max < r.min {
        return Err("Invalid number range");
    }
    Ok(format!("[{}, {}]", r.min, r.max))
}
fn probability(p: f64) -> Js {
    if !(0.0..=1.0).contains(&p) {
        return Err("Probability must be between 0 and 1");
    }
    Ok(p.to_string())
}
fn tag(s: &str) -> String {
    quote(&format!("#{}", s.trim_start_matches('#')))
}
impl Version {
    fn render(self, p: &LootPatchset) -> LootExportOutput {
        let mut out = LootExportOutput::default();
        for (mode, event) in [
            (LootMode::Modifier, "modifiers"),
            (LootMode::DirectTable, "lootTables"),
        ] {
            let mut body = String::new();
            for r in p.rules.iter().filter(|r| r.enabled && r.mode == mode) {
                match self.rule(r) {
                    Ok(js) => body.push_str(&js),
                    Err(reason) => out.warnings.push(LootExportWarning {
                        rule_id: r.id.clone(),
                        message: reason.into(),
                    }),
                }
            }
            if !body.is_empty() {
                out.script
                    .push_str(&format!("LootJS.{event}(e => {{\n{body}}});\n"))
            }
        }
        out
    }
    fn rule(self, r: &LootRule) -> Js {
        let direct = r.mode == LootMode::DirectTable;
        if direct && self == Self::V2 {
            return Err("DirectTable requires LootJS 3");
        }
        if r.actions.is_empty() {
            return Err("Rule has no actions");
        }
        let mut conditions = String::new();
        for c in &r.conditions {
            conditions.push_str(&self.condition(c)?)
        }
        let mut actions = String::new();
        for a in &r.actions {
            actions.push_str(&self.action(a, direct, &conditions)?)
        }
        if direct {
            let LootTarget::Table {
                ids,
                regex: None,
                mod_id: None,
                loot_types,
            } = &r.target
            else {
                return Err("DirectTable needs explicit table IDs");
            };
            if ids.is_empty() || !loot_types.is_empty() {
                return Err("DirectTable needs explicit table IDs");
            }
            return Ok(strings(ids).iter().map(|id|format!("  if (e.hasLootTable({id})) {{\n    const t = e.getLootTable({id});\n{actions}  }}\n")).collect());
        }
        let target = self.target(&r.target)?;
        Ok(format!("  e.{target}{conditions}{actions};\n"))
    }
    fn target(self, target: &LootTarget) -> Js {
        let old = self == Self::V2;
        let (method, args) = match target {
            LootTarget::Entity { ids, tag: t } | LootTarget::Block { ids, tag: t, .. } => {
                let mut args = strings(ids);
                if let Some(t) = t {
                    require_id(t)?;
                    args.push(tag(t))
                }
                let name = if let LootTarget::Block { regex, .. } = target {
                    if let Some(re) = regex {
                        if re.trim().is_empty() {
                            return Err("Empty selector");
                        }
                        args.push(format!("new RegExp({})", quote(re)))
                    }
                    if old {
                        "addBlockLootModifier"
                    } else {
                        "addBlockModifier"
                    }
                } else if old {
                    "addEntityLootModifier"
                } else {
                    "addEntityModifier"
                };
                (name, args)
            }
            LootTarget::Table {
                ids,
                regex,
                mod_id,
                loot_types,
            } => {
                let mut args = strings(ids);
                if let Some(re) = regex {
                    if re.trim().is_empty() {
                        return Err("Empty selector");
                    }
                    args.push(format!("new RegExp({})", quote(re)))
                }
                if let Some(m) = mod_id {
                    if m.is_empty()
                        || !m.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                        })
                    {
                        return Err("Invalid mod ID");
                    }
                    args.push(format!("/^{m}:.*/"))
                }
                if old && !args.is_empty() && !loot_types.is_empty() {
                    return Err("LootJS 2 needs separate table and loot type rules");
                }
                for ty in loot_types {
                    if old
                        && !matches!(
                            ty,
                            LootType::Block
                                | LootType::Chest
                                | LootType::Entity
                                | LootType::Fishing
                                | LootType::Gift
                                | LootType::Unknown
                        )
                    {
                        return Err("Unsupported LootType in LootJS 2");
                    }
                    let name = serde_json::to_value(ty).unwrap();
                    args.push(format!(
                        "LootType.{}",
                        name.as_str().unwrap().to_uppercase()
                    ))
                }
                (
                    if !old {
                        "addTableModifier"
                    } else if loot_types.is_empty() {
                        "addLootTableModifier"
                    } else {
                        "addLootTypeModifier"
                    },
                    args,
                )
            }
        };
        if args.is_empty() {
            return Err("Empty modifier target");
        }
        let args = if old { args.join(", ") } else { list(args)? };
        Ok(format!("{method}({args})"))
    }
    fn filter(self, f: &ItemFilterSpec) -> Js {
        use ItemFilterSpec::*;
        match f {
            Id(id) | Tag(id) | Mod(id) | HasComponent(id) | HasEnchantment { id, .. } => {
                require_id(id)?
            }
            _ => (),
        }
        let old = self == Self::V2;
        Ok(match f {
            Any => if old {
                "ItemFilter.ALWAYS_TRUE"
            } else {
                "ItemFilter.ANY"
            }
            .into(),
            None => if old {
                "ItemFilter.ALWAYS_FALSE"
            } else {
                "ItemFilter.NONE"
            }
            .into(),
            Id(s) => quote(s),
            Tag(s) => tag(s),
            Mod(s) => quote(&format!("@{s}")),
            Not(_) if old => return Err("Nested Not filters require the LootJS 3 exporter"),
            Not(f) => format!("ItemFilter.not({})", self.filter(f)?),
            HasComponent(_) if old => return Err("HasComponent requires LootJS 3"),
            HasComponent(s) => format!("ItemFilter.hasComponent({})", quote(s)),
            HasEnchantment { id, min, max } => {
                let level = if min.is_none() && max.is_none() {
                    String::new()
                } else {
                    let lo = min.unwrap_or(0);
                    let hi = max.unwrap_or(i32::MAX as u32);
                    if lo > hi {
                        return Err("Invalid enchantment levels");
                    }
                    if old {
                        format!(", {lo}, {hi}")
                    } else {
                        format!(", [{lo}, {hi}]")
                    }
                };
                format!("ItemFilter.hasEnchantment({}{level})", quote(id))
            }
        })
    }

    fn condition(self, c: &LootConditionRule) -> Js {
        if let LootCondition::DamageSourceTag { tag_id } = &c.condition {
            require_id(tag_id)?;
        }
        use LootCondition::*;
        let old = self == Self::V2;
        let mut standalone = false;
        let call = match &c.condition {
            RandomChance { probability: p } => format!("randomChance({})", probability(*p)?),
            RandomChanceWithLooting {
                base,
                per_level,
                max_level,
            } => {
                probability(*base)?;
                probability(*per_level)?;
                if old {
                    format!("randomChanceWithLooting({base}, {per_level})")
                } else {
                    let levels = (0..=*max_level)
                        .map(|i| (base + per_level * f64::from(i)).min(1.0).to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("randomChanceWithEnchantment('minecraft:looting', [{levels}])")
                }
            }
            KilledByPlayer => "killedByPlayer()".into(),
            Biome { ids_or_tags: ids }
            | Dimension { ids }
            | Structure {
                ids_or_tags: ids, ..
            } => {
                let args = strings(ids);
                let selector = list(args.clone())?;
                let values = args.join(", ");
                match &c.condition {
                    Biome { .. } if old => format!("anyBiome({values})"),
                    Biome { .. } => format!("matchBiome({selector})"),
                    Structure { exact, .. } if old => format!("anyStructure([{values}], {exact})"),
                    Structure { exact, .. } => format!("matchStructure({selector}, {exact})"),
                    _ if old => format!("anyDimension({values})"),
                    _ if ids.len() == 1 => format!("matchDimension({selector})"),
                    _ => {
                        standalone = true;
                        let calls = args
                            .iter()
                            .map(|id| format!("LootCondition.matchDimension({id})"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("matchAnyOf({calls})")
                    }
                }
            }
            Tool { filter } if !old => format!("matchTool({})", self.filter(filter)?),
            MainHand { filter } | Tool { filter } => {
                format!("matchMainHand({})", self.filter(filter)?)
            }
            Weather {
                raining,
                thundering,
            } => {
                if old {
                    let fields = [("raining", raining), ("thundering", thundering)]
                        .into_iter()
                        .filter_map(|(k, v)| v.map(|b| format!("{k}: {b}")))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("weatherCheck({{ {fields} }})")
                } else {
                    format!(
                        "matchWeather({}, {})",
                        serde_json::json!(raining),
                        serde_json::json!(thundering)
                    )
                }
            }
            Time { period, min, max } => {
                if min > max || period.is_some_and(|p| p <= 0) {
                    return Err("Invalid time range");
                }
                let prefix = period.map(|p| format!("{p}, ")).unwrap_or_default();
                let method = if old { "timeCheck" } else { "matchTime" };
                format!("{method}({prefix}{min}, {max})")
            }
            DamageSourceTag { .. } if old => return Err("DamageSourceTag requires LootJS 3"),
            DamageSourceTag { tag_id } => format!(
                "matchDamageSource({{ tags: [{{ id: {}, expected: true }}] }})",
                quote(tag_id.trim_start_matches('#'))
            ),
        };
        if old && c.negate {
            return Ok(format!(".not(n => n.{call})"));
        }
        if standalone || c.negate {
            let suffix = if c.negate { ".not()" } else { "" };
            return Ok(format!(".addCondition(LootCondition.{call}{suffix})"));
        }
        Ok(format!(".{call}"))
    }

    fn entry(self, entry: &LootEntrySpec, weighted: bool) -> Js {
        use LootEntrySpec::*;
        match entry {
            Item { id, .. } | Tag { tag_id: id, .. } | TableReference { table_id: id } => {
                require_id(id)?
            }
            Empty => (),
        }
        let old = self == Self::V2;
        match entry {
            Item {
                id,
                count,
                chance,
                looting_bonus,
                ore_fortune,
            } => {
                let bounds = range(count)?;
                let id = quote(id);
                if old
                    && ((weighted && count.min != count.max)
                        || looting_bonus.is_some()
                        || *ore_fortune
                        || (weighted && chance.is_some()))
                {
                    return Err(
                        "LootJS 2 needs fixed item counts, no bonus and no extra weighted chance",
                    );
                }
                let mut js = if !old {
                    format!("LootEntry.of({id}).setCount({bounds})")
                } else if weighted {
                    if count.min == 1 {
                        format!("Item.of({id})")
                    } else {
                        format!("Item.of({id}, {})", count.min)
                    }
                } else if count.min != count.max || count.min == 0 {
                    // The single-provider overload sets the count in LootJS 2.
                    format!("LootEntry.of({id}).limitCount({bounds})")
                } else {
                    format!("LootEntry.of({id}, {})", count.min)
                };
                if let Some(p) = chance
                    && *p != 1.
                {
                    js += &format!(".when(c => c.randomChance({}))", probability(*p)?)
                }
                if let Some(b) = looting_bonus {
                    js += &format!(".applyEnchantmentBonus({})", range(b)?)
                }
                if *ore_fortune {
                    js += ".applyOreBonus('minecraft:fortune')"
                }
                Ok(js)
            }
            TableReference { .. } if old => Err("TableReference requires LootJS 3"),
            _ if old => Err("LootJS 2 supports only item entries in this exporter"),
            TableReference { table_id } => Ok(format!("LootEntry.reference({})", quote(table_id))),
            Tag { tag_id, expanded } => Ok(format!(
                "LootEntry.tag({}, {expanded})",
                quote(tag_id.trim_start_matches('#'))
            )),
            Empty => Ok("LootEntry.empty()".into()),
        }
    }
    fn action(self, a: &LootActionRule, direct: bool, conditions: &str) -> Js {
        use LootActionRule::*;
        if let RemoveTag { tag_id: id } | RemoveReference { table_id: id } = a {
            require_id(id)?;
        }
        let old = self == Self::V2;
        if direct && !conditions.is_empty() && !matches!(a, AddEntry(_) | AddWeightedPool { .. }) {
            return Err("DirectTable conditions require entries or pools");
        }
        match a {
            ClearTable if direct => Ok("    t.clear();\n".into()),
            RemoveTag { tag_id } if direct => Ok(format!("    t.removeTag({});\n", tag(tag_id))),
            RemoveReference { table_id } if direct => {
                Ok(format!("    t.removeReference({});\n", quote(table_id)))
            }
            ClearTable | RemoveTag { .. } | RemoveReference { .. } => {
                Err("ClearTable, RemoveTag and RemoveReference require DirectTable in LootJS 3")
            }
            RemoveLoot { filter } if direct => {
                Ok(format!("    t.removeItem({});\n", self.filter(filter)?))
            }
            RemoveLoot { filter } => Ok(format!(".removeLoot({})", self.filter(filter)?)),
            ReplaceLoot { .. } | DropExperience { .. } if direct => {
                Err("ReplaceLoot and DropExperience require Modifier mode")
            }
            ReplaceLoot {
                filter,
                replacement,
                preserve_count,
            } => Ok(format!(
                ".replaceLoot({}, {}, {preserve_count})",
                self.filter(filter)?,
                self.entry(replacement, false)?
            )),
            DropExperience { amount } => {
                let bounds = range(amount)?;
                if old && amount.min != amount.max {
                    return Err("LootJS 2 needs fixed experience");
                }
                if old {
                    Ok(format!(".dropExperience({})", amount.min))
                } else {
                    Ok(format!(".dropExperience({bounds})"))
                }
            }
            AddEntry(e) => {
                let mut entry = self.entry(e, false)?;
                if direct {
                    if !conditions.is_empty() {
                        entry += &format!(".when(c => c{conditions})")
                    }
                    Ok(format!("    t.firstPool().addEntry({entry});\n"))
                } else {
                    Ok(format!(".addLoot({entry})"))
                }
            }
            AddWeightedPool {
                rolls,
                bonus_rolls,
                entries,
            } => {
                let rolls = range(rolls)?;
                if entries.is_empty() || entries.iter().any(|e| e.weight <= 0) {
                    return Err("Pool needs entries with positive weights");
                }
                let mut items = Vec::new();
                for e in entries {
                    let entry = self.entry(&e.entry, true)?;
                    let weight = e.weight;
                    items.push(if old {
                        format!("{entry}.withChance({weight})")
                    } else {
                        format!("      p.addEntry({entry}.withWeight({weight}));\n")
                    });
                }
                if old {
                    if bonus_rolls.is_some() {
                        return Err("Bonus rolls require LootJS 3");
                    }
                    return Ok(format!(".addWeightedLoot({rolls}, [{}])", items.join(", ")));
                }
                let mut pool = format!("p => {{\n      p.rolls({rolls});\n");
                if let Some(b) = bonus_rolls {
                    pool += &format!("      p.bonusRolls({});\n", range(b)?)
                }
                if direct && !conditions.is_empty() {
                    pool += &format!("      p.when(c => c{conditions});\n")
                }
                pool += &items.concat();
                pool += "    }";
                if direct {
                    Ok(format!("    t.createPool({pool});\n"))
                } else {
                    Ok(format!(".pool({pool})"))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LootActionRule::*;
    fn item() -> LootEntrySpec {
        LootEntrySpec::Item {
            id: "demo:gem".into(),
            count: NumberRange { min: 1, max: 1 },
            chance: None,
            looting_bonus: None,
            ore_fortune: false,
        }
    }
    fn rule() -> LootRule {
        LootRule {
            id: "r".into(),
            enabled: true,
            name: "Лут".into(),
            native_count: 0,
            mode: LootMode::Modifier,
            target: LootTarget::Entity {
                ids: vec!["demo:mob".into()],
                tag: None,
            },
            conditions: vec![],
            actions: vec![
                RemoveLoot {
                    filter: ItemFilterSpec::Any,
                },
                AddWeightedPool {
                    rolls: NumberRange { min: 1, max: 3 },
                    bonus_rolls: None,
                    entries: vec![WeightedLootEntry {
                        entry: item(),
                        weight: 7,
                    }],
                },
            ],
        }
    }
    #[test]
    fn incomplete_slots_do_not_export_empty_ids() {
        let mut r = rule();
        let mut e = item();
        if let LootEntrySpec::Item { id, .. } = &mut e {
            id.clear()
        }
        r.actions.push(AddEntry(e));
        let project = LootPatchset { rules: vec![r] };
        for out in [
            LootJsV2Exporter.export(&project),
            LootJsV3Exporter.export(&project),
        ] {
            assert!(out.script.is_empty());
            assert_eq!(out.warnings[0].message, "Missing ID");
        }
    }
    #[test]
    fn resetting_reloaded_native_pair_keeps_manual_drop_with_same_id() {
        let tmp = tempfile::tempdir().unwrap();
        let mut r = rule();
        r.actions = vec![AddEntry(item())];
        let manual = r.clone();
        r.set_native(
            0..0,
            vec![
                RemoveLoot {
                    filter: ItemFilterSpec::Id("demo:gem".into()),
                },
                AddEntry(item()),
            ],
        );
        LootPatchset { rules: vec![r] }.save(tmp.path()).unwrap();
        let mut p = LootPatchset::load(tmp.path()).unwrap();
        let rule = &mut p.rules[0];
        let span = rule.native_range("demo:gem");
        assert_eq!(span, 0..2);
        rule.set_native(span, vec![]);
        assert_eq!(*rule, manual);
    }
    #[test]
    fn round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let mut p = LootPatchset::load(game).unwrap();
        assert!(p.rules.is_empty());
        p.rules.push(rule());
        p.save(game).unwrap();
        assert!(game.join(".modklin/loot_rules.json").is_file());
        assert_eq!(LootPatchset::load(game).unwrap(), p);
        let out = LootJsV3Exporter.export(&p);
        out.write_script(game).unwrap();
        assert_eq!(
            std::fs::read_to_string(game.join("kubejs/server_scripts/modklin-loot.js")).unwrap(),
            out.script
        );
    }
    #[test]
    fn modifiers_v3() {
        let mut r = rule();
        r.conditions = vec![
            LootConditionRule {
                negate: true,
                condition: LootCondition::KilledByPlayer,
            },
            LootConditionRule {
                negate: false,
                condition: LootCondition::DamageSourceTag {
                    tag_id: "#demo:fire".into(),
                },
            },
            LootConditionRule {
                negate: false,
                condition: LootCondition::RandomChanceWithLooting {
                    base: 0.25,
                    per_level: 0.25,
                    max_level: 2,
                },
            },
        ];
        let out = LootJsV3Exporter.export(&LootPatchset { rules: vec![r] });
        assert!(out.warnings.is_empty());
        for part in [
            "LootJS.modifiers(e =>",
            "addEntityModifier('demo:mob')",
            ".addCondition(LootCondition.killedByPlayer().not())",
            "matchDamageSource({ tags: [{ id: 'demo:fire', expected: true }] })",
            "randomChanceWithEnchantment('minecraft:looting', [0.25, 0.5, 0.75])",
            "removeLoot(ItemFilter.ANY)",
            ".pool(p =>",
            "p.rolls([1, 3])",
            "p.addEntry(LootEntry.of('demo:gem').setCount([1, 1]).withWeight(7))",
        ] {
            assert!(out.script.contains(part), "{}", out.script)
        }
        assert!(!out.script.contains("setWeight"));
    }
    #[test]
    fn direct_tables() {
        let mut r = rule();
        r.target = LootTarget::Table {
            ids: vec!["demo:a".into(), "demo:b".into()],
            regex: None,
            mod_id: None,
            loot_types: vec![],
        };
        r.mode = LootMode::DirectTable;
        r.actions.insert(0, ClearTable);
        r.actions.push(AddEntry(item()));
        let p = LootPatchset { rules: vec![r] };
        let js = LootJsV3Exporter.export(&p).script;
        assert!(js.contains("LootJS.lootTables(e =>"));
        for id in ["demo:a", "demo:b"] {
            assert!(js.contains(&format!("if (e.hasLootTable('{id}')) {{\n    const t = e.getLootTable('{id}');\n    t.clear();")))
        }
        for part in ["t.createPool(", "t.firstPool().addEntry(", "t.removeItem("] {
            assert_eq!(js.matches(part).count(), 2)
        }
        assert_eq!(LootJsV2Exporter.export(&p).warnings.len(), 1);
    }
    #[test]
    fn legacy_skips_unsupported_targets_and_conditions() {
        let mut vault = rule();
        vault.id = "vault".into();
        vault.target = LootTarget::Table {
            ids: vec![],
            regex: None,
            mod_id: None,
            loot_types: vec![LootType::Vault],
        };
        let mut damage = rule();
        damage.id = "damage".into();
        damage.conditions.push(LootConditionRule {
            negate: true,
            condition: LootCondition::DamageSourceTag {
                tag_id: "demo:fire".into(),
            },
        });
        let mut block = rule();
        block.target = LootTarget::Block {
            ids: vec![],
            tag: Some("demo:ores".into()),
            regex: None,
        };
        let p = LootPatchset {
            rules: vec![vault, block, damage],
        };
        let out = LootJsV2Exporter.export(&p);
        assert_eq!(out.warnings.len(), 2);
        assert_eq!(out.warnings[0].rule_id, "vault");
        assert_eq!(out.warnings[1].rule_id, "damage");
        assert!(out.script.contains("addBlockLootModifier('#demo:ores')"));
        assert!(!out.script.contains("addEntityLootModifier"));
        let modern = exporter(&VersionProfile::default(), None).export(&p);
        assert!(modern.script.contains("addTableModifier(LootType.VAULT)"));
        assert!(modern.script.contains("addBlockModifier('#demo:ores')"));
    }
    #[test]
    fn legacy_and_override() {
        let profile = VersionProfile::detect(Some("1.20.1"), Some("Forge"));
        let mut rules = vec![rule()];
        for action in [
            ClearTable,
            RemoveLoot {
                filter: ItemFilterSpec::HasComponent("demo:c".into()),
            },
            AddEntry(LootEntrySpec::TableReference {
                table_id: "demo:t".into(),
            }),
        ] {
            let mut r = rule();
            r.actions.push(action);
            rules.push(r)
        }
        let mut off = rule();
        off.enabled = false;
        rules.push(off);
        let p = LootPatchset { rules };
        let out = exporter(&profile, None).export(&p);
        assert_eq!(out.warnings.len(), 3);
        assert_eq!(out.script.matches("addEntityLootModifier").count(), 1);
        assert!(out.script.contains(".removeLoot(ItemFilter.ALWAYS_TRUE).addWeightedLoot([1, 3], [Item.of('demo:gem').withChance(7)])"));
        assert!(
            exporter(&profile, Some(Version::V3))
                .export(&p)
                .script
                .contains("addEntityModifier")
        );
    }

    #[test]
    fn fabric_block_condition() {
        use crate::mc_version_profile::{
            ModLoader::Fabric, ScriptBackend::CraftTweaker, parse_version,
        };
        for v in ["1.18.2", "1.19.2", "1.20.1", "1.21.1"] {
            let p = VersionProfile::new(parse_version(v).unwrap(), Fabric, Some(CraftTweaker));
            let mut r = rule();
            r.target = LootTarget::Block {
                ids: vec!["demo:ore".into()],
                tag: None,
                regex: None,
            };
            r.actions = vec![AddEntry(item())];
            let o = exporter(&p, None).export(&LootPatchset { rules: vec![r] });
            assert!(o.script.contains(
                "LootConditions.only(BlockStatePropertyLootCondition.create(<block:demo:ore>))"
            ));
            assert!(!o.script.contains("LootTableIdLootCondition"))
        }
    }
    #[test]
    fn table_condition_matrix() {
        use crate::mc_version_profile::{ModLoader::*, ScriptBackend::*, parse_version};
        let mut r = rule();
        r.target = LootTarget::Table {
            ids: vec!["demo:chest".into()],
            regex: None,
            mod_id: None,
            loot_types: vec![],
        };
        r.actions = vec![AddEntry(item())];
        let data = LootPatchset { rules: vec![r] };
        for v in [
            "1.12.2", "1.16.5", "1.18.2", "1.19.2", "1.20.1", "1.21.1", "26.1.2",
        ] {
            let version = parse_version(v).unwrap();
            for &l in version.loaders() {
                for backend in [KubeJS, CraftTweaker, DatapackOnly] {
                    let p = VersionProfile::new(version, l, Some(backend));
                    if p.script_backend != backend {
                        continue;
                    }
                    let o = exporter(&p, None).export(&data);
                    if p.disabled() || !p.capabilities.supports_loot_scripts {
                        assert!(o.script.is_empty());
                        continue;
                    }
                    if p.ct() {
                        let supported =
                            v == "1.21.1" || l == Forge && !matches!(v, "1.12.2" | "1.16.5");
                        assert_eq!(o.script.contains("LootTableIdLootCondition"), supported);
                        assert_eq!(
                            o.script
                                .contains("LootConditionBuilder.create().add<LootTableId>"),
                            v == "1.16.5"
                        );
                        assert_eq!(
                            o.script.contains("loot.modifiers.register"),
                            supported || v == "1.16.5"
                        );
                        assert_eq!(o.warnings.is_empty(), !o.script.is_empty());
                    } else {
                        assert!(
                            o.script.contains(if p.legacy_js() {
                                "onEvent('lootjs'"
                            } else {
                                "LootJS.modifiers"
                            }),
                            "{v} {l:?}"
                        )
                    }
                }
            }
        }
    }
}
