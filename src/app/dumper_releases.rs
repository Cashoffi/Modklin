use crate::{
    dumper::{Error, MAX, Target, verify},
    updater,
};
use semver::Version;
use serde::Deserialize;
use std::io::{Read, Write};

pub const HOME: &str = "https://github.com/Cashoffi/Modklin-dumper/releases";
const API: &str = "https://api.github.com/repos/Cashoffi/Modklin-dumper/releases";
const SUMS: &str = "SHA256SUMS.txt";

#[derive(Deserialize)]
pub struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}

#[derive(Clone, Debug)]
pub struct Build {
    pub version: Version,
    pub name: String,
    tag: String,
    size: u64,
}
impl Build {
    pub fn page(&self) -> String {
        format!("{HOME}/tag/{}", self.tag)
    }
    fn asset(&self, name: &str) -> String {
        format!("{HOME}/download/{}/{}", self.tag, name.replace('+', "%2B"))
    }
}
pub fn latest(rows: &[Release], target: &Target) -> Option<Build> {
    if target.mc.is_empty()
        || !target.mc.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        || !matches!(target.loader.as_str(), "forge" | "neoforge" | "fabric")
    {
        return None;
    }
    rows.iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let version =
                Version::parse(r.tag_name.strip_prefix(&format!("mc{}-v", target.mc))?).ok()?;
            if !version.pre.is_empty() || !version.build.is_empty() {
                return None;
            }
            let name = format!(
                "modklin-bridge-{version}+mc{}-{}.jar",
                target.mc, target.loader
            );
            let jar = r
                .assets
                .iter()
                .find(|a| a.name == name && (1..=MAX).contains(&a.size))?;
            r.assets
                .iter()
                .find(|a| a.name == SUMS && (1..=65536).contains(&a.size))?;
            Some(Build {
                version,
                name,
                tag: r.tag_name.clone(),
                size: jar.size,
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version))
}

fn network(e: ureq::Error) -> Error {
    match e {
        ureq::Error::StatusCode(403 | 429) => Error::Rate,
        ureq::Error::StatusCode(_) => Error::Github,
        _ => Error::Offline,
    }
}
pub fn fetch() -> Result<Vec<Release>, Error> {
    let mut all = vec![];
    for page in 1..=50 {
        let mut body =
            updater::get(&format!("{API}?per_page=100&page={page}"), 18).map_err(network)?;
        let rows: Vec<Release> = body
            .with_config()
            .limit(8 * 1024 * 1024)
            .read_json()
            .map_err(|_| Error::Github)?;
        let done = rows.len() < 100;
        all.extend(rows);
        if done {
            return Ok(all);
        }
    }
    Err(Error::Github)
}
pub fn download(
    target: &Target,
    b: &Build,
    mut progress: impl FnMut(f32),
) -> Result<(tempfile::NamedTempFile, String), Error> {
    let mut tmp = tempfile::NamedTempFile::new()?;
    let mut body = updater::get(&b.asset(&b.name), 60).map_err(network)?;
    let mut reader = body.as_reader();
    let mut buf = [0; 32768];
    let mut total = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|_| Error::Offline)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > b.size {
            return Err(Error::Invalid);
        }
        tmp.write_all(&buf[..n])?;
        progress(total as f32 / b.size as f32);
    }
    if total != b.size {
        return Err(Error::Invalid);
    }
    let sums = updater::get(&b.asset(SUMS), 18)
        .map_err(network)?
        .with_config()
        .limit(65536)
        .read_to_string()
        .map_err(|_| Error::Github)?;
    progress(-1.);
    verify(tmp.path(), target, b, &sums)?;
    Ok((tmp, sums))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dumper::{Dump, change, dump, scan};
    use std::{fs, path::Path};

    const PAIRS: [(&str, &str); 11] = [
        ("1.12.2", "forge"),
        ("1.16.5", "forge"),
        ("1.16.5", "fabric"),
        ("1.18.2", "forge"),
        ("1.18.2", "fabric"),
        ("1.19.2", "forge"),
        ("1.19.2", "fabric"),
        ("1.20.1", "forge"),
        ("1.20.1", "fabric"),
        ("1.21.1", "fabric"),
        ("1.21.1", "neoforge"),
    ];
    fn fixture(mc: &str, loader: &str, v: &str) -> Release {
        Release {
            tag_name: format!("mc{mc}-v{v}"),
            draft: false,
            prerelease: false,
            assets: vec![
                Asset {
                    name: format!("modklin-bridge-{v}+mc{mc}-{loader}.jar"),
                    size: 100,
                },
                Asset {
                    name: SUMS.into(),
                    size: 100,
                },
            ],
        }
    }
    #[test]
    fn dumper_matrix() {
        let rows: Vec<_> = PAIRS.iter().map(|(m, l)| fixture(m, l, "0.1.0")).collect();
        for (m, l) in PAIRS {
            let mut t = Target {
                mc: m.into(),
                loader: l.into(),
                game: Default::default(),
            };
            assert_eq!(
                latest(&rows, &t).unwrap().name,
                format!("modklin-bridge-0.1.0+mc{m}-{l}.jar")
            );
            t.mc = "1.17.1".into();
            assert!(latest(&rows, &t).is_none());
        }
        assert_eq!(network(ureq::Error::StatusCode(429)), Error::Rate);
        assert_eq!(
            network(ureq::Error::Io(std::io::ErrorKind::NotConnected.into())),
            Error::Offline
        );
    }
    #[test]
    #[ignore = "Live public GitHub releases, no game instance"]
    fn dumper_live() {
        let rows = fetch().unwrap();
        for (m, l) in PAIRS {
            let instance = tempfile::tempdir().unwrap();
            let game = instance.path().join("minecraft");
            fs::create_dir(&game).unwrap();
            let uid = match l {
                "forge" => "net.minecraftforge",
                "fabric" => "net.fabricmc.fabric-loader",
                _ => "net.neoforged",
            };
            fs::write(instance.path().join("mmc-pack.json"),serde_json::json!({"components":[{"uid":"net.minecraft","version":m},{"uid":uid,"version":"1"}]}).to_string()).unwrap();
            let t = Target {
                mc: m.into(),
                loader: l.into(),
                game,
            };
            let b = latest(&rows, &t).unwrap();
            println!("{}", b.name);
            let (tmp, sums) = download(&t, &b, |_| {}).unwrap();
            change(&t, None, Some((&b, tmp.path(), &sums))).unwrap();
            let installed = scan(&t).unwrap().unwrap();
            assert!(installed.compatible);
            assert_eq!(installed.version, b.version);
            let project = crate::project::open(instance.path().into()).unwrap();
            assert_eq!(project.files.len(), 1);
            assert_eq!(project.prism_game.as_ref(), Some(&t.game));
            change(&t, Some(&installed), None).unwrap();
            assert!(scan(&t).unwrap().is_none());
        }
    }
    fn fake(path: &Path, v: &str) -> String {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let opt = zip::write::SimpleFileOptions::default();
        z.start_file("fabric.mod.json", opt).unwrap();
        write!(
            z,
            "{}",
            serde_json::json!({"id":"modklin_bridge","version":v,"depends":{"minecraft":"1.20.1"}})
        )
        .unwrap();
        z.start_file("Bridge.class", opt).unwrap();
        z.write_all(&[0xca, 0xfe, 0xba, 0xbe]).unwrap();
        z.finish().unwrap();
        sha(path)
    }
    fn sha(path: &Path) -> String {
        ring::digest::digest(&ring::digest::SHA256, &fs::read(path).unwrap())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
    #[test]
    fn dumper_transaction() {
        let game = tempfile::tempdir().unwrap();
        let t = Target {
            mc: "1.20.1".into(),
            loader: "fabric".into(),
            game: game.path().into(),
        };
        let release = |v| fixture(&t.mc, &t.loader, v);
        let a = latest(&[release("0.1.0")], &t).unwrap();
        let mut draft = release("1.0.0");
        draft.draft = true;
        let b = latest(
            &[
                draft,
                release("0.10.0"),
                release("0.2.0"),
                release("2.0.0-beta"),
            ],
            &t,
        )
        .unwrap();
        assert_eq!(b.version, Version::new(0, 10, 0));
        let path = t.game.join("temp");
        fs::write(&path, "bad").unwrap();
        let sums = |s: String, b: &Build| format!("{s}  {}", b.name);
        assert_eq!(
            verify(&path, &t, &a, &sums(sha(&path), &a)),
            Err(Error::Invalid)
        );
        let hash = fake(&path, "0.1.0");
        assert_eq!(
            verify(&path, &t, &a, &sums("0".repeat(64), &a)),
            Err(Error::Hash)
        );
        change(&t, None, Some((&a, &path, &sums(hash, &a)))).unwrap();
        let manual = t.game.join("mods/manual.jar");
        fs::rename(t.game.join("mods").join(&a.name), &manual).unwrap();
        let old = scan(&t).unwrap().unwrap();
        for other in [
            Target {
                mc: "1.19.2".into(),
                ..t.clone()
            },
            Target {
                loader: "forge".into(),
                ..t.clone()
            },
        ] {
            assert!(!scan(&other).unwrap().unwrap().compatible)
        }
        let duplicate = t.game.join("mods/copy.jar");
        fs::copy(&manual, &duplicate).unwrap();
        assert_eq!(scan(&t), Err(Error::Conflict));
        assert!(change(&t, Some(&old), None).is_err());
        fs::remove_file(duplicate).unwrap();
        let hash = fake(&path, "0.10.0");
        let valid = sums(hash, &b);
        assert!(change(&t, None, Some((&b, &path, &valid))).is_err());
        assert!(change(&t, Some(&old), Some((&b, &t.game.join("gone"), &valid))).is_err());
        assert_eq!(
            change(&t, Some(&old), Some((&b, &path, "bad"))),
            Err(Error::Hash)
        );
        assert_eq!(scan(&t).unwrap().as_ref(), Some(&old));
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _lock = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&manual)
                .unwrap();
            assert_eq!(
                change(&t, Some(&old), Some((&b, &path, &valid))),
                Err(Error::Io)
            );
            assert_eq!(scan(&t).unwrap().as_ref(), Some(&old));
        }
        change(&t, Some(&old), Some((&b, &path, &valid))).unwrap();
        let new = scan(&t).unwrap().unwrap();
        assert_eq!(new.version, b.version);
        assert!(change(&t, Some(&old), None).is_err());
        change(&t, Some(&new), None).unwrap();
        assert!(scan(&t).unwrap().is_none());
        assert_eq!(dump(&t), Dump::Missing);
        let root = t.game.join(".modklin/dump");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("meta.json"), r#"{"schema_version":2}"#).unwrap();
        assert_eq!(dump(&t), Dump::Present);
        fs::write(
            root.join("manifest.json"),
            r#"{"bridge_schema_version":1,"mc_version":"1.21.1"}"#,
        )
        .unwrap();
        assert_eq!(dump(&t), Dump::Refresh);
    }
}
