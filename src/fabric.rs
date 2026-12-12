use crate::jar::{self, MAX_METADATA, Side, read_entry};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{self, Read, Seek};
use zip::ZipArchive;

pub const METADATA: &str = "fabric.mod.json";

#[derive(Debug, Deserialize)]
struct EmbeddedJar {
    file: String,
}

#[derive(Debug, Deserialize)]
struct Metadata {
    name: Option<String>,
    description: Option<String>,
    environment: Option<String>,
    #[serde(default)]
    provides: Vec<String>,
    #[serde(default)]
    jars: Vec<EmbeddedJar>,
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub depends: BTreeMap<String, Requirement>,
    #[serde(default)]
    breaks: BTreeMap<String, Requirement>,
    #[serde(default)]
    conflicts: BTreeMap<String, Requirement>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Requirement {
    Range(String),
    AnyOf(Vec<String>),
}

fn metadata<R: Read + Seek>(jar: &mut ZipArchive<R>) -> io::Result<Option<Metadata>> {
    let Some(data) = read_entry(jar, METADATA, MAX_METADATA)? else {
        return Ok(None);
    };
    Ok(Some(serde_json::from_slice(&data)?))
}

pub fn read_archive<R: Read + Seek>(
    jar: &mut ZipArchive<R>,
) -> io::Result<(Vec<jar::Mod>, Vec<String>)> {
    let Some(m) = metadata(jar)? else {
        return Ok((vec![], vec![]));
    };
    let side = match m.environment.as_deref() {
        Some("client") => Some(Side::Client),
        Some("server") => Some(Side::Server),
        Some("*") | None => Some(Side::Both),
        _ => None,
    };
    let dependencies = [
        (jar::Kind::Required, m.depends),
        (jar::Kind::Breaks, m.breaks),
        (jar::Kind::Conflict, m.conflicts),
    ]
    .into_iter()
    .flat_map(|(kind, map)| {
        map.into_iter()
            .map(move |(id, requirement)| jar::Dependency {
                kind,
                id,
                version_range: Some(match requirement {
                    Requirement::Range(value) => value,
                    Requirement::AnyOf(values) => values.join(" || "),
                }),
                side: side.unwrap_or_default(),
            })
    })
    .collect();
    let entry = jar::Mod {
        loader: jar::Loader::Fabric,
        id: m.id,
        display_name: m.name,
        version: Some(m.version),
        aliases: m.provides,
        description: m.description,
        authors: None,
        license: None,
        side,
        dependencies,
    };
    Ok((
        vec![entry],
        m.jars.into_iter().map(|jar| jar.file).collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(path: &std::path::Path) -> io::Result<Option<Metadata>> {
        metadata(&mut ZipArchive::new(std::fs::File::open(path)?)?)
    }
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn jar(name: &str, data: &[u8]) -> NamedTempFile {
        let file = NamedTempFile::new().unwrap();
        let mut zip = ZipWriter::new(file.as_file());
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
        zip.finish().unwrap();
        file
    }

    #[test]
    fn reads_only_required_dependencies_with_original_ranges() {
        let file = jar(
            METADATA,
            br#"{
            "schemaVersion": 1, "id": "sample", "version": "2.0+build.3",
            "depends": {"fabricloader": ">=0.15", "minecraft": ["1.20", "1.21"]},
            "suggests": {"optional": "*"}
        }"#,
        );
        let meta = read(file.path()).unwrap().unwrap();
        assert_eq!(meta.id, "sample");
        assert_eq!(meta.version, "2.0+build.3");
        assert_eq!(meta.depends.len(), 2);
        assert_eq!(
            meta.depends["fabricloader"],
            Requirement::Range(">=0.15".into())
        );
        assert_eq!(
            meta.depends["minecraft"],
            Requirement::AnyOf(vec!["1.20".into(), "1.21".into()])
        );
    }

    #[test]
    fn distinguishes_missing_metadata_from_invalid_files() {
        assert!(
            read(jar("META-INF/MANIFEST.MF", b"").path())
                .unwrap()
                .is_none()
        );
        assert!(read(NamedTempFile::new().unwrap().path()).is_err());
        assert!(read(jar(METADATA, b"{").path()).is_err());
        assert!(read(jar(METADATA, br#"{"id":"sample"}"#).path()).is_err());
    }

    #[test]
    fn enforces_uncompressed_size_limit() {
        let mut json = br#"{"id":"sample","version":"1"}"#.to_vec();
        json.resize(MAX_METADATA as usize, b' ');
        assert!(
            read(jar(METADATA, &json).path())
                .unwrap()
                .unwrap()
                .depends
                .is_empty()
        );
        json.push(b' ');
        assert_eq!(
            read(jar(METADATA, &json).path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
