use crate::{
    config_files::{open_mod, regular},
    recipes::valid_id,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zip::ZipArchive;

const MAX_JSON: u64 = 128 * 1024;
const MAX_PNG: u64 = 1024 * 1024;

#[derive(Clone)]
pub struct Source {
    pub game: PathBuf,
    pub client: Option<PathBuf>,
    pub asset_sources: Arc<BTreeMap<String, Vec<Arc<str>>>>,
}

pub struct Icon {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

enum Files<'a> {
    Jar(ZipArchive<File>),
    Local(&'a Path),
}

impl Files<'_> {
    fn bytes(&mut self, entry: &str, limit: u64) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        match self {
            Self::Jar(archive) => {
                let file = archive.by_name(entry)?;
                if !file.is_file() || file.size() > limit {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                file.take(limit + 1).read_to_end(&mut bytes)?;
            }
            Self::Local(root) => {
                let mut path = root.to_path_buf();
                for part in std::iter::once("kubejs").chain(entry.split('/')) {
                    if part.is_empty() || matches!(part, "." | "..") || part.contains(['\\', ':']) {
                        return Err(io::ErrorKind::InvalidInput.into());
                    }
                    path.push(part);
                    let metadata = path.symlink_metadata()?;
                    if !regular(&metadata) {
                        return Err(io::ErrorKind::InvalidInput.into());
                    }
                }
                let file = File::open(path)?;
                let metadata = file.metadata()?;
                if !metadata.is_file() || metadata.len() > limit {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                file.take(limit + 1).read_to_end(&mut bytes)?;
            }
        }
        if bytes.len() as u64 > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    fn json(&mut self, path: &str) -> Option<Value> {
        let bytes = self.bytes(path, MAX_JSON).ok()?;
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
    }
}

struct Assets<'a> {
    source: &'a Source,
    opened: HashMap<String, Option<Files<'a>>>,
}

impl Assets<'_> {
    fn bytes(
        &mut self,
        preferred: &str,
        namespace: &str,
        path: &str,
        limit: u64,
    ) -> Option<Vec<u8>> {
        let sources = self
            .source
            .asset_sources
            .get(namespace)
            .into_iter()
            .flatten()
            .map(AsRef::as_ref);
        for source in std::iter::once(preferred)
            .chain(sources.filter(|source| *source != preferred))
            .take(12)
        {
            if self.opened.len() >= 64 && !self.opened.contains_key(source) {
                self.opened.clear();
            }
            let files = self
                .opened
                .entry(source.into())
                .or_insert_with(|| self.source.open(source).ok());
            if let Some(files) = files
                && let Ok(bytes) = files.bytes(path, limit)
            {
                return Some(bytes);
            }
        }
        None
    }

    fn json(&mut self, preferred: &str, namespace: &str, path: &str) -> Option<Value> {
        let bytes = self.bytes(preferred, namespace, path, MAX_JSON)?;
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
    }
}

impl Source {
    fn open(&self, source: &str) -> io::Result<Files<'_>> {
        if source.starts_with("mods/") {
            Ok(Files::Jar(open_mod(&self.game, source)?))
        } else if source.starts_with("kubejs/") {
            Ok(Files::Local(&self.game))
        } else if let Some(client) = &self.client
            && client.file_name().is_some_and(|name| name == source)
        {
            Ok(Files::Jar(ZipArchive::new(File::open(client)?)?))
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    pub fn icons(&self, requests: Vec<(String, String)>) -> Vec<(String, Option<Icon>)> {
        let mut assets = Assets {
            source: self,
            opened: HashMap::new(),
        };
        requests
            .into_iter()
            .map(|(id, source)| {
                let preferred = if source.starts_with("kubejs/") {
                    "kubejs/"
                } else {
                    &source
                };
                let picture = icon(&mut assets, preferred, &id);
                (id, picture)
            })
            .collect()
    }

    pub fn recipe(&self, source: &str, id: &str) -> io::Result<String> {
        if !valid_id(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (namespace, name) = id.split_once(':').unwrap();
        let mut files = self.open(source)?;
        let value = if let Some(path) = source.strip_prefix("kubejs/") {
            files.json(path)
        } else {
            ["recipe", "recipes"]
                .iter()
                .find_map(|folder| files.json(&format!("data/{namespace}/{folder}/{name}.json")))
        }
        .ok_or(io::ErrorKind::InvalidData)?;
        serde_json::to_string_pretty(&value).map_err(io::Error::other)
    }
}

fn model_path(value: &str, default: &str) -> Option<(String, String)> {
    let id = if value.contains(':') {
        value.to_owned()
    } else {
        format!("{default}:{value}")
    };
    if !valid_id(&id) {
        return None;
    }
    let (a, b) = id.split_once(':')?;
    Some((a.into(), b.into()))
}

fn texture_paths(
    files: &mut Assets<'_>,
    preferred: &str,
    namespace: &str,
    name: &str,
) -> Vec<(String, String)> {
    let modern = files.json(
        preferred,
        namespace,
        &format!("assets/{namespace}/items/{name}.json"),
    );
    let model = modern
        .as_ref()
        .and_then(|v| v.get("model")?.get("model")?.as_str())
        .and_then(|value| model_path(value, namespace));
    let mut model = model.or_else(|| Some((namespace.into(), format!("item/{name}"))));
    let mut textures = BTreeMap::new();
    for depth in 0..8 {
        let Some((ns, path)) = model else {
            break;
        };
        let Some(value) = files
            .json(preferred, &ns, &format!("assets/{ns}/models/{path}.json"))
            .or_else(|| {
                if depth == 0 {
                    files.json(
                        preferred,
                        namespace,
                        &format!("assets/{namespace}/models/block/{name}.json"),
                    )
                } else {
                    None
                }
            })
        else {
            break;
        };
        if let Some(object) = value.get("textures").and_then(Value::as_object) {
            for (key, value) in object {
                if let Some(value) = value.as_str() {
                    textures
                        .entry(key.to_owned())
                        .or_insert_with(|| (ns.clone(), value.to_owned()));
                }
            }
        }
        model = value
            .get("parent")
            .and_then(Value::as_str)
            .and_then(|value| model_path(value, &ns));
    }
    let mut paths = Vec::new();
    for key in ["layer0", "all", "front", "side", "top", "particle"]
        .into_iter()
        .chain(textures.keys().map(String::as_str))
    {
        let mut key = key;
        for _ in 0..8 {
            let Some((ns, value)) = textures.get(key) else {
                break;
            };
            if let Some(reference) = value.strip_prefix('#') {
                key = reference;
                continue;
            }
            if let Some(texture) = model_path(value, ns) {
                paths.push(texture);
            }
            break;
        }
    }
    paths.push((namespace.into(), format!("item/{name}")));
    paths.push((namespace.into(), format!("block/{name}")));
    paths
}

fn icon(files: &mut Assets<'_>, preferred: &str, id: &str) -> Option<Icon> {
    if !valid_id(id) {
        return None;
    }
    let (namespace, name) = id.split_once(':')?;
    for (ns, path) in texture_paths(files, preferred, namespace, name) {
        let Some(bytes) = files.bytes(
            preferred,
            &ns,
            &format!("assets/{ns}/textures/{path}.png"),
            MAX_PNG,
        ) else {
            continue;
        };
        let mut decoder =
            image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(512);
        limits.max_image_height = Some(1024);
        limits.max_alloc = Some(8 * 1024 * 1024);
        decoder.limits(limits);
        let Ok(mut image) = decoder.decode() else {
            continue;
        };
        let (width, height) = (image.width(), image.height());
        if width > 0 && height > width && height % width == 0 {
            image = image.crop_imm(0, 0, width, width);
        }
        let image = image
            .resize(40, 40, image::imageops::FilterType::Nearest)
            .into_rgba8();
        return Some(Icon {
            width: image.width() as usize,
            height: image.height() as usize,
            rgba: image.into_raw(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn follows_model_texture_into_another_mod_jar() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::create_dir(root.join("mods"))?;
        let mut zip = zip::ZipWriter::new(File::create(root.join("mods/example.jar"))?);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("assets/demo/models/item/hammer.json", options)?;
        zip.write_all(br#"{"textures":{"0":"palette:item/blue_hammer"}}"#)?;
        zip.start_file("data/demo/recipe/hammer.json", options)?;
        zip.write_all(br#"{"type":"minecraft:crafting_shapeless"}"#)?;
        zip.finish()?;
        let mut zip = zip::ZipWriter::new(File::create(root.join("mods/palette.jar"))?);
        zip.start_file("assets/palette/textures/item/blue_hammer.png", options)?;
        use image::ImageEncoder;
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(&[3, 7, 229, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        zip.write_all(&bytes)?;
        zip.finish()?;
        let index = crate::registry::build(
            root,
            None,
            None,
            &["mods/example.jar".into(), "mods/palette.jar".into()],
        );
        let source = Source {
            game: root.into(),
            client: None,
            asset_sources: index.asset_sources,
        };
        let icons = source.icons(vec![
            ("demo:hammer".into(), "mods/example.jar".into()),
            ("demo:missing".into(), "mods/example.jar".into()),
        ]);
        assert_eq!(&icons[0].1.as_ref().unwrap().rgba[..4], &[3, 7, 229, 255]);
        assert!(icons[1].1.is_none());
        assert!(
            source
                .recipe("mods/example.jar", "demo:hammer")?
                .contains("minecraft:crafting_shapeless")
        );
        Ok(())
    }
}
