use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use serde::Deserialize;
use zip::{ZipArchive, result::ZipError};

const METADATA: &str = "fabric.mod.json";
const MAX_METADATA: u64 = 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct Metadata {
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub depends: BTreeMap<String, Requirement>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Requirement {
    Range(String),
    AnyOf(Vec<String>),
}

/// Returns None only when the archive has no root fabric.mod.json.
pub fn read(path: &Path) -> io::Result<Option<Metadata>> {
    let mut jar = ZipArchive::new(File::open(path)?)?;
    let entry = match jar.by_name(METADATA) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut data = Vec::new();
    entry.take(MAX_METADATA + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_METADATA {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "fabric.mod.json exceeds the reading limit",
        ));
    }
    Ok(Some(serde_json::from_slice(&data)?))
}

#[cfg(test)]
mod tests {
    use super::*;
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
