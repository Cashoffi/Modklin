use crate::{
    recipe_dump::{self, Dump, Source, Tags},
    worldgen_rules::checked,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
const SECTIONS: [&str; 7] = [
    "registries",
    "tags",
    "recipes",
    "loot_tables",
    "creative_tabs",
    "names",
    "icons",
];
pub struct Snapshot {
    pub manifest: Value,
    pub sections: BTreeMap<&'static str, Value>,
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
    let mut left = 3_000_000;
    for key in SECTIONS {
        let c = &m["capabilities"][key];
        match required(c, "status")? {
            "complete" | "partial" => {}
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
        let b = bytes(root, name, &mut budget)?;
        let mut v = if c["format"] == "ndjson" || name.ends_with(".ndjson") {
            let mut a = vec![];
            for (i, line) in b.split(|x| *x == b'\n').enumerate() {
                if line.trim_ascii().is_empty() {
                    continue;
                }
                if a.len() >= 250_000 || line.len() > 4194304 {
                    return Err(format!("{key}: limit"));
                }
                let row = parse(line).map_err(|e| format!("{name}:{} {e}", i + 1))?;
                if !row.is_object() {
                    return Err(format!("{name}:{}", i + 1));
                }
                count(&row, &mut left)?;
                a.push(row)
            }
            Value::Array(a)
        } else {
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
impl Snapshot {
    pub fn rows(&self, key: &str) -> &[Value] {
        self.sections
            .get(key)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn tags(&self, kind: &str) -> Tags {
        let mut out = Tags::new();
        let mut add = |id: &str, a: &Value| {
            let Some(a) = a.as_array() else { return };
            let values = a
                .iter()
                .filter_map(|x| {
                    let name = x.as_str().or_else(|| x["id"].as_str())?;
                    Some(if x["meta_wildcard"] == true || x["legacy_meta"] == 32767 {
                        format!("{name}:*")
                    } else if let Some(meta) = x["legacy_meta"].as_u64() {
                        format!("{name}:{meta}")
                    } else {
                        name.to_owned()
                    })
                })
                .collect();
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
    pub fn dump(self, game: &Path) -> Result<Dump, String> {
        let mut categories = BTreeMap::new();
        let mut notes = vec![];
        for key in SECTIONS {
            let c = &self.manifest["capabilities"][key];
            if matches!(c["status"].as_str(), Some("partial" | "error")) {
                notes.push(format!(
                    "{key}: {} {}",
                    c["status"],
                    c["reason"].as_str().unwrap_or("")
                ))
            }
        }
        for row in self.rows("recipes") {
            let Some(id) = row["id"].as_str() else {
                notes.push(row.to_string());
                continue;
            };
            let mut raw = row["raw_json"].clone();
            if !raw.is_object() {
                raw = json!({"type":row["recipe_type"].as_str().or(row["type"].as_str()).unwrap_or("unknown")})
            }
            let ir = crate::recipe_ir::UniversalRecipe::parse(id.to_owned(), raw);
            recipe_dump::static_recipe(&mut categories, &ir);
            let r = categories
                .get_mut(&ir.recipe_type)
                .unwrap()
                .recipes
                .last_mut()
                .unwrap();
            if row["slots"].is_array() && row["slots"].as_array().is_some_and(|a| !a.is_empty()) {
                if let Ok(slots) =
                    serde_json::from_value::<Vec<recipe_dump::Slot>>(row["slots"].clone())
                {
                    r.slots = slots
                } else {
                    notes.push(format!("{id}: slots"));
                }
            }
            r.raw_json = row["raw_json"].as_object().cloned().map(Value::Object);
            r.raw_json_error = ["raw_json_error", "encoding_error", "error"]
                .iter()
                .find_map(|k| row.get(k).filter(|v| !v.is_null()).map(Value::to_string));
            r.source = if row["source"] == "recipe_manager"
                && row["id_origin"] != "synthetic"
                && r.raw_json_error.is_none()
                && r.raw_json.is_some()
                && recipe_dump::exact_id(id)
                && !matches!(row["status"].as_str(), Some("partial" | "error"))
            {
                Source::RecipeManager
            } else {
                Source::Unknown
            };
        }
        let mods =
            serde_json::from_value(self.manifest["mods"].clone()).map_err(|e| e.to_string())?;
        Ok(Dump {
            schema_version: 1,
            game: game.into(),
            mods,
            notes,
            viewer: "Bridge".into(),
            categories: categories.into_values().collect(),
            tags: self.tags("item"),
            fluids: self
                .rows("registries")
                .iter()
                .filter(|v| v["kind"] == "fluid")
                .filter_map(|v| v["id"].as_str().map(str::to_owned))
                .collect(),
        })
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
