use crate::{
    recipe_dump::{self, Dump, Source, Tags},
    worldgen_rules::checked,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
const SECTIONS: [&str; 8] = [
    "registries",
    "tags",
    "recipes",
    "loot_tables",
    "creative_tabs",
    "names",
    "icons",
    "categories",
];
// Create Fabric's older JEI slots report visual tank fill. The raw pack
// retains droplets, including in dumps whose slot counts are already fixed.
/// Restores item input counts from `raw_json.ingredients` when a dumper fell back to `count: 1`
/// for `SizedIngredient`-style entries (`{"ingredient": {"item"|"tag": ...}, "count": N}`).
fn sync_sized_input_counts(
    raw: &Value,
    slots: &mut [recipe_dump::Slot],
    item_tags: &recipe_dump::Tags,
) {
    let Some(ingredients) = raw["ingredients"].as_array() else {
        return;
    };
    let mut input_slots = slots
        .iter_mut()
        .filter(|s| s.role == "input" && s.material() == recipe_dump::Material::Item);
    for (slot, entry) in input_slots.by_ref().zip(ingredients) {
        if slot.count != 1 {
            continue;
        }
        let Some(count) = entry["count"].as_u64().filter(|&n| n > 1) else {
            continue;
        };
        let inner = entry.get("ingredient").unwrap_or(entry);
        let matches = inner["item"]
            .as_str()
            .is_some_and(|id| slot.entries.iter().any(|e| e == id))
            || inner["id"]
                .as_str()
                .is_some_and(|id| slot.entries.iter().any(|e| e == id))
            || inner["tag"].as_str().is_some_and(|tag| {
                let tag_key = format!("#{}", tag.trim_start_matches('#'));
                slot.entries.iter().any(|e| e == &tag_key)
                    || recipe_dump::members(item_tags, &tag_key).is_some_and(|members| {
                        !slot.entries.is_empty() && slot.entries.iter().all(|e| members.contains(e))
                    })
            });
        if matches {
            slot.count = count;
        }
    }
}

fn create_fluid_counts(raw: &Value, slots: &mut [recipe_dump::Slot]) {
    for (field, output) in [("ingredients", false), ("results", true)] {
        let Some(values) = raw[field].as_array() else {
            continue;
        };
        let mut fluids: Vec<_> = slots
            .iter_mut()
            .filter(|s| s.fluid() && !s.extra.contains_key("amount") && s.output() == output)
            .collect();
        if fluids.is_empty() {
            continue;
        }
        for key in ["fluid", "fluidTag"] {
            for v in values {
                let (Some(id), Some(amount)) = (v[key].as_str(), v["amount"].as_u64()) else {
                    continue;
                };
                if let Some(i) = fluids
                    .iter()
                    .position(|s| key == "fluidTag" || s.entries.iter().any(|e| e == id))
                {
                    fluids.remove(i).count = (amount.saturating_add(40) / 81).max(1);
                }
            }
        }
    }
}

pub struct Snapshot {
    pub manifest: Value,
    pub sections: BTreeMap<&'static str, Value>,
}
fn stack(v: &Value) -> Option<String> {
    let id = v.as_str().or_else(|| v["id"].as_str())?;
    Some(if v["meta_wildcard"] == true || v["legacy_meta"] == 32767 {
        format!("{id}:*")
    } else if let Some(meta) = v["legacy_meta"].as_u64() {
        format!("{id}:{meta}")
    } else {
        id.to_owned()
    })
}
pub fn base_item(id: &str) -> &str {
    if let Some((base, m)) = id.rsplit_once(':')
        && base.contains(':')
        && (m == "*" || m.parse::<u16>().is_ok())
    {
        base
    } else {
        id
    }
}
fn required<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v[k].as_str()
        .filter(|x| !x.is_empty())
        .ok_or_else(|| format!("manifest.json / {k}"))
}
fn validate_paths(root: &Path, v: &Value) -> Result<(), String> {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                if k == "file" && !x.is_null() {
                    checked(root, required(v, k)?).map_err(|e| format!("{x}: {e}"))?;
                }
                validate_paths(root, x)?;
            }
        }
        Value::Array(a) => {
            for x in a {
                validate_paths(root, x)?;
            }
        }
        _ => {}
    }
    Ok(())
}
const MAX_NDJSON_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_NDJSON_LINES: usize = 1_000_000;
const MAX_NDJSON_LINE_BYTES: usize = 16 * 1024 * 1024;
const MAX_JSON_NODES: usize = 40_000_000;

fn visit_lines(
    root: &Path,
    name: &str,
    key: &str,
    mut visit: impl FnMut(usize, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Read};
    let p = checked(root, name).map_err(|e| e.to_string())?;
    let meta = std::fs::symlink_metadata(&p).map_err(|e| format!("{name}: {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!("{name}: not a regular file"));
    }
    if meta.len() > MAX_NDJSON_BYTES {
        return Err(format!("{name}: file too large"));
    }
    let file = std::fs::File::open(&p).map_err(|e| format!("{name}: {e}"))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut buf = Vec::with_capacity(4096);
    let mut total_read = 0u64;
    let mut line_no = 0usize;
    loop {
        buf.clear();
        let n = (&mut reader)
            .take(MAX_NDJSON_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut buf)
            .map_err(|e| format!("{name}: {e}"))?;
        if n == 0 {
            break;
        }
        total_read = total_read.saturating_add(n as u64);
        if total_read > MAX_NDJSON_BYTES {
            return Err(format!("{name}: file too large"));
        }
        if line_no == 0 && buf.starts_with(b"\xef\xbb\xbf") {
            return Err(format!("{name}: BOM"));
        }
        if buf.len() > MAX_NDJSON_LINE_BYTES {
            return Err(format!("{key}: limit"));
        }
        line_no += 1;
        if line_no > MAX_NDJSON_LINES {
            return Err(format!("{key}: limit"));
        }
        let line = buf.trim_ascii();
        if line.is_empty() {
            continue;
        }
        visit(line_no, line)?;
    }
    Ok(())
}

fn parse_row(
    line: &[u8],
    name: &str,
    line_no: usize,
    key: &str,
    left: Option<&mut usize>,
) -> Result<Option<Value>, String> {
    let row = match parse(line) {
        Ok(v) => v,
        Err(_) if key == "recipes" => return Ok(None),
        Err(e) => return Err(format!("{name}:{line_no} {e}")),
    };
    if key == "recipes"
        && (!row.is_object()
            || row["status"] == "error"
            || !row["encoding_error"].is_null()
            || !row["error"].is_null())
    {
        return Ok(None);
    }
    if !row.is_object() {
        return Err(format!("{name}:{line_no}"));
    }
    if let Some(budget) = left {
        count(&row, budget)?;
    } else {
        let mut row_nodes = 500_000;
        count(&row, &mut row_nodes)?;
    }
    Ok(Some(row))
}

fn visit_ndjson_stream<F>(
    root: &Path,
    name: &str,
    key: &str,
    mut left: Option<&mut usize>,
    mut on_row: F,
) -> Result<(), String>
where
    F: FnMut(Value) -> Result<(), String>,
{
    visit_lines(root, name, key, |line_no, line| {
        if let Some(row) = parse_row(line, name, line_no, key, left.as_deref_mut())? {
            on_row(row)?;
        }
        Ok(())
    })
}

#[derive(Default)]
struct RecipeBatch {
    component_candidates: std::collections::BTreeSet<String>,
    categories: BTreeMap<String, recipe_dump::Category>,
    enchantments: BTreeMap<String, Value>,
    notes: Vec<String>,
}

impl RecipeBatch {
    fn append(&mut self, other: Self) {
        for (id, mut category) in other.categories {
            if let Some(current) = self.categories.get_mut(&id) {
                current.recipes.append(&mut category.recipes);
            } else {
                self.categories.insert(id, category);
            }
        }
        for (id, value) in other.enchantments {
            self.enchantments.entry(id).or_insert(value);
        }
        self.component_candidates.extend(other.component_candidates);
        self.notes.extend(other.notes);
    }
}
fn parallel_batches<T: Default + Send>(
    root: &Path,
    name: &str,
    process: impl Fn(&mut T, Value) -> Result<(), String> + Sync,
    mut merge: impl FnMut(T),
) -> Result<(), String> {
    use std::sync::mpsc::sync_channel;
    // Only one batch per worker in flight. Merge in file order, regardless
    // of completion order, so category templates and recipe pages are stable.
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(2)
        .clamp(1, 6);
    std::thread::scope(|scope| {
        let mut queue = std::collections::VecDeque::new();
        for _ in 0..workers {
            let (send, jobs) = sync_channel::<Vec<u8>>(1);
            let (done, results) = sync_channel(1);
            let process = &process;
            scope.spawn(move || {
                for bytes in jobs {
                    let mut batch = T::default();
                    let result = bytes
                        .split(|&b| b == b'\n')
                        .filter(|l| !l.is_empty())
                        .try_for_each(|line| {
                            if let Some(row) = parse_row(line, name, 0, "recipes", None)? {
                                process(&mut batch, row)?;
                            }
                            Ok::<_, String>(())
                        });
                    if done.send(result.map(|_| batch)).is_err() {
                        break;
                    }
                }
            });
            queue.push_back((send, results, false));
        }
        let stopped = || "Bridge: recipe worker stopped".to_owned();
        let mut submit = |bytes| {
            let (send, results, busy) = queue.pop_front().unwrap();
            if busy {
                merge(results.recv().map_err(|_| stopped())??);
            }
            send.send(bytes).map_err(|_| stopped())?;
            queue.push_back((send, results, true));
            Ok::<_, String>(())
        };
        let mut buf = Vec::new();
        visit_lines(root, name, "recipes", |_, line| {
            buf.extend_from_slice(line);
            buf.push(b'\n');
            if buf.len() >= 512 * 1024 {
                submit(std::mem::take(&mut buf))?;
            }
            Ok(())
        })?;
        if !buf.is_empty() {
            submit(buf)?;
        }
        for (_, results, busy) in queue {
            if busy {
                merge(results.recv().map_err(|_| stopped())??);
            }
        }
        Ok(())
    })
}

fn read_ndjson_stream(
    root: &Path,
    name: &str,
    key: &str,
    left: &mut usize,
) -> Result<Value, String> {
    let mut rows = Vec::new();
    visit_ndjson_stream(root, name, key, Some(left), |row| {
        rows.push(row);
        Ok(())
    })?;
    Ok(Value::Array(rows))
}

fn recipe_file(manifest: &Value) -> Result<Option<(&str, bool)>, String> {
    let c = &manifest["capabilities"]["recipes"];
    match required(c, "status")? {
        "ok" | "complete" | "partial" => {}
        "not_requested" | "unavailable" | "error" => return Ok(None),
        _ => return Err("recipes.status".into()),
    }
    let name = c["file"].as_str().unwrap_or("recipes.ndjson");
    if name.ends_with(".tmp") || name.ends_with(".part") {
        return Err(name.into());
    }
    Ok(Some((
        name,
        c["format"] == "ndjson" || name.ends_with(".ndjson"),
    )))
}
// Keep only the typed projection needed by the consumer in each batch.
pub fn visit_recipes<T: serde::de::DeserializeOwned + Send>(
    root: &Path,
    manifest: &Value,
    mut visit: impl FnMut(T),
) -> Result<(), String> {
    if let Some((name, true)) = recipe_file(manifest)? {
        parallel_batches(
            root,
            name,
            |batch: &mut Vec<T>, row| {
                if let Ok(value) = serde_json::from_value(row) {
                    batch.push(value);
                }
                Ok(())
            },
            |batch| batch.into_iter().for_each(&mut visit),
        )
    } else {
        for_each_recipe(root, manifest, |row| {
            if let Ok(value) = serde_json::from_value(row) {
                visit(value);
            }
            Ok(())
        })
    }
}

pub fn for_each_recipe<F>(root: &Path, manifest: &Value, mut on_row: F) -> Result<(), String>
where
    F: FnMut(Value) -> Result<(), String>,
{
    let Some((name, ndjson)) = recipe_file(manifest)? else {
        return Ok(());
    };
    let mut left = MAX_JSON_NODES;
    if ndjson {
        visit_ndjson_stream(root, name, "recipes", None, on_row)
    } else {
        let mut budget = 128 * 1024 * 1024;
        let b = bytes(root, name, &mut budget)?;
        let mut v = parse(&b)?;
        count(&v, &mut left)?;
        for field in ["recipes", "entries", "values"] {
            if v[field].is_array() {
                v = v[field].take();
                break;
            }
        }
        if let Value::Array(arr) = v {
            for row in arr {
                if row.is_object() {
                    on_row(row)?;
                }
            }
        }
        Ok(())
    }
}

fn bytes(root: &Path, name: &str, left: &mut u64) -> Result<Vec<u8>, String> {
    let p = checked(root, name).map_err(|e| e.to_string())?;
    let b = recipe_dump::read(&p, left).map_err(|e| format!("{name}: {e}"))?;
    if b.starts_with(b"\xef\xbb\xbf") {
        return Err(format!("{name}: BOM"));
    }
    Ok(b)
}
fn parse(b: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(b).map_err(|e| e.to_string())
}
fn count(v: &Value, left: &mut usize) -> Result<(), String> {
    *left = left.checked_sub(1).ok_or("Bridge: limit")?;
    match v {
        Value::Array(a) => {
            for x in a {
                count(x, left)?
            }
        }
        Value::Object(o) => {
            for x in o.values() {
                count(x, left)?
            }
        }
        _ => {}
    }
    Ok(())
}
pub fn load(root: &Path) -> Result<Snapshot, String> {
    load_inner(root, &[])
}

pub fn load_dump(root: &Path, game: &Path) -> Result<Dump, String> {
    let snapshot = load_catalog_metadata(root)?;
    snapshot.dump_streaming(game, Some(root))
}

pub fn load_metadata(root: &Path) -> Result<Snapshot, String> {
    load_inner(root, &["recipes"])
}

pub fn load_catalog_metadata(root: &Path) -> Result<Snapshot, String> {
    load_inner(root, &["recipes", "loot_tables"])
}

fn load_inner(root: &Path, skip: &[&str]) -> Result<Snapshot, String> {
    if let Some(game) = root.parent().and_then(Path::parent) {
        checked(game, ".modklin/dump").map_err(|e| e.to_string())?;
    }
    let original = bytes(root, "manifest.json", &mut 4194304)?;
    let m = parse(&original)?;
    if m["bridge_schema_version"] != 1 {
        return Err(format!(
            "bridge_schema_version = {}",
            m["bridge_schema_version"]
        ));
    }
    for k in ["dump_id", "mc_version"] {
        required(&m, k)?;
    }
    for k in ["id", "version"] {
        required(&m["loader"], k)?;
    }
    if !matches!(
        required(&m, "side")?,
        "integrated_server" | "dedicated_server" | "client"
    ) || !matches!(
        required(&m, "tag_system")?,
        "registry_tags" | "ore_dictionary"
    ) || !m["mods"].is_array()
    {
        return Err("manifest.json: side / tag_system / mods".into());
    }
    validate_paths(root, &m)?;
    let mut sections = BTreeMap::new();
    if m["mods"].as_array().is_some_and(|mods| mods.len() > 50000) {
        return Err("mods: limit".into());
    }
    let mut budget = 128 * 1024 * 1024;
    let mut left = MAX_JSON_NODES;
    for key in SECTIONS.into_iter().chain(["fluids", "chemicals"]) {
        if skip.contains(&key) {
            continue;
        }
        let c = &m["capabilities"][key];
        let optional = matches!(key, "fluids" | "chemicals");
        if c.is_null()
            && (key == "categories" || optional && !root.join(format!("{key}.json")).is_file())
        {
            continue;
        }
        match if optional && c.is_null() {
            "ok"
        } else {
            required(c, "status")?
        } {
            "ok" | "complete" | "partial" => {}
            "not_requested" | "unavailable" | "error" => continue,
            _ => return Err(format!("{key}.status")),
        }
        let ext = if matches!(key, "recipes" | "loot_tables") {
            "ndjson"
        } else {
            "json"
        };
        let default = format!("{key}.{ext}");
        let name = c["file"].as_str().unwrap_or(&default);
        if key == "icons" && (!name.ends_with(".json") || c["file"].is_null()) {
            continue;
        }
        if name.ends_with(".tmp") || name.ends_with(".part") {
            return Err(name.into());
        }
        let mut v = if c["format"] == "ndjson" || name.ends_with(".ndjson") {
            read_ndjson_stream(root, name, key, &mut left)?
        } else {
            let b = bytes(root, name, &mut budget)?;
            let v = parse(&b)?;
            count(&v, &mut left)?;
            v
        };
        if key == "icons" {
            validate_paths(root, &v)?;
        }
        if let Some(base) = v.get("base_dump_id")
            && base != &m["dump_id"]
            && base != &m["base_dump_id"]
        {
            return Err("base_dump_id".into());
        }
        for field in [key, "entries", "values", "ore_dictionary", "registry_tags"] {
            if v[field].is_array() || v[field].is_object() {
                v = v[field].take();
                break;
            }
        }
        if !v.is_array() && !v.is_object() || v.as_array().is_some_and(|a| a.len() > 250000) {
            return Err(name.into());
        }
        if key == "registries" {
            for r in v.as_array().ok_or("registries")? {
                required(r, "kind")?;
                required(r, "id")?;
            }
        }
        sections.insert(key, v);
    }
    if bytes(root, "manifest.json", &mut 4194304)? != original {
        return Err("manifest.json: dump_id".into());
    }
    Ok(Snapshot {
        manifest: m,
        sections,
    })
}

// IE draws secondary rolls in a dedicated column. A disabled tag may
// remove one of them from JEI, so require a complete one-to-one layout.
fn secondary_rolls<'a>(
    raw: &'a Value,
    slots: &[recipe_dump::Slot],
) -> Option<(usize, &'a [Value])> {
    let primary = match raw["type"].as_str()? {
        "immersiveengineering:arc_furnace" => raw["results"].as_array()?.len(),
        "immersiveengineering:crusher" => 1,
        _ => return None,
    };
    let rolls = raw["secondaries"].as_array()?;
    let count = slots.iter().filter(|s| s.output()).count();
    (primary > 0 && primary + rolls.len() == count).then_some((primary, rolls))
}

fn parse_slots(mut rows: Value) -> serde_json::Result<Vec<recipe_dump::Slot>> {
    let mut next = [0, 0];
    for slot in rows.as_array_mut().into_iter().flatten() {
        if !slot.is_object() {
            continue;
        }
        let energy = slot["kind"] == "energy";
        if let Some(amount) = slot["amount"].as_u64() {
            slot["count"] = json!(amount);
        }
        if slot["entries"].is_null() || slot["entries"].as_array().is_some_and(Vec::is_empty) {
            if let Some(tag) = slot["tag"].as_str() {
                slot["entries"] = json!([format!("#{}", tag.trim_start_matches('#'))]);
            } else if let Some(id) = slot["id"].as_str() {
                slot["entries"] = json!([id]);
            }
        }
        if energy {
            for k in ["x", "y", "width", "height"] {
                slot[k] = json!(0);
            }
            continue;
        }
        let side = usize::from(slot["role"] == "output");
        let i = next[side];
        next[side] += 1;
        for (k, v) in [
            ("x", 4 + side * 94 + i % 3 * 18),
            ("y", 4 + i / 3 * 18),
            ("width", 18),
            ("height", 18),
        ] {
            if slot[k].is_null() {
                slot[k] = json!(v);
            }
        }
    }
    serde_json::from_value(rows)
}
pub fn furnace_filter(r: &recipe_dump::Recipe) -> Option<crate::recipes::RemoveFilter> {
    if r.source != Source::BridgeFurnace {
        return None;
    }
    let raw = r.raw_json.as_ref()?;
    let input = stack(&raw["ingredient"])?;
    let output = stack(&raw["result"])?;
    let [a, b] = r.slots.as_slice() else {
        return None;
    };
    if a.role != "input"
        || !b.output()
        || a.entries != [input.as_str()]
        || b.entries != [output.as_str()]
        || output.ends_with(":*")
    {
        return None;
    }
    crate::crafttweaker_gen::stack(&input, true)?;
    crate::crafttweaker_gen::stack(&output, true)?;
    Some(crate::recipes::RemoveFilter {
        furnace: true,
        input: Some(input),
        output: Some(output),
        ..Default::default()
    })
}
fn icons_available(m: &Value) -> bool {
    matches!(
        m["capabilities"]["icons"]["status"].as_str(),
        Some("ok" | "complete" | "partial")
    )
}
pub fn icon_patterns(game: &Path) -> Option<Value> {
    let root = game.join(".modklin/dump");
    if !root.join("manifest.json").is_file() {
        return Some(Value::Null);
    }
    let mut m = parse(&bytes(&root, "manifest.json", &mut 4194304).ok()?).ok()?;
    (m["bridge_schema_version"] == 1 && icons_available(&m))
        .then(|| m["capabilities"]["icons"].take())
}
#[derive(serde::Deserialize)]
struct Layout {
    width: u32,
    height: u32,
    background_png: Option<String>,
    #[serde(default)]
    slots: Vec<recipe_dump::Slot>,
}
// A category frame may contain peripheral slots and holes. Infer a grid
// only when all four corners identify exactly one contiguous rectangle.
fn nested_grid_frame(layout: &Layout, rows: &[Value]) -> Option<Layout> {
    let w = rows.first()?.as_str()?.chars().count();
    let h = rows.len();
    if !(2..=16).contains(&w)
        || !(2..=16).contains(&h)
        || rows
            .iter()
            .any(|r| r.as_str().is_none_or(|s| s.chars().count() != w))
    {
        return None;
    }
    let cells: std::collections::BTreeSet<_> = layout
        .slots
        .iter()
        .filter(|s| {
            s.role == "input"
                && s.kind == "item"
                && s.width > 0
                && s.height > 0
                && s.width <= layout.width
                && s.height <= layout.height
                && s.x >= 0
                && s.y >= 0
                && s.x <= layout.width as i32
                && s.y <= layout.height as i32
        })
        .map(|s| (s.x, s.y, s.width as i32, s.height as i32))
        .collect();
    let mut origins = cells.iter().copied().filter(|&(x, y, dx, dy)| {
        let right = x + (w as i32 - 1) * dx;
        let bottom = y + (h as i32 - 1) * dy;
        right + dx <= layout.width as i32
            && bottom + dy <= layout.height as i32
            && [(right, y), (x, bottom), (right, bottom)]
                .iter()
                .all(|&(a, b)| cells.contains(&(a, b, dx, dy)))
    });
    let (x, y, dx, dy) = origins.next()?;
    if origins.next().is_some() {
        return None;
    }
    let mut slots: Vec<_> = layout
        .slots
        .iter()
        .filter(|s| s.output())
        .cloned()
        .collect();
    for row in 0..h as i32 {
        for col in 0..w as i32 {
            slots.push(recipe_dump::Slot {
                x: x + col * dx,
                y: y + row * dy,
                width: dx as u32,
                height: dy as u32,
                kind: "item".into(),
                role: "input".into(),
                entries: vec![],
                count: 1,
                chance: 1.,
                extra: Default::default(),
            });
        }
    }
    Some(Layout {
        width: layout.width,
        height: layout.height,
        background_png: None,
        slots,
    })
}

// Join serializer parameters to a unique viewer result after parallel batches merge.
// Never infer a registry identity from a viewer card.
fn match_component_layouts(
    categories: &mut BTreeMap<String, recipe_dump::Category>,
    candidates: &std::collections::BTreeSet<String>,
) {
    if candidates.is_empty() {
        return;
    }
    let mut requests = BTreeMap::new();
    for (ty, c) in categories.iter() {
        if c.background_png.is_some() {
            continue;
        }
        for (index, r) in c.recipes.iter().enumerate() {
            if r.source != Source::RecipeManager
                || r.layout_match.is_some()
                || !candidates.contains(&r.id)
                || r.slots.len() != 1
                || r.slots[0].role != "input"
            {
                continue;
            }
            let Some(raw) = r.raw_json.as_ref() else {
                continue;
            };
            let (Some(spell), Some(item), Some(count), Some((ns, _))) = (
                raw["enchantment"].as_str(),
                raw["input"]["item"].as_str(),
                raw["input"]["count"].as_u64(),
                ty.split_once(':'),
            ) else {
                continue;
            };
            let level = raw.get("level").map_or(Some(1), Value::as_u64);
            if let Some(level) = level {
                requests
                    .entry((
                        ns.to_owned(),
                        spell.to_owned(),
                        level,
                        item.to_owned(),
                        count,
                    ))
                    .and_modify(|v| *v = None)
                    .or_insert(Some((ty.clone(), index)));
            }
        }
    }
    if requests.is_empty() {
        return;
    }
    let namespaces: std::collections::BTreeSet<_> = requests.keys().map(|k| k.0.as_str()).collect();
    let mut matches = BTreeMap::new();
    for (ty, c) in categories.iter() {
        let Some((ns, _)) = ty.split_once(':') else {
            continue;
        };
        if !namespaces.contains(ns) || c.background_png.is_none() {
            continue;
        }
        for (index, card) in c.recipes.iter().enumerate() {
            if card.grid_fallback || !card.id.starts_with("modklin_bridge:jei/") {
                continue;
            }
            let mut outputs = card.slots.iter().filter(|s| s.output());
            let Some(out) = outputs.next() else { continue };
            if outputs.next().is_some() {
                continue;
            }
            let Some(variants) = out.extra.get("variants").and_then(Value::as_array) else {
                continue;
            };
            let [stack] = variants.as_slice() else {
                continue;
            };
            let levels = crate::enchantments::levels(&stack["components"]);
            let [(spell, level)] = levels.as_slice() else {
                continue;
            };
            for mat in card
                .slots
                .iter()
                .filter(|s| s.role == "input" && s.kind == "item")
            {
                let [item] = mat.entries.as_slice() else {
                    continue;
                };
                if let Some(Some(target)) =
                    requests.get(&(ns.into(), spell.clone(), *level, item.clone(), mat.count))
                {
                    matches
                        .entry(target.clone())
                        .and_modify(|v| *v = None)
                        .or_insert(Some((ty.clone(), index)));
                }
            }
        }
    }
    let mut stations = BTreeMap::new();
    for ((ty, _), (station, _)) in matches.iter().filter_map(|(k, v)| Some((k, v.as_ref()?))) {
        stations
            .entry(ty.clone())
            .and_modify(|v| {
                if *v != Some(station) {
                    *v = None
                }
            })
            .or_insert(Some(station));
    }
    for ((ty, i), candidate) in &matches {
        let Some((station, j)) = candidate else {
            continue;
        };
        if stations[ty].is_none() {
            continue;
        }
        let mut rm = categories.remove(ty).unwrap();
        let jei = &categories[station];
        let card = &jei.recipes[*j];
        if rm.background_png.is_none() {
            for other in &mut rm.recipes {
                other.grid_fallback = true;
            }
        }
        let r = &mut rm.recipes[*i];
        r.slots = card.slots.clone();
        r.width = card.width;
        r.height = card.height;
        r.grid_fallback = false;
        r.layout_match = Some("component".into());
        r.station_type = Some(station.clone());
        if rm.background_png.is_none() {
            rm.background_png = jei.background_png.clone();
            rm.width = jei.width;
            rm.height = jei.height;
            rm.frame_slots = jei.frame_slots.clone();
            rm.workstations = jei.workstations.clone();
            rm.icon_item = jei.icon_item.clone();
            rm.title = jei.title.clone();
        }
        categories.insert(ty.clone(), rm);
    }
}

impl Layout {
    // Some stations omit tanks from the JEI slot list. Only fill the
    // missing rectangles for known background dimensions.
    fn add_tanks(&mut self, id: &str) {
        let coords = match (id, self.width, self.height) {
            ("ad_astra:cryo_freezing", 180, 100) => (87, 35, 12, 44),
            ("advanced_ae:reaction_chamber", 168, 75) => (146, 6, 16, 58),
            _ => return,
        };
        if !self.slots.iter().any(|s| s.output() && s.fluid()) {
            let (x, y, width, height) = coords;
            self.slots.push(recipe_dump::Slot {
                kind: "fluid".into(),
                role: "output".into(),
                x,
                y,
                width,
                height,
                entries: vec![],
                count: 1,
                chance: 1.,
                extra: Default::default(),
            });
        }
    }
    // Older JEI dumps kept Crushing positions or RecipeManager's generic
    // output when a compat tag was empty. Only repair those known layouts.
    fn repair_milling(&self, slots: &mut [recipe_dump::Slot]) {
        if (self.width, self.height) != (177, 53) {
            return;
        }
        let outputs = slots.iter().filter(|s| s.output()).count();
        let crushing = slots.iter().any(|s| s.output() && s.y == 77);
        let generic = !slots.iter().any(|s| !s.output() && !s.entries.is_empty())
            && slots.iter().any(|s| s.output() && (s.x, s.y) == (90, 18));
        if !(crushing || generic) || !(1..=4).contains(&outputs) {
            return;
        }
        let mut i = 0;
        for slot in slots {
            // Create MillingCategory positions 16px icons one pixel inside each frame.
            (slot.x, slot.y) = if slot.output() {
                let x = if outputs == 1 {
                    138
                } else {
                    132 + 19 * (i % 2)
                };
                let y = 26 - 19 * (i / 2);
                i += 1;
                (x, y)
            } else {
                (14, 8)
            };
            (slot.width, slot.height) = (18, 18);
        }
    }

    fn apply(&self, r: &mut recipe_dump::Recipe, positioned: bool) {
        let mut positions = Vec::new();
        let mut next = BTreeMap::new();
        for s in &r.slots {
            // Energy is displayed below the canvas and has no physical rectangle.
            if s.material() == recipe_dump::Material::Energy {
                positions.push((s.x, s.y, s.width, s.height));
                continue;
            }
            let target = if positioned {
                Some(s)
            } else {
                let n = next.entry((&s.kind, &s.role)).or_insert(0usize);
                let target = self
                    .slots
                    .iter()
                    .filter(|t| t.role == s.role && t.kind == s.kind)
                    .nth(*n);
                *n += 1;
                target
            };
            let Some(t) = target else { return };
            // Older JEI adapters padded 16px icons even at the edge of a canvas.
            let unpad =
                t.kind == "item" && t.width == 18 && t.height == 18 && (t.x == -1 || t.y == -1);
            let (x, y, w, h) = if unpad {
                (t.x.saturating_add(1), t.y.saturating_add(1), 16, 16)
            } else {
                (t.x, t.y, t.width, t.height)
            };
            if x < 0
                || y < 0
                || w == 0
                || h == 0
                || (x as u32).saturating_add(w) > self.width
                || (y as u32).saturating_add(h) > self.height
            {
                return;
            }
            positions.push((x, y, w, h));
        }
        for (s, pos) in r.slots.iter_mut().zip(positions) {
            (s.x, s.y, s.width, s.height) = pos;
        }
        r.width = self.width;
        r.height = self.height as i32;
        r.grid_fallback = false;
    }
    fn apply_grid(
        &self,
        r: &mut recipe_dump::Recipe,
        inputs: &[crate::recipe_ir::RecipeSlotValue],
    ) -> bool {
        if inputs.is_empty() || inputs.iter().any(|i| i.grid_pos.is_none()) {
            return false;
        }
        let r_inputs: Vec<_> = r.slots.iter().filter(|s| s.role == "input").collect();
        if r_inputs.len() != inputs.len() {
            return false;
        }
        let layout_inputs: Vec<_> = self
            .slots
            .iter()
            .filter(|s| s.role == "input" && s.kind == "item")
            .collect();
        let mut xs: Vec<_> = layout_inputs.iter().map(|s| s.x).collect();
        xs.sort_unstable();
        xs.dedup();
        let mut ys: Vec<_> = layout_inputs.iter().map(|s| s.y).collect();
        ys.sort_unstable();
        ys.dedup();
        if xs.is_empty() || ys.is_empty() || xs.len() * ys.len() != layout_inputs.len() {
            return false;
        }
        let layout_outputs: Vec<_> = self
            .slots
            .iter()
            .filter(|s| s.role == "output" && s.kind == "item")
            .collect();
        let mut input_i = 0usize;
        let mut output_i = 0usize;
        let mut positions = Vec::with_capacity(r.slots.len());
        for s in &r.slots {
            if s.material() == recipe_dump::Material::Energy {
                positions.push((s.x, s.y, s.width, s.height));
            } else if s.role == "input" {
                let Some((col, row)) = inputs.get(input_i).and_then(|v| v.grid_pos) else {
                    return false;
                };
                input_i += 1;
                if col >= xs.len() || row >= ys.len() {
                    return false;
                }
                let Some(t) = layout_inputs
                    .iter()
                    .find(|t| t.x == xs[col] && t.y == ys[row])
                else {
                    return false;
                };
                positions.push((t.x, t.y, t.width, t.height));
            } else if s.role == "output" {
                let Some(t) = layout_outputs.get(output_i) else {
                    return false;
                };
                output_i += 1;
                positions.push((t.x, t.y, t.width, t.height));
            } else {
                return false;
            }
        }
        for (s, pos) in r.slots.iter_mut().zip(positions) {
            (s.x, s.y, s.width, s.height) = pos;
        }
        r.width = self.width;
        r.height = self.height as i32;
        r.grid_fallback = false;
        true
    }
}
// Some Bridge adapters emit only results at generic coordinates. Restore a
// single explicit item/tag only when it agrees with the normalized input.
fn restore_missing_input(
    raw: &Value,
    parsed: &[recipe_dump::Slot],
    slots: &mut Vec<recipe_dump::Slot>,
) -> bool {
    let ingredient = raw.get("ingredient").unwrap_or(&raw["input"]);
    let Some(id) = ingredient["item"]
        .as_str()
        .or_else(|| ingredient["items"].as_str())
        .map(str::to_owned)
        .or_else(|| ingredient["tag"].as_str().map(|tag| format!("#{tag}")))
    else {
        return false;
    };
    let mut inputs = parsed
        .iter()
        .filter(|s| !s.output() && s.entries.first().is_some_and(|id| id != "energy"));
    let Some(input) = inputs.next() else {
        return false;
    };
    if inputs.next().is_some() || input.entries != [id] {
        return false;
    }
    slots.insert(0, input.clone());
    if raw["type"] == "actuallyadditions:crushing"
        && let Some(results) = raw["result"].as_array()
        && results.len() == 2
        && slots.len() == 2
        && slots[1]
            .entries
            .first()
            .is_some_and(|id| results[0]["result"]["id"] == id.as_str())
        && let Some(id) = results[1]["result"]["id"].as_str()
    {
        let mut second = slots[1].clone();
        second.extra = Default::default();
        second.entries = vec![id.into()];
        second.count = results[1]["result"]["count"].as_u64().unwrap_or(1);
        second.chance = crate::recipe_ir::output_chance(&results[1]).unwrap_or(1.);
        second.y = second.y.saturating_add(18);
        slots.push(second);
    }
    true
}

// JEI can emit one entry per accepted fluid interleaved with empty
// item placeholders. Only combine identical tank bounds and equal amounts.
fn merge_tank_alternatives(slots: &mut Vec<recipe_dump::Slot>) {
    if !slots.iter().any(|s| s.fluid() && s.height > 18) {
        return;
    }
    let mut groups = BTreeMap::new();
    for (i, s) in slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.height > 18 && s.role == "input")
    {
        groups
            .entry((s.x, s.y, s.width, s.height))
            .or_insert_with(Vec::new)
            .push(i);
    }
    let mut skip = vec![false; slots.len()];
    for indices in groups.values().filter(|ids| ids.len() > 1) {
        let Some(&first) = indices.iter().find(|&&i| slots[i].fluid()) else {
            continue;
        };
        if !indices.iter().all(|&i| {
            let s = &slots[i];
            (s.kind == "item" && s.entries.is_empty() && !s.extra.contains_key("variants"))
                || (s.fluid()
                    && s.count == slots[first].count
                    && !s.entries.is_empty()
                    && !s.extra.contains_key("variants")
                    && !s.extra.contains_key("components"))
        }) {
            continue;
        }
        for &i in indices {
            if i == first {
                continue;
            }
            skip[i] = true;
            for id in std::mem::take(&mut slots[i].entries) {
                if !slots[first].entries.contains(&id) {
                    slots[first].entries.push(id);
                }
            }
        }
    }
    let mut n = 0;
    slots.retain(|_| {
        let keep = !skip[n];
        n += 1;
        keep
    });
}

// Some adapters append registry fallback inputs after the positioned JEI
// slots. A concrete ID may already be one alternative of an expanded tag.
fn trim_duplicate_inputs(slots: &mut Vec<recipe_dump::Slot>, frame: &Layout, expected: usize) {
    let inside = |s: &recipe_dump::Slot| {
        s.x >= 0
            && s.y >= 0
            && s.x.saturating_add_unsigned(s.width) <= frame.width as i32
            && s.y.saturating_add_unsigned(s.height) <= frame.height as i32
    };
    let placed: Vec<_> = slots
        .iter()
        .filter(|s| s.role == "input" && inside(s))
        .collect();
    if expected == 0 || placed.len() != expected {
        return;
    }
    let duplicate = |s: &recipe_dump::Slot| {
        s.role == "input"
            && s.kind == "item"
            && !inside(s)
            && s.entries.len() == 1
            && placed.iter().any(|v| {
                v.kind == s.kind && v.count == s.count && v.entries.contains(&s.entries[0])
            })
    };
    if slots.iter().all(|s| inside(s) || duplicate(s)) {
        slots.retain(inside);
    }
}

fn agrees_with_card(raw: &Value, card: &recipe_dump::Recipe, tags: &recipe_dump::Tags) -> bool {
    let Some(obj) = raw.as_object() else {
        return false;
    };
    let mut matched = std::collections::BTreeSet::new();
    for (key, v) in obj {
        if !v.is_object() || key.contains("fluid") || key.starts_with("output") || key == "result" {
            continue;
        }
        let id = v["item"]
            .as_str()
            .or_else(|| v["items"].as_str())
            .or_else(|| v["id"].as_str());
        let tag = v["tag"].as_str();
        if id.is_none() && tag.is_none() {
            continue;
        }
        let mut hits = card.slots.iter().enumerate().filter(|(_, slot)| {
            slot.role == "input"
                && slot.kind == "item"
                && slot.count == v["count"].as_u64().unwrap_or(1)
                && (id.is_some_and(|id| slot.entries.iter().any(|e| e == id))
                    || tag.is_some_and(|t| {
                        let tag = format!("#{}", t.trim_start_matches('#'));
                        slot.entries == [tag.as_str()]
                            || recipe_dump::members(tags, &tag).is_some_and(|members| {
                                !slot.entries.is_empty()
                                    && slot.entries.iter().all(|e| members.contains(e))
                            })
                    }))
        });
        let Some((index, _)) = hits.next() else {
            return false;
        };
        if hits.next().is_some() || !matched.insert(index) {
            return false;
        }
    }
    !matched.is_empty()
}

// A decorative gauge may be painted into the background without any JEI
// fluid slot. Look for a single pair of long recessed edges at logical scale.
fn recessed_gauge(
    icon: &crate::recipe_assets::Icon,
    w: u32,
    h: u32,
) -> Option<(i32, i32, u32, u32)> {
    let (w, h) = (w as usize, h as usize);
    if !(20..=512).contains(&w) || !(36..=512).contains(&h) || icon.width < w || icon.height < h {
        return None;
    }
    let light = |x: usize, y: usize| {
        let px = (2 * x + 1) * icon.width / (2 * w);
        let py = (2 * y + 1) * icon.height / (2 * h);
        let rgb = &icon.rgba[4 * (py * icon.width + px)..];
        if rgb[3] < 180 {
            return -1000;
        }
        (rgb[0] as i32 + rgb[1] as i32 + rgb[2] as i32) / 3
    };
    let mut edges = Vec::new();
    for x in 1..w - 1 {
        let mut start = 0;
        for y in 0..=h {
            if y < h {
                let center = light(x, y);
                if center >= 0 && light(x - 1, y) - center >= 22 && light(x + 1, y) - center >= 22 {
                    continue;
                }
            }
            if y >= start + 32 && (y - start) * 2 >= h {
                edges.push((x, start, y));
            }
            start = y + 1;
        }
    }
    let mut candidate = None;
    for (i, &(left, top, end)) in edges.iter().enumerate() {
        for &(right, t, b) in &edges[i + 1..] {
            if !(10..=26).contains(&(right - left)) || top.abs_diff(t) > 2 || end.abs_diff(b) > 2 {
                continue;
            }
            if candidate.is_some() {
                return None;
            }
            let y = top.max(t);
            candidate = Some((
                (left + 1) as i32,
                y as i32,
                (right - left - 1) as u32,
                (end.min(b) - y) as u32,
            ));
        }
    }
    candidate
}

// A viewer integration may use a different namespace, or split one serializer
// into several stations by a type parameter. Join only one-to-one matches.
fn join_station_cards(
    game: &Path,
    categories: &mut BTreeMap<String, recipe_dump::Category>,
    tags: &recipe_dump::Tags,
) {
    let viewers: Vec<_> = categories
        .iter()
        .filter(|(_, c)| {
            c.background_png.is_some()
                && c.recipes
                    .iter()
                    .any(|r| r.id.starts_with("modklin_bridge:jei/"))
        })
        .map(|(id, _)| id.clone())
        .collect();
    let mut claims = BTreeMap::new();
    for (ty, source) in categories
        .iter()
        .filter(|(_, c)| c.background_png.is_none())
    {
        let Some((namespace, path)) = ty.split_once(':') else {
            continue;
        };
        let mut index = BTreeMap::new();
        for station in &viewers {
            let Some((viewer_ns, name)) = station.split_once(':') else {
                continue;
            };
            let Some(prefix) = name.strip_suffix(path) else {
                continue;
            };
            if prefix.is_empty()
                && !viewer_ns.starts_with(namespace)
                && !namespace.starts_with(viewer_ns)
            {
                continue;
            }
            for (j, card) in categories[station].recipes.iter().enumerate() {
                if card.grid_fallback || !card.id.starts_with("modklin_bridge:jei/") {
                    continue;
                }
                let mut outputs = card.slots.iter().filter(|s| s.output());
                let Some(out) = outputs.next() else { continue };
                if outputs.next().is_some() || out.entries.len() != 1 || out.kind != "item" {
                    continue;
                }
                index
                    .entry((&out.entries[0], out.count))
                    .or_insert_with(Vec::new)
                    .push((station, j, prefix, card));
            }
        }
        if index.is_empty() {
            continue;
        }
        for (i, r) in source.recipes.iter().enumerate() {
            if r.source != Source::RecipeManager || r.layout_match.is_some() {
                continue;
            }
            let mut outputs = r.slots.iter().filter(|s| s.output());
            let Some(out) = outputs.next() else { continue };
            if outputs.next().is_some() || out.entries.len() != 1 || out.kind != "item" {
                continue;
            }
            let Some(candidates) = index.get(&(&out.entries[0], out.count)) else {
                continue;
            };
            let Some(raw) = r.raw_json.as_ref() else {
                continue;
            };
            let mut hits = candidates.iter().filter(|(_, _, prefix, card)| {
                if !r
                    .slots
                    .iter()
                    .filter(|s| s.role == "input" && s.kind == "item")
                    .all(|s| {
                        card.slots.iter().any(|v| {
                            v.role == "input"
                                && v.kind == s.kind
                                && v.count == s.count
                                && s.entries.iter().any(|id| {
                                    v.entries.contains(id)
                                        || recipe_dump::members(tags, id).is_some_and(|members| {
                                            v.entries.iter().any(|e| members.contains(e))
                                        })
                                })
                        })
                    })
                {
                    return false;
                }

                (prefix.is_empty()
                    || raw.as_object().is_some_and(|o| {
                        o.iter().any(|(k, v)| {
                            k != "type"
                                && k.to_ascii_lowercase().ends_with("type")
                                && v.as_str() == Some(*prefix)
                        })
                    }))
                    && agrees_with_card(raw, card, tags)
            });
            if let Some((station, j, _, _)) = hits.next()
                && hits.next().is_none()
            {
                claims
                    .entry(((*station).clone(), *j))
                    .and_modify(|v| *v = None)
                    .or_insert(Some((ty.clone(), i)));
            }
        }
    }
    // Remove from the end so earlier source indices remain valid.
    let mut transfers: Vec<_> = claims
        .into_iter()
        .filter_map(|(target, source)| Some((source?, target)))
        .collect();
    transfers.sort_unstable();
    let mut gauges = BTreeMap::new();
    for ((ty, i), (station, j)) in transfers.into_iter().rev() {
        let source = categories.get_mut(&ty).unwrap();
        let mut registry = source.recipes.swap_remove(i);
        if source.recipes.is_empty() {
            categories.remove(&ty);
        }
        let category = categories.get_mut(&station).unwrap();
        let gauge = if registry.slots.iter().filter(|s| s.fluid()).count() == 1
            && !category.recipes[j].slots.iter().any(|s| s.fluid())
        {
            *gauges.entry(station.clone()).or_insert_with(|| {
                let icon = recipe_dump::background(game, category.background_png.as_deref()?)?;
                recessed_gauge(&icon, category.width, category.height)
            })
        } else {
            None
        };
        let card = &mut category.recipes[j];
        let mut slots = std::mem::take(&mut card.slots);
        if let Some(original) = registry.slots.iter().find(|s| s.output())
            && let Some(output) = slots.iter_mut().find(|s| s.output())
        {
            output.chance = original.chance;
            if let Some(variants) = original.extra.get("variants") {
                output.extra.insert("variants".into(), variants.clone());
            }
        }
        let mut extra_x = 0;
        // Keep unrepresented tank amounts in a separate row below the JEI canvas.
        for extra in registry
            .slots
            .iter()
            .filter(|s| s.material() != recipe_dump::Material::Item)
        {
            if !slots
                .iter()
                .any(|v| v.kind == extra.kind && v.role == extra.role && v.entries == extra.entries)
            {
                let mut s = extra.clone();
                s.x = extra_x;
                extra_x += 18;
                s.y = card.height;
                s.width = 18;
                s.height = 18;
                if extra.fluid()
                    && let Some((x, y, w, h)) = gauge
                    && !slots.iter().any(|v| {
                        v.x < x + w as i32
                            && v.y < y + h as i32
                            && v.x.saturating_add_unsigned(v.width) > x
                            && v.y.saturating_add_unsigned(v.height) > y
                    })
                {
                    (s.x, s.y, s.width, s.height) = (x, y, w, h);
                }
                slots.push(s);
            }
        }
        registry.slots = slots;
        registry.width = card.width;
        registry.height = card.height;
        registry.category_id = station.clone();
        registry.station_type = Some(station);
        registry.layout_match = Some("station_inputs".into());
        registry.grid_fallback = false;
        *card = registry;
    }
}

fn is_fallback_slots(slots: &[recipe_dump::Slot], layout: &Layout) -> bool {
    if layout.slots.is_empty() {
        return false;
    }
    let out_of_bounds = slots.iter().any(|s| {
        if s.material() == recipe_dump::Material::Energy {
            return false;
        }
        let unpad = s.kind == "item" && s.width == 18 && s.height == 18 && (s.x == -1 || s.y == -1);
        let (x, y, w, h) = if unpad {
            (s.x.saturating_add(1), s.y.saturating_add(1), 16, 16)
        } else {
            (s.x, s.y, s.width, s.height)
        };
        x < 0
            || y < 0
            || (x as u32).saturating_add(w) > layout.width
            || (y as u32).saturating_add(h) > layout.height
    });
    if out_of_bounds {
        return true;
    }
    let layout_output_far = layout
        .slots
        .iter()
        .find(|s| s.role == "output")
        .is_some_and(|o| (o.x - 90).abs() > 8 || (o.y - 18).abs() > 8);
    if !layout_output_far {
        return false;
    }
    let mut saw_output = false;
    let generic = slots.iter().all(|s| {
        if s.material() == recipe_dump::Material::Energy {
            return true;
        }
        if s.role == "output" {
            saw_output = true;
            // Dumper fallback outputs sit on the generic 18px grid at x >= 72
            // (e.g. items at (90, 18), fluids at (90, 72)) or static_recipe grid (x = 72+i%3*18).
            s.x >= 72
                && s.y >= 0
                && s.x % 18 == 0
                && s.y % 18 == 0
                && s.width == 18
                && s.height == 18
        } else {
            s.x >= 0
                && s.y >= 0
                && s.x % 18 == 0
                && s.y % 18 == 0
                && s.width == 18
                && s.height == 18
        }
    });
    saw_output && generic
}
impl Snapshot {
    pub fn icons_available(&self) -> bool {
        icons_available(&self.manifest)
    }

    pub fn rows(&self, key: &str) -> &[Value] {
        self.sections
            .get(key)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn item_order(&self) -> BTreeMap<String, i64> {
        self.rows("registries")
            .iter()
            .filter(|v| v["kind"] == "item")
            .filter_map(|v| Some((stack(v)?, v["sort_order"].as_i64()?)))
            .collect()
    }
    pub fn items(&self) -> impl Iterator<Item = String> + '_ {
        self.rows("registries")
            .iter()
            .filter(|v| v["kind"] == "item")
            .filter_map(stack)
    }
    pub fn names(&self) -> BTreeMap<String, crate::item_names::Names> {
        let mut names = BTreeMap::<String, crate::item_names::Names>::new();
        for row in self.rows("names") {
            if row["kind"] == "item"
                && let (Some(id), Some(lang), Some(name)) =
                    (stack(row), row["language"].as_str(), row["name"].as_str())
            {
                names.entry(id).or_default().insert_bridge(lang, name);
            }
        }
        names
    }
    pub fn tags(&self, kind: &str) -> Tags {
        let mut out = Tags::new();
        let mut add = |id: &str, a: &Value| {
            let Some(a) = a.as_array() else { return };
            let values = a.iter().filter_map(stack).collect();
            out.insert(id.to_owned(), values);
        };
        if let Some(o) = self.sections.get("tags").and_then(Value::as_object)
            && kind == "item"
        {
            for (id, a) in o {
                add(id, a)
            }
        }
        for t in self.rows("tags") {
            let registry = t["registry"]
                .as_str()
                .or(t["kind"].as_str())
                .unwrap_or("item")
                .trim_start_matches("minecraft:");
            if registry != kind && !(kind == "item" && registry == "ore_dictionary") {
                continue;
            }
            if let Some(id) = t["id"]
                .as_str()
                .or(t["name"].as_str())
                .or(t["tag"].as_str())
            {
                for k in ["entries", "values", "members"] {
                    if t[k].is_array() {
                        add(id, &t[k]);
                        break;
                    }
                }
            }
        }
        out
    }

    pub(crate) fn substances(&self, key: &str, kind: &str) -> recipe_dump::ResourceCatalog {
        let mut catalog = recipe_dump::ResourceCatalog {
            // Only explicit #references should expand. A registry ID can also be a tag name.
            tags: self
                .tags(kind)
                .into_iter()
                .map(|(tag, ids)| (format!("#{}", tag.trim_start_matches('#')), ids))
                .collect(),
            ..Default::default()
        };
        let mut add = |id: &str, v: &Value| {
            let name = |locale: &str, short: &str| {
                [
                    "names",
                    "localized_names",
                    "name",
                    "display_name",
                    "localized_name",
                    "translations",
                ]
                .iter()
                .find_map(|k| v[*k][locale].as_str().or(v[*k][short].as_str()))
                .or(v[format!("name_{short}")].as_str())
                .or(v[format!("name_{locale}")].as_str())
                .or(v["display_name"].as_str())
                .or(v["name"].as_str())
                .or(v["localized_name"].as_str())
            };
            let en = name("en_us", "en");
            let ru = name("ru_ru", "ru");
            let tint = v["tint"].as_i64().map(|n| n as u32).or_else(|| {
                v["tint"].as_str().and_then(|s| {
                    u32::from_str_radix(s.trim_start_matches('#').trim_start_matches("0x"), 16).ok()
                })
            });
            let texture = [
                &v["texture_path"],
                &v["texture"]["path"],
                &v["texture"],
                &v["still_texture"],
                &v["texture"]["still"],
                &v["textures"]["still"],
                &v["icon"],
                &v["sprite"],
            ]
            .into_iter()
            .find_map(Value::as_str)
            .map(str::to_owned);
            for tag in v["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                catalog
                    .tags
                    .entry(format!("#{}", tag.trim_start_matches('#')))
                    .or_default()
                    .push(id.into());
            }
            catalog.entries.insert(
                id.into(),
                recipe_dump::Substance {
                    ru: ru.or(en).unwrap_or(id).into(),
                    en: en.or(ru).unwrap_or(id).into(),
                    tint,
                    texture,
                    tags: vec![],
                },
            );
        };
        if let Some(map) = self.sections.get(key).and_then(Value::as_object) {
            for (id, v) in map {
                if v.is_object() {
                    add(id, v)
                }
            }
        } else {
            for v in self.rows(key) {
                if let Some(id) = v["id"].as_str() {
                    add(id, v)
                }
            }
        }
        for (tag, ids) in &catalog.tags {
            for id in ids {
                if let Some(v) = catalog.entries.get_mut(id) {
                    v.tags.push(tag.clone())
                }
            }
        }
        for v in catalog.entries.values_mut() {
            v.tags.sort();
            v.tags.dedup();
        }
        catalog
    }
    pub fn dump(self, game: &Path) -> Result<Dump, String> {
        self.dump_streaming(game, None)
    }

    fn dump_streaming(mut self, game: &Path, stream_root: Option<&Path>) -> Result<Dump, String> {
        let mut notes = vec![];
        for key in SECTIONS.into_iter().chain(["fluids", "chemicals"]) {
            let c = &self.manifest["capabilities"][key];
            if matches!(c["status"].as_str(), Some("partial" | "error")) {
                notes.push(format!(
                    "{key}: {} {}",
                    c["status"],
                    c["reason"].as_str().unwrap_or("")
                ))
            }
        }
        let item_tags = self.tags("item");
        let fluids = self.substances("fluids", "fluid");
        let chemicals = self.substances("chemicals", "chemical");
        self.sections.remove("tags");
        self.sections.remove("creative_tabs");
        self.sections.remove("icons");
        self.sections.remove("loot_tables");
        let recipes_in_memory = if stream_root.is_none() {
            self.sections.remove("recipes")
        } else {
            None
        };
        let mut layouts = BTreeMap::new();
        let mut titles = BTreeMap::new();
        let key = |id: &str| {
            if id.contains(':') {
                id.to_owned()
            } else if id.contains('.') {
                id.replacen('.', ":", 1)
            } else {
                crate::recipe_ir::normalize(id)
            }
        };
        // A station's own ID takes precedence over other stations' recipe_types.
        let exact: std::collections::BTreeSet<_> = self
            .rows("categories")
            .iter()
            .filter_map(|c| c["id"].as_str())
            .map(key)
            .collect();
        let mut crafting = std::collections::BTreeSet::new();
        for category in self.rows("categories") {
            let id = category["id"].as_str().map(key);
            let types = category["recipe_types"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(key)
                .filter(|ty| !exact.contains(ty))
                .chain(id.clone());
            if id.as_deref() == Some("minecraft:crafting") {
                crafting.extend(types.clone());
            }
            // JEI titles remain useful even without valid slot geometry.
            if let Some(title) = category["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                for ty in types.clone() {
                    titles.entry(ty).or_insert(title);
                }
            }
            let Ok(mut layout) = serde_json::from_value::<Layout>(category.clone()) else {
                continue;
            };
            if !(1..=4096).contains(&layout.width) || !(1..=4096).contains(&layout.height) {
                continue;
            }
            layout.add_tanks(category["id"].as_str().unwrap_or_default());
            let layout = std::sync::Arc::new(layout);
            for ty in types {
                layouts.entry(ty).or_insert((category, layout.clone()));
            }
        }
        if let Some(chamber) = layouts.get("advanced_ae:reaction_chamber").cloned() {
            layouts
                .entry("advanced_ae:reaction".into())
                .or_insert(chamber);
        }
        if let Some(&title) = titles.get("advanced_ae:reaction_chamber") {
            titles.entry("advanced_ae:reaction".into()).or_insert(title);
        }
        let filter_stations = matches!(
            self.manifest["capabilities"]["categories"]["status"].as_str(),
            Some("ok" | "partial")
        );
        let enchantments: BTreeMap<String, Value> = self
            .rows("registries")
            .iter()
            .filter(|v| v["kind"] == "enchantment")
            .filter_map(|v| Some((v["id"].as_str()?.to_owned(), v.clone())))
            .collect();
        let manifest = &self.manifest;
        let process_row = |batch: &mut RecipeBatch, mut row: Value| -> Result<(), String> {
            let RecipeBatch {
                component_candidates,
                categories,
                enchantments,
                notes,
            } = batch;
            if let Some(id) = row["raw_json"]["enchantment"].as_str() {
                enchantments.entry(id.to_owned()).or_default();
            }
            for slot in row["slots"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(row["outputs"].as_array().into_iter().flatten())
            {
                for stack in slot["variants"].as_array().into_iter().flatten() {
                    for (id, _) in crate::enchantments::levels(&stack["components"]) {
                        enchantments.entry(id).or_default();
                    }
                }
            }
            let Some(id) = row["id"].as_str().map(str::to_owned) else {
                notes.push(row.to_string());
                return Ok(());
            };
            let is_synthetic_jei = row["source"] == "jei";
            let mut raw = row
                .as_object_mut()
                .and_then(|o| o.remove("raw_json"))
                .unwrap_or(Value::Null);
            let has_raw_object = raw.is_object();
            if raw.is_object() && raw["type"].is_null() {
                raw["type"] = row["recipe_type"].clone();
            }
            if !raw.is_object() {
                raw = json!({"type":row["recipe_type"].as_str().or(row["type"].as_str()).unwrap_or("unknown")})
            }
            if raw["type"] == crate::recipe_patch::MECHANICAL {
                for axis in ["width", "height"] {
                    if raw[axis].is_null() && row[axis].is_u64() {
                        raw[axis] = row[axis].clone();
                    }
                }
            }
            let mut ir = crate::recipe_ir::UniversalRecipe::parse(id, raw);
            let special = |ty: &str| {
                ty == "minecraft:crafting_special"
                    || ty.starts_with("minecraft:crafting_special_")
                    || ty.starts_with("cofh_core:crafting_")
                    || ty == "create:toolbox_dyeing"
                    || (!ty.starts_with("minecraft:") && crafting.contains(ty))
            };
            // The station groups cards. Keep the original serializer in raw_json.
            let table = row["station_type"].as_str().map_or_else(
                || row["category_id"] == "minecraft:crafting" || crafting.contains(&ir.recipe_type),
                |station| station == "minecraft:crafting",
            );
            if table && !ir.recipe_type.starts_with("minecraft:") {
                let exact_rm = row["source"] == "recipe_manager" && row["id_origin"] != "synthetic";
                ir.recipe_type = if exact_rm && crate::recipe_patch::custom_shaped(&ir.raw_json) {
                    "minecraft:crafting_shaped"
                } else if exact_rm && crate::recipe_patch::custom_shapeless(&ir.raw_json) {
                    "minecraft:crafting_shapeless"
                } else {
                    "minecraft:crafting_special"
                }
                .into();
            // The IR already expands the default namespace. Compare Bridge
            // aliases in the same form without rewriting the source JSON.
            } else if special(&ir.recipe_type)
                || row["recipe_type"].as_str().is_some_and(|ty| {
                    if ty.contains(':') {
                        special(ty)
                    } else {
                        special(&crate::recipe_ir::normalize(ty))
                    }
                })
            {
                ir.recipe_type = "minecraft:crafting_special".into();
            }
            let explicit_empty = row["slots"].as_array().is_some_and(Vec::is_empty);
            let mut viewer_slots = row.as_object_mut().and_then(|obj| obj.remove("slots"));
            let outputs = row["outputs"].as_array();
            if ir.outputs.is_empty() && outputs.is_some() {
                ir.outputs = crate::recipe_ir::UniversalRecipe::parse(
                    String::new(),
                    json!({"outputs":row["outputs"]}),
                )
                .outputs;
            }
            let mut nested = None;
            if row["source"] == "recipe_manager"
                && ir.inputs.is_empty()
                && let Some(grid) = ir.raw_json.as_object().and_then(|obj| {
                    let mut grids = obj
                        .values()
                        .filter(|v| v["key"].is_object() && v["pattern"].is_array());
                    let first = grids.next()?;
                    grids.next().is_none().then_some(first)
                })
                && let Some(rows) = grid["pattern"].as_array()
                && rows.len() <= 16
                && rows
                    .iter()
                    .all(|v| v.as_str().is_some_and(|s| s.chars().count() <= 16))
                && viewer_slots
                    .as_ref()
                    .and_then(Value::as_array)
                    .is_none_or(|slots| {
                        slots.iter().all(|s| {
                            s["role"] == "output"
                                || s["entries"]
                                    .as_array()
                                    .is_some_and(|a| a.iter().all(|v| v == "" || v == "#"))
                        })
                    })
            {
                let parsed = crate::recipe_ir::UniversalRecipe::parse(
                    String::new(),
                    json!({"key":grid["key"],"pattern":rows}),
                );
                if !parsed.inputs.is_empty()
                    && parsed.inputs.iter().all(|i| {
                        i.grid_pos.is_some()
                            && !matches!(i.value, crate::recipe_ir::Ingredient::Unknown(_))
                    })
                {
                    ir.inputs = parsed.inputs;
                    viewer_slots = None;
                    nested = Some(rows);
                }
            }
            recipe_dump::static_recipe(categories, &ir);
            let category = categories.get_mut(&ir.recipe_type).unwrap();
            let default_icon = match ir.recipe_type.as_str() {
                "minecraft:smelting" => Some("minecraft:furnace"),
                "minecraft:blasting" => Some("minecraft:blast_furnace"),
                "minecraft:smoking" => Some("minecraft:smoker"),
                "minecraft:campfire_cooking" => Some("minecraft:campfire"),
                "minecraft:stonecutting" => Some("minecraft:stonecutter"),
                "minecraft:smithing_transform" | "minecraft:smithing_trim" => {
                    Some("minecraft:smithing_table")
                }
                ty if recipe_dump::is_crafting_category(ty)
                    || ty == "minecraft:crafting_special" =>
                {
                    Some("minecraft:crafting_table")
                }
                _ => None,
            };
            if let Some(icon) = default_icon {
                category.icon_item = Some(icon.into());
            }
            if category.recipes.len() == 1
                && (!ir.recipe_type.starts_with("minecraft:")
                    || matches!(
                        ir.recipe_type.as_str(),
                        "minecraft:anvil" | "minecraft:brewing" | "minecraft:crafting"
                    ))
                && let Some(&title) = titles.get(&ir.recipe_type)
            {
                category.title = title.into();
            }
            let layout = layouts.get(ir.recipe_type.as_str());
            if let Some((jei, layout)) = layout {
                if let Some(icon) = stack(&jei["icon_item"]) {
                    category.icon_item = Some(icon);
                }
                if category.recipes.len() == 1 {
                    category.workstations = jei["workstations"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(stack)
                        .collect();
                    category.background_png = layout.background_png.clone();
                    category.frame_slots = layout.slots.clone();
                    if category.background_png.is_some() {
                        category.width = layout.width;
                        category.height = layout.height;
                    }
                }
            }
            let r = category.recipes.last_mut().unwrap();
            r.layout_match = row["layout_match"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            r.station_type = row["station_type"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let mut positioned = false;
            let mut recovered = false;
            if let Some(slots @ Value::Array(_)) = viewer_slots
                && !explicit_empty
            {
                if let Ok(mut slots) = parse_slots(slots) {
                    if row["category_id"].is_string() {
                        merge_tank_alternatives(&mut slots);
                    }
                    // The registry can have a tag result even when no stack resolves.
                    // Keep the symbolic output without guessing a concrete item.
                    if table
                        && row["source"] == "recipe_manager"
                        && matches!(
                            ir.recipe_type.as_str(),
                            "minecraft:crafting_shaped" | "minecraft:crafting_shapeless"
                        )
                        && ir.raw_json["result"]["tag"].is_string()
                        && ir.outputs.len() == 1
                        && !slots.iter().any(|s| s.output())
                        && let Some(result) = r.slots.iter().find(|s| s.output())
                    {
                        slots.push(result.clone());
                    }
                    // Some registry projections include inputs and fluid tanks
                    // but leave item results only in outputs and raw_json.
                    if row["source"] == "recipe_manager"
                        && row["category_id"].is_null()
                        && ir.raw_json["results"].is_array()
                        && !slots.iter().any(|s| s.output() && s.kind == "item")
                        && let Some(outputs) = outputs
                    {
                        let items: Vec<_> = r
                            .slots
                            .iter()
                            .filter(|s| s.output() && s.kind == "item")
                            .collect();
                        let declared: Vec<_> =
                            outputs.iter().filter(|v| v["kind"] == "item").collect();
                        if !items.is_empty()
                            && items.len() == declared.len()
                            && items.iter().zip(declared).all(|(s, v)| {
                                v["id"].as_str().is_some_and(|id| s.entries == [id])
                                    && v["count"].as_u64().unwrap_or(1) == s.count
                            })
                        {
                            slots.extend(items.into_iter().cloned());
                            recovered = true;
                        }
                    }
                    if row["source"] == "recipe_manager"
                        && row["category_id"].is_string()
                        && let Some((_, frame)) = layout
                        && let Some(ingredients) = ir.raw_json["ingredients"].as_array()
                    {
                        trim_duplicate_inputs(&mut slots, frame, ingredients.len());
                    }
                    if row["source"] == "recipe_manager"
                        && row["category_id"].is_null()
                        && ir.raw_json["input_item"].is_object()
                        && !slots.iter().any(|s| s.role == "input" && s.kind == "item")
                    {
                        if let Some(input) = r
                            .slots
                            .iter()
                            .find(|s| s.role == "input" && s.kind == "item")
                        {
                            slots.insert(0, input.clone());
                        }
                    }
                    let output_only = row["source"] == "recipe_manager"
                        && row["category_id"].is_null()
                        && slots
                            .iter()
                            .all(|s| s.output() || s.material() == recipe_dump::Material::Energy)
                        && slots.iter().any(|s| s.output());
                    if output_only
                        && ir.recipe_type == "advanced_ae:reaction"
                        && ir.raw_json["input_items"].is_array()
                    {
                        // Keep the parsed input_items and input_fluid instead of the incomplete viewer grid.
                        recovered = true;
                    } else {
                        if output_only {
                            recovered = restore_missing_input(&ir.raw_json, &r.slots, &mut slots);
                        }
                        positioned = true;
                        r.slots = slots;
                    }
                } else {
                    notes.push(format!("{}: slots", r.id));
                }
            }
            if ir.recipe_type == "advanced_ae:reaction"
                && row["source"] == "recipe_manager"
                && (recovered || explicit_empty)
            {
                let output = &ir.raw_json["output"];
                if let Some(slot) = r.slots.iter_mut().find(|s| {
                    s.output()
                        && s.entries
                            .first()
                            .is_some_and(|id| output["id"] == id.as_str())
                }) && let Some(count) = output["#"].as_u64()
                {
                    slot.count = count;
                    if output["#t"] == "ae2:f" {
                        slot.kind = "fluid".into();
                    }
                }
            }
            if manifest["loader"]["id"] == "fabric"
                && manifest["mc_version"] == "1.19.2"
                && ir.recipe_type.starts_with("create:")
                && row["source"] == "recipe_manager"
            {
                create_fluid_counts(&ir.raw_json, &mut r.slots);
            }
            if row["source"] == "recipe_manager" {
                sync_sized_input_counts(&ir.raw_json, &mut r.slots, &item_tags);
            }
            // JEI may show only the main result. Include hidden outcomes in the
            // denominator and leave the original weights in raw_json for export.
            let assembly_weight = (ir.recipe_type == "create:sequenced_assembly")
                .then(|| ir.outputs.iter().map(|out| out.chance).sum::<f64>());
            let rolls = secondary_rolls(&ir.raw_json, &r.slots);
            for (i, slot) in r.slots.iter_mut().filter(|s| s.output()).enumerate() {
                if !slot.extra.contains_key("variants")
                    && let Some(variants) = outputs
                        .and_then(|rows| rows.get(i))
                        .and_then(|v| v["variants"].as_array())
                    && variants.iter().any(|v| {
                        v["id"]
                            .as_str()
                            .is_some_and(|id| slot.entries.iter().any(|e| e == id))
                    })
                {
                    slot.extra
                        .insert("variants".into(), Value::Array(variants.clone()));
                }
                if ir.recipe_type.starts_with("minecraft:")
                    || r.category_id.starts_with("minecraft:")
                {
                    slot.chance = 1.;
                    continue;
                }
                if slot.extra.contains_key("amount") {
                    continue;
                }
                let matches = |id: &str| slot.entries.iter().any(|e| e == id);
                if let Some(total) = assembly_weight {
                    if let Some(out) = ir
                        .outputs
                        .get(i)
                        .filter(|out| matches(&out.value.label()))
                        .or_else(|| ir.outputs.iter().find(|out| matches(&out.value.label())))
                    {
                        slot.count = out.count;
                        slot.chance = if total > 0. { out.chance / total } else { 0. };
                    }
                    continue;
                }
                // Positioned JEI slots may report 100% even for a fractional extra roll.
                let raw_chance = ir
                    .outputs
                    .get(i)
                    .filter(|out| matches(&out.value.label()))
                    .map(|out| out.chance);
                let reported = outputs
                    .and_then(|a| a.get(i))
                    .filter(|out| {
                        stack(out)
                            .or_else(|| stack(&out["item"]))
                            .is_none_or(|id| matches(&id))
                    })
                    .and_then(crate::recipe_ir::output_chance);
                if let Some(chance) = [raw_chance, reported]
                    .into_iter()
                    .flatten()
                    .find(|&v| v > 1.)
                {
                    slot.chance = chance;
                } else if slot.chance == 1. {
                    slot.chance = rolls
                        .and_then(|(primary, entries)| entries.get(i.checked_sub(primary)?))
                        .and_then(crate::recipe_ir::output_chance)
                        .or(reported)
                        .or(raw_chance)
                        .unwrap_or(1.);
                }
            }
            r.height = r
                .slots
                .iter()
                .map(|s| s.y.saturating_add(s.height.min(4096) as i32))
                .max()
                .unwrap_or(54)
                .max(if positioned { 54 } else { r.height })
                .clamp(54, 4096);
            if manifest["tag_system"] == "ore_dictionary" {
                let raw = &ir.raw_json;
                // Empty cells are null in the ingredient array and absent from slots.
                let mut inputs = raw["ingredients"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|x| !x.is_null());
                for slot in &mut r.slots {
                    for e in &mut slot.entries {
                        if let Some(base) = e.strip_suffix(":32767") {
                            *e = format!("{base}:*");
                        }
                    }
                    if slot.material() == recipe_dump::Material::Item
                        && slot.role == "input"
                        && let Some(v) = inputs.next()
                        && let Some(ore) = v["ore"].as_str()
                        && crate::crafttweaker_gen::ore(ore)
                    {
                        slot.entries = vec![format!("#{ore}")];
                    }
                }
            }
            if let Some(rows) = nested {
                r.grid_fallback = true;
                if let Some((_, frame)) = layout
                    && frame.background_png.is_some()
                {
                    if table && ir.recipe_type == "minecraft:crafting_shaped" {
                        frame.apply_grid(r, &ir.inputs);
                    } else if let Some(grid) = nested_grid_frame(frame, rows) {
                        grid.apply_grid(r, &ir.inputs);
                    }
                }
            } else if let Some((_, layout)) = layout
                && layout.background_png.is_some()
                && (positioned || !r.grid_fallback)
            {
                if positioned && ir.recipe_type == "create:milling" {
                    layout.repair_milling(&mut r.slots);
                }
                let applied = !recovered
                    && positioned
                    && row["category_id"].is_null()
                    && is_fallback_slots(&r.slots, layout)
                    && layout.apply_grid(r, &ir.inputs);
                if !applied {
                    let generic_grid = row["category_id"].is_null()
                        && !table
                        && !r.slots.iter().any(|s| s.output())
                        && layout.slots.iter().any(|s| s.role == "input")
                        && ir.raw_json["ingredients"].is_array()
                        && r.slots.iter().all(|s| {
                            s.x % 18 == 0 && s.y % 18 == 0 && s.width == 18 && s.height == 18
                        });
                    let use_positioned = !generic_grid
                        && !recovered
                        && positioned
                        && !(row["category_id"].is_null() && is_fallback_slots(&r.slots, layout));
                    r.grid_fallback = true;
                    layout.apply(r, use_positioned);
                }
            }
            if layout.is_none()
                && positioned
                && row["category_id"].is_null()
                && let Some(named) = crate::recipes::vertical_inputs(&ir.raw_json)
            {
                // Only bind named inputs when the complete registry projection agrees.
                let inputs = r
                    .slots
                    .iter()
                    .filter(|s| s.role == "input")
                    .collect::<Vec<_>>();
                if inputs.len() == named.len()
                    && r.slots.len() == inputs.len() + 1
                    && r.slots.iter().filter(|s| s.output()).count() == 1
                    && inputs.iter().zip(&named).all(|(s, (_, field))| {
                        s.material() == recipe_dump::Material::Item
                            && (s.entries.as_slice() == std::slice::from_ref(&field.id)
                                || (field.id.starts_with('#')
                                    && recipe_dump::members(&item_tags, &field.id).is_some_and(
                                        |members| {
                                            !members.is_empty()
                                                && members.len() == s.entries.len()
                                                && s.entries.iter().all(|id| members.contains(id))
                                        },
                                    )))
                    })
                {
                    let mut fields = named.into_iter();
                    for slot in &mut r.slots {
                        if slot.output() {
                            slot.x = 90;
                            slot.y = 18;
                        } else if let Some((row, field)) = fields.next() {
                            slot.x = 18;
                            slot.y = 18 * row as i32;
                            slot.kind = slot.replacement_kind(&field.id).into();
                            slot.entries = vec![field.id];
                        }
                    }
                }
            }
            // A modifier or transformation may have no fixed output stack.
            if layout.is_none()
                && row["category_id"].is_null()
                && row["source"] == "recipe_manager"
                && !r.slots.is_empty()
                && r.slots.len() <= 6
                && r.slots.iter().enumerate().all(|(i, s)| {
                    s.role == "input"
                        && s.kind == "item"
                        && s.y == 0
                        && s.x == i as i32 * 18
                        && s.width == 18
                        && s.height == 18
                })
            {
                let start = (r.width as i32 - r.slots.len() as i32 * 18) / 2;
                for s in &mut r.slots {
                    s.x += start;
                    s.y = (r.height - 18) / 2;
                }
            }
            // Center simple registry rows on the fallback arrow, leaving viewer layouts intact.
            if layout.is_none()
                && row["category_id"].is_null()
                && !ir.recipe_type.starts_with("minecraft:")
                && !r.grid_fallback
                && r.slots.iter().any(|s| s.role == "input")
                && r.slots.iter().any(|s| s.output())
                && r.slots.iter().all(|s| {
                    s.height == 18
                        && s.width == 18
                        && ((s.role == "input" && s.y == 0)
                            || (s.output() && matches!(s.y, 0 | 18)))
                })
                && r.slots
                    .iter()
                    .filter(|s| !s.output())
                    .map(|s| s.x)
                    .max()
                    .unwrap_or_default()
                    .saturating_add(46)
                    <= r.slots
                        .iter()
                        .filter(|s| s.output())
                        .map(|s| s.x)
                        .min()
                        .unwrap_or_default()
            {
                for slot in &mut r.slots {
                    slot.y = 18;
                }
            }
            let keep_raw = !is_synthetic_jei && has_raw_object;
            r.raw_json_error = ["raw_json_error", "encoding_error", "error"]
                .iter()
                .find_map(|k| row.get(k).filter(|v| !v.is_null()).map(Value::to_string));
            let forge_craft = row["source"] == "forge_registry"
                && row["id_origin"] == "registry"
                && matches!(
                    ir.recipe_type.as_str(),
                    "minecraft:crafting_shaped" | "minecraft:crafting_shapeless"
                );
            // Explicitly empty viewer slots take precedence over the generic raw_json grid.
            let view_only = filter_stations
                && layout.is_none()
                && (explicit_empty
                    || r.slots
                        .iter()
                        .all(|slot| slot.output() || slot.entries.is_empty()));
            r.source = if (forge_craft || row["source"] == "recipe_manager")
                && !view_only
                && ir.recipe_type != "minecraft:crafting_special"
                && row["id_origin"] != "synthetic"
                && r.raw_json_error.is_none()
                && keep_raw
                && recipe_dump::exact_id(&r.id)
                && !matches!(row["status"].as_str(), Some("partial" | "error"))
            {
                Source::RecipeManager
            } else if row["source"] == "furnace"
                && row["id_origin"] == "synthetic"
                && ir.recipe_type == "minecraft:smelting"
                && manifest["tag_system"] == "ore_dictionary"
                && r.raw_json_error.is_none()
                && !matches!(row["status"].as_str(), Some("partial" | "error"))
            {
                Source::BridgeFurnace
            } else {
                Source::Unknown
            };
            if keep_raw {
                if ir.raw_json["enchantment"].is_string()
                    && ir.raw_json["input"]["item"].is_string()
                    && r.slots.len() == 1
                {
                    component_candidates.insert(r.id.clone());
                }
                r.raw_json = Some(ir.raw_json).into();
                r.raw_json.pack();
            }
            for slot in &mut r.slots {
                if !slot.extra.is_empty() {
                    slot.extra.pack();
                }
            }
            Ok(())
        };
        let mut batch = RecipeBatch {
            notes,
            enchantments,
            ..Default::default()
        };
        if let Some(root) = stream_root {
            if let Some((name, true)) = recipe_file(manifest)? {
                parallel_batches(root, name, process_row, |rows| batch.append(rows))?;
            } else {
                for_each_recipe(root, manifest, |row| process_row(&mut batch, row))?;
            }
        } else if let Some(Value::Array(rows)) = recipes_in_memory {
            for row in rows {
                process_row(&mut batch, row)?;
            }
        }
        let RecipeBatch {
            component_candidates,
            mut categories,
            enchantments,
            notes,
        } = batch;
        match_component_layouts(&mut categories, &component_candidates);
        join_station_cards(game, &mut categories, &item_tags);
        // A station item with the exact same ID is stronger evidence than a recipe output.
        for item in self.rows("names") {
            if item["kind"] == "item"
                && let Some(id) = item["id"].as_str()
                && !id.starts_with("minecraft:")
                && let Some(c) = categories.get_mut(id)
            {
                if c.title == c.id
                    && let Some(name) = item["name"].as_str().filter(|n| !n.trim().is_empty())
                {
                    c.title = name.into();
                }
                if c.icon_item.is_none() && c.workstations.is_empty() {
                    c.icon_item = Some(id.into());
                }
            }
        }
        // A prefixed machine item can provide an icon for a station with
        // no viewer assets. Never use this hint to associate recipes.
        let mut hints = BTreeMap::new();
        for row in self.rows("names") {
            if row["kind"] != "item" {
                continue;
            }
            let Some(id) = row["id"].as_str() else {
                continue;
            };
            let Some((ns, path)) = id.split_once(':') else {
                continue;
            };
            let Some((_, suffix)) = path.rsplit_once('_') else {
                continue;
            };
            if suffix.len() < 5 {
                continue;
            }
            let station = format!("{ns}:{suffix}");
            if categories.get(&station).is_some_and(|c| {
                c.title == station
                    && c.background_png.is_none()
                    && c.icon_item.is_none()
                    && c.workstations.is_empty()
            }) {
                hints
                    .entry(station)
                    .and_modify(|candidate| {
                        if *candidate != Some(id) {
                            *candidate = None
                        }
                    })
                    .or_insert(Some(id));
            }
        }
        for (station, icon) in hints {
            if let Some(id) = icon {
                categories.get_mut(&station).unwrap().icon_item = Some(id.into());
            }
        }
        let mut counts = BTreeMap::new();
        for c in categories.values() {
            *counts.entry(c.title.clone()).or_insert(0) += 1;
        }
        for c in categories.values_mut() {
            if c.title != c.id && counts[&c.title] > 1 {
                c.title = format!("{} ({})", c.title, c.id);
            }
        }
        let mods =
            serde_json::from_value(self.manifest["mods"].clone()).map_err(|e| e.to_string())?;
        Ok(Dump {
            enchantments,
            schema_version: 1,
            game: game.into(),
            mods,
            notes,
            viewer: "Bridge".into(),
            categories: categories.into_values().collect(),
            tags: item_tags,
            fluids: self
                .rows("registries")
                .iter()
                .filter(|v| v["kind"] == "fluid")
                .filter_map(|v| v["id"].as_str().map(str::to_owned))
                .chain(fluids.entries.keys().cloned())
                .collect(),
            resources: [fluids, chemicals],
        })
    }
}
#[test]
fn synthetic_furnace_requires_matching_stacks() {
    let fixture: Value = serde_json::from_str(include_str!("../../tests/bridge_112.json")).unwrap();
    let mut row = fixture["recipes"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    row["raw_json"]["ingredient"]
        .as_object_mut()
        .unwrap()
        .remove("meta_wildcard");
    let s = Snapshot {
        manifest: fixture["manifest"].clone(),
        sections: BTreeMap::from([("recipes", json!([row]))]),
    };
    let mut d = s.dump(Path::new(".")).unwrap();
    let recipe = &mut d.categories[0].recipes[0];
    assert_eq!(
        furnace_filter(recipe).unwrap().input.as_deref(),
        Some("minecraft:iron_sword:*")
    );
    recipe.slots[0]
        .entries
        .push("minecraft:iron_sword:1".into());
    assert!(furnace_filter(recipe).is_none());
    recipe.slots[0].entries.remove(0);
    assert!(furnace_filter(recipe).is_none());
}

#[test]
fn fabric_create_volumes_override_visual_fill() {
    for (ty, fluid, droplets, visual, mb) in [
        ("create:mixing", "minecraft:water", 81000, 753, 1000),
        ("create:compacting", "minecraft:lava", 8100, 78, 100),
    ] {
        for (loader, amount, count) in [
            ("fabric", droplets, visual),
            ("fabric", droplets, mb),
            ("forge", mb, mb),
        ] {
            let rows = json!([{"id":"create:test","source":"recipe_manager","recipe_type":ty,
                "raw_json":{"type":ty,"ingredients":[{"item":"a:b"},{"fluid":fluid,"amount":amount}],
                    "results":[{"item":"a:c"}]},
                "slots":[{"kind":"fluid","role":"input","x":44,"y":50,"width":18,"height":18,
                    "entries":[fluid],"count":count}]}]);
            let dump = Snapshot {
                manifest: json!({"mods":[],"loader":{"id":loader},"mc_version":"1.19.2"}),
                sections: [("recipes", rows)].into(),
            }
            .dump(Path::new("."))
            .unwrap();
            let recipe = &dump.categories[0].recipes[0];
            assert_eq!(recipe.slots[0].count, mb);
            assert_eq!(
                recipe.raw_json.as_ref().unwrap()["ingredients"][1]["amount"],
                amount
            );
        }
    }
}

#[test]
fn contract() {
    let d = tempfile::tempdir().unwrap();
    let game = d.path();
    let root = game.join(".modklin/dump");
    std::fs::create_dir_all(&root).unwrap();
    let write = |name: &str, s: &str| std::fs::write(root.join(name), s).unwrap();
    let mut m = json!({"bridge_schema_version":1,"dump_id":"d","mc_version":"1.12.2","loader":{"id":"forge","version":"14"},"side":"integrated_server","tag_system":"ore_dictionary","mods":[],"extra":42,"capabilities":{"future":{"status":"future"}}});
    for key in SECTIONS {
        m["capabilities"][key] = json!({"status":"complete"});
        write(&format!("{key}.json"), "[]")
    }
    write(
        "registries.json",
        r#"[{"id":"water","kind":"fluid","id_kind":"legacy_fluid_registry"}]"#,
    );
    write(
        "tags.json",
        r#"[{"name":"oreIron","entries":[{"id":"a:b","legacy_meta":32767,"meta_wildcard":true}]}]"#,
    );
    write(
        "recipes.ndjson",
        r#"{"id":"a:s","id_origin":"synthetic","source":"recipe_manager","raw_json":{"type":"a:b"}}
{"id":"a:t","encoding_error":"failed"}"#,
    );
    write("loot_tables.ndjson", r#"{"id":"a:l"}"#);
    write("recipes.tmp", "!");
    let save = |m: &Value| write("manifest.json", &m.to_string());
    save(&m);
    let s = load(&root).unwrap();
    assert_eq!(s.rows("loot_tables").len(), 1);
    assert_eq!(s.tags("item")["oreIron"], ["a:b:*"]);
    m["side"] = json!("dedicated_server");
    for k in ["icons", "names", "creative_tabs"] {
        m["capabilities"][k]["status"] = json!("unavailable")
    }
    m["capabilities"]["recipes"]["status"] = json!("partial");
    save(&m);
    let dump = recipe_dump::load(game).unwrap();
    assert!(dump.fluids.contains("water"));
    assert!(
        dump.categories
            .iter()
            .flat_map(|c| &c.recipes)
            .all(|r| r.source != Source::RecipeManager)
    );
    m["tag_system"] = json!("registry_tags");
    write(
        "tags.json",
        r#"{"tags":[{"registry":"minecraft:item","id":"c:test","values":["a:b"]}]}"#,
    );
    write(
        "recipes.ndjson",
        r#"{"id":"a:original","source":"recipe_manager","raw_json":{"type":"minecraft:smelting","result":{"id":"a:b","components":{"a:c":4}}}}"#,
    );
    save(&m);
    let dump = recipe_dump::load(game).unwrap();
    assert_eq!(dump.tags["c:test"], ["a:b"]);
    let r = &dump.categories[0].recipes[0];
    assert_eq!(r.source, Source::RecipeManager);
    assert_eq!(
        r.raw_json.as_ref().unwrap()["result"]["components"]["a:c"],
        4
    );
    assert_eq!(
        crate::dump_registries::load(game)
            .unwrap()
            .unwrap()
            .loot_tables[0]
            .id,
        "a:l"
    );
    for major in [0, 2] {
        m["bridge_schema_version"] = json!(major);
        save(&m);
        assert!(recipe_dump::load(game).is_err())
    }
    m["bridge_schema_version"] = json!(1);
    m["capabilities"]["icons"]["file"] = json!("../x");
    save(&m);
    assert!(load(&root).is_err())
}

#[test]
fn optional_material_sections_and_compact_slots() {
    use recipe_dump::Material;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    let root = game.join(".modklin/dump");
    std::fs::create_dir_all(&root).unwrap();
    let mut m = json!({"bridge_schema_version":1,"dump_id":"d","mc_version":"1.21.1","loader":{"id":"neoforge","version":"21"},"side":"client","tag_system":"registry_tags","mods":[]});
    for key in SECTIONS {
        m["capabilities"][key] = json!({"status":"unavailable"});
    }
    let write = |name: &str, v: &Value| std::fs::write(root.join(name), v.to_string()).unwrap();
    write("manifest.json", &m);
    let old = recipe_dump::load(game).unwrap();
    assert!(old.notes.is_empty() && old.resources.iter().all(|c| c.entries.is_empty()));
    m["capabilities"]["fluids"] = json!({"status":"ok"});
    m["capabilities"]["chemicals"] = json!({"status":"partial"});
    m["capabilities"]["recipes"] = json!({"status":"ok"});
    write("manifest.json", &m);
    write(
        "fluids.json",
        &json!({"fluids":[{"id":"minecraft:water","names":{"ru_ru":"Вода","en_us":"Water"},"tint":"#123456","texture":"icons/water.png","tags":["c:water"]}]}),
    );
    write(
        "chemicals.json",
        &json!({"mekanism:hydrogen":{"name":"Hydrogen","tint":-1,"tags":["#c:gas"]}}),
    );
    let raw = json!({"type":"demo:split","unknown":{"abc":1}});
    write(
        "recipes.ndjson",
        &json!({"id":"demo:split","raw_json":raw,"slots":[
            {"kind":"item","role":"input","entries":["demo:ore"],"x":22,"y":4,"width":18,"height":18},
            {"kind":"fluid","role":"input","id":"minecraft:water","amount":1000},
            {"kind":"chemical","role":"output","id":"mekanism:hydrogen","amount":200,"chance":0.25},
            {"kind":"energy","role":"output","amount":5000},
            {"kind":"fluid","role":"output","tag":"c:water","amount":125,"chance":1.5}
        ]}),
    );
    let d = recipe_dump::load(game).unwrap();
    let water = &d.resources[0].entries["minecraft:water"];
    assert_eq!(water.name(true), "Вода");
    assert_eq!(water.tint, Some(0x123456));
    assert_eq!(water.texture.as_deref(), Some("icons/water.png"));
    assert_eq!(d.resources[1].tags["#c:gas"], ["mekanism:hydrogen"]);
    let r = &d.categories[0].recipes[0];
    assert_eq!(r.raw_json.as_ref(), Some(&raw));
    let s = &r.slots;
    assert_eq!(s[0].entries, ["demo:ore"]);
    assert_eq!(
        (s[1].material(), s[1].count, s[1].output()),
        (Material::Fluid, 1000, false)
    );
    assert_eq!(
        (s[2].material(), s[2].count, s[2].chance),
        (Material::Chemical, 200, 0.25)
    );
    assert_eq!(
        (s[3].material(), s[3].count, s[3].output()),
        (Material::Energy, 5000, true)
    );
    assert_eq!(s[4].entries, ["#c:water"]);
    assert_eq!(s[4].chance, 1.5);
    m["capabilities"]["chemicals"]["status"] = json!("unavailable");
    write("manifest.json", &m);
    assert!(
        recipe_dump::load(game).unwrap().resources[1]
            .entries
            .is_empty()
    );
}

#[test]
fn maps_uncategorized_fallback_slots_to_jei_layouts() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();

    let mut extreme_slots = Vec::new();
    for row in 0..9 {
        for col in 0..9 {
            extreme_slots.push(json!({
                "kind":"item","role":"input","index":row * 9 + col,
                "x":1 + col * 18,"y":1 + row * 18,"width":18,"height":18
            }));
        }
    }
    extreme_slots.push(json!({
        "kind":"item","role":"output","index":81,"x":167,"y":73,"width":18,"height":18
    }));

    let snap = Snapshot {
        manifest: json!({
            "bridge_schema_version": 1,
            "mc_version": "1.21.1",
            "loader": { "id": "neoforge" },
            "mods": [],
            "capabilities": {
                "categories": { "status": "ok" },
                "recipes": { "status": "ok" }
            }
        }),
        sections: BTreeMap::from([
            (
                "categories",
                json!([
                    {
                        "id": "avaritia:extreme_crafting",
                        "title": "Extreme Crafting",
                        "width": 189,
                        "height": 163,
                        "recipe_types": ["avaritia:extreme_shaped", "avaritia:extreme_shapeless"],
                        "background_png": "backgrounds/extreme.png",
                        "slots": extreme_slots
                    },
                    {
                        "id": "avaritia:compressor",
                        "title": "Neutronium Compressor",
                        "width": 102,
                        "height": 41,
                        "recipe_types": ["avaritia:compressor"],
                        "background_png": "backgrounds/compressor.png",
                        "slots": [
                            {"kind":"item","role":"input","index":0,"x":1,"y":5,"width":18,"height":18},
                            {"kind":"item","role":"output","index":1,"x":79,"y":5,"width":18,"height":18}
                        ]
                    }
                ]),
            ),
            (
                "recipes",
                json!([
                    {
                        "id": "avaritia:test_shaped",
                        "source": "recipe_manager",
                        "recipe_type": "avaritia:extreme_shaped",
                        "station_type": "avaritia:extreme_crafting",
                        "raw_json": {
                            "type": "avaritia:extreme_shaped",
                            "pattern": ["A       B", "         ", "         ", "         ", "         ", "         ", "         ", "         ", "    C    "],
                            "key": {
                                "A": {"item": "demo:a"},
                                "B": {"item": "demo:b"},
                                "C": {"item": "demo:c"}
                            },
                            "result": {"id": "demo:out"}
                        },
                        "slots": [
                            {"kind":"item","role":"input","index":0,"x":0,"y":0,"width":18,"height":18,"entries":["demo:a"]},
                            {"kind":"item","role":"input","index":1,"x":18,"y":0,"width":18,"height":18,"entries":["demo:b"]},
                            {"kind":"item","role":"input","index":2,"x":36,"y":0,"width":18,"height":18,"entries":["demo:c"]},
                            {"kind":"item","role":"output","index":0,"x":90,"y":18,"width":18,"height":18,"entries":["demo:out"]}
                        ]
                    },
                    {
                        "id": "avaritia:test_shapeless",
                        "source": "recipe_manager",
                        "recipe_type": "avaritia:extreme_shapeless",
                        "station_type": "avaritia:extreme_crafting",
                        "raw_json": {
                            "type": "avaritia:extreme_shapeless",
                            "ingredients": [{"item": "demo:a"}, {"item": "demo:b"}, {"item": "demo:c"}, {"item": "demo:d"}],
                            "result": {"id": "demo:out2"}
                        },
                        "slots": [
                            {"kind":"item","role":"input","index":0,"x":0,"y":0,"width":18,"height":18,"entries":["demo:a"]},
                            {"kind":"item","role":"input","index":1,"x":18,"y":0,"width":18,"height":18,"entries":["demo:b"]},
                            {"kind":"item","role":"input","index":2,"x":36,"y":0,"width":18,"height":18,"entries":["demo:c"]},
                            {"kind":"item","role":"input","index":3,"x":0,"y":18,"width":18,"height":18,"entries":["demo:d"]},
                            {"kind":"item","role":"output","index":0,"x":90,"y":18,"width":18,"height":18,"entries":["demo:out2"]}
                        ]
                    },
                    {
                        "id": "avaritia:gold_singularity",
                        "source": "recipe_manager",
                        "recipe_type": "avaritia:compressor",
                        "station_type": "avaritia:compressor",
                        "raw_json": {
                            "type": "avaritia:compressor",
                            "cost": 200,
                            "ingredients": [{"tag": "c:storage_blocks/gold"}],
                            "result": {"id": "avaritia:gold_singularity"}
                        },
                        "slots": [
                            {"kind":"item","role":"input","index":0,"x":0,"y":0,"width":18,"height":18,"entries":["minecraft:gold_block"]},
                            {"kind":"item","role":"output","index":0,"x":90,"y":18,"width":18,"height":18,"entries":["avaritia:gold_singularity"]}
                        ]
                    }
                ]),
            ),
        ]),
    };

    let dump = snap.dump(game).unwrap();
    let find = |id: &str| dump.categories.iter().find(|c| c.id == id).unwrap();

    let shaped = &find("avaritia:extreme_shaped").recipes[0];
    assert!(!shaped.grid_fallback);
    assert_eq!((shaped.slots[0].x, shaped.slots[0].y), (1, 1));
    assert_eq!((shaped.slots[1].x, shaped.slots[1].y), (145, 1));
    assert_eq!((shaped.slots[2].x, shaped.slots[2].y), (73, 145));
    assert_eq!((shaped.slots[3].x, shaped.slots[3].y), (167, 73));

    let shapeless = &find("avaritia:extreme_shapeless").recipes[0];
    assert!(!shapeless.grid_fallback);
    assert_eq!((shapeless.slots[0].x, shapeless.slots[0].y), (1, 1));
    assert_eq!((shapeless.slots[3].x, shapeless.slots[3].y), (55, 1));
    assert_eq!((shapeless.slots[4].x, shapeless.slots[4].y), (167, 73));

    let compressor = &find("avaritia:compressor").recipes[0];
    assert!(!compressor.grid_fallback);
    assert_eq!((compressor.slots[0].x, compressor.slots[0].y), (1, 5));
    assert_eq!((compressor.slots[1].x, compressor.slots[1].y), (79, 5));
}

#[test]
fn restores_sized_ingredient_input_counts_from_raw_json() {
    let raw = serde_json::json!({
        "type": "demo:assembly",
        "ingredients": [
            {"ingredient": {"item": "demo:oxide"}, "count": 15},
            {"ingredient": {"item": "demo:shield"}, "count": 1},
            {"ingredient": {"tag": "c:plates/steel"}, "count": 2},
            {"ingredient": {"item": "demo:other"}, "count": 9}
        ]
    });
    let mut slots: Vec<recipe_dump::Slot> = serde_json::from_value(serde_json::json!([
        {"kind":"item","role":"input","x":0,"y":0,"width":18,"height":18,"entries":["demo:oxide"],"count":1},
        {"kind":"item","role":"input","x":18,"y":0,"width":18,"height":18,"entries":["demo:shield"],"count":1},
        {"kind":"item","role":"input","x":36,"y":0,"width":18,"height":18,"entries":["demo:steel_plate"],"count":1},
        {"kind":"item","role":"input","x":54,"y":0,"width":18,"height":18,"entries":["demo:unrelated"],"count":1},
        {"kind":"item","role":"output","x":90,"y":0,"width":18,"height":18,"entries":["demo:capsule"],"count":1}
    ]))
    .unwrap();
    let mut tags = recipe_dump::Tags::new();
    tags.insert("#c:plates/steel".into(), vec!["demo:steel_plate".into()]);

    sync_sized_input_counts(&raw, &mut slots, &tags);
    assert_eq!(slots[0].count, 15);
    assert_eq!(slots[1].count, 1);
    assert_eq!(slots[2].count, 2);
    assert_eq!(slots[3].count, 1);
    assert_eq!(slots[4].count, 1);
}

#[test]
fn streams_ndjson_with_bom_check_and_error_skipping() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("recipes.ndjson");
    std::fs::write(
        &path,
        concat!(
            "{\"id\":\"a:1\",\"source\":\"recipe_manager\"}\n",
            "\n",
            "{broken json\n",
            "{\"id\":\"a:err\",\"status\":\"error\"}\n",
            "{\"id\":\"a:2\",\"source\":\"jei\"}\n"
        ),
    )
    .unwrap();
    let mut left = 1000;
    let parsed = read_ndjson_stream(root, "recipes.ndjson", "recipes", &mut left).unwrap();
    let rows = parsed.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], "a:1");
    assert_eq!(rows[1]["id"], "a:2");

    let bom_path = root.join("bom.ndjson");
    std::fs::write(&bom_path, b"\xef\xbb\xbf{\"id\":\"a:1\"}\n").unwrap();
    assert!(
        read_ndjson_stream(root, "bom.ndjson", "recipes", &mut left)
            .unwrap_err()
            .contains("BOM")
    );
}

#[test]
fn parallel_batches_preserve_file_order_and_lazy_payloads() {
    use std::io::Write;
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join(".modklin/dump");
    std::fs::create_dir_all(&root).unwrap();
    let mut m = json!({"bridge_schema_version":1,"dump_id":"d","mc_version":"1.21.1","loader":{"id":"neoforge","version":"21"},"side":"integrated_server","tag_system":"registry_tags","mods":[]});
    for key in SECTIONS {
        m["capabilities"][key] = json!({"status":"complete"});
        std::fs::write(root.join(format!("{key}.json")), "[]").unwrap();
    }
    std::fs::write(root.join("manifest.json"), m.to_string()).unwrap();
    let mut f =
        std::io::BufWriter::new(std::fs::File::create(root.join("recipes.ndjson")).unwrap());
    // Force more batches than workers without allocating thousands of recipes.
    let padding = "x".repeat(270 * 1024);
    for i in 0..17 {
        let row = json!({"id":format!("demo:r{i}"),"source":"recipe_manager",
        "raw_json":{"type":"demo:mix","result":{"id":"demo:c","components":{"demo:x":i}}},
        "slots":[{"role":"input","kind":"item","id":"demo:a","variants":[{"id":"demo:a"}]}]});
        writeln!(f, "{{bad json").unwrap();
        writeln!(f, "{{\"status\":\"error\"}}").unwrap();
        let mut line = row.to_string();
        line.pop();
        writeln!(f, r#"{line},"padding":"{padding}"}}"#).unwrap();
    }
    drop(f);
    let dump = recipe_dump::load(d.path()).unwrap();
    assert_eq!(dump.categories.len(), 1);
    let recipes = &dump.categories[0].recipes;
    assert_eq!(recipes.len(), 17);
    for (i, r) in recipes.iter().enumerate() {
        assert_eq!(r.id, format!("demo:r{i}"));
        assert!(
            matches!(&r.raw_json,recipe_dump::Deferred::Packed(_,cache) if cache.get().is_none())
        );
        assert_eq!(
            r.raw_json.as_ref().unwrap()["result"]["components"]["demo:x"],
            i
        );
        let mut edited = r.slots[0].clone();
        edited.extra.clear();
        assert_eq!(r.slots[0].extra["variants"][0]["id"], "demo:a");
    }
}

#[test]
fn incomplete_machine_slots_use_registry_ingredients_and_tanks() {
    let recipes = json!([
        {"id":"demo:ore","source":"recipe_manager","raw_json":{"type":"actuallyadditions:crushing","ingredient":{"tag":"c:ores/copper"},"result":[{"result":{"id":"demo:copper","count":2}},{"chance":0.05,"result":{"id":"demo:gold"}}]},
        "slots":[{"kind":"item","role":"output","id":"demo:copper","count":2,"x":90,"y":18}]},
        {"id":"demo:ice","source":"recipe_manager","raw_json":{"type":"ad_astra:cryo_freezing","ingredient":{"item":"demo:ice"},"energy":40,"result":{"id":"demo:fuel","amount":25}},
        "slots":[{"kind":"energy","role":"input","amount":40},{"kind":"fluid","role":"output","id":"demo:fuel","amount":25,"x":90,"y":72}]},
        {"id":"demo:reaction","source":"recipe_manager","raw_json":{"type":"advanced_ae:reaction","input_fluid":{"amount":4000,"ingredient":{"fluid":"minecraft:water"}},"input_items":[{"ingredient":{"item":"demo:dust"}}],"output":{"#":1000,"#t":"ae2:f","id":"demo:fluid"}},"slots":[]},
        {"id":"modklin_bridge:jei/demo","source":"jei","id_origin":"synthetic","recipe_type":"minecraft:anvil","slots":[]}
    ]);
    let slot = |kind: &str, role: &str, x: i32, y: i32| json!({"kind":kind,"role":role,"x":x,"y":y,"width":18,"height":18});
    let categories = json!([
        {"id":"actuallyadditions:crushing","width":56,"height":79,"background_png":"crusher.png","slots":[slot("item","input",19,7),slot("item","output",7,55),slot("item","output",31,55)]},
        {"id":"ad_astra:cryo_freezing","width":180,"height":100,"background_png":"cryogenic.png","slots":[slot("item","input",26,65)]},
        {"id":"advanced_ae:reaction_chamber","width":168,"height":75,"background_png":"chamber.png","slots":[slot("item","input",36,8),slot("fluid","input",4,6)]}
    ]);
    let dump = Snapshot {
        manifest: json!({"mods":[],"capabilities":{"categories":{"status":"ok"}}}),
        sections: [("recipes", recipes), ("categories", categories)].into(),
    }
    .dump(Path::new("."))
    .unwrap();
    let recipe = |id: &str| {
        dump.categories
            .iter()
            .flat_map(|c| &c.recipes)
            .find(|r| r.id == id)
            .unwrap()
    };
    let ore = recipe("demo:ore");
    assert_eq!(ore.slots[0].entries, ["#c:ores/copper"]);
    assert_eq!((ore.slots[0].x, ore.slots[0].y), (19, 7));
    assert_eq!((ore.slots[2].x, ore.slots[2].chance), (31, 0.05));
    let ice = recipe("demo:ice");
    assert_eq!(ice.slots[0].entries, ["demo:ice"]);
    assert_eq!((ice.slots[2].x, ice.slots[2].count), (87, 25));
    let reaction = recipe("demo:reaction");
    let output = reaction.slots.iter().find(|s| s.output()).unwrap();
    assert!(output.fluid());
    assert_eq!((output.x, output.count), (146, 1000));
    for r in [ore, ice, reaction] {
        assert!(!r.grid_fallback);
        assert_eq!(r.source, Source::RecipeManager);
    }
    assert_eq!(recipe("modklin_bridge:jei/demo").source, Source::Unknown);
}

#[test]
fn fallback_fluid_output_aligns_to_tank_layout_and_keeps_layout_match() {
    let recipes = json!([
        {
            "id": "demo:fluidize/block",
            "source": "recipe_manager",
            "recipe_type": "demo:fluidizersolid",
            "station_type": "demo:fluidizer",
            "category_id": null,
            "slots": [
                {"kind": "item", "role": "input", "x": 0, "y": 0, "width": 18, "height": 18, "entries": ["demo:uranium_block"]},
                {"kind": "fluid", "role": "output", "x": 90, "y": 72, "width": 18, "height": 18, "amount": 9000, "entries": ["demo:yellorium"]}
            ],
            "raw_json": {"type": "demo:fluidizersolid"}
        },
        {
            "id": "demo:altar/pick",
            "source": "recipe_manager",
            "recipe_type": "demo:altar_crafting",
            "station_type": "demo:altar_crafting",
            "category_id": "demo:altar_crafting",
            "layout_match": "output_unique",
            "slots": [
                {"kind": "item", "role": "input", "x": 10, "y": 10, "width": 18, "height": 18, "entries": ["demo:stick"]},
                {"kind": "item", "role": "output", "x": 60, "y": 10, "width": 18, "height": 18, "entries": ["demo:pick"]}
            ],
            "raw_json": {"type": "demo:altar_crafting"}
        },
        {
            "id": "demo:legacy/no_layout_match",
            "source": "recipe_manager",
            "recipe_type": "demo:bulk_scribing",
            "category_id": null,
            "slots": [],
            "raw_json": {"type": "demo:bulk_scribing", "id": "demo:scriber"}
        }
    ]);
    let categories = json!([
        {
            "id": "demo:fluidizer_solid",
            "recipe_types": ["demo:fluidizer_solid", "demo:fluidizersolid"],
            "width": 138,
            "height": 98,
            "background_png": "fluidizer.png",
            "slots": [
                {"kind": "fluid", "role": "output", "x": 71, "y": 23, "width": 16, "height": 64},
                {"kind": "item", "role": "input", "x": 25, "y": 46, "width": 18, "height": 18}
            ]
        },
        {
            "id": "demo:altar_crafting",
            "recipe_types": ["demo:altar_crafting"],
            "width": 148,
            "height": 220,
            "background_png": "altar.png",
            "slots": []
        }
    ]);
    let dump = Snapshot {
        manifest: json!({"mods": [], "capabilities": {"categories": {"status": "ok"}}}),
        sections: [("recipes", recipes), ("categories", categories)].into(),
    }
    .dump(Path::new("."))
    .unwrap();
    let find = |id: &str| {
        dump.categories
            .iter()
            .flat_map(|c| &c.recipes)
            .find(|r| r.id == id)
            .unwrap()
    };
    let fluid = find("demo:fluidize/block");
    assert_eq!(
        (
            fluid.slots[0].x,
            fluid.slots[0].y,
            fluid.slots[0].width,
            fluid.slots[0].height
        ),
        (25, 46, 18, 18)
    );
    assert_eq!(
        (
            fluid.slots[1].x,
            fluid.slots[1].y,
            fluid.slots[1].width,
            fluid.slots[1].height
        ),
        (71, 23, 16, 64)
    );
    assert!(!fluid.grid_fallback);
    assert_eq!(fluid.station_type.as_deref(), Some("demo:fluidizer"));
    assert_eq!(fluid.layout_match, None);

    let altar = find("demo:altar/pick");
    assert_eq!(altar.layout_match.as_deref(), Some("output_unique"));
    assert_eq!(altar.station_type.as_deref(), Some("demo:altar_crafting"));

    let legacy = find("demo:legacy/no_layout_match");
    assert_eq!(legacy.layout_match, None);
    assert_eq!(legacy.station_type, None);
    assert!(legacy.slots.is_empty());
}

#[test]
fn nested_grid_uses_unique_frame_and_preserves_spaces() {
    let mut frame = json!({"id":"example:press","recipe_types":["example:press"],"width":160,"height":120,"background_png":"press.png","slots":[]});
    for (x, y, role) in [
        (7, 9, "input"),
        (47, 9, "input"),
        (7, 49, "input"),
        (47, 49, "input"),
        (110, 80, "input"),
        (100, 30, "output"),
    ] {
        frame["slots"]
            .as_array_mut()
            .unwrap()
            .push(json!({"x":x,"y":y,"width":20,"height":20,"role":role,"kind":"item"}));
    }
    let raw = json!({"type":"example:press","grid":{"pattern":["AA ","   ","  B"],"key":{"A":{"ingredient":{"item":"example:ore"}},"B":{"tag":"example:metals"}}},"outputs":[{"id":"example:plate","count":2}]});
    let recipes = json!([{"id":"example:plate","source":"recipe_manager","recipe_type":"example:press","raw_json":raw,"slots":[]}]);
    let dump = Snapshot {
        manifest: json!({"mods":[]}),
        sections: [("recipes", recipes), ("categories", json!([frame]))].into(),
    }
    .dump(Path::new("."))
    .unwrap();
    let r = &dump.categories[0].recipes[0];
    assert_eq!(r.raw_json.as_ref().unwrap(), &raw);
    assert_eq!(
        r.slots
            .iter()
            .map(|s| (s.x, s.y, s.entries[0].as_str()))
            .collect::<Vec<_>>(),
        [
            (7, 9, "example:ore"),
            (27, 9, "example:ore"),
            (47, 49, "#example:metals"),
            (100, 30, "example:plate")
        ]
    );
    assert_eq!(r.slots[3].count, 2);
    let mut layout: Layout = serde_json::from_value(frame).unwrap();
    layout.slots.extend(
        layout.slots[..4]
            .iter()
            .cloned()
            .map(|mut s| {
                s.x += 70;
                s
            })
            .collect::<Vec<_>>(),
    );
    assert!(nested_grid_frame(&layout, raw["grid"]["pattern"].as_array().unwrap()).is_none());
}

#[test]
fn component_match_requires_unique_level_material_and_namespace() {
    let raw = json!({"type":"sample:infuse","input":{"item":"sample:dust","count":12},"enchantment":"example:spell"});
    let registry = json!({"id":"sample:spell","source":"recipe_manager","recipe_type":"sample:infuse","raw_json":raw,"slots":[{"kind":"item","role":"input","entries":["sample:dust"],"count":12}]});
    let card = |id: &str, level: u64, count: u64| json!({"id":format!("modklin_bridge:jei/{id}"),"source":"jei","recipe_type":"sample:desk","category_id":"sample:desk","slots":[{"x":5,"y":5,"role":"input","kind":"item","entries":["sample:dust"],"count":count},{"x":50,"y":5,"role":"output","kind":"item","entries":["sample:scroll"]}],"outputs":[{"id":"sample:scroll","variants":[{"id":"sample:scroll","components":{"minecraft:stored_enchantments":{"levels":{"example:spell":level}}}}]}]});
    for duplicate in [false, true] {
        let recipes = json!([
            card("other", 2, 12),
            registry,
            card("base", 1, 12),
            card("extra", 1, if duplicate { 12 } else { 13 })
        ]);
        let categories = json!([{"id":"sample:desk","recipe_types":["sample:desk"],"background_png":"desk.png","width":85,"height":35,"slots":[]}]);
        let dump = Snapshot {
            manifest: json!({"mods":[]}),
            sections: [("recipes", recipes), ("categories", categories)].into(),
        }
        .dump(Path::new("."))
        .unwrap();
        let r = dump
            .categories
            .iter()
            .flat_map(|c| &c.recipes)
            .find(|r| r.id == "sample:spell")
            .unwrap();
        assert_eq!(r.raw_json.as_ref().unwrap(), &raw);
        assert_eq!(
            r.layout_match.as_deref(),
            (!duplicate).then_some("component")
        );
        assert_eq!(r.slots.len(), if duplicate { 1 } else { 2 });
    }
}

#[test]
fn station_aliases_preserve_registry_identity_and_extra_inputs() {
    let mut rows = vec![];
    let mut frames = vec![];
    for (ty, station, prefix) in [
        ("example:press", "examplecompat:press", ""),
        ("other:forge", "minecraft:coldforge", "cold"),
    ] {
        let mut raw = json!({"type":ty,"input_item":{"item":"test:ingot"},"input_fluid":{"id":"test:water","amount":1500},"output_item":{"id":"test:plate"}});
        if !prefix.is_empty() {
            raw["modeType"] = json!(prefix);
            raw["reagent"] = json!({"item":"test:tool"});
        }
        rows.push(json!({"id":format!("{ty}/plate"),"recipe_type":ty,"raw_json":raw,"source":"recipe_manager","slots":[{"kind":"fluid","role":"input","entries":["test:water"],"count":1500,"x":0,"y":72},{"kind":"item","role":"output","entries":["test:plate"],"x":90,"y":18}]}));
        frames.push(
            json!({"id":station,"width":120,"height":60,"background_png":"bg.png","slots":[]}),
        );
        rows.push(json!({"id":format!("modklin_bridge:jei/{prefix}plate"),"recipe_type":station,"category_id":station,"source":"jei","slots":[{"kind":"item","role":"input","entries":["test:ingot"],"x":8,"y":4},{"kind":"item","role":"input","entries":["test:tool"],"x":30,"y":4},{"kind":"item","role":"output","entries":["test:plate"],"x":90,"y":4}]}));
    }
    for duplicate in [false, true] {
        if duplicate {
            let mut copy = rows[1].clone();
            copy["id"] = json!("modklin_bridge:jei/duplicate");
            rows.push(copy);
        }
        let d = Snapshot {
            manifest: json!({"mods":[]}),
            sections: [("recipes", json!(rows)), ("categories", json!(frames))].into(),
        }
        .dump(Path::new("."))
        .unwrap();
        for i in [0, 2] {
            let r = d
                .categories
                .iter()
                .flat_map(|c| &c.recipes)
                .find(|r| rows[i]["id"] == r.id)
                .unwrap();
            assert_eq!(r.raw_json.as_ref().unwrap(), &rows[i]["raw_json"]);
            assert_eq!(r.source, Source::RecipeManager);
            assert!(r.slots.iter().any(|s| s.entries == ["test:ingot"]));
            if duplicate && i == 0 {
                assert!(r.layout_match.is_none());
                continue;
            }
            assert_eq!(r.category_id, rows[i + 1]["category_id"]);
            assert_eq!(r.slots[3].count, 1500);
            assert_eq!(r.slots[3].y, 60);
        }
    }
}

#[test]
fn only_trim_outside_duplicates_when_all_inputs_are_present() {
    let frame: Layout = serde_json::from_value(json!({"width":100,"height":60})).unwrap();
    let mut slots=parse_slots(json!([{"role":"input","kind":"item","entries":["test:a","test:b"],"x":1,"y":1},{"role":"input","kind":"item","entries":["test:b"],"x":0,"y":180}])).unwrap();
    trim_duplicate_inputs(&mut slots, &frame, 2);
    assert_eq!(slots.len(), 2);
    trim_duplicate_inputs(&mut slots, &frame, 1);
    assert_eq!(slots.len(), 1);
}

#[test]
fn recover_single_wrapped_inputs_before_source_classification() {
    for input in [
        json!({"tag":"test:metals"}),
        json!({"items":"test:egg","components":{"test:key":3}}),
    ] {
        let raw = json!({"type":"demo:process","input":input,"aux":{"item":"test:tool"},"result":{"id":"demo:out"}});
        let recipes = json!([{"id":"demo:r","recipe_type":"demo:process","raw_json":raw,"source":"recipe_manager","slots":[{"kind":"item","role":"output","entries":["demo:out"]}]}]);
        let d = Snapshot {
            manifest: json!({"mods":[],"capabilities":{"categories":{"status":"ok"}}}),
            sections: [("recipes", recipes)].into(),
        }
        .dump(Path::new("."))
        .unwrap();
        let r = &d.categories[0].recipes[0];
        assert_eq!(r.source, Source::RecipeManager);
        assert_eq!(r.slots.len(), 2);
        assert_eq!(r.raw_json.as_ref().unwrap(), &raw);
    }
}

#[test]
fn wrapped_table_recipe_keeps_serializer_and_slot_indices() {
    let raw = json!({"type":"demo:tiered","pattern":{"key":{"a":{"item":"demo:a"},"b":{"tag":"demo:b"}},"pattern":["a a","bbb","a a"],"other":true},"primary":3,"secondary":5,"result":{"id":"demo:a","count":1}});
    let rows = json!([{"id":"demo:upgrade","source":"recipe_manager","recipe_type":"demo:tiered","station_type":"minecraft:crafting","raw_json":raw,"slots":[{"kind":"item","role":"output","x":90,"y":18,"entries":["demo:a"]}]}]);
    let mut frame =
        vec![json!({"kind":"item","role":"output","x":94,"y":18,"width":18,"height":18})];
    for i in 0..9 {
        frame.push(
            json!({"kind":"item","role":"input","x":18*(i%3),"y":18*(i/3),"width":18,"height":18}),
        );
    }
    let cats = json!([{"id":"minecraft:crafting","recipe_types":["minecraft:crafting_shaped"],"width":116,"height":54,"background_png":"bg.png","slots":frame}]);
    let dump = Snapshot {
        manifest: json!({"mods":[]}),
        sections: [("recipes", rows), ("categories", cats)].into(),
    }
    .dump(Path::new("."))
    .unwrap();
    let r = &dump.categories[0].recipes[0];
    assert_eq!(r.category_id, "minecraft:crafting_shaped");
    assert_eq!(r.source, Source::RecipeManager);
    assert_eq!(r.slots.len(), 8);
    assert_eq!(r.slots[1].x, 36);
    assert_eq!(r.slots[7].x, 94);
    let mut edited = r.slots.clone();
    edited[0].entries = vec!["demo:new".into()];
    let result =
        crate::recipe_patch::patch_original(&raw, &r.slots, &edited, None, &dump.tags).unwrap();
    let v: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(v["type"], raw["type"]);
    assert_eq!(v["pattern"]["other"], true);
    assert_eq!(v["primary"], 3);
    assert_eq!(v["secondary"], 5);
    assert!(result.contains("demo:new"));
    assert_eq!(r.raw_json.as_ref().unwrap(), &raw);
}

#[test]
fn combines_alternatives_only_in_same_tank() {
    let mut slots=parse_slots(json!([
{"role":"input","kind":"fluid","x":2,"y":2,"width":15,"height":47,"amount":1000,"id":"demo:water"},
{"role":"input","kind":"item","x":2,"y":2,"width":15,"height":47,"entries":[]},
{"role":"input","kind":"fluid","x":2,"y":2,"width":15,"height":47,"amount":1000,"id":"demo:brine"},
{"role":"output","kind":"fluid","x":80,"y":2,"width":15,"height":47,"amount":500,"id":"demo:salt"}])).unwrap();
    let mut different = slots.clone();
    different[2].count = 200;
    merge_tank_alternatives(&mut different);
    assert_eq!(different.len(), 4);
    merge_tank_alternatives(&mut slots);
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].entries, ["demo:water", "demo:brine"]);
    assert_eq!(slots[1].count, 500);
}

#[test]
fn detect_only_one_recessed_gauge() {
    let mut icon = crate::recipe_assets::Icon {
        width: 120,
        height: 140,
        rgba: vec![255; 120 * 140 * 4],
    };
    for left in [4, 35] {
        for x in [left, left + 16] {
            for y in 7..65 {
                icon.rgba[((y * 2 + 1) * 120 + x * 2 + 1) * 4..][..3].fill(32);
            }
        }
        assert_eq!(
            recessed_gauge(&icon, 60, 70),
            (left == 4).then_some((5, 7, 15, 58))
        );
    }
}

#[test]
fn recover_missing_results_from_agreeing_registry_data() {
    let rows = json!([{"id":"demo:mill/a","recipe_type":"demo:mill","source":"recipe_manager","raw_json":{"type":"demo:mill","ingredients":[{"item":"demo:ore"}],"results":[{"id":"demo:dust","count":3}]},"slots":[{"role":"input","kind":"item","entries":["demo:ore"],"x":0,"y":0}],"outputs":[{"kind":"item","id":"demo:dust","count":3}]}]);
    let cats = json!([{"id":"demo:mill","width":130,"height":70,"background_png":"bg.png","slots":[{"role":"input","kind":"item","x":32,"y":20,"width":18,"height":18},{"role":"output","kind":"item","x":93,"y":20,"width":18,"height":18}]}]);
    let dump = Snapshot {
        manifest: json!({"mods":[]}),
        sections: [("recipes", rows), ("categories", cats)].into(),
    }
    .dump(Path::new("."))
    .unwrap();
    let r = &dump.categories[0].recipes[0];
    assert!(!r.grid_fallback);
    assert_eq!(r.slots.len(), 2);
    assert_eq!((r.slots[0].x, r.slots[1].x, r.slots[1].count), (32, 93, 3));
}
