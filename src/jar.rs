use crate::{fabric, neoforge};
use std::fs::File;
use std::io::{self, Cursor, Read, Seek};
use std::path::Path;
use zip::{ZipArchive, result::ZipError};

pub const MAX_METADATA: u64 = 1024 * 1024;
const MAX_EMBEDDED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EMBEDDED_JARS: usize = 128;
const MAX_NESTING: usize = 4;

#[derive(Clone, Copy, Default, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum Side {
    #[default]
    Both,
    Client,
    Server,
}

#[derive(Default)]
pub struct Metadata {
    pub other_loader: Option<Loader>,
    pub mods: Vec<Mod>,
    pub bundled: Vec<Mod>,
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub enum Loader {
    NeoForge,
    Fabric,
}

impl Loader {
    fn platform(self, id: &str) -> bool {
        id == "minecraft"
            || match self {
                Self::NeoForge => id == "neoforge",
                Self::Fabric => matches!(id, "fabricloader" | "java"),
            }
    }
}

pub struct Mod {
    pub loader: Loader,
    pub id: String,
    pub aliases: Vec<String>,
    pub display_name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub authors: Option<String>,
    pub license: Option<String>,
    pub side: Option<Side>,
    pub dependencies: Vec<Dependency>,
}

impl Mod {
    pub fn name(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.id)
    }
    pub fn provided_ids(&self) -> impl Iterator<Item = (Loader, &str)> {
        std::iter::once(&self.id)
            .chain(&self.aliases)
            .map(|id| (self.loader, id.as_str()))
    }
    pub fn requires_mod(&self, id: &str) -> bool {
        !self.loader.platform(id)
    }
}

pub struct Dependency {
    pub kind: Kind,
    pub id: String,
    pub version_range: Option<String>,
    pub side: Side,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Required,
    Optional,
    Breaks,
    Conflict,
}

struct Budget {
    bytes: u64,
    jars: usize,
}

pub fn read(path: &Path, loader: Option<Loader>) -> io::Result<Metadata> {
    let mut budget = Budget {
        bytes: MAX_EMBEDDED_BYTES,
        jars: MAX_EMBEDDED_JARS,
    };
    read_archive(File::open(path)?, &mut budget, 0, loader)
}

fn read_archive(
    reader: impl Read + Seek,
    budget: &mut Budget,
    depth: usize,
    loader: Option<Loader>,
) -> io::Result<Metadata> {
    let mut jar = ZipArchive::new(reader)?;

    let has = |name: &str| jar.index_for_name(name).is_some();
    let detected = match (
        has(fabric::METADATA),
        has(neoforge::METADATA) || has("META-INF/jarjar/metadata.json"),
    ) {
        (true, false) => Some(Loader::Fabric),
        (false, true) if has(neoforge::METADATA) => Some(Loader::NeoForge),
        _ => None,
    };
    let other_loader =
        detected.filter(|found| depth == 0 && loader.is_some_and(|expected| expected != *found));
    // Keep the foreign descriptor for names and dependency checks, without
    // letting an embedded archive switch the parent loader.
    let loader = other_loader
        .or(loader)
        .or(detected)
        .unwrap_or(Loader::NeoForge);
    let (mods, paths) = match loader {
        Loader::Fabric => fabric::read_archive(&mut jar)?,
        Loader::NeoForge => neoforge::read_archive(&mut jar)?,
    };
    let mut bundled = Vec::new();
    for path in paths {
        if depth >= MAX_NESTING || budget.jars == 0 {
            return Err(invalid_data("embedded JAR limit exceeded"));
        }
        budget.jars -= 1;
        let raw = read_entry(&mut jar, &path, budget.bytes)?
            .ok_or_else(|| invalid_data("embedded JAR is absent"))?;
        budget.bytes -= raw.len() as u64;
        let nested = read_archive(Cursor::new(raw), budget, depth + 1, Some(loader))?;
        bundled.extend(nested.mods);
        bundled.extend(nested.bundled);
    }
    Ok(Metadata {
        mods,
        bundled,
        other_loader,
    })
}

pub fn read_entry<R: Read + Seek>(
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

pub fn invalid_data(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
