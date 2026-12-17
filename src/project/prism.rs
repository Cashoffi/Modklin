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
    pub mod_loader: Option<crate::jar::Loader>,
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

fn instance_root(path: &Path) -> &Path {
    if matches!(
        path.file_name().and_then(OsStr::to_str),
        Some("minecraft" | ".minecraft")
    ) && let Some(parent) = path.parent()
        && parent.join("mmc-pack.json").is_file()
    {
        parent
    } else {
        path
    }
}

pub fn find(path: &Path) -> io::Result<Option<Instance>> {
    let root = instance_root(path);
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
        use crate::jar::Loader;
        let (name, kind) = match component.uid.as_str() {
            "net.neoforged" => ("NeoForge", Some(Loader::NeoForge)),
            "net.minecraftforge" => ("Forge", None),
            "net.fabricmc.fabric-loader" => ("Fabric", Some(Loader::Fabric)),
            "org.quiltmc.quilt-loader" => ("Quilt", None),
            _ => return None,
        };
        Some((
            match &component.version {
                Some(version) => format!("{name} {version}"),
                None => name.to_owned(),
            },
            kind,
        ))
    });
    let (loader, mod_loader) = loader.unzip();
    Ok(Some(Instance {
        root: root.to_owned(),
        game,
        name,
        minecraft,
        loader,
        mod_loader: mod_loader.flatten(),
    }))
}

fn decode_icon(bytes: &[u8]) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    Some(reader.decode().ok()?.thumbnail(96, 96).into_rgba8())
}

fn builtin_icon(key: &str) -> Option<image::RgbaImage> {
    let mut icons = zip::ZipArchive::new(io::Cursor::new(include_bytes!(
        "../../assets/prism-icons.zip"
    )))
    .ok()?;
    let mut bytes = Vec::new();
    icons
        .by_name(&format!("{key}.png"))
        .ok()?
        .take(128 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    decode_icon(&bytes)
}

pub fn instance_icon(path: &Path) -> Option<image::RgbaImage> {
    let root = instance_root(path);
    let cfg = read_small(&root.join("instance.cfg")).ok().flatten();
    if cfg.is_none() && !root.join("mmc-pack.json").is_file() {
        return None;
    }
    let key = cfg
        .as_deref()
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|s| {
            s.trim_start_matches('\u{feff}')
                .lines()
                .find_map(|line| line.strip_prefix("iconKey="))
        })
        .map(str::trim)
        .unwrap_or("default");
    if key.is_empty()
        || key == "default"
        || key.len() > 200
        || key.contains(['/', '\\', ':', '\0'])
        || matches!(key, "." | "..")
    {
        return builtin_icon("grass");
    }
    let launcher = root
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("icons"));
    let appdata = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("PrismLauncher/icons"));
    for dir in launcher.into_iter().chain(
        appdata
            .filter(|_| root.parent().and_then(Path::file_name) != Some(OsStr::new("instances"))),
    ) {
        for ext in ["png", "webp", "jpg", "jpeg"] {
            let path = dir.join(format!("{key}.{ext}"));
            if let Ok(file) = File::open(path) {
                const LIMIT: u64 = 4 * 1024 * 1024;
                let mut bytes = Vec::new();
                if file.take(LIMIT + 1).read_to_end(&mut bytes).is_ok()
                    && bytes.len() as u64 <= LIMIT
                    && let Some(icon) = decode_icon(&bytes)
                {
                    return Some(icon);
                }
            }
        }
    }
    builtin_icon(key).or_else(|| builtin_icon("grass"))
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

pub fn file_enabled(folder: &str, name: &OsStr) -> Option<bool> {
    let extension = match folder {
        "mods" => "jar",
        "resourcepacks" | "shaderpacks" => "zip",
        _ => return None,
    };
    let path = Path::new(name);
    let enabled = path.extension()? != "disabled";
    let base = if enabled {
        path
    } else {
        Path::new(path.file_stem()?)
    };
    base.extension()?
        .to_str()?
        .eq_ignore_ascii_case(extension)
        .then_some(enabled)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    SetEnabled(bool),
    Delete,
}

pub struct Edit {
    pub action: Action,
    pub paths: Vec<String>,
}

fn checked_folder(path: &Path) -> io::Result<()> {
    if !path.symlink_metadata()?.file_type().is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn trash_folder(game: &Path) -> io::Result<PathBuf> {
    let trash = game.join(".modklin-trash");
    match fs::create_dir(&trash) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => checked_folder(&trash)?,
        Err(e) => return Err(e),
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let batch = trash.join(stamp.to_string());
    fs::create_dir(&batch)?;
    Ok(batch)
}

pub fn apply(game: &Path, edit: &Edit) -> io::Result<()> {
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut trash = None;
    for relative in &edit.paths {
        let (folder, name) = relative
            .split_once('/')
            .ok_or(io::ErrorKind::InvalidInput)?;
        if name.contains(['/', '\\', ':', '\0'])
            || !matches!(
                Path::new(name).components().next(),
                Some(Component::Normal(_))
            )
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let enabled = file_enabled(folder, OsStr::new(name)).ok_or(io::ErrorKind::InvalidInput)?;
        let dir = game.join(folder);
        checked_folder(&dir)?;
        let from = dir.join(name);
        if !from.symlink_metadata()?.file_type().is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let to = match edit.action {
            Action::SetEnabled(target) if target == enabled => continue,
            Action::SetEnabled(true) => from.with_extension(""),
            Action::SetEnabled(false) => dir.join(format!("{name}.disabled")),
            Action::Delete => {
                if trash.is_none() {
                    trash = Some(trash_folder(game)?);
                }
                let target = trash.as_ref().unwrap().join(folder);
                fs::create_dir_all(&target)?;
                checked_folder(&target)?;
                target.join(name)
            }
        };
        if to.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        moves.push((from, to));
    }
    // Check the whole batch before writing. Never overwrite a concurrent change.
    for (index, (from, to)) in moves.iter().enumerate() {
        if let Err(error) = rename_without_replacing(from, to) {
            let mut failure = error;
            for (original, moved) in moves[..index].iter().rev() {
                if let Err(err) = rename_without_replacing(moved, original) {
                    failure = err;
                }
            }
            return Err(failure);
        }
    }
    Ok(())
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

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn prism_icons_follow_key_and_reject_invalid_files() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("instances/Example");
        let icons = dir.path().join("icons");
        fs::create_dir_all(root.join(".minecraft"))?;
        fs::create_dir_all(&icons)?;
        let cfg = root.join("instance.cfg");
        assert!(instance_icon(&root).is_none());
        fs::write(root.join("mmc-pack.json"), "{}")?;
        fs::write(&cfg, "iconKey=default")?;
        let grass = instance_icon(&root).unwrap();
        assert_eq!(grass.dimensions(), (96, 96));
        fs::write(&cfg, "iconKey=diamond")?;
        assert_ne!(instance_icon(&root).unwrap(), grass);
        let pixels = image::RgbaImage::from_pixel(32, 16, image::Rgba([1, 50, 90, 255]));
        for ext in ["png", "webp"] {
            let key = format!("modrinth_example_{ext}");
            fs::write(&cfg, format!("\u{feff}iconKey={key}\r\n"))?;
            let file = icons.join(format!("{key}.{ext}"));
            pixels.save(&file).unwrap();
            let icon = instance_icon(&root.join(".minecraft")).unwrap();
            assert_eq!(icon.width(), 2 * icon.height());
            assert_eq!(icon.get_pixel(0, 0), pixels.get_pixel(0, 0));
            fs::write(file, b"bad")?;
            assert_eq!(instance_icon(&root).unwrap(), grass);
        }
        pixels.save(dir.path().join("escape.png")).unwrap();
        fs::write(&cfg, "iconKey=../escape")?;
        assert_eq!(instance_icon(&root).unwrap(), grass);
        Ok(())
    }
    #[test]
    fn batch_checks_conflicts_and_preserves_deleted_files() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let paths = [
            "mods/Test.jar",
            "resourcepacks/Texture.zip",
            "shaderpacks/Sky.zip",
        ];
        for name in paths {
            let path = root.join(name);
            fs::create_dir(path.parent().unwrap())?;
            fs::write(path, name)?;
        }
        let mut edit = Edit {
            action: Action::SetEnabled(false),
            paths: paths.map(String::from).to_vec(),
        };
        let conflict = root.join("shaderpacks/Sky.zip.disabled");
        fs::write(&conflict, b"collision")?;
        assert!(apply(root, &edit).is_err());
        assert_eq!(fs::read(&conflict)?, b"collision");
        assert!(paths.iter().all(|p| root.join(p).exists()));
        fs::remove_file(conflict)?;
        apply(root, &edit)?;
        let disabled = crate::project::open(root.to_owned())?;
        assert_eq!(disabled.files.len(), 3);
        assert!(disabled.files.iter().all(|f| f.enabled == Some(false)));
        edit.paths = disabled.files.into_iter().map(|f| f.path).collect();
        edit.action = Action::SetEnabled(true);
        apply(root, &edit)?;
        edit.paths = paths.map(String::from).to_vec();
        apply(root, &edit)?;
        edit.action = Action::Delete;
        apply(root, &edit)?;
        let batch = fs::read_dir(root.join(".modklin-trash"))?
            .next()
            .unwrap()?
            .path();
        for path in paths {
            assert!(!root.join(path).exists());
            rename_without_replacing(&batch.join(path), &root.join(path))?;
            assert_eq!(fs::read_to_string(root.join(path))?, path);
        }
        Ok(())
    }
}
