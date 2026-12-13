use crate::{config_files::regular, mc_model_renderer::SIZE, recipe_assets::Source};
use image::{ImageEncoder, RgbaImage};
use std::collections::{BTreeSet, hash_map::DefaultHasher};
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

const FORMAT_VERSION: &str = "v1";
const MAX_CACHE_PNG: u64 = 64 * 1024;
const MAX_LOCAL_ASSETS: usize = 8_192;
const MAX_LOCAL_DEPTH: usize = 24;

pub(crate) struct IconCache(PathBuf);

impl IconCache {
    pub fn for_source(source: &Source) -> Option<Self> {
        #[cfg(test)]
        {
            let _ = source;
            None
        }
        #[cfg(not(test))]
        {
            let root = PathBuf::from(std::env::var_os(if cfg!(windows) {
                "LOCALAPPDATA"
            } else {
                "XDG_CACHE_HOME"
            })?)
            .join("Modklin")
            .join("cache")
            .join("minecraft-icons");
            Self::at(&root, source)
        }
    }

    fn at(root: &Path, source: &Source) -> Option<Self> {
        let mut hash = DefaultHasher::new();
        source.game.hash(&mut hash);
        if let Some(client) = &source.client {
            fingerprint_file(client, &mut hash);
        }
        let archives: BTreeSet<_> = source
            .asset_sources
            .values()
            .flatten()
            .filter(|name| name.starts_with("mods/"))
            .map(|name| crate::registry::asset_archive_path(name))
            .collect();
        for archive in archives {
            fingerprint_file(&source.game.join(archive), &mut hash);
        }
        for (namespace, providers) in source.asset_sources.iter() {
            (namespace, providers).hash(&mut hash);
        }
        let kubejs = source.game.join("kubejs");
        if kubejs
            .symlink_metadata()
            .is_ok_and(|metadata| !regular(&metadata) || !metadata.is_dir())
        {
            return None;
        }
        let local = kubejs.join("assets");
        if let Ok(metadata) = local.symlink_metadata() {
            if !regular(&metadata) || !metadata.is_dir() {
                return None;
            }
            fingerprint_tree(&local, &mut hash)?;
        }
        let folder = root
            .join(FORMAT_VERSION)
            .join(format!("{:016x}", hash.finish()));
        fs::create_dir_all(&folder).ok()?;
        Some(Self(folder))
    }

    fn path(&self, id: &str, preferred: &str) -> PathBuf {
        let mut hash = DefaultHasher::new();
        (id, preferred).hash(&mut hash);
        self.0.join(format!("{:016x}.png", hash.finish()))
    }

    pub fn get(&self, id: &str, preferred: &str) -> Option<RgbaImage> {
        let path = self.path(id, preferred);
        let metadata = path.symlink_metadata().ok()?;
        if !regular(&metadata) || !metadata.is_file() || metadata.len() > MAX_CACHE_PNG {
            return None;
        }
        let mut bytes = Vec::new();
        File::open(path)
            .ok()?
            .take(MAX_CACHE_PNG + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_CACHE_PNG {
            return None;
        }
        let mut reader =
            image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(SIZE);
        limits.max_image_height = Some(SIZE);
        limits.max_alloc = Some(256 * 1024);
        reader.limits(limits);
        let image = reader.decode().ok()?.into_rgba8();
        (image.dimensions() == (SIZE, SIZE)).then_some(image)
    }

    pub fn put(&self, id: &str, preferred: &str, image: &RgbaImage) {
        let Ok(mut temp) = tempfile::NamedTempFile::new_in(&self.0) else {
            return;
        };
        if image::codecs::png::PngEncoder::new(temp.as_file_mut())
            .write_image(image.as_raw(), SIZE, SIZE, image::ExtendedColorType::Rgba8)
            .is_ok()
        {
            let _ = temp.persist(self.path(id, preferred));
        }
    }
}

fn fingerprint_file(path: &Path, hash: &mut DefaultHasher) {
    path.hash(hash);
    if let Ok(metadata) = path.symlink_metadata() {
        metadata.len().hash(hash);
        metadata.modified().ok().hash(hash);
    }
}

fn fingerprint_tree(root: &Path, hash: &mut DefaultHasher) -> Option<()> {
    let mut pending = vec![(root.to_owned(), 0)];
    let mut paths = Vec::new();
    let mut visited = 0;
    while let Some((folder, depth)) = pending.pop() {
        for entry in fs::read_dir(folder).ok()? {
            let entry = entry.ok()?;
            visited += 1;
            if visited > MAX_LOCAL_ASSETS {
                return None;
            }
            let path = entry.path();
            let metadata = path.symlink_metadata().ok()?;
            if !regular(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                if depth >= MAX_LOCAL_DEPTH {
                    return None;
                }
                pending.push((path.clone(), depth + 1));
            }
            paths.push((path, metadata.len(), metadata.modified().ok()));
        }
    }
    paths.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    paths.hash(hash);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, sync::Arc};

    #[test]
    fn cache_round_trips_and_invalidates_changed_assets() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let game = directory.path().join("instance");
        let cache_dir = directory.path().join("cache");
        fs::create_dir_all(game.join("mods"))?;
        let jar = game.join("mods/blocks.jar");
        fs::write(&jar, "original")?;
        let source = Source {
            game,
            client: None,
            asset_sources: Arc::new(BTreeMap::from([(
                "example".into(),
                vec![Arc::from("mods/blocks.jar")],
            )])),
        };
        let image = RgbaImage::from_pixel(SIZE, SIZE, image::Rgba([1, 23, 45, 255]));
        let cold = IconCache::at(&cache_dir, &source).unwrap();
        cold.put("example:block", "mods/blocks.jar", &image);
        let warm = IconCache::at(&cache_dir, &source).unwrap();
        assert_eq!(warm.get("example:block", "mods/blocks.jar"), Some(image));
        assert!(warm.get("example:block", "mods/other.jar").is_none());
        fs::write(&jar, "new texture content")?;
        let changed = IconCache::at(&cache_dir, &source).unwrap();
        assert!(changed.get("example:block", "mods/blocks.jar").is_none());
        Ok(())
    }
}
