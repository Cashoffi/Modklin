use crate::jar::{self, MAX_METADATA, Side, invalid_data, read_entry};
use serde::{Deserialize, Deserializer, de};
use std::collections::BTreeMap;
use std::io::{self, Read, Seek};
use zip::ZipArchive;

pub const METADATA: &str = "META-INF/neoforge.mods.toml";
const JARJAR_INDEX: &str = "META-INF/jarjar/metadata.json";
const MANIFEST: &str = "META-INF/MANIFEST.MF";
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

pub fn read_archive<R: Read + Seek>(
    jar: &mut ZipArchive<R>,
) -> io::Result<(Vec<jar::Mod>, Vec<String>)> {
    let mods = read_mods(jar)?
        .into_iter()
        .map(|m| jar::Mod {
            loader: jar::Loader::NeoForge,
            id: m.id,
            display_name: m.display_name,
            version: m.version,
            description: m.description,
            authors: m.authors,
            license: m.license,
            side: None,
            aliases: vec![],
            dependencies: m
                .dependencies
                .into_iter()
                .map(|d| jar::Dependency {
                    kind: match d.kind {
                        Some(DependencyKind::Incompatible) => jar::Kind::Breaks,
                        Some(DependencyKind::Discouraged) => jar::Kind::Conflict,
                        _ if d.required() => jar::Kind::Required,
                        _ => jar::Kind::Optional,
                    },
                    id: d.id,
                    version_range: d.version_range,
                    side: d.side,
                })
                .collect(),
        })
        .collect();
    let paths = if let Some(raw) = read_entry(jar, JARJAR_INDEX, MAX_METADATA)? {
        let index: JarJarIndex = serde_json::from_slice(&raw)?;
        index
            .jars
            .into_iter()
            .map(|embedded| embedded.path)
            .collect()
    } else {
        vec![]
    };
    Ok((mods, paths))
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
