use crate::{mc_version_profile::*, project::ProjectFile, worldgen_rules::checked};
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::Path,
};
const SETTINGS: &str = ".modklin/project.json";
pub fn loader_label(label: Option<String>, profile: VersionProfile) -> Option<String> {
    match label {
        Some(s) if ModLoader::parse(&s) != profile.loader => Some(format!("{:?}", profile.loader)),
        other => other,
    }
}
fn small(p: &Path) -> io::Result<String> {
    let mut s = String::new();
    fs::File::open(p)?.take(4_194_305).read_to_string(&mut s)?;
    if s.len() > 4_194_304 {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(s.trim_start_matches('\u{feff}').to_owned())
}
fn scripts(path: &Path, ext: &str, depth: u8, left: &mut usize) -> bool {
    if depth == 0 || *left == 0 {
        return false;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    for e in entries.flatten() {
        if *left == 0 {
            break;
        }
        *left -= 1;
        let Ok(t) = e.file_type() else { continue };
        if t.is_file()
            && e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case(ext))
            || t.is_dir() && scripts(&e.path(), ext, depth - 1, left)
        {
            return true;
        }
    }
    false
}
pub fn curse(cf: &Value) -> (Option<String>, Option<String>) {
    let m = &cf["minecraft"];
    let loader = m["modLoaders"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["primary"] == true).or(a.first()))
        .and_then(|x| x["id"].as_str());
    (
        m["version"].as_str().map(str::to_owned),
        loader.map(str::to_owned),
    )
}
fn choose(base: VersionProfile, js: u8, ct: u8) -> ScriptBackend {
    use ScriptBackend::*;
    let js = js * u8::from(base.capabilities.supports_kubejs);
    let ct = ct * u8::from(base.capabilities.supports_crafttweaker);
    if ct > js {
        CraftTweaker
    } else if js > 0 {
        KubeJS
    } else {
        DatapackOnly
    }
}
pub fn archive<'a>(
    mc: Option<&str>,
    loader: Option<&str>,
    names: impl Iterator<Item = &'a str>,
) -> VersionProfile {
    let base = VersionProfile::detect(mc, loader);
    let (mut js, mut ct) = (0, 0);
    for name in names {
        let lower = name.to_ascii_lowercase();
        let path = lower
            .strip_prefix("overrides/")
            .or_else(|| lower.strip_prefix("client-overrides/"))
            .unwrap_or(&lower);
        if path.starts_with("kubejs/") {
            js |= if path.ends_with(".js") { 4 } else { 1 }
        }
        if path.starts_with("scripts/") {
            ct |= if path.ends_with(".zs") { 4 } else { 1 }
        }
        if path.ends_with(".jar") {
            if path.starts_with("mods/kubejs-") || path == "mods/kubejs.jar" {
                js |= 2
            }
            if path.starts_with("mods/crafttweaker-")
                || path.starts_with("mods/crafttweaker2-")
                || path == "mods/crafttweaker.jar"
            {
                ct |= 2
            }
        }
    }
    VersionProfile::new(base.version, base.loader, Some(choose(base, js, ct)))
}
pub fn detect(
    root: &Path,
    game: &Path,
    mut mc: Option<String>,
    mut loader: Option<String>,
    files: &[ProjectFile],
) -> (Option<String>, Option<String>, VersionProfile) {
    let json = |p: &Path| {
        small(p)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_default()
    };
    for dir in [root, game] {
        let cf = json(&dir.join("manifest.json"));
        let (version, platform) = curse(&cf);
        mc = mc.or(version);
        loader = loader.or(platform);
        let mr = json(&dir.join("modrinth.index.json"));
        let deps = &mr["dependencies"];
        mc = mc.or_else(|| deps["minecraft"].as_str().map(str::to_owned));
        loader = loader.or_else(|| {
            ["neoforge", "forge", "fabric-loader"]
                .iter()
                .find_map(|k| Some(format!("{k} {}", deps[*k].as_str()?)))
        });
        if let Ok(cfg) = small(&dir.join("instance.cfg")) {
            for (k, v) in cfg.lines().filter_map(|s| s.split_once('=')) {
                let v = v.trim();
                if v.is_empty() {
                    continue;
                }
                match k.trim().to_ascii_lowercase().as_str() {
                    "intendedversion" | "minecraftversion" | "mcversion" | "mc_version" => {
                        mc.get_or_insert_with(|| v.to_owned());
                    }
                    "loader" | "modloader" | "mod_loader" => {
                        loader.get_or_insert_with(|| v.to_owned());
                    }
                    "forgeversion" | "neoforgeversion" | "fabricloaderversion" => {
                        loader.get_or_insert_with(|| format!("{k} {v}"));
                    }
                    _ => {}
                }
            }
        }
        if root == game {
            break;
        }
    }
    for f in files
        .iter()
        .filter(|f| f.enabled == Some(true) && f.path.starts_with("mods/"))
    {
        let name = f
            .path
            .trim_start_matches("mods/")
            .trim_end_matches(".jar")
            .to_ascii_lowercase();
        for part in name.split(['-', '_', '+']) {
            let v = part.trim_start_matches("mc");
            if (v.starts_with("1.") || v.starts_with("26."))
                && parse_version(v).is_some_and(|v| v.0 == 26 || (12..=21).contains(&v.1))
            {
                mc.get_or_insert_with(|| v.to_owned());
            }
            if matches!(part, "forge" | "neoforge" | "fabric") {
                loader.get_or_insert_with(|| part.to_owned());
            }
        }
    }
    if loader.is_none() {
        loader = files
            .iter()
            .filter(|f| f.enabled == Some(true))
            .flat_map(|f| &f.mods)
            .next()
            .map(|m| {
                match m.loader {
                    crate::jar::Loader::Fabric => "Fabric",
                    _ => "NeoForge",
                }
                .to_owned()
            })
    }
    let saved = checked(game, SETTINGS)
        .map(|p| json(&p))
        .unwrap_or_default();
    mc = saved["mc_version"]
        .as_str()
        .filter(|s| parse_version(s).is_some())
        .map(str::to_owned)
        .or(mc);
    loader = saved["loader"].as_str().map(str::to_owned).or(loader);
    let base = VersionProfile::detect(mc.as_deref(), loader.as_deref());
    let score = |dir: &str, id: &str, ext: &str| {
        let path = game.join(dir);
        (if scripts(&path, ext, 8, &mut 10000) {
            4
        } else {
            0
        }) + 2 * u8::from(crate::recipe_export::installed(files, id))
            + u8::from(path.is_dir())
    };
    let choice = serde_json::from_value(saved["script_backend"].clone()).unwrap_or_else(|_| {
        choose(
            base,
            score("kubejs", "kubejs", "js"),
            score("scripts", "crafttweaker", "zs"),
        )
    });
    (
        mc,
        loader_label(loader, base),
        VersionProfile::new(base.version, base.loader, Some(choice)),
    )
}
pub fn save(game: &Path, mc: &str, p: VersionProfile) -> io::Result<()> {
    let path = checked(game, SETTINGS)?;
    let mut obj: serde_json::Map<String, Value> = if path.try_exists()? {
        serde_json::from_str(&small(&path)?)?
    } else {
        Default::default()
    };
    obj.insert("mc_version".into(), mc.into());
    obj.insert("loader".into(), serde_json::to_value(p.loader)?);
    obj.insert(
        "script_backend".into(),
        serde_json::to_value(p.script_backend)?,
    );
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = checked(game, ".modklin/project.json.tmp")?;
    let mut file = fs::File::create_new(&tmp)?;
    use std::io::Write;
    file.write_all(&serde_json::to_vec_pretty(&obj)?)?;
    drop(file);
    fs::rename(tmp, path)
}
#[test]
fn legacy_neoforge_profile_is_migrated_only_on_save() -> io::Result<()> {
    let d = tempfile::tempdir()?;
    let game = d.path();
    let path = game.join(SETTINGS);
    fs::create_dir(game.join(".modklin"))?;
    let saved = r#"{"mc_version":"1.20.1","loader":"NeoForge","script_backend":"CraftTweaker","extra":true}"#;
    fs::write(&path, saved)?;
    let (_, label, profile) = detect(game, game, None, None, &[]);
    assert_eq!(label.as_deref(), Some("Forge"));
    assert_eq!(profile.loader, ModLoader::Forge);
    assert_eq!(profile.script_backend, ScriptBackend::CraftTweaker);
    assert_eq!(small(&path)?, saved);
    save(game, "1.20.1", profile)?;
    let json: Value = serde_json::from_str(&small(&path)?)?;
    assert_eq!(json["loader"], "Forge");
    assert_eq!(json["extra"], true);
    let archive_profile = archive(
        Some("1.20.1"),
        Some("neoforge-47"),
        ["kubejs/test.js"].into_iter(),
    );
    assert_eq!(archive_profile.loader, ModLoader::Forge);
    assert_eq!(archive_profile.script_backend, ScriptBackend::KubeJS);
    Ok(())
}

#[test]
fn detect_and_migrate() -> io::Result<()> {
    let d = tempfile::tempdir()?;
    let g = d.path();
    fs::create_dir_all(g.join(".modklin"))?;
    fs::write(g.join(SETTINGS), r#"{"extra":true}"#)?;
    fs::write(
        g.join("manifest.json"),
        r#"{"minecraft":{"version":"1.20.1","modLoaders":[{"id":"forge-47"}]}}"#,
    )?;
    fs::create_dir(g.join("kubejs"))?;
    fs::create_dir(g.join("scripts"))?;
    fs::write(g.join("scripts/test.zs"), "")?;
    let (_, _, p) = detect(g, g, None, None, &[]);
    assert_eq!(p.script_backend, ScriptBackend::CraftTweaker);
    save(
        g,
        "26.4",
        VersionProfile::detect(Some("26.4"), Some("Fabric")),
    )?;
    let (_, _, p) = detect(g, g, None, None, &[]);
    assert_eq!(p.loader, ModLoader::Fabric);
    assert_eq!(p.script_backend, ScriptBackend::DatapackOnly);
    assert!(small(&g.join(SETTINGS))?.contains("extra"));
    Ok(())
}

#[test]
fn metadata_sources() -> io::Result<()> {
    use ScriptBackend::*;
    let d = tempfile::tempdir()?;
    let g = d.path();
    fs::write(
        g.join("instance.cfg"),
        "IntendedVersion=1.16.5\nLoader=Fabric",
    )?;
    let (_, _, p) = detect(g, g, None, None, &[]);
    assert_eq!(p.loader, ModLoader::Fabric);
    assert_eq!(p.version, McVersion(1, 16, 5));
    fs::write(
        g.join("modrinth.index.json"),
        r#"{"dependencies":{"minecraft":"1.21.1","neoforge":"21.1"}}"#,
    )?;
    let (_, _, p) = detect(g, g, None, None, &[]);
    assert_eq!(p.loader, ModLoader::NeoForge);
    assert_eq!(p.script_backend, DatapackOnly);
    assert_eq!(
        archive(
            Some("1.20.1"),
            Some("forge"),
            ["mods/kubejs-forge.jar", "overrides/scripts/example.zs"].into_iter()
        )
        .script_backend,
        CraftTweaker
    );
    let d = tempfile::tempdir()?;
    fs::create_dir(d.path().join("mods"))?;
    fs::write(d.path().join("mods/kubejs-fabric-1.18.2.jar"), "")?;
    let p = crate::project::open(d.path().into())?.profile;
    assert_eq!(
        (p.version, p.loader, p.script_backend),
        (McVersion(1, 18, 2), ModLoader::Fabric, KubeJS)
    );
    Ok(())
}
