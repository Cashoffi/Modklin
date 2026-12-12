use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek};
use std::path::Path;

use serde::{Deserialize, Deserializer, de};
use zip::{ZipArchive, result::ZipError};

const METADATA: &str = "META-INF/neoforge.mods.toml";
const JARJAR_INDEX: &str = "META-INF/jarjar/metadata.json";
const MANIFEST: &str = "META-INF/MANIFEST.MF";
const MAX_METADATA: u64 = 1024 * 1024;
const MAX_EMBEDDED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EMBEDDED_JARS: usize = 128;
const MAX_NESTING: usize = 4;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mod {
    #[serde(rename = "modId")]
    pub id: String,
    pub display_name: Option<String>,
    #[serde(default = "default_version")]
    pub version: Option<String>,
    pub description: Option<String>,
    pub authors: Option<String>,
    #[serde(skip)]
    pub license: Option<String>,
    #[serde(skip)]
    pub dependencies: Vec<Dependency>,
}

fn default_version() -> Option<String> {
    Some("1".to_owned())
}

impl Mod {
    pub fn name(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.id)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    #[serde(rename = "modId")]
    pub id: String,
    #[serde(rename = "type", default, deserialize_with = "dependency_kind")]
    kind: Option<DependencyKind>,
    mandatory: Option<bool>,
    pub version_range: Option<String>,
    #[serde(default)]
    pub side: Side,
}

impl Dependency {
    pub fn required(&self) -> bool {
        self.kind.map_or_else(
            || self.mandatory.unwrap_or(true),
            |kind| kind == DependencyKind::Required,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DependencyKind {
    Required,
    Optional,
    Incompatible,
    Discouraged,
}

fn dependency_kind<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<DependencyKind>, D::Error> {
    let value = String::deserialize(deserializer)?;
    let kind = match value.to_ascii_lowercase().as_str() {
        "required" => DependencyKind::Required,
        "optional" => DependencyKind::Optional,
        "incompatible" => DependencyKind::Incompatible,
        "discouraged" => DependencyKind::Discouraged,
        _ => {
            return Err(de::Error::custom(format!(
                "unknown dependency type {value}"
            )));
        }
    };
    Ok(Some(kind))
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum Side {
    #[default]
    Both,
    Client,
    Server,
}

#[derive(Default)]
pub struct Metadata {
    pub mods: Vec<Mod>,
    pub bundled: Vec<Mod>,
}

#[derive(Deserialize)]
struct ModFile {
    mods: Vec<Mod>,
    license: Option<String>,
    #[serde(default)]
    dependencies: BTreeMap<String, toml::Value>,
}

#[derive(Deserialize)]
struct JarJarIndex {
    jars: Vec<EmbeddedJar>,
}

#[derive(Deserialize)]
struct EmbeddedJar {
    path: String,
}

struct Budget {
    bytes: u64,
    jars: usize,
}

pub fn read(path: &Path) -> io::Result<Metadata> {
    let mut budget = Budget {
        bytes: MAX_EMBEDDED_BYTES,
        jars: MAX_EMBEDDED_JARS,
    };
    read_archive(File::open(path)?, &mut budget, 0)
}

fn read_archive(
    reader: impl Read + Seek,
    budget: &mut Budget,
    depth: usize,
) -> io::Result<Metadata> {
    let mut jar = ZipArchive::new(reader)?;
    let mods = read_mods(&mut jar)?;
    let mut bundled = Vec::new();

    if let Some(raw) = read_entry(&mut jar, JARJAR_INDEX, MAX_METADATA)? {
        let index: JarJarIndex = serde_json::from_slice(&raw)?;
        for embedded in index.jars {
            if depth >= MAX_NESTING || budget.jars == 0 {
                return Err(invalid_data("embedded JAR limit exceeded"));
            }
            budget.jars -= 1;
            let raw = read_entry(&mut jar, &embedded.path, budget.bytes)?
                .ok_or_else(|| invalid_data("embedded JAR is absent"))?;
            budget.bytes -= raw.len() as u64;
            let nested = read_archive(Cursor::new(raw), budget, depth + 1)?;
            bundled.extend(nested.mods);
            bundled.extend(nested.bundled);
        }
    }
    Ok(Metadata { mods, bundled })
}

fn read_mods<R: Read + Seek>(jar: &mut ZipArchive<R>) -> io::Result<Vec<Mod>> {
    let Some(raw) = read_entry(jar, METADATA, MAX_METADATA)? else {
        return Ok(Vec::new());
    };
    let raw = std::str::from_utf8(&raw).map_err(invalid_data)?;
    let mut metadata: ModFile = toml::from_str(raw).map_err(invalid_data)?;
    let uses_manifest = metadata
        .mods
        .iter()
        .any(|entry| entry.version.as_deref() == Some("${file.jarVersion}"));
    let version = if uses_manifest {
        read_entry(jar, MANIFEST, MAX_METADATA)?.and_then(|raw| manifest_version(&raw))
    } else {
        None
    };

    for entry in &mut metadata.mods {
        entry.license = metadata.license.clone();
        if entry.version.as_deref() == Some("${file.jarVersion}") {
            entry.version = version.clone();
        }
        if let Some(dependencies) = metadata.dependencies.remove(&entry.id) {
            entry.dependencies = dependencies.try_into().map_err(invalid_data)?;
        }
    }
    Ok(metadata.mods)
}

fn manifest_version(raw: &[u8]) -> Option<String> {
    let mut lines = std::str::from_utf8(raw).ok()?.lines().peekable();
    while let Some(line) = lines.next().filter(|line| !line.is_empty()) {
        let Some((name, value)) = line.split_once(": ") else {
            continue;
        };
        if name.eq_ignore_ascii_case("Implementation-Version") {
            let mut version = value.to_owned();
            while let Some(continuation) = lines.peek().and_then(|line| line.strip_prefix(' ')) {
                version.push_str(continuation);
                lines.next();
            }
            return Some(version);
        }
    }
    None
}

fn read_entry<R: Read + Seek>(
    jar: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> io::Result<Option<Vec<u8>>> {
    let entry = match jar.by_name(name) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if entry.size() > limit {
        return Err(invalid_data("archive entry exceeds the reading limit"));
    }
    let mut data = Vec::new();
    entry.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(invalid_data("archive entry exceeds the reading limit"));
    }
    Ok(Some(data))
}

fn invalid_data(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
