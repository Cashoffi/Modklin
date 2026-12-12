use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

pub struct Instance {
    pub root: PathBuf,
    pub game: PathBuf,
    pub name: Option<String>,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
}

#[derive(Deserialize)]
struct Pack {
    components: Vec<PackComponent>,
}

#[derive(Deserialize)]
struct PackComponent {
    uid: String,
    version: Option<String>,
}

pub fn find(path: &Path) -> io::Result<Option<Instance>> {
    let root = if matches!(
        path.file_name().and_then(OsStr::to_str),
        Some("minecraft" | ".minecraft")
    ) && let Some(parent) = path.parent()
        && parent.join("mmc-pack.json").is_file()
    {
        parent
    } else {
        path
    };
    let Some(pack) = read_small(&root.join("mmc-pack.json"))? else {
        return Ok(None);
    };
    let pack: Pack = serde_json::from_slice(&pack)?;
    let modern = root.join("minecraft");
    let legacy = root.join(".minecraft");
    let game = if legacy.is_dir() && !modern.exists() {
        legacy
    } else {
        modern
    };
    let config = read_small(&root.join("instance.cfg"))?;
    let name = config
        .as_deref()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .and_then(|text| {
            text.trim_start_matches('\u{feff}')
                .lines()
                .find_map(|line| line.strip_prefix("name="))
        })
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned);

    let minecraft = pack
        .components
        .iter()
        .find(|component| component.uid == "net.minecraft")
        .and_then(|component| component.version.clone());
    let loader = pack.components.iter().find_map(|component| {
        let name = match component.uid.as_str() {
            "net.neoforged" => "NeoForge",
            "net.minecraftforge" => "Forge",
            "net.fabricmc.fabric-loader" => "Fabric",
            "org.quiltmc.quilt-loader" => "Quilt",
            _ => return None,
        };
        Some(match &component.version {
            Some(version) => format!("{name} {version}"),
            None => name.to_owned(),
        })
    });
    Ok(Some(Instance {
        root: root.to_owned(),
        game,
        name,
        minecraft,
        loader,
    }))
}

fn read_small(path: &Path) -> io::Result<Option<Vec<u8>>> {
    const LIMIT: u64 = 1024 * 1024;
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(Some(bytes))
}

#[derive(Clone, Deserialize)]
pub struct IndexedMod {
    filename: String,
    pub name: Option<String>,
    pub side: Option<String>,
    #[serde(rename = "x-prismlauncher-version-number")]
    pub version: Option<String>,
    #[serde(rename = "x-prismlauncher-release-type")]
    pub channel: Option<String>,
    #[serde(default)]
    update: BTreeMap<String, toml::Value>,
}

impl IndexedMod {
    pub fn source(&self) -> Option<&'static str> {
        match (
            self.update.contains_key("modrinth"),
            self.update.contains_key("curseforge"),
        ) {
            (true, false) => Some("Modrinth"),
            (false, true) => Some("CurseForge"),
            _ => None,
        }
    }
}

pub fn mod_index(game: &Path) -> BTreeMap<String, IndexedMod> {
    let Ok(entries) = fs::read_dir(game.join("mods/.index")) else {
        return BTreeMap::new();
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort_unstable();
    paths
        .into_iter()
        .filter_map(|path| {
            let bytes = read_small(&path).ok()??;
            let record: IndexedMod = toml::from_str(std::str::from_utf8(&bytes).ok()?).ok()?;
            Some((record.filename.to_owned(), record))
        })
        .collect()
}

pub fn mod_enabled(name: &OsStr) -> Option<bool> {
    let path = Path::new(name);
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("jar") {
        Some(true)
    } else if extension == "disabled"
        && Path::new(path.file_stem()?)
            .extension()?
            .to_str()?
            .eq_ignore_ascii_case("jar")
    {
        Some(false)
    } else {
        None
    }
}

pub fn toggle_mod(game: &Path, name: &OsStr) -> io::Result<()> {
    let mut components = Path::new(name).components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let enabled = mod_enabled(name).ok_or(io::ErrorKind::InvalidInput)?;
    let folder = game.join("mods").canonicalize()?;
    let from = folder.join(name);
    if !from.symlink_metadata()?.file_type().is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let to = if enabled {
        let mut disabled = name.to_owned();
        disabled.push(".disabled");
        folder.join(disabled)
    } else {
        from.with_extension("")
    };
    rename_without_replacing(&from, &to)
}

#[cfg(windows)]
fn rename_without_replacing(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let from: Vec<u16> = from.as_os_str().encode_wide().chain([0]).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain([0]).collect();
    // Both paths are NUL-terminated and live for the duration of the call.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn rename_without_replacing(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}
