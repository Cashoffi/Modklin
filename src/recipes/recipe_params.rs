use crate::recipe_ir::OutputDisplay;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub const MAX_DEPTH: usize = 8;
pub const MAX_NODES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParamKind {
    // Specialized confirmed types
    ItemId,
    TagId,
    FluidId,
    ChemicalId,
    Energy,
    Duration,
    Count,
    Chance,
    Range { min_key: String, max_key: String },
    MinMaxObject,
    Components,
    Conditions,
    // Generic fallback types
    Number { is_float: bool },
    Bool,
    String,
    Null,
    Array,
    Object,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnlyReason {
    StructuralId,
    AmbiguousResource,
    AmbiguousChance,
    AmbiguousRange,
    DepthOrSizeLimit,
    UnsupportedShape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamNode {
    /// RFC 6901 JSON Pointer from root of raw_json (e.g. "/requirements/arcana").
    pub pointer: String,
    /// Original JSON key or array index (e.g. "arcana", "0").
    pub key: String,
    /// Semantic kind inferred from key name, sibling context, and value shape.
    pub kind: ParamKind,
    /// Optional unit hint (e.g. "ticks", "mB", "FE", "RF/t").
    pub unit: Option<String>,
    /// True if editing is blocked because the mapping is ambiguous or unsafe.
    pub read_only: bool,
    /// Optional reason why this node is read-only.
    pub read_only_reason: Option<ReadOnlyReason>,
    /// Child nodes for containers.
    pub children: Vec<ParamNode>,
}

#[derive(Clone, Debug)]
pub struct ParamTree {
    pub nodes: Vec<ParamNode>,
    pub truncated: bool,
    pub ambiguous_count: usize,
}

fn escape_pointer(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

fn norm_key(key: &str) -> String {
    key.replace(['_', '-', ' '], "").to_ascii_lowercase()
}

fn is_conditions_key(key: &str) -> bool {
    matches!(
        norm_key(key).as_str(),
        "conditions"
            | "neoforge:conditions"
            | "forge:conditions"
            | "fabric:loadconditions"
            | "loadconditions"
    )
}

fn is_components_key(key: &str) -> bool {
    matches!(
        norm_key(key).as_str(),
        "components" | "component" | "datacomponents" | "patch"
    )
}

fn is_minmax_key(key: &str) -> bool {
    let n = norm_key(key);
    n.contains("requirements")
        || n.contains("bounds")
        || n.contains("minmax")
        || n.ends_with("limits")
        || n.ends_with("range")
}

fn is_chance_key(key: &str) -> bool {
    matches!(
        norm_key(key).as_str(),
        "chance"
            | "probability"
            | "secondarychance"
            | "extrachance"
            | "additionalchance"
            | "dropchance"
            | "outputchance"
            | "bonuschance"
    )
}

fn is_primary_chance_key(key: &str) -> bool {
    matches!(norm_key(key).as_str(), "chance" | "probability")
}

fn is_bonus_chance_key(key: &str) -> bool {
    matches!(
        norm_key(key).as_str(),
        "extrachance" | "additionalchance" | "bonuschance"
    )
}

fn is_count_key(key: &str) -> bool {
    matches!(
        norm_key(key).as_str(),
        "count" | "amount" | "quantity" | "stacksize" | "volume" | "mb"
    )
}

fn is_fluid_context(
    key: &str,
    parent_key: Option<&str>,
    parent_obj: Option<&serde_json::Map<String, Value>>,
) -> bool {
    let k = norm_key(key);
    if k.contains("fluid") || k == "liquid" || k == "mb" {
        return true;
    }
    if let Some(p) = parent_key {
        let pn = norm_key(p);
        if pn.contains("fluid") || pn == "liquid" {
            return true;
        }
    }
    parent_obj.is_some_and(|m| {
        m.contains_key("fluid")
            || m.contains_key("fluid_tag")
            || m.contains_key("fluidTag")
            || m.get("type")
                .and_then(Value::as_str)
                .is_some_and(|t| t.contains("fluid"))
    })
}

fn is_chemical_context(
    key: &str,
    parent_key: Option<&str>,
    parent_obj: Option<&serde_json::Map<String, Value>>,
) -> bool {
    let k = norm_key(key);
    if matches!(
        k.as_str(),
        "chemical" | "gas" | "slurry" | "infusetype" | "pigment"
    ) || k.contains("chemical")
    {
        return true;
    }
    if let Some(p) = parent_key {
        let pn = norm_key(p);
        if pn.contains("chemical") || pn.contains("gas") || pn.contains("slurry") {
            return true;
        }
    }
    parent_obj.is_some_and(|m| {
        ["chemical", "gas", "slurry", "infuse_type", "pigment"]
            .iter()
            .any(|k| m.contains_key(*k))
    })
}

fn is_item_context(
    parent_key: Option<&str>,
    parent_obj: Option<&serde_json::Map<String, Value>>,
) -> bool {
    if let Some(obj) = parent_obj
        && ["count", "chance", "probability", "components", "component"]
            .iter()
            .any(|k| obj.contains_key(*k))
    {
        return true;
    }
    parent_key.is_some_and(|p| {
        let n = norm_key(p);
        matches!(
            n.as_str(),
            "result"
                | "results"
                | "output"
                | "outputs"
                | "outputitem"
                | "inputitem"
                | "ingredient"
                | "ingredients"
                | "input"
                | "inputs"
                | "item"
                | "catalyst"
                | "secondary"
                | "secondaries"
        )
    })
}

fn detect_resource_ambiguity(
    parent_obj: Option<&serde_json::Map<String, Value>>,
    key: &str,
) -> bool {
    let Some(obj) = parent_obj else {
        return false;
    };
    const RESOURCE_KEYS: [&str; 6] = ["item", "items", "tag", "fluid", "chemical", "gas"];
    if !RESOURCE_KEYS.contains(&key) {
        return false;
    }
    RESOURCE_KEYS
        .iter()
        .filter(|k| obj.contains_key(**k))
        .count()
        >= 2
}

fn detect_range_pair(obj: &serde_json::Map<String, Value>) -> Option<Result<(String, String), ()>> {
    const PAIRS: [(&str, &str); 3] = [
        ("min", "max"),
        ("min_inclusive", "max_inclusive"),
        ("lower", "upper"),
    ];
    let mut matched = Vec::new();
    for (lo, hi) in PAIRS {
        if obj.contains_key(lo) || obj.contains_key(hi) {
            matched.push((lo, hi));
        }
    }
    if matched.is_empty() {
        return None;
    }
    if matched.len() > 1 {
        return Some(Err(()));
    }
    let (lo, hi) = matched[0];
    if let (Some(lv), Some(hv)) = (obj.get(lo), obj.get(hi)) {
        if lv.is_number() && hv.is_number() {
            return Some(Ok((lo.to_owned(), hi.to_owned())));
        }
        return Some(Err(()));
    }
    None
}

fn detect_energy_string(s: &str) -> Option<&'static str> {
    let lower = s.trim().to_ascii_lowercase();
    for (suffix, unit) in [
        ("fe/t", "FE/t"),
        ("rf/t", "RF/t"),
        ("eu/t", "EU/t"),
        ("j/t", "J/t"),
        ("mj/t", "MJ/t"),
        ("fe", "FE"),
        ("rf", "RF"),
        ("eu", "EU"),
        ("mj", "MJ"),
        ("mana", "mana"),
        ("j", "J"),
    ] {
        if let Some(num) = lower.strip_suffix(suffix) {
            let num = num.trim();
            if !num.is_empty() && num.parse::<f64>().is_ok_and(f64::is_finite) {
                return Some(unit);
            }
        }
    }
    None
}

fn detect_chance_ambiguity(parent_obj: Option<&serde_json::Map<String, Value>>, key: &str) -> bool {
    let Some(obj) = parent_obj else {
        return false;
    };
    if is_primary_chance_key(key) {
        obj.keys().any(|k| is_bonus_chance_key(k))
    } else if is_bonus_chance_key(key) {
        obj.keys().any(|k| is_primary_chance_key(k))
    } else {
        false
    }
}

fn sibling_count(raw: &Value, node_pointer: &str) -> u64 {
    let Some((parent_ptr, _)) = node_pointer.rsplit_once('/') else {
        return 1;
    };
    raw.pointer(parent_ptr)
        .and_then(|p| p.get("count").or_else(|| p.get("amount")))
        .and_then(Value::as_u64)
        .unwrap_or(1)
}

/// Format a chance field preview using the shared `OutputDisplay` rules (never clamping to 1.0).
pub fn chance_display(raw: &Value, node: &ParamNode) -> Option<OutputDisplay> {
    let chance = raw.pointer(&node.pointer)?.as_f64()?;
    if !chance.is_finite() || chance < 0.0 {
        return None;
    }
    let count = sibling_count(raw, &node.pointer);
    Some(OutputDisplay::new(count, chance))
}

/// Returns true if a range node currently has inverted bounds (`min > max`).
pub fn is_range_inverted(raw: &Value, node: &ParamNode) -> bool {
    let ParamKind::Range { min_key, max_key } = &node.kind else {
        return false;
    };
    let Some(obj) = raw.pointer(&node.pointer).and_then(Value::as_object) else {
        return false;
    };
    match (
        obj.get(min_key).and_then(Value::as_f64),
        obj.get(max_key).and_then(Value::as_f64),
    ) {
        (Some(lo), Some(hi)) => lo > hi,
        _ => false,
    }
}

/// Analyze a recipe `raw_json` recursively into a typed parameter tree.
pub fn analyze(raw: &Value) -> ParamTree {
    let mut tree = ParamTree {
        nodes: Vec::new(),
        truncated: false,
        ambiguous_count: 0,
    };
    let mut count = 0usize;
    if let Some(map) = raw.as_object() {
        for (key, value) in map {
            if count >= MAX_NODES {
                tree.truncated = true;
                break;
            }
            let pointer = format!("/{}", escape_pointer(key));
            let node = build_node(
                key,
                value,
                None,
                Some(map),
                1,
                pointer,
                &mut count,
                &mut tree.truncated,
                &mut tree.ambiguous_count,
            );
            tree.nodes.push(node);
        }
    }
    tree
}

#[allow(clippy::too_many_arguments)]
fn build_node(
    key: &str,
    value: &Value,
    parent_key: Option<&str>,
    parent_obj: Option<&serde_json::Map<String, Value>>,
    depth: usize,
    pointer: String,
    count: &mut usize,
    truncated: &mut bool,
    ambiguous_count: &mut usize,
) -> ParamNode {
    *count += 1;
    let structural = depth == 1 && matches!(key, "type" | "id");
    let k_norm = norm_key(key);

    if structural {
        return ParamNode {
            pointer,
            key: key.to_owned(),
            kind: if value.is_string() {
                ParamKind::String
            } else {
                ParamKind::Object
            },
            unit: None,
            read_only: true,
            read_only_reason: Some(ReadOnlyReason::StructuralId),
            children: Vec::new(),
        };
    }

    if depth > MAX_DEPTH {
        *truncated = true;
        return ParamNode {
            pointer,
            key: key.to_owned(),
            kind: match value {
                Value::Object(_) => ParamKind::Object,
                Value::Array(_) => ParamKind::Array,
                Value::Number(n) => ParamKind::Number {
                    is_float: n.is_f64(),
                },
                Value::Bool(_) => ParamKind::Bool,
                Value::String(_) => ParamKind::String,
                Value::Null => ParamKind::Null,
            },
            unit: None,
            read_only: true,
            read_only_reason: Some(ReadOnlyReason::DepthOrSizeLimit),
            children: Vec::new(),
        };
    }

    match value {
        Value::Object(map) => {
            let mut read_only = false;
            let mut read_only_reason = None;
            let kind = if is_conditions_key(key) {
                ParamKind::Conditions
            } else if is_components_key(key) {
                ParamKind::Components
            } else if let Some(pair) = detect_range_pair(map) {
                match pair {
                    Ok((min_key, max_key)) => ParamKind::Range { min_key, max_key },
                    Err(()) => {
                        read_only = true;
                        read_only_reason = Some(ReadOnlyReason::AmbiguousRange);
                        *ambiguous_count += 1;
                        ParamKind::Object
                    }
                }
            } else if is_minmax_key(key) {
                ParamKind::MinMaxObject
            } else {
                ParamKind::Object
            };

            let mut children = Vec::new();
            for (ck, cv) in map {
                if *count >= MAX_NODES {
                    *truncated = true;
                    break;
                }
                let child_ptr = format!("{}/{}", pointer, escape_pointer(ck));
                let mut child = build_node(
                    ck,
                    cv,
                    Some(key),
                    Some(map),
                    depth + 1,
                    child_ptr,
                    count,
                    truncated,
                    ambiguous_count,
                );
                if read_only && !child.read_only {
                    child.read_only = true;
                    child.read_only_reason = read_only_reason;
                }
                children.push(child);
            }
            ParamNode {
                pointer,
                key: key.to_owned(),
                kind,
                unit: None,
                read_only,
                read_only_reason,
                children,
            }
        }
        Value::Array(items) => {
            let kind = if is_conditions_key(key) {
                ParamKind::Conditions
            } else {
                ParamKind::Array
            };
            let mut children = Vec::new();
            for (idx, item) in items.iter().enumerate() {
                if *count >= MAX_NODES {
                    *truncated = true;
                    break;
                }
                let idx_str = idx.to_string();
                let child_ptr = format!("{pointer}/{idx_str}");
                children.push(build_node(
                    &idx_str,
                    item,
                    Some(key),
                    None,
                    depth + 1,
                    child_ptr,
                    count,
                    truncated,
                    ambiguous_count,
                ));
            }
            ParamNode {
                pointer,
                key: key.to_owned(),
                kind,
                unit: None,
                read_only: false,
                read_only_reason: None,
                children,
            }
        }
        Value::Number(n) => {
            let mut read_only = false;
            let mut read_only_reason = None;
            let mut unit = None;
            let kind = if is_chance_key(key) {
                if detect_chance_ambiguity(parent_obj, key) {
                    read_only = true;
                    read_only_reason = Some(ReadOnlyReason::AmbiguousChance);
                    *ambiguous_count += 1;
                }
                ParamKind::Chance
            } else if crate::recipe_patch::is_time_param(&k_norm) {
                unit = Some("ticks".into());
                ParamKind::Duration
            } else if let Some((u, _, tick)) = crate::recipe_patch::energy_shape(key) {
                let u = if !u.is_empty() {
                    u
                } else {
                    parent_obj
                        .and_then(|m| {
                            ["unit", "energy_unit", "energyUnit"]
                                .iter()
                                .find_map(|k| m.get(*k).and_then(Value::as_str))
                        })
                        .unwrap_or("FE")
                };
                unit = Some(if tick && !u.contains('/') {
                    format!("{u}/t")
                } else {
                    u.to_owned()
                });
                ParamKind::Energy
            } else if is_count_key(key) {
                if is_fluid_context(key, parent_key, parent_obj)
                    || is_chemical_context(key, parent_key, parent_obj)
                {
                    unit = Some("mB".into());
                }
                ParamKind::Count
            } else {
                ParamKind::Number {
                    is_float: n.is_f64(),
                }
            };
            ParamNode {
                pointer,
                key: key.to_owned(),
                kind,
                unit,
                read_only,
                read_only_reason,
                children: Vec::new(),
            }
        }
        Value::Bool(_) => ParamNode {
            pointer,
            key: key.to_owned(),
            kind: ParamKind::Bool,
            unit: None,
            read_only: false,
            read_only_reason: None,
            children: Vec::new(),
        },
        Value::String(s) => {
            let mut read_only = false;
            let mut read_only_reason = None;
            let mut unit = None;
            if detect_resource_ambiguity(parent_obj, key) {
                read_only = true;
                read_only_reason = Some(ReadOnlyReason::AmbiguousResource);
                *ambiguous_count += 1;
            }
            let kind = if let Some(u) = detect_energy_string(s) {
                unit = Some(u.to_owned());
                ParamKind::Energy
            } else if matches!(k_norm.as_str(), "tag" | "fluidtag" | "chemicaltag")
                || (s.starts_with('#') && s.contains(':'))
            {
                ParamKind::TagId
            } else if is_fluid_context(key, parent_key, parent_obj)
                && matches!(k_norm.as_str(), "fluid" | "fluidid" | "id" | "liquid")
            {
                ParamKind::FluidId
            } else if is_chemical_context(key, parent_key, parent_obj)
                && matches!(
                    k_norm.as_str(),
                    "chemical" | "gas" | "slurry" | "infusetype" | "pigment" | "id"
                )
            {
                ParamKind::ChemicalId
            } else if matches!(k_norm.as_str(), "item" | "items")
                || (k_norm == "id" && is_item_context(parent_key, parent_obj))
            {
                ParamKind::ItemId
            } else {
                ParamKind::String
            };
            ParamNode {
                pointer,
                key: key.to_owned(),
                kind,
                unit,
                read_only,
                read_only_reason,
                children: Vec::new(),
            }
        }
        Value::Null => ParamNode {
            pointer,
            key: key.to_owned(),
            kind: ParamKind::Null,
            unit: None,
            read_only: true,
            read_only_reason: Some(ReadOnlyReason::UnsupportedShape),
            children: Vec::new(),
        },
    }
}

/// Apply a validated edit to a copy of `raw_json` at `node.pointer`, preserving all other fields.
/// Returns `Ok(true)` if modified, `Ok(false)` if unchanged, or `Err(())` if blocked/invalid.
pub fn set_leaf_value(raw: &mut Value, node: &ParamNode, next: Value) -> Result<bool, ()> {
    if node.read_only {
        return Err(());
    }
    let Some(target) = raw.pointer_mut(&node.pointer) else {
        return Err(());
    };
    if *target == next {
        return Ok(false);
    }
    let ok = match &node.kind {
        ParamKind::Bool => next.is_boolean(),
        ParamKind::Duration => next
            .as_u64()
            .is_some_and(|v| v >= 1 && v <= i32::MAX as u64),
        ParamKind::Count => next.as_u64().is_some_and(|v| v <= i32::MAX as u64),
        ParamKind::Chance => {
            // Never clamp chance to 1.0!
            next.as_f64().is_some_and(|v| v.is_finite() && v >= 0.0)
        }
        ParamKind::Energy => {
            (target.is_number() && next.as_f64().is_some_and(|v| v.is_finite() && v >= 0.0))
                || (target.is_string() && next.is_string())
        }
        ParamKind::Number { .. } => next.as_f64().is_some_and(f64::is_finite),
        ParamKind::ItemId | ParamKind::FluidId | ParamKind::ChemicalId => next
            .as_str()
            .is_some_and(|s| !s.trim().is_empty() && !s.starts_with('#')),
        ParamKind::TagId => next.as_str().is_some_and(|s| !s.trim().is_empty()),
        ParamKind::String => next.is_string(),
        ParamKind::Null
        | ParamKind::Array
        | ParamKind::Object
        | ParamKind::Range { .. }
        | ParamKind::MinMaxObject
        | ParamKind::Components
        | ParamKind::Conditions => false,
    };
    if !ok {
        return Err(());
    }
    *target = next;
    Ok(true)
}

/// Set a leaf value from user text input, preserving int vs float or energy suffix when possible.
pub fn parse_and_set_text(raw: &mut Value, node: &ParamNode, text: &str) -> Result<bool, ()> {
    if node.read_only {
        return Err(());
    }
    let current = raw.pointer(&node.pointer).ok_or(())?.clone();
    let trimmed = text.trim();
    match &node.kind {
        ParamKind::Chance | ParamKind::Number { is_float: true } => {
            let v: f64 = trimmed.replace(',', ".").parse().map_err(|_| ())?;
            if !v.is_finite() || (matches!(node.kind, ParamKind::Chance) && v < 0.0) {
                return Err(());
            }
            set_leaf_value(raw, node, json!(v))
        }
        ParamKind::Number { is_float: false } => {
            let normalized = trimmed.replace(',', ".");
            if current.is_u64() && !normalized.contains(['.', 'e', 'E', '-']) {
                let v: u64 = normalized.parse().map_err(|_| ())?;
                set_leaf_value(raw, node, json!(v))
            } else if current.is_i64() && !normalized.contains(['.', 'e', 'E']) {
                let v: i64 = normalized.parse().map_err(|_| ())?;
                set_leaf_value(raw, node, json!(v))
            } else {
                let v: f64 = normalized.parse().map_err(|_| ())?;
                if !v.is_finite() {
                    return Err(());
                }
                set_leaf_value(raw, node, json!(v))
            }
        }
        ParamKind::Duration | ParamKind::Count => {
            let v: u64 = trimmed.parse().map_err(|_| ())?;
            set_leaf_value(raw, node, json!(v))
        }
        ParamKind::Energy => {
            if current.is_string() {
                // Keep exact suffix if user typed only a number.
                let old_str = current.as_str().unwrap_or_default();
                let next_str = if trimmed
                    .replace(',', ".")
                    .parse::<f64>()
                    .is_ok_and(f64::is_finite)
                    && let Some(idx) =
                        old_str.find(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
                {
                    let suffix = &old_str[idx..];
                    format!("{}{}", trimmed.replace(',', "."), suffix)
                } else {
                    trimmed.to_owned()
                };
                set_leaf_value(raw, node, Value::String(next_str))
            } else if current.is_f64() {
                let v: f64 = trimmed.replace(',', ".").parse().map_err(|_| ())?;
                if !v.is_finite() || v < 0.0 {
                    return Err(());
                }
                set_leaf_value(raw, node, json!(v))
            } else {
                let v: u64 = trimmed.parse().map_err(|_| ())?;
                set_leaf_value(raw, node, json!(v))
            }
        }
        ParamKind::ItemId
        | ParamKind::TagId
        | ParamKind::FluidId
        | ParamKind::ChemicalId
        | ParamKind::String => set_leaf_value(raw, node, Value::String(trimmed.to_owned())),
        _ => Err(()),
    }
}

/// Top-level keys handled by dedicated slot/grid/header editors (so the recursive
/// parameter inspector focuses on nested/extra/non-slot parameters without clutter,
/// while still allowing users to inspect components/conditions/nested structures).
pub fn is_slot_managed_top_key(key: &str) -> bool {
    matches!(
        key,
        "type"
            | "id"
            | "ingredient"
            | "ingredients"
            | "input"
            | "inputs"
            | "result"
            | "results"
            | "output"
            | "outputs"
            | "pattern"
            | "key"
            | "sequence"
            | "transitional_item"
    )
}

/// Carry modified editable recursive parameter values from `current` onto `base`
/// without overwriting slot-managed top-level structures or read-only/ambiguous nodes.
pub fn carry_edits(base: &mut Value, original: &Value, current: &Value) {
    if current["type"] != original["type"] {
        return;
    }
    let tree = analyze(original);
    let mut skip_top: BTreeSet<&str> = BTreeSet::new();
    for k in [
        "type",
        "id",
        "ingredient",
        "ingredients",
        "input",
        "inputs",
        "result",
        "results",
        "output",
        "outputs",
        "pattern",
        "key",
        "sequence",
        "transitional_item",
    ] {
        skip_top.insert(k);
    }
    for node in &tree.nodes {
        if skip_top.contains(node.key.as_str()) {
            continue;
        }
        carry_node(base, original, current, node);
    }
}

fn carry_node(base: &mut Value, original: &Value, current: &Value, node: &ParamNode) {
    if node.read_only {
        return;
    }
    if node.children.is_empty() {
        let Some(orig_val) = original.pointer(&node.pointer) else {
            return;
        };
        let Some(curr_val) = current.pointer(&node.pointer) else {
            return;
        };
        if curr_val != orig_val {
            let _ = set_leaf_value(base, node, curr_val.clone());
        }
    } else {
        for child in &node.children {
            carry_node(base, original, current, child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apotheosis_potion_charm_requirements_are_editable() {
        let raw = json!({
            "neoforge:conditions": [
                {
                    "type": "neoforge:mod_loaded",
                    "modid": "apothic_enchanting"
                }
            ],
            "type": "apotheosis:potion_charm_infusion",
            "max_requirements": {
                "arcana": 37.5,
                "eterna": 100.0,
                "quanta": 13.5
            },
            "requirements": {
                "arcana": 32.5,
                "eterna": 100.0,
                "quanta": 8.5
            }
        });
        let tree = analyze(&raw);
        assert_eq!(tree.ambiguous_count, 0);
        assert!(!tree.truncated);

        let req = tree.nodes.iter().find(|n| n.key == "requirements").unwrap();
        assert_eq!(req.kind, ParamKind::MinMaxObject);
        let max_req = tree
            .nodes
            .iter()
            .find(|n| n.key == "max_requirements")
            .unwrap();
        assert_eq!(max_req.kind, ParamKind::MinMaxObject);

        let arcana = req.children.iter().find(|c| c.key == "arcana").unwrap();
        let eterna = req.children.iter().find(|c| c.key == "eterna").unwrap();
        let quanta = req.children.iter().find(|c| c.key == "quanta").unwrap();
        assert!(!arcana.read_only);
        assert!(!eterna.read_only);
        assert!(!quanta.read_only);

        let mut patched = raw.clone();
        assert_eq!(parse_and_set_text(&mut patched, arcana, "45.25"), Ok(true));
        let max_quanta = max_req.children.iter().find(|c| c.key == "quanta").unwrap();
        assert_eq!(parse_and_set_text(&mut patched, max_quanta, "20"), Ok(true));

        assert_eq!(patched["requirements"]["arcana"], 45.25);
        assert_eq!(patched["requirements"]["eterna"], 100.0);
        assert_eq!(patched["requirements"]["quanta"], 8.5);
        assert_eq!(patched["max_requirements"]["quanta"], 20.0);
        assert_eq!(patched["neoforge:conditions"], raw["neoforge:conditions"]);

        // Verify carry_edits keeps nested edits intact.
        let mut base = raw.clone();
        carry_edits(&mut base, &raw, &patched);
        assert_eq!(base["requirements"]["arcana"], 45.25);
        assert_eq!(base["max_requirements"]["quanta"], 20.0);
    }

    #[test]
    fn fictional_unknown_serializer_preserves_nested_fields_and_components() {
        let raw = json!({
            "type": "chronos:flux_condenser",
            "mystery_config": {
                "enabled": true,
                "label": "alpha",
                "coefficients": [1.5, 2.5],
                "temp_range": { "min": 200, "max": 800 },
                "bonus_drop": {
                    "item": "chronos:dust",
                    "count": 2,
                    "chance": 8.5,
                    "components": {
                        "minecraft:custom_name": "{\"text\":\"Charged\"}"
                    }
                }
            },
            "fluid_input": {
                "fluid": "minecraft:water",
                "amount": 500
            },
            "unknown_extra": { "nested": { "flag": false } },
            "neoforge:conditions": [{ "type": "neoforge:mod_loaded", "modid": "chronos" }]
        });
        let tree = analyze(&raw);
        let cfg = tree
            .nodes
            .iter()
            .find(|n| n.key == "mystery_config")
            .unwrap();
        assert_eq!(cfg.kind, ParamKind::Object);

        let range = cfg.children.iter().find(|c| c.key == "temp_range").unwrap();
        assert_eq!(
            range.kind,
            ParamKind::Range {
                min_key: "min".into(),
                max_key: "max".into()
            }
        );
        assert!(!is_range_inverted(&raw, range));

        let drop = cfg.children.iter().find(|c| c.key == "bonus_drop").unwrap();
        let chance = drop.children.iter().find(|c| c.key == "chance").unwrap();
        assert_eq!(chance.kind, ParamKind::Chance);
        // OutputDisplay rule: chance=8.5 with count=2 preserves count=2 and shows +50%.
        let display = chance_display(&raw, chance).unwrap();
        assert_eq!(display.summary, "× 2 (+50%)");

        let mut patched = raw.clone();
        assert_eq!(parse_and_set_text(&mut patched, chance, "3.25"), Ok(true));
        // Chance must NOT be clamped to 1.0!
        assert_eq!(patched["mystery_config"]["bonus_drop"]["chance"], 3.25);

        let fluid_node = tree.nodes.iter().find(|n| n.key == "fluid_input").unwrap();
        let fluid_id = fluid_node
            .children
            .iter()
            .find(|c| c.key == "fluid")
            .unwrap();
        assert_eq!(fluid_id.kind, ParamKind::FluidId);
        let fluid_amt = fluid_node
            .children
            .iter()
            .find(|c| c.key == "amount")
            .unwrap();
        assert_eq!(fluid_amt.kind, ParamKind::Count);
        assert_eq!(fluid_amt.unit.as_deref(), Some("mB"));

        // Preserves unknown_extra, components, and conditions untouched.
        assert_eq!(patched["unknown_extra"], raw["unknown_extra"]);
        assert_eq!(
            patched["mystery_config"]["bonus_drop"]["components"],
            raw["mystery_config"]["bonus_drop"]["components"]
        );
        assert_eq!(patched["neoforge:conditions"], raw["neoforge:conditions"]);
    }

    #[test]
    fn ambiguous_fields_are_read_only_and_blocked() {
        let raw = json!({
            "type": "demo:ambiguous",
            "bad_input": { "item": "minecraft:iron_ingot", "tag": "c:ingots/iron" },
            "bad_output": { "id": "minecraft:gold_ingot", "chance": 0.5, "extra_chance": 0.25 },
            "bad_range": { "min": 1, "min_inclusive": 2, "max": 10 }
        });
        let tree = analyze(&raw);
        assert!(tree.ambiguous_count >= 3);

        let bad_input = tree.nodes.iter().find(|n| n.key == "bad_input").unwrap();
        let item = bad_input.children.iter().find(|c| c.key == "item").unwrap();
        assert!(item.read_only);
        assert_eq!(
            item.read_only_reason,
            Some(ReadOnlyReason::AmbiguousResource)
        );

        let bad_output = tree.nodes.iter().find(|n| n.key == "bad_output").unwrap();
        let chance = bad_output
            .children
            .iter()
            .find(|c| c.key == "chance")
            .unwrap();
        assert!(chance.read_only);
        assert_eq!(
            chance.read_only_reason,
            Some(ReadOnlyReason::AmbiguousChance)
        );

        let bad_range = tree.nodes.iter().find(|n| n.key == "bad_range").unwrap();
        assert!(bad_range.read_only);
        assert_eq!(
            bad_range.read_only_reason,
            Some(ReadOnlyReason::AmbiguousRange)
        );

        let mut copy = raw.clone();
        assert_eq!(
            parse_and_set_text(&mut copy, item, "minecraft:diamond"),
            Err(())
        );
        assert_eq!(parse_and_set_text(&mut copy, chance, "0.9"), Err(()));
        assert_eq!(copy, raw);
    }

    #[test]
    fn depth_limit_protects_against_deep_nesting() {
        let mut val = json!("leaf");
        for _ in 0..12 {
            val = json!({ "nested": val });
        }
        let raw = json!({ "type": "demo:deep", "root": val });
        let tree = analyze(&raw);
        assert!(tree.truncated);
    }
}
