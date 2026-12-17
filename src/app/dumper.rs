use crate::{dumper_releases::Build, jar, worldgen_rules::checked};
use ring::digest::{SHA256, digest};
use semver::Version;
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use zip::ZipArchive;

pub const MAX: u64 = 32 * 1024 * 1024;
const ID: &str = "modklin_bridge";
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub game: PathBuf,
    pub mc: String,
    pub loader: String,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    Profile,
    Offline,
    Rate,
    Github,
    Hash,
    Invalid,
    Conflict,
    Io,
}
impl From<io::Error> for Error {
    fn from(_: io::Error) -> Self {
        Self::Io
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub path: PathBuf,
    pub version: Version,
    pub compatible: bool,
    pub disabled: bool,
    hash: String,
}

fn hash(path: &Path) -> Result<String, Error> {
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err(Error::Invalid);
    }
    Ok(digest(&SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

// Forge 1.12 uses mcmod.info and omits the +mc suffix.
fn metadata(loader: &str, bytes: &[u8]) -> Option<(String, String, bool)> {
    let json = || serde_json::from_slice::<Value>(bytes).ok();
    let (version, mc, single) = match loader {
        "fabric" => {
            let m = json()?;
            if m["id"] != ID {
                return None;
            }
            (
                m["version"].clone(),
                m["depends"]["minecraft"].clone(),
                true,
            )
        }
        "legacy" => {
            let m = json()?;
            let mods = m.as_array().or_else(|| m["modList"].as_array())?;
            let entry = mods.iter().find(|m| m["modid"] == ID)?;
            (
                entry["version"].clone(),
                entry["mcversion"].clone(),
                mods.len() == 1,
            )
        }
        _ => {
            let m: Value = toml::from_str(std::str::from_utf8(bytes).ok()?).ok()?;
            let mods = m["mods"].as_array()?;
            let entry = mods.iter().find(|m| m["modId"] == ID)?;
            let dep = m["dependencies"][ID]
                .as_array()?
                .iter()
                .find(|d| d["modId"] == "minecraft")?;
            (
                entry["version"].clone(),
                dep["versionRange"].clone(),
                mods.len() == 1,
            )
        }
    };
    Some((version.as_str()?.into(), mc.as_str()?.into(), single))
}

fn inspect(path: &Path, target: &Target, strict: bool) -> Result<Option<Installed>, Error> {
    let file = fs::File::open(path)?;
    let mut z = ZipArchive::new(file).map_err(|_| Error::Invalid)?;
    if z.len() > 100000 {
        return Err(Error::Invalid);
    }
    let mut found = None;
    let mut formats = 0;
    for (name, kind) in [
        ("fabric.mod.json", "fabric"),
        ("META-INF/neoforge.mods.toml", "neoforge"),
        ("META-INF/mods.toml", "forge"),
        ("mcmod.info", "legacy"),
    ] {
        let Some(bytes) = jar::read_entry(&mut z, name, jar::MAX_METADATA)? else {
            continue;
        };
        formats += 1;
        if !bytes.windows(ID.len()).any(|w| w == ID.as_bytes()) {
            continue;
        }
        let Some((v, mc, single)) = metadata(kind, &bytes) else {
            if strict {
                return Err(Error::Invalid);
            }
            return Err(Error::Conflict);
        };
        if !single || found.is_some() {
            return Err(Error::Conflict);
        }
        let mut version = Version::parse(&v).map_err(|_| Error::Conflict)?;
        let suffix =
            version.build.is_empty() || version.build.as_str() == format!("mc{}", target.mc);
        version.build = Default::default();
        let loader = if kind == "legacy" { "forge" } else { kind };
        let compatible = loader == target.loader
            && suffix
            && (mc == target.mc || mc == format!("[{}]", target.mc));
        found = Some(Installed {
            path: path.into(),
            version,
            compatible,
            disabled: path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("disabled")),
            hash: hash(path)?,
        });
    }
    if found.is_some() && formats != 1 {
        return Err(Error::Conflict);
    }
    if strict {
        if z.len() > 4096 || !z.file_names().any(|n| n.ends_with(".class")) {
            return Err(Error::Invalid);
        }
        let mut left = 64 * 1024 * 1024u64;
        for i in 0..z.len() {
            let entry = z.by_index(i).map_err(|_| Error::Invalid)?;
            if entry.enclosed_name().is_none()
                || entry.size() > left
                || entry.name().ends_with(".jar")
            {
                return Err(Error::Invalid);
            }
            let size = entry.size();
            if io::copy(&mut entry.take(size + 1), &mut io::sink()).map_err(|_| Error::Invalid)?
                != size
            {
                return Err(Error::Invalid);
            }
            left -= size;
        }
    }
    Ok(found)
}
pub fn verify(path: &Path, t: &Target, b: &Build, sums: &str) -> Result<(), Error> {
    let mut matches = sums.lines().filter_map(|line| {
        let mut parts = line.split_whitespace();
        let sha = parts.next()?;
        (parts.next()?.trim_start_matches('*') == b.name && parts.next().is_none()).then_some(sha)
    });
    let actual = hash(path)?;
    if !matches
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case(&actual))
        || matches.next().is_some()
    {
        return Err(Error::Hash);
    }
    let entry = inspect(path, t, true)?.ok_or(Error::Invalid)?;
    if !entry.compatible || entry.version != b.version {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub fn scan(t: &Target) -> Result<Option<Installed>, Error> {
    // A saved editor profile can differ from the actual Prism components.
    if let Some(instance) = crate::prism::find(&t.game)?
        && (instance.game != t.game
            || instance.minecraft.as_ref().is_some_and(|v| v != &t.mc)
            || instance.loader.as_deref().is_some_and(|l| {
                !l.split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .eq_ignore_ascii_case(&t.loader)
            }))
    {
        return Err(Error::Profile);
    }
    let mods = checked(&t.game, "mods")?;
    if !mods.try_exists()? {
        return Ok(None);
    }
    let mut current = None;
    for item in fs::read_dir(mods)? {
        let item = item?;
        let filename = item.file_name();
        let name = filename.to_string_lossy().to_ascii_lowercase();
        if !name.ends_with(".jar") && !name.ends_with(".jar.disabled") {
            continue;
        }
        if !item.file_type()?.is_file() {
            return Err(Error::Conflict);
        }
        let path = checked(
            &t.game,
            &format!("mods/{}", filename.to_str().ok_or(Error::Conflict)?),
        )?;
        match inspect(&path, t, false) {
            Ok(Some(m)) if current.is_none() => current = Some(m),
            Ok(Some(_)) | Err(Error::Conflict) => return Err(Error::Conflict),
            _ if name.contains("modklin-bridge")
                || name.contains("modklin_bridge")
                || name.contains("modklin-dumper") =>
            {
                return Err(Error::Conflict);
            }
            Err(Error::Io) => return Err(Error::Io),
            _ => {}
        }
    }
    Ok(current)
}

pub fn change(
    t: &Target,
    expected: Option<&Installed>,
    new: Option<(&Build, &Path, &str)>,
) -> Result<(), Error> {
    let mods = checked(&t.game, "mods")?;
    if let Some((build, path, sums)) = new {
        if expected.is_some_and(|m| m.disabled || !m.compatible || m.version >= build.version) {
            return Err(Error::Conflict);
        }
        if !mods.try_exists()? {
            fs::create_dir(&mods)?
        }
        let mut staged = tempfile::NamedTempFile::new_in(&mods)?;
        io::copy(&mut fs::File::open(path)?.take(MAX + 1), &mut staged)?;
        staged.as_file().sync_all()?;
        verify(staged.path(), t, build, sums)?;
        if scan(t)?.as_ref() != expected {
            return Err(Error::Conflict);
        }
        // Keep the existing filename so replacement is a single atomic operation.
        if let Some(old) = expected {
            staged.persist(&old.path).map_err(|_| Error::Io)?;
        } else {
            staged
                .persist_noclobber(mods.join(&build.name))
                .map_err(|_| Error::Io)?;
        }
    } else {
        let old = expected.ok_or(Error::Conflict)?;
        if scan(t)?.as_ref() != Some(old) {
            return Err(Error::Conflict);
        }
        fs::remove_file(&old.path)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dump {
    Missing,
    Present,
    Refresh,
}
pub fn dump(t: &Target) -> Dump {
    let root = t.game.join(".modklin/dump");
    let manifest = root.join("manifest.json");
    let v1 = manifest.exists();
    let path = if v1 { manifest } else { root.join("meta.json") };
    if !path.exists() {
        return Dump::Missing;
    }
    let data: Value = fs::File::open(path)
        .ok()
        .and_then(|f| serde_json::from_reader(f.take(4194304)).ok())
        .unwrap_or_default();
    if (if v1 {
        data["bridge_schema_version"] != 1
    } else {
        data["schema_version"] != 2
    }) || data["mc_version"]
        .as_str()
        .is_some_and(|mc| !t.mc.is_empty() && mc != t.mc)
        || data["loader"]["id"]
            .as_str()
            .is_some_and(|l| !t.loader.is_empty() && !l.eq_ignore_ascii_case(&t.loader))
    {
        Dump::Refresh
    } else {
        Dump::Present
    }
}
