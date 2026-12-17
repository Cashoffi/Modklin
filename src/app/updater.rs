use ring::digest::{Context, SHA256};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

const API: &str = "https://api.github.com/repos/Cashoffi/Modklin/releases/latest";
pub const RELEASES: &str = "https://github.com/Cashoffi/Modklin/releases";
const ASSET: &str = "Modklin-windows-x86_64.exe";
const MAX_SIZE: u64 = 128 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}
#[derive(Debug)]
pub struct Update {
    pub version: Version,
    size: u64,
    sha256: String,
}

fn select(release: Release, current: &Version) -> Result<Option<Update>, ()> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let tag = release.tag_name.strip_prefix('v').ok_or(())?;
    let version = Version::parse(tag).map_err(|_| ())?;
    if !version.pre.is_empty() || !version.build.is_empty() || version <= *current {
        return Ok(None);
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == ASSET)
        .ok_or(())?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or(())?;
    if !(1..=MAX_SIZE).contains(&asset.size)
        || sha256.len() != 64
        || !sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(());
    }
    Ok(Some(Update {
        version,
        size: asset.size,
        sha256: sha256.to_ascii_lowercase(),
    }))
}

pub(crate) fn get(url: &str, seconds: u64) -> Result<ureq::Body, ureq::Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(concat!("Modklin/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .max_redirects(4)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into();
    Ok(agent.get(url).call()?.into_body())
}

pub fn check() -> Result<Option<Update>, ()> {
    let mut body = get(API, 15).map_err(|_| ())?;
    let release = body
        .with_config()
        .limit(1024 * 1024)
        .read_json()
        .map_err(|_| ())?;
    select(
        release,
        &Version::parse(env!("CARGO_PKG_VERSION")).map_err(|_| ())?,
    )
}

pub fn install(update: Update) -> Result<(), ()> {
    if !cfg!(all(windows, target_arch = "x86_64", not(debug_assertions))) {
        return Err(());
    }
    let exe = std::env::current_exe().map_err(|_| ())?;
    // Never use an arbitrary download URL supplied in release metadata.
    let url = format!("{RELEASES}/download/v{}/{ASSET}", update.version);
    let mut body = get(&url, 180).map_err(|_| ())?;
    replace(&exe, &update, body.as_reader())
}

fn replace(exe: &Path, update: &Update, input: impl Read) -> Result<(), ()> {
    let dir = exe.parent().ok_or(())?;
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| ())?;
    let mut hash = Context::new(&SHA256);
    let mut reader = input.take(update.size + 1);
    let mut buf = [0; 65536];
    let mut size = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|_| ())?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hash.update(&buf[..n]);
        temp.write_all(&buf[..n]).map_err(|_| ())?;
    }
    let digest: String = hash
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if size != update.size || digest != update.sha256 {
        return Err(());
    }
    temp.as_file().sync_all().map_err(|_| ())?;
    let staged = temp.into_temp_path();
    // Windows allows a running image to be renamed. Keep the old binary
    // in a unique sibling directory even if the second rename fails.
    let backup_dir = tempfile::Builder::new()
        .prefix("Modklin-backup-")
        .tempdir_in(dir)
        .map_err(|_| ())?;
    let backup = backup_dir.path().join(exe.file_name().ok_or(())?);
    fs::rename(exe, &backup).map_err(|_| ())?;
    let _ = backup_dir.keep();
    if staged.persist_noclobber(exe).is_err() {
        if !exe.exists() {
            let _ = fs::rename(backup, exe);
        }
        return Err(());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn stable_release_only() {
        let current = Version::new(0, 9, 0);
        let mut r = json!({"tag_name":"v0.10.0","draft":false,"prerelease":false,
          "assets":[{"name":ASSET,"digest":format!("sha256:{}","a".repeat(64)),"size":42}]});
        let pick =
            |r: &serde_json::Value| select(serde_json::from_value(r.clone()).unwrap(), &current);
        assert_eq!(pick(&r).unwrap().unwrap().version, Version::new(0, 10, 0));
        for tag in ["v0.8.0", "v0.9.0", "v0.10.0-rc.1"] {
            r["tag_name"] = json!(tag);
            assert!(pick(&r).unwrap().is_none());
        }
        r["tag_name"] = json!("v1.0.0");
        for key in ["draft", "prerelease"] {
            r[key] = json!(true);
            assert!(pick(&r).unwrap().is_none());
            r[key] = json!(false);
        }
        r["assets"][0]["digest"] = json!(null);
        assert!(pick(&r).is_err());
    }
    #[test]
    fn verify_before_replacing() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Modklin.exe");
        fs::write(&exe, b"old").unwrap();
        let update = Update {
            version: Version::new(1, 0, 0),
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        for bytes in ["bad", "ab", "abcd"] {
            assert!(replace(&exe, &update, bytes.as_bytes()).is_err());
            assert_eq!(fs::read(&exe).unwrap(), b"old");
        }
        replace(&exe, &update, &b"abc"[..]).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"abc");
        let backup = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|e| e.path().is_dir())
            .unwrap();
        assert_eq!(fs::read(backup.path().join("Modklin.exe")).unwrap(), b"old");
    }
}
