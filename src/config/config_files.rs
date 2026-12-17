use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

const FOLDERS: &[&str] = &[
    "config",
    "defaultconfigs",
    "configureddefaults",
    "kubejs",
    "scripts",
];
const ROOT_FILES: &[&str] = &["options.txt", "servers.dat"];
const MAX_BYTES: u64 = 512 * 1024;
const MAX_ENTRIES: usize = 10_000;
const MAX_DEPTH: usize = 32;
const MAX_SEARCH_BYTES: u64 = 32 * 1024 * 1024;
const MAX_MATCHES: usize = 300;

pub struct Entry {
    pub path: String,
    pub directory: bool,
}

pub struct Listing {
    pub entries: Vec<Entry>,
    pub limited: bool,
}

#[derive(Clone)]
pub struct Document {
    pub text: String,
    original: Vec<u8>,
}

impl Document {
    pub fn line_ending(&self) -> &'static str {
        if self.original.windows(2).any(|pair| pair == b"\r\n") {
            "CRLF"
        } else {
            "LF"
        }
    }

    pub fn encoding(&self) -> &'static str {
        if self.original.starts_with(b"\xef\xbb\xbf") {
            "UTF-8 BOM"
        } else {
            "UTF-8"
        }
    }
}

pub struct Match {
    pub path: String,
    pub line: usize,
    pub preview: String,
}

pub struct Search {
    pub matches: Vec<Match>,
    pub limited: bool,
}

pub(crate) fn regular(metadata: &Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other reparse points can redirect outside the game directory.
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !matches!(
            name.split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase()
                .as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            name.split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase()
                .strip_prefix(prefix)
                .is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
        })
}

fn resolve(root: &Path, relative: &str, allow_missing: bool) -> io::Result<PathBuf> {
    let parts: Vec<_> = relative.split('/').collect();
    let allowed =
        (parts.len() == 1 && ROOT_FILES.contains(&parts[0])) || FOLDERS.contains(&parts[0]);
    if !allowed
        || parts.len() > MAX_DEPTH + 1
        || parts.iter().any(|name| {
            !valid_name(name)
                || !matches!(
                    Path::new(name).components().next(),
                    Some(Component::Normal(_))
                )
        })
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let metadata = root.symlink_metadata()?;
    if !regular(&metadata) || !metadata.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let mut path = root.to_path_buf();
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        let last = index + 1 == parts.len();
        match path.symlink_metadata() {
            Ok(meta) if regular(&meta) && (last || meta.is_dir()) => {}
            Err(error) if last && allow_missing && error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    Ok(path)
}

pub fn list(root: &Path) -> io::Result<Listing> {
    let mut listing = Listing {
        entries: Vec::new(),
        limited: false,
    };
    let mut remaining = MAX_ENTRIES;
    for name in FOLDERS.iter().chain(ROOT_FILES) {
        match resolve(root, name, false) {
            Ok(path) => walk(&path, name, 0, &mut listing, &mut remaining)?,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(listing)
}

fn walk(
    path: &Path,
    relative: &str,
    depth: usize,
    listing: &mut Listing,
    remaining: &mut usize,
) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    if !regular(&metadata) || !(metadata.is_dir() || metadata.is_file()) {
        return Ok(());
    }
    listing.entries.push(Entry {
        path: relative.into(),
        directory: metadata.is_dir(),
    });
    if !metadata.is_dir() {
        return Ok(());
    }
    if depth >= MAX_DEPTH {
        listing.limited = true;
        return Ok(());
    }
    let mut children = Vec::new();
    for entry in fs::read_dir(path)? {
        if *remaining == 0 {
            listing.limited = true;
            break;
        }
        *remaining -= 1;
        let entry = entry?;
        if let Some(name) = entry.file_name().to_str().filter(|name| valid_name(name)) {
            children.push((name.to_owned(), entry.path(), entry.file_type()?.is_dir()));
        }
    }
    children.sort_unstable_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    for (name, path, _) in children {
        walk(
            &path,
            &format!("{relative}/{name}"),
            depth + 1,
            listing,
            remaining,
        )?;
    }
    Ok(())
}

pub fn open_external(root: &Path, relative: &str, editor: &Path) -> io::Result<()> {
    let path = resolve(root, relative, false)?;
    if !path.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let program = if editor.as_os_str().is_empty() {
        // Shell associations can execute scripts. Only delegate passive text formats.
        let extension = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(
            extension.as_str(),
            "txt"
                | "cfg"
                | "conf"
                | "toml"
                | "json"
                | "json5"
                | "jsonc"
                | "yaml"
                | "yml"
                | "properties"
                | "snbt"
                | "ini"
                | "xml"
                | "lang"
        ) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Path::new("explorer.exe")
    } else {
        editor
    };
    std::process::Command::new(program).arg(path).spawn()?;
    Ok(())
}

pub fn read(root: &Path, relative: &str) -> io::Result<Document> {
    let path = resolve(root, relative, false)?;
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    decode(file)
}

fn decode(reader: impl Read) -> io::Result<Document> {
    let mut original = Vec::new();
    reader.take(MAX_BYTES + 1).read_to_end(&mut original)?;
    let body = original.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&original);
    let text = std::str::from_utf8(body).map_err(|_| io::ErrorKind::InvalidData)?;
    if original.len() as u64 > MAX_BYTES
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Document {
        text: text.replace("\r\n", "\n"),
        original,
    })
}

pub(crate) fn open_mod(root: &Path, path: &str) -> io::Result<zip::ZipArchive<File>> {
    let name = path
        .strip_prefix("mods/")
        .ok_or(io::ErrorKind::InvalidInput)?;
    if !valid_name(name) || crate::prism::file_enabled("mods", name.as_ref()).is_none() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let folder = root.join("mods");
    for folder in [root, folder.as_path()] {
        let metadata = folder.symlink_metadata()?;
        if !regular(&metadata) || !metadata.is_dir() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    let file = folder.join(name);
    let metadata = file.symlink_metadata()?;
    if !regular(&metadata) || !metadata.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(zip::ZipArchive::new(File::open(file)?)?)
}

pub fn mod_listing(root: &Path, path: &str) -> io::Result<Listing> {
    let archive = open_mod(root, path)?;
    let mut paths = std::collections::BTreeMap::new();
    let mut limited = false;
    for name in archive.file_names() {
        let entry = name.trim_end_matches('/');
        if entry.split('/').any(|part| !valid_name(part)) || entry.matches('/').count() > MAX_DEPTH
        {
            continue;
        }
        for (index, _) in entry.match_indices('/') {
            paths.insert(entry[..index].to_owned(), true);
        }
        paths.entry(entry.to_owned()).or_insert(name.ends_with('/'));
        if paths.len() >= MAX_ENTRIES {
            limited = true;
            break;
        }
    }
    Ok(Listing {
        entries: paths
            .into_iter()
            .map(|(path, directory)| Entry { path, directory })
            .collect(),
        limited,
    })
}

pub fn read_mod_entry(root: &Path, path: &str, entry: &str) -> io::Result<Document> {
    let mut archive = open_mod(root, path)?;
    let file = archive.by_name(entry)?;
    if !file.is_file() || file.size() > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    decode(file)
}

fn validate(relative: &str, text: &str) -> io::Result<()> {
    match Path::new(relative)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("json") => {
            serde_json::from_str::<serde_json::Value>(text).map_err(io::Error::other)?;
        }
        Some("toml") => {
            toml::from_str::<toml::Table>(text).map_err(io::Error::other)?;
        }
        _ => {}
    }
    Ok(())
}

pub fn save(
    root: &Path,
    relative: &str,
    original: Option<Document>,
    text: String,
) -> io::Result<Document> {
    let path = resolve(root, relative, original.is_none())?;
    if relative == "servers.dat" || FOLDERS.contains(&relative) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    validate(relative, &text)?;
    let mut bytes = Vec::new();
    if let Some(previous) = &original
        && !relative.ends_with(".zs")
        && previous.original.starts_with(b"\xef\xbb\xbf")
    {
        bytes.extend_from_slice(b"\xef\xbb\xbf");
    }
    let crlf = original
        .as_ref()
        .is_some_and(|doc| doc.original.windows(2).any(|pair| pair == b"\r\n"));
    if crlf {
        bytes.extend_from_slice(text.replace('\n', "\r\n").as_bytes());
    } else {
        bytes.extend_from_slice(text.as_bytes());
    }
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    match original {
        Some(previous) => {
            if read(root, relative)?.original != previous.original {
                return Err(io::ErrorKind::Interrupted.into());
            }
            temp.persist(path)?;
        }
        None => {
            temp.persist_noclobber(path)?;
        }
    }
    Ok(Document {
        text,
        original: bytes,
    })
}

pub fn create_folder(root: &Path, relative: &str) -> io::Result<()> {
    if relative == "options.txt" || relative == "servers.dat" {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    fs::create_dir(resolve(root, relative, true)?)
}

pub fn search(root: &Path, query: &str, case_sensitive: bool) -> io::Result<Search> {
    let listing = list(root)?;
    let mut result = Search {
        matches: Vec::new(),
        limited: listing.limited,
    };
    let mut remaining = MAX_SEARCH_BYTES;
    let needle = if case_sensitive {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    if needle.is_empty() {
        return Ok(result);
    }
    for entry in listing.entries.into_iter().filter(|entry| !entry.directory) {
        if remaining < MAX_BYTES {
            result.limited = true;
            break;
        }
        let Ok(document) = read(root, &entry.path) else {
            continue;
        };
        remaining -= document.original.len() as u64;
        for (index, line) in document.text.lines().enumerate() {
            let found = if case_sensitive {
                line.contains(&needle)
            } else {
                line.to_lowercase().contains(&needle)
            };
            if found {
                result.matches.push(Match {
                    path: entry.path.clone(),
                    line: index + 1,
                    preview: line.trim().chars().take(200).collect(),
                });
                if result.matches.len() == MAX_MATCHES {
                    result.limited = true;
                    return Ok(result);
                }
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_mod_archive_entries_without_extracting() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        fs::create_dir(root.join("mods"))?;
        let relative = "mods/example.jar.disabled";
        let path = root.join(relative);
        let mut archive = zip::ZipWriter::new(File::create(&path)?);
        let options = zip::write::SimpleFileOptions::default();
        archive.start_file("assets/example/lang/ru_ru.json", options)?;
        archive.write_all("{\"name\":\"Пример\"}".as_bytes())?;
        archive.start_file("data/oversized.json", options)?;
        archive.write_all(&vec![b' '; MAX_BYTES as usize + 1])?;
        archive.start_file("../outside.txt", options)?;
        archive.write_all(b"outside")?;
        archive.finish()?;
        let listing = mod_listing(root, relative)?;
        assert!(
            listing
                .entries
                .iter()
                .any(|entry| entry.directory && entry.path == "assets/example/lang")
        );
        assert!(
            !listing
                .entries
                .iter()
                .any(|entry| entry.path.contains("outside"))
        );
        assert_eq!(
            read_mod_entry(root, relative, "assets/example/lang/ru_ru.json")?.text,
            "{\"name\":\"Пример\"}"
        );
        assert!(read_mod_entry(root, relative, "data/oversized.json").is_err());
        assert!(mod_listing(root, "mods/../example.jar").is_err());
        assert!(!root.join("assets").exists());
        Ok(())
    }

    #[test]
    fn config_round_trip_preserves_format_and_refuses_external_edits() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        create_folder(root, "config")?;
        create_folder(root, "config/Пример")?;
        let relative = "config/Пример/test.toml";
        let path = root.join(relative);
        fs::write(&path, b"\xef\xbb\xbflevel = 1\r\n")?;
        let initial = read(root, relative)?;
        assert_eq!(initial.text, "level = 1\n");
        assert!(save(root, relative, Some(initial.clone()), "level = [".into()).is_err());
        assert_eq!(fs::read(&path)?, b"\xef\xbb\xbflevel = 1\r\n");
        fs::write(&path, b"level = 3\n")?;
        let conflict = save(root, relative, Some(initial), "level = 2\n".into())
            .err()
            .unwrap();
        assert_eq!(conflict.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(&path)?, b"level = 3\n");
        assert!(save(root, relative, None, "level = 9\n".into()).is_err());
        assert_eq!(fs::read(&path)?, b"level = 3\n");
        fs::write(&path, b"\xef\xbb\xbflevel = 1\r\n")?;
        save(
            root,
            relative,
            Some(read(root, relative)?),
            "level = 2\n".into(),
        )?;
        assert_eq!(fs::read(&path)?, b"\xef\xbb\xbflevel = 2\r\n");
        Ok(())
    }

    #[test]
    fn scopes_listing_search_and_creation_to_game_configs() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        create_folder(root, "config")?;
        fs::create_dir(root.join("saves"))?;
        fs::write(root.join("saves/details.txt"), "Пример")?;
        fs::write(root.join("config/binary.dat"), b"\0\xff")?;
        fs::write(root.join("options.txt"), "Пример")?;
        let relative = "config/example.json";
        save(root, relative, None, "{\n  \"name\": \"Пример\"\n}".into())?;
        let tree = list(root)?;
        assert!(tree.entries.iter().any(|e| e.path == relative));
        assert!(!tree.entries.iter().any(|e| e.path.starts_with("saves")));
        assert!(read(root, "config/binary.dat").is_err());
        let result = search(root, "ПРИМЕР", false)?;
        assert_eq!(result.matches.len(), 2);
        assert_eq!(result.matches[0].line, 2);
        assert!(search(root, "ПРИМЕР", true)?.matches.is_empty());
        for path in [
            "config/../saves/details.txt",
            "saves/config.txt",
            "config/name:stream",
            "config/CON.txt",
        ] {
            assert!(save(root, path, None, String::new()).is_err());
        }
        Ok(())
    }
}
