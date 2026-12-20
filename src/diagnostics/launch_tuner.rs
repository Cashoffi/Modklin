use crate::project::Project;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Audit {
    pub jars: usize,
    pub hd: usize,
    pub shaders: usize,
    pub heavy: BTreeSet<String>,
    pub opt: BTreeSet<String>,
    pub missing: Vec<&'static str>,
}
const HEAVY: &str = "create mekanism appliedenergistics2 ae2 gregtech gtceu iceandfire alexscaves terralith tectonic minecolonies immersiveengineering thermal thermal_foundation ars_nouveau ad_astra botania twilightforest biomesoplenty alexsmobs";
const OPT: &str = "sodium embeddium rubidium lithium canary radium ferritecore modernfix immediatelyfast entityculling c2me noisium badoptimizations moreculling iris oculus";
fn version(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.split('.');
    let nums = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next().unwrap_or("0").parse().ok()?,
    );
    parts.next().is_none().then_some(nums)
}
pub fn java(v: &str) -> Option<u32> {
    match version(v)? {
        (1, 0..=15, _) | (1, 16, 0..=5) => Some(8),
        (1, 17..=19, _) | (1, 20, 0..=4) => Some(17),
        (1, 20, 5..) | (1, 21, 0..=11) => Some(21),
        x if x >= (26, 1, 0) => Some(25),
        _ => None,
    }
}
impl Audit {
    fn has(&self, group: &str) -> bool {
        group.split_whitespace().any(|id| self.opt.contains(id))
    }
    pub fn scan(p: &Project, folders: (usize, usize)) -> Self {
        let mut a = Self::default();
        (a.hd, a.shaders) = folders;
        for f in &p.files {
            let path = f.path.to_lowercase();
            if f.enabled == Some(false) || path.ends_with(".disabled") {
                continue;
            }
            let Some((folder, name)) = path.split_once('/') else {
                continue;
            };
            if name.contains('/') {
                continue;
            }
            match folder {
                "shaderpacks" => a.shaders += 1,
                "resourcepacks" => a.hd += usize::from(hd(name, f.bytes)),
                "mods" if name.ends_with(".jar") => {
                    a.jars += 1;
                    for (list, set) in [(HEAVY, &mut a.heavy), (OPT, &mut a.opt)] {
                        for id in list.split_whitespace() {
                            if f.mods.iter().any(|m| m.id == id)
                                || (f.mods.is_empty()
                                    && name.strip_prefix(id).is_some_and(|tail| {
                                        tail == ".jar" || tail.starts_with(['-', '_', '.'])
                                    }))
                            {
                                set.insert(id.to_owned());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let loader = p.loader.as_deref().unwrap_or_default().to_lowercase();
        let mc = p.minecraft.as_deref().and_then(version);
        let forge = loader.starts_with("forge");
        let legacy = matches!(mc, Some((1, 18, 2) | (1, 19, 2) | (1, 20, 1)));
        let modern = mc == Some((1, 21, 1));
        if (loader.starts_with("fabric") && (legacy || modern))
            || (forge && legacy)
            || (loader.starts_with("neoforge") && modern)
        {
            for (group, suggestion) in [
                (
                    "sodium rubidium embeddium",
                    if forge { "embeddium" } else { "sodium" },
                ),
                (
                    "lithium radium canary",
                    if forge { "canary" } else { "lithium" },
                ),
                ("ferritecore", "ferritecore"),
                ("modernfix", "modernfix"),
                ("entityculling", "entityculling"),
                ("iris oculus", if forge { "oculus" } else { "iris" }),
            ] {
                if !a.has(group) && (group != "iris oculus" || a.shaders > 0) {
                    a.missing.push(suggestion)
                }
            }
        }
        a
    }
    // Estimated working set, independent of the additional headroom on larger PCs.
    fn working_set(&self, shader: bool) -> u32 {
        2048 + self.jars.min(10000) as u32 * 16
            + self.heavy.len() as u32 * 256
            + self.hd.min(4) as u32 * 512
            + u32::from(shader) * 1024
    }
    pub fn memory(&self, ram: u32, shader: bool) -> (u32, u32) {
        let cap = (ram * 7 / 10).min(ram.saturating_sub(4096)) / 256 * 256;
        let mut target = self.working_set(shader);
        // Windows reports usable RAM, which is often slightly below the installed size.
        if ram >= 15 * 1024 && self.jars >= 100 {
            let headroom = if self.jars >= 150 { 2048 } else { 1536 };
            target = (target + headroom + u32::from(self.has("c2me")) * 1024).max(6144);
        }
        (target.next_multiple_of(512).min(12288), cap)
    }
}
fn hd(name: &str, size: u64) -> bool {
    [
        "64x", "128x", "256x", "512x", "1024x", "x64", "x128", "x256", "x512", "x1024",
    ]
    .iter()
    .any(|s| name.contains(s))
        || size >= 128 * 1024 * 1024
}
pub fn initial_heap(max: u32) -> u32 {
    if max <= 6144 { max } else { 4096 }
}

pub fn flags(mode: usize, j: u32, max: u32) -> Option<&'static str> {
    match mode {
        0 if j >= 17 => Some(concat!(
            "-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=100 ",
            "-XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC -XX:G1NewSizePercent=20 ",
            "-XX:G1MaxNewSizePercent=40 -XX:G1HeapRegionSize=32M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5"
        )),
        0 => Some("-XX:+UseG1GC -XX:MaxGCPauseMillis=100 -XX:+ParallelRefProcEnabled"),
        1 if max >= 8192 && j >= 21 => Some(if j < 23 {
            "-XX:+UseZGC -XX:+ZGenerational"
        } else {
            "-XX:+UseZGC"
        }),
        2 => Some("-XX:+UseG1GC"),
        _ => None,
    }
}
#[derive(Clone, Default)]
pub struct Pc {
    pub cpu: String,
    pub gpu: String,
    pub cores: u32,
    pub threads: u32,
    pub base: u32,
    pub ram: u32,
    pub free: u32,
    pub vram: u32,
    pub disk: usize,
    c: Option<usize>,
    g: Option<usize>,
}
#[cfg(test)]
pub fn test_pc() -> Pc {
    Pc {
        cpu: "AMD Ryzen 5 5600".into(),
        gpu: "NVIDIA GeForce RTX 3060".into(),
        cores: 6,
        threads: 12,
        base: 3500,
        ram: 16320,
        free: 8192,
        vram: 12288,
        c: Some(2),
        g: Some(2),
        disk: 1,
    }
}
pub struct Estimate {
    pub low: u32,
    pub high: u32,
    pub limit: usize,
    pub load: f32,
}
pub fn excessive_heap(max: u32, mode: usize) -> bool {
    max > 12288 && mode != 1
}

pub fn low_vram(vram: u32, quality: usize) -> bool {
    vram > 0 && vram < [6144, 6144, 8192][quality]
}

impl Audit {
    // Approximate throughput ceilings at 12 chunks, uncapped. Slowest subsystem limits each phase.
    pub fn fps(&self, pc: &Pc, res: usize, quality: usize, max: u32) -> Option<[Estimate; 4]> {
        if max < 1024 {
            return None;
        }
        let gain = |ids: &str, x: f32| if self.has(ids) { x } else { 1. };
        let weight = self.jars as f32 / 500.;
        let heavy = self.heavy.len() as f32;
        let single = [75., 150., 330., 445.][pc.c?]
            * gain("lithium canary radium", 1.17)
            * gain("immediatelyfast badoptimizations", 1.07);
        let workers = if pc.cores > 0 {
            pc.cores as f32 + pc.threads.saturating_sub(pc.cores) as f32 * 0.4
        } else {
            pc.threads as f32 * 0.7
        };
        let parallel = single
            * (workers.clamp(1.4, 14.) / 5.6).sqrt()
            * [0.85, 1., 0.62][pc.disk]
            * gain("c2me", 1.25)
            * gain("noisium", 1.1);
        let pixels = [1., 1.78, 4.][res];
        let graphics = [50., 140., 310., 490.][pc.g?] * gain("sodium embeddium rubidium", 1.45)
            / f32::sqrt(pixels);
        let heap = max as f32 * gain("modernfix", 1.08) * gain("ferritecore", 1.12);
        let machines = [
            "create",
            "mekanism",
            "ae2",
            "appliedenergistics2",
            "gregtech",
            "gtceu",
        ]
        .iter()
        .filter(|&&id| self.heavy.contains(id))
        .count() as f32;
        // The shader scenario uses the same base as stage two, so quality can be compared directly.
        Some(std::array::from_fn(|i| {
            let shaders = i == 3;
            let (shader_rate, extra_vram) = if shaders {
                [(0.56, 2048.), (0.32, 4096.), (0.17, 6144.)][quality]
            } else {
                (1., 0.)
            };
            let required = pixels * 1024. + self.hd as f32 * 600. + extra_vram;
            let vram = if pc.vram == 0 {
                1.
            } else {
                (pc.vram as f32 / required).clamp(0.35, 1.)
            };
            let budget = heap / self.working_set(shaders) as f32;
            let entities = if i == 2 {
                gain("entityculling", 1.17)
            } else {
                1.
            };
            let limits = [
                single * entities
                    / (1.
                        + weight
                        + heavy * [0.025, 0.04, 0.1, 0.04][i]
                        + [0., 0.15, 1.25 + machines * 0.24, 0.15][i]),
                parallel * [0.71, 1.3, 2., 1.3][i] / (1. + weight + heavy * 0.04),
                graphics * vram * shader_rate * entities * gain("moreculling", 1.08)
                    / (1. + weight * 0.55 + [0., 0.12, 0.48, 0.12][i]),
                260. * budget.min(1.4).powi(3) / [1., 1.12, 1.45, 1.12][i],
            ];
            let (limit, &mid) = limits
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            Estimate {
                low: (mid * 0.68).max(1.) as u32,
                high: (mid * 1.23).max(2.) as u32,
                limit,
                load: (60. / mid).min(1.),
            }
        }))
    }
}
fn small(path: &Path) -> io::Result<String> {
    let mut s = String::new();
    fs::File::open(path)?.take(1048577).read_to_string(&mut s)?;
    if s.len() > 1048576 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(s)
}
fn key(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.trim_start_matches('\u{feff}').trim().split_once('=')?;
    Some((k.trim(), v.trim()))
}
// QSettings stores root keys under [General]. Legacy files can be flat.
fn section(line: &str) -> Option<&str> {
    line.trim()
        .strip_prefix('[')?
        .strip_suffix(']')
        .map(str::trim)
}

fn get<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    let mut root = true;
    for line in s.trim_start_matches('\u{feff}').lines() {
        if let Some(name) = section(line) {
            root = name.eq_ignore_ascii_case("General");
        } else if root
            && let Some((name, value)) = key(line)
            && name == k
        {
            return Some(value);
        }
    }
    None
}
pub struct Config {
    path: PathBuf,
    raw: String,
}
pub type Changes = Vec<(&'static str, String)>;
pub fn changes(max: u32, args: &str, path: Option<&str>) -> Changes {
    let mut v = vec![
        ("OverrideMemory", "true".into()),
        ("MinMemAlloc", initial_heap(max).to_string()),
        ("MaxMemAlloc", max.to_string()),
        ("OverrideJavaArgs", "true".into()),
        ("JvmArgs", args.into()),
    ];
    if let Some(p) = path {
        v.extend([
            ("OverrideJavaLocation", "true".into()),
            ("JavaPath", p.replace('\\', "/")),
        ]);
    }
    v
}
impl Config {
    pub(super) fn load(root: &Path) -> Option<Self> {
        let path = root.join("instance.cfg");
        Some(Self {
            raw: small(&path).ok()?,
            path,
        })
    }
    pub fn old(&self, k: &str) -> &str {
        get(&self.raw, k).unwrap_or("—")
    }
    fn render(&self, changes: &Changes) -> io::Result<String> {
        let bom = self.raw.starts_with('\u{feff}');
        let eol = if self.raw.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut out = if bom { "\u{feff}" } else { "" }.to_owned();
        let mut seen = BTreeSet::new();
        let start = out.len();
        let mut root = true;
        let mut general = false;
        let mut insert_at = start;
        let mut has_sections = false;
        for line in self
            .raw
            .trim_start_matches('\u{feff}')
            .split_inclusive('\n')
        {
            if let Some(name) = section(line) {
                has_sections = true;
                root = name.eq_ignore_ascii_case("General");
                if root && std::mem::replace(&mut general, true) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            if root
                && let Some((name, _)) = key(line)
                && let Some((k, v)) = changes.iter().find(|p| p.0 == name)
            {
                if !seen.insert(*k) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                out.push_str(&format!(
                    "{k}={v}{}",
                    &line[line.trim_end_matches(['\r', '\n']).len()..]
                ));
            } else {
                out.push_str(line)
            }
            if root {
                insert_at = out.len();
            }
        }
        let mut additions = String::new();
        if has_sections && !general {
            insert_at = start;
            additions.push_str(&format!("[General]{eol}"));
        } else if insert_at > start
            && !out[..insert_at].ends_with('\n')
            && changes.iter().any(|(k, _)| !seen.contains(k))
        {
            additions.push_str(eol);
        }
        for (k, v) in changes {
            if v.contains(['\r', '\n']) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if !seen.contains(k) {
                additions.push_str(&format!("{k}={v}{eol}"));
            }
        }
        out.insert_str(insert_at, &additions);
        Ok(out)
    }
    pub fn save(&mut self, values: &Changes) -> io::Result<()> {
        let next = self.render(values)?;
        let dir = self.path.parent().unwrap();
        let replace = |path: &Path, s: &str| -> io::Result<()> {
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            temp.write_all(s.as_bytes())?;
            temp.as_file().sync_all()?;
            temp.persist(path)?;
            Ok(())
        };
        if self.path.is_symlink() || small(&self.path)? != self.raw {
            return Err(io::ErrorKind::InvalidData.into());
        }
        replace(&dir.join("instance.cfg.bak"), &self.raw)?;
        if small(&self.path)? != self.raw {
            return Err(io::ErrorKind::InvalidData.into());
        }
        replace(&self.path, &next)?;
        if small(&self.path)? != next {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.raw = next;
        Ok(())
    }
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Jvm {
    pub path: String,
    pub version: String,
    pub major: u32,
}
fn runtime(path: &Path) -> Option<Jvm> {
    if !path.is_file() {
        return None;
    }
    let release = small(&path.parent()?.parent()?.join("release")).ok()?;
    let v = get(&release, "JAVA_VERSION")?.trim_matches('"');
    let major = v
        .strip_prefix("1.")
        .unwrap_or(v)
        .split(['.', '-', '_', '+'])
        .next()?
        .parse()
        .ok()?;
    Some(Jvm {
        major,
        version: v.to_owned(),
        path: path.to_str()?.to_owned(),
    })
}
#[derive(Default)]
pub struct Report {
    pub folders: (usize, usize),
    pub pc: Pc,
    pub cfg: Option<Config>,
    pub current: Option<Jvm>,
    pub unresolved: Option<String>,
    pub jvms: Vec<Jvm>,
    pub prism: bool,
}
pub fn probe(source: PathBuf, game: Option<PathBuf>) -> Report {
    use std::env;
    let root = game.as_deref().and_then(Path::parent);
    let cfg = root.and_then(Config::load);
    let mut bins = Vec::new();
    if let Some(home) = env::var_os("JAVA_HOME") {
        bins.push(PathBuf::from(home).join("bin"))
    }
    bins.extend(
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .take(128),
    );
    let env_bins = bins.len();
    let mut roots = vec![];
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(dir) = env::var_os(var) {
            let dir = PathBuf::from(dir);
            let dir = if var == "LOCALAPPDATA" {
                dir.join("Programs")
            } else {
                dir
            };
            for name in [
                "Eclipse Adoptium",
                "Adoptium",
                "Zulu",
                "BellSoft",
                "Microsoft",
                "Oracle",
                "Java",
                "OpenJDK",
            ] {
                roots.push(dir.join(name))
            }
        }
    }
    if let Some(d) = env::var_os("APPDATA") {
        roots.push(PathBuf::from(d).join("PrismLauncher/java"))
    }
    let prism = root.and_then(Path::parent).and_then(Path::parent);
    if let Some(d) = prism {
        roots.push(d.join("java"))
    }
    for dir in roots {
        for e in fs::read_dir(dir).into_iter().flatten().flatten().take(80) {
            bins.push(e.path().join("bin"));
            bins.push(e.path().join("jre/bin"));
        }
    }
    let global = prism.and_then(|d| small(&d.join("prismlauncher.cfg")).ok());
    let configured = if let Some(c) = &cfg
        && c.old("OverrideJavaLocation").eq_ignore_ascii_case("true")
    {
        get(&c.raw, "JavaPath")
    } else {
        global.as_deref().and_then(|s| get(s, "JavaPath"))
    };
    let mut jvms = Vec::new();
    let mut env_java = None;
    for (i, bin) in bins.into_iter().enumerate() {
        if let Some(j) = runtime(&bin.join("java.exe")) {
            if i < env_bins && env_java.is_none() {
                env_java = Some(j.clone())
            }
            if !jvms.contains(&j) {
                jvms.push(j)
            }
        }
    }
    let mut unresolved = None;
    let current = match configured.filter(|s| !s.is_empty()) {
        Some(path) => {
            let path = path
                .trim_matches('"')
                .replace("\\\\", "\\")
                .replace('/', "\\");
            let path = Path::new(&path);
            let resolved = if path.is_relative() {
                prism.unwrap_or(Path::new("")).join(path)
            } else {
                path.to_owned()
            };
            let ver = runtime(&resolved);
            if let Some(j) = &ver {
                if !jvms.contains(j) {
                    jvms.push(j.clone());
                }
            } else {
                unresolved = Some(resolved.display().to_string());
            }
            ver
        }
        None => env_java,
    };
    let dir = game.as_ref().unwrap_or(&source);
    let folders = |folder: &str| {
        fs::read_dir(dir.join(folder))
            .into_iter()
            .flatten()
            .take(4096)
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                e.file_type().is_ok_and(|t| t.is_dir())
                    && !name.ends_with(".disabled")
                    && (folder == "shaderpacks" || hd(&name, 0))
            })
            .count()
    };
    let pc = hardware(dir);
    Report {
        folders: (folders("resourcepacks"), folders("shaderpacks")),
        pc,
        cfg,
        current,
        unresolved,
        jvms,
        prism: root.is_some(),
    }
}
// Driver names vary in spacing and trademarks. Extract the model after its family,
// not the generation prefix or the clock speed at the end of the string.
fn model_after(name: &str, family: &str) -> Option<u32> {
    let (_, tail) = name.split_once(family)?;
    let digits = tail.trim_start_matches(|c: char| !c.is_ascii_digit());
    digits
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

fn cpu_class(name: &str) -> Option<usize> {
    let n = name
        .to_ascii_uppercase()
        .replace(['®', '™'], "")
        .replace("(TM)", "")
        .replace("(R)", "");
    if n.contains("RYZEN") {
        if n.contains("X3D") {
            return Some(3);
        }
        for tier in [3, 5, 7, 9] {
            if let Some(model) = model_after(&n, &format!("RYZEN {tier}")) {
                return Some(match model / 1000 {
                    9 | 7 if tier >= 7 => 3,
                    5..=9 => 2,
                    1..=4 => 1,
                    _ => return None,
                });
            }
        }
    }
    if let Some(tier) = model_after(&n, "CORE ULTRA") {
        return match tier {
            7 | 9 => Some(3),
            5 => Some(2),
            _ => None,
        };
    }
    for tier in [3, 5, 7, 9] {
        if let Some(model) = model_after(&n, &format!("I{tier}-")) {
            let generation = if (1000..=1199).contains(&model) {
                model / 100
            } else {
                model / 1000
            };
            return Some(match generation {
                13..=14 if tier >= 7 => 3,
                12..=14 => 2,
                10..=11 if tier >= 7 => 2,
                1..=11 => 1,
                _ => return None,
            });
        }
    }
    if ["CELERON", "PENTIUM", "ATHLON", "INTEL N100"]
        .iter()
        .any(|id| n.contains(id))
    {
        Some(0)
    } else {
        None
    }
}

fn virtual_gpu(n: &str) -> bool {
    [
        "MICROSOFT BASIC",
        "PARSEC",
        "VIRTUAL",
        "INDIRECT DISPLAY",
        "REMOTE DISPLAY",
    ]
    .iter()
    .any(|id| n.contains(id))
}
fn gpu_class(name: &str) -> Option<usize> {
    let n = name
        .to_ascii_uppercase()
        .replace("(TM)", "")
        .replace("(R)", "");
    if virtual_gpu(&n) {
        return None;
    }
    if let Some(model) = model_after(&n, "RTX") {
        let enhanced =
            n.contains(" TI") || n.contains("TI ") || n.ends_with("TI") || n.contains("SUPER");
        let tier: usize = match model {
            4070..=4099 | 5070..=5099 | 3080..=3099 => 3,
            3070 | 5060 if enhanced => 3,
            2060..=2099 | 3060..=3079 | 4060 | 5060 => 2,
            2000..=2059 | 3000..=3059 | 4000..=4059 | 5000..=5059 => 1,
            _ => return None,
        };
        return Some(
            tier.saturating_sub(usize::from(n.contains("LAPTOP") || n.contains("MOBILE"))),
        );
    }
    if let Some(model) = model_after(&n, "RX") {
        return Some(match model {
            6800..=6999 | 7800..=7999 | 9070..=9999 => 3,
            6600..=6799 | 7600..=7799 | 9060..=9069 => 2,
            400..=599 | 5000..=6599 | 7000..=7599 => 1,
            _ => return None,
        });
    }
    if let Some((_, tail)) = n.split_once("ARC") {
        let tail = tail.trim();
        if tail.starts_with(['A', 'B']) {
            return model_after(&n, "ARC").map(|model| usize::from(model >= 500) + 1);
        }
        return Some(1);
    }
    if n.contains("GTX") {
        return Some(1);
    }
    if ["UHD", "HD GRAPHICS", "IRIS", "RADEON GRAPHICS", "VEGA"]
        .iter()
        .any(|s| n.contains(s))
    {
        return Some(0);
    }
    None
}

fn adapter_rank(name: &str, mb: u32) -> (u8, u32) {
    let n = name
        .to_ascii_uppercase()
        .replace("(TM)", "")
        .replace("(R)", "");
    let discrete = [
        "GEFORCE",
        "RTX",
        "GTX",
        "QUADRO",
        "RX ",
        "RADEON PRO",
        "ARC A",
        "ARC B",
    ]
    .iter()
    .any(|s| n.contains(s));
    (
        if virtual_gpu(&n) {
            0
        } else if discrete {
            2
        } else {
            1
        },
        mb,
    )
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        path::{Component, Prefix},
        ptr,
    };
    use windows_sys::Win32::System::{
        IO::DeviceIoControl, Ioctl::*, Registry::*, SystemInformation::*,
    };

    fn read(key: &str, name: &str) -> Option<(u32, Vec<u8>)> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let (key, name) = (wide(key), wide(name));
        let mut data = vec![0u8; 4096];
        let mut size = data.len() as u32;
        let mut kind = 0;
        // SAFETY: both strings are NUL-terminated, and size bounds writes to data.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_ANY | RRF_NOEXPAND,
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != 0 {
            return None;
        }
        data.truncate(size as usize);
        Some((kind, data))
    }
    fn string(key: &str, name: &str) -> Option<String> {
        let (REG_SZ, bytes) = read(key, name)? else {
            return None;
        };
        let words = bytes
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .take_while(|&w| w != 0)
            .collect::<Vec<_>>();
        let s = String::from_utf16_lossy(&words).trim().to_owned();
        (!s.is_empty()).then_some(s)
    }
    pub(super) fn memory_mb(kind: u32, data: &[u8]) -> Option<u32> {
        let bytes = match (kind, data.len()) {
            (REG_QWORD | REG_BINARY, 8) => u64::from_le_bytes(data.try_into().ok()?),
            (REG_DWORD | REG_BINARY, 4) => u32::from_le_bytes(data.try_into().ok()?) as u64,
            _ => return None,
        };
        u32::try_from(bytes >> 20).ok().filter(|&n| n > 0)
    }
    fn adapter(index: u32) -> Option<(String, u32)> {
        let key = format!(
            r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{index:04}"
        );
        let name = string(&key, "DriverDesc")?;
        let mb = [
            ("HardwareInformation.qwMemorySize", 8),
            ("HardwareInformation.MemorySize", 4),
        ]
        .into_iter()
        .find_map(|(field, size)| {
            let (kind, bytes) = read(&key, field)?;
            if bytes.len() != size {
                return None;
            }
            memory_mb(kind, &bytes)
        })
        .unwrap_or(0);
        Some((name, mb))
    }
    fn cores() -> Option<u32> {
        let mut bytes = 0;
        // SAFETY: a null buffer with zero length requests the required byte count.
        unsafe {
            GetLogicalProcessorInformationEx(RelationProcessorCore, ptr::null_mut(), &mut bytes)
        };
        if !(8..=4_194_304).contains(&bytes) {
            return None;
        }
        let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
        // SAFETY: u64 storage is suitably aligned and covers the requested bytes.
        if unsafe {
            GetLogicalProcessorInformationEx(
                RelationProcessorCore,
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        } == 0
        {
            return None;
        }
        let mut offset = 0;
        let mut count = 0;
        while offset < bytes as usize {
            // Each variable-length record starts with a 32-bit relationship and a 32-bit byte length.
            let word = |i: usize| buffer.get(i / 2).map(|v| (v >> (32 * (i % 2))) as u32);
            let size = word(offset / 4 + 1)? as usize;
            if size < 8 || size % 4 != 0 || size > bytes as usize - offset {
                return None;
            }
            count += 1;
            offset += size;
        }
        Some(count)
    }
    fn disk(path: &Path) -> Option<usize> {
        let Component::Prefix(prefix) = path.components().next()? else {
            return None;
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return None;
        };
        let volume = fs::OpenOptions::new()
            .access_mode(0)
            .share_mode(3)
            .open(format!(r"\\.\{}:", letter as char))
            .ok()?;
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceSeekPenaltyProperty,
            QueryType: PropertyStandardQuery,
            ..Default::default()
        };
        let mut result = [0u8; size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>()];
        let mut returned = 0;
        // SAFETY: the volume remains open, both buffers live through the synchronous call.
        let ok = unsafe {
            DeviceIoControl(
                volume.as_raw_handle(),
                IOCTL_STORAGE_QUERY_PROPERTY,
                ptr::from_ref(&query).cast(),
                std::mem::size_of_val(&query) as u32,
                result.as_mut_ptr().cast(),
                result.len() as u32,
                &mut returned,
                ptr::null_mut(),
            )
        };
        let flag = std::mem::offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty);
        if ok == 0 || returned as usize <= flag {
            return None;
        }
        match result[flag] {
            0 => Some(1),
            1 => Some(2),
            _ => None,
        }
    }
    pub(super) fn populate(pc: &mut Pc, path: &Path) {
        const CPU: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        pc.cpu = string(CPU, "ProcessorNameString").unwrap_or_default();
        pc.base = read(CPU, "~MHz")
            .and_then(|(kind, b)| {
                if kind == REG_DWORD {
                    Some(u32::from_le_bytes(b.try_into().ok()?))
                } else {
                    None
                }
            })
            .unwrap_or_default();
        pc.cores = cores().unwrap_or_default();
        if let Some((name, mb)) = (0..4)
            .filter_map(adapter)
            .max_by_key(|(name, mb)| adapter_rank(name, *mb))
        {
            pc.gpu = name;
            pc.vram = mb;
        }
        pc.c = cpu_class(&pc.cpu);
        pc.g = gpu_class(&pc.gpu);
        pc.disk = disk(path).unwrap_or_default();
        let mut info = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: info is writable and dwLength matches the Win32 structure.
        if unsafe { GlobalMemoryStatusEx(&mut info) } != 0 {
            pc.ram = (info.ullTotalPhys >> 20) as u32;
            pc.free = (info.ullAvailPhys >> 20) as u32;
        }
    }
}
fn hardware(path: &Path) -> Pc {
    let mut pc = Pc {
        threads: std::thread::available_parallelism().map_or(0, |n| n.get() as u32),
        ..Default::default()
    };
    #[cfg(windows)]
    native::populate(&mut pc, path);
    pc
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn java_boundaries_and_flags() {
        for (mc, j) in [
            ("1.16.5", 8),
            ("1.17", 17),
            ("1.20.1", 17),
            ("1.21.1", 21),
            ("1.20.4", 17),
            ("1.20.5", 21),
            ("1.21.11", 21),
            ("26.1", 25),
        ] {
            assert_eq!(java(mc), Some(j))
        }
        assert_eq!(java("snapshot"), None);
        assert!(flags(1, 17, 8192).is_none());
        assert!(flags(1, 21, 7936).is_none());
        assert!(flags(1, 21, 8192).unwrap().contains("ZGenerational"));
        assert_eq!(flags(1, 25, 8192), Some("-XX:+UseZGC"));
    }
    #[test]
    fn release_version_from_synthetic_jdk() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let exe = bin.join("java.exe");
        fs::write(&exe, []).unwrap();
        for (version, j) in [("1.8.0_402", 8), ("21.0.4+7", 21)] {
            fs::write(
                dir.path().join("release"),
                format!("JAVA_VERSION=\"{version}\""),
            )
            .unwrap();
            let found = runtime(&exe).unwrap();
            assert_eq!(found.major, j);
            assert_eq!(found.version, version);
            assert_eq!(Path::new(&found.path), exe);
        }
    }
    #[test]
    fn prism_settings_stay_in_general() -> io::Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("instance.cfg");
        let ui = "[UI]\r\nJvmArgs=unrelated\r\nMaxMemAlloc=123\r\n";
        for prefix in [
            "[General]\r\nname=Test\r\n",
            "",
            "[Other]\r\nname=A\r\n[General]\r\nOverrideMemory=false\r\n",
        ] {
            let raw = format!("\u{feff}{prefix}{ui}");
            fs::write(&path, &raw)?;
            let mut cfg = Config::load(d.path()).unwrap();
            assert_eq!(cfg.old("JvmArgs"), "—");
            let patch = changes(
                4096,
                "-XX:MaxGCPauseMillis=100",
                Some("C:/Java/bin/java.exe"),
            );
            cfg.save(&patch)?;
            let saved = small(&path)?;
            assert_eq!(small(&d.path().join("instance.cfg.bak"))?, raw);
            assert!(saved.ends_with(ui));
            let general = saved
                .split_once("[General]\r\n")
                .unwrap()
                .1
                .split_once("[UI]")
                .unwrap()
                .0;
            for (key, value) in &patch {
                assert!(general.contains(&format!("{key}={value}\r\n")));
                assert_eq!(cfg.old(key), value);
            }
            assert_eq!(cfg.render(&patch)?, saved);
        }
        Ok(())
    }
    #[test]
    fn prism_backup_and_stale_preview() -> io::Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("instance.cfg");
        let raw = "\u{feff}[General]\r\nname=Пример\r\nOverrideMemory=false\r\nAccount=abc\r\nJavaPath=old\r\nJvmArgs=-Dfoo=1";
        fs::write(&path, raw)?;
        let mut cfg = Config {
            path: path.clone(),
            raw: raw.to_owned(),
        };
        let patch = changes(4096, "-XX:+UseG1GC", None);
        cfg.save(&patch)?;
        assert_eq!(small(&d.path().join("instance.cfg.bak"))?, raw);
        assert!(small(&path)?.starts_with("\u{feff}[General]\r\nname=Пример\r\nOverrideMemory=true\r\nAccount=abc\r\nJavaPath=old\r\nJvmArgs=-XX:+UseG1GC\r\n"));
        assert_eq!(cfg.old("MaxMemAlloc"), "4096");
        fs::write(&path, "external")?;
        assert!(cfg.save(&patch).is_err());
        assert_eq!(small(&path)?, "external");
        Ok(())
    }
    #[test]
    fn audit_and_performance() -> io::Result<()> {
        let d = tempfile::tempdir()?;
        for folder in ["mods", "resourcepacks", "shaderpacks"] {
            fs::create_dir(d.path().join(folder))?
        }
        for file in [
            "mods/create-1.jar",
            "mods/sodium.jar.disabled",
            "mods/modernfix.jar",
            "resourcepacks/128x.zip",
            "shaderpacks/test.zip",
        ] {
            fs::write(d.path().join(file), [])?
        }
        let mut p = crate::project::open(d.path().to_owned())?;
        p.loader = Some("NeoForge 21".into());
        p.minecraft = Some("1.21.1".into());
        let mut a = Audit::scan(&p, (0, 0));
        assert_eq!((a.jars, a.shaders, a.hd), (2, 1, 1));
        assert!(
            a.heavy.contains("create")
                && a.missing.contains(&"sodium")
                && !a.missing.contains(&"modernfix")
        );
        assert_eq!(a.memory(8192, false).1, 4096);
        assert_eq!(a.memory(32768, false).1, 22784);
        assert_eq!(a.memory(2048, false).1, 0);
        let pc = test_pc();
        let normal = a.fps(&pc, 0, 1, 8192).unwrap();
        assert!(normal.iter().all(|e| e.low < e.high));
        assert!(a.fps(&pc, 2, 2, 8192).unwrap()[3].high < normal[1].high);
        assert_eq!(a.fps(&pc, 0, 1, 1024).unwrap()[1].limit, 3);
        a.opt.insert("c2me".into());
        assert!(a.fps(&pc, 0, 1, 8192).unwrap()[0].low > normal[0].low);
        Ok(())
    }

    #[test]
    fn comfortable_heap_and_g1() {
        let mut audit = Audit {
            jars: 100,
            ..Default::default()
        };
        assert_eq!(audit.memory(16320, false).0, 6144);
        audit.jars = 160;
        audit.opt.insert("c2me".into());
        audit.heavy.insert("create".into());
        for ram in [16384, 32694, 65536] {
            assert_eq!(audit.memory(ram, false).0, 8192);
            assert_eq!(audit.memory(ram, true).0, 9216);
        }
        audit.jars = 900;
        assert_eq!(audit.memory(32768, true).0, 12288);
        for (max, min) in [(4096, 4096), (6144, 6144), (6400, 4096), (8192, 4096)] {
            assert_eq!(initial_heap(max), min);
            assert!(changes(max, "", None).contains(&("MinMemAlloc", min.to_string())));
        }
        for j in [17, 21, 25] {
            assert_eq!(
                flags(0, j, 8192),
                Some(
                    "-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=100 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC -XX:G1NewSizePercent=20 -XX:G1MaxNewSizePercent=40 -XX:G1HeapRegionSize=32M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5"
                )
            );
        }
        assert!(!flags(0, 8, 4096).unwrap().contains("G1NewSizePercent"));
    }
    #[test]
    fn heap_limits_and_gc_warning() {
        let a = Audit {
            jars: 900,
            ..Default::default()
        };
        for (ram, expected) in [(8192, 4096), (16384, 11264), (32768, 22784)] {
            let (need, cap) = a.memory(ram, true);
            assert_eq!(cap, expected);
            assert!(need.min(cap) <= ram - 4096);
            assert!(need.min(cap) <= ram * 7 / 10);
        }
        assert!(!excessive_heap(12288, 0));
        assert!(excessive_heap(12544, 2));
        assert!(!excessive_heap(16384, 1));
    }
    #[test]
    fn bases_and_shader_quality() {
        let pc = test_pc();
        let mut a = Audit {
            jars: 180,
            ..Default::default()
        };
        a.heavy.insert("create".into());
        let base = a.fps(&pc, 0, 1, 8192).unwrap();
        a.opt.extend(["sodium".into(), "lithium".into()]);
        let tuned = a.fps(&pc, 0, 1, 8192).unwrap();
        for i in [1, 2] {
            assert!(tuned[i].low > base[i].low && tuned[i].high > base[i].high);
        }
        let light = a.fps(&pc, 2, 0, 8192).unwrap();
        let medium = a.fps(&pc, 2, 1, 8192).unwrap();
        let high = a.fps(&pc, 2, 2, 8192).unwrap();
        assert_eq!(high[3].limit, 2);
        assert!(light[3].high > medium[3].high && medium[3].high > high[3].high);
        for i in 0..3 {
            assert_eq!(light[i].high, high[i].high);
        }
        assert!(low_vram(4096, 0) && low_vram(6144, 2) && !low_vram(8192, 2));
    }

    #[cfg(windows)]
    #[test]
    fn registry_memory_widths() {
        use windows_sys::Win32::System::Registry::*;
        for kind in [REG_BINARY, REG_QWORD] {
            assert_eq!(
                native::memory_mb(kind, &17179869184u64.to_le_bytes()),
                Some(16384)
            );
        }
        for kind in [REG_BINARY, REG_DWORD] {
            assert_eq!(
                native::memory_mb(kind, &2147483648u32.to_le_bytes()),
                Some(2048)
            );
        }
        assert_eq!(native::memory_mb(REG_QWORD, &[0; 4]), None);
        assert_eq!(native::memory_mb(REG_BINARY, &[0; 7]), None);
    }
    #[test]
    fn processors_and_graphics() {
        for (name, tier) in [
            ("AMD Ryzen 5 5600 6-Core Processor", 2),
            ("Ryzen 7 7800X3D", 3),
            ("Ryzen 7 9800X3D", 3),
            ("Intel(R) Core(TM) i5-12400F", 2),
            ("13th Gen Intel(R) Core(TM) i7-13700K", 3),
            ("Intel(R) Core(TM) Ultra 7 155H", 3),
        ] {
            assert_eq!(cpu_class(name), Some(tier), "{name}");
        }
        for (name, tier) in [
            ("NVIDIA GeForce RTX 4070 Ti SUPER", 3),
            ("RTX 4070 Laptop GPU", 2),
            ("RTX 5070", 3),
            ("AMD Radeon RX 7900 XTX", 3),
            ("AMD Radeon RX 9060 XT", 2),
            ("Intel(R) Arc(TM) B580 Graphics", 2),
            ("Intel UHD Graphics 630", 0),
        ] {
            assert_eq!(gpu_class(name), Some(tier), "{name}");
        }
        let adapters = [
            ("Microsoft Basic Display Adapter", 64000),
            ("Parsec Virtual Display", 64000),
            ("Intel UHD Graphics", 24000),
            ("RTX 3060", 12288),
            ("RTX 4070 Ti SUPER", 16384),
        ];
        assert_eq!(
            adapters
                .into_iter()
                .max_by_key(|(name, v)| adapter_rank(name, *v)),
            Some(adapters[4])
        );
    }
    #[test]
    fn missing_hardware_skips_forecast() {
        let a = Audit::default();
        let mut pc = Pc::default();
        assert!(a.fps(&pc, 1, 1, 8192).is_none());
        pc.c = cpu_class("AMD Ryzen 5 5600");
        pc.g = gpu_class("Microsoft Basic Display Adapter");
        assert!(a.fps(&pc, 1, 1, 8192).is_none());
        pc.c = cpu_class("");
        pc.g = gpu_class("RTX 4070");
        assert!(a.fps(&pc, 1, 1, 8192).is_none());
    }
    #[test]
    fn optimized_1440p_scenarios() {
        let pc = Pc {
            c: cpu_class("AMD Ryzen 5 5600"),
            g: gpu_class("NVIDIA GeForce RTX 4070 Ti SUPER"),
            vram: 16384,
            ..test_pc()
        };
        let a = Audit {
            jars: 200,
            heavy: ["create", "mekanism", "ae2"].map(String::from).into(),
            opt: [
                "sodium",
                "lithium",
                "immediatelyfast",
                "entityculling",
                "c2me",
                "modernfix",
                "ferritecore",
                "noisium",
                "moreculling",
            ]
            .map(String::from)
            .into(),
            ..Default::default()
        };
        let f = a.fps(&pc, 1, 2, 8192).unwrap();
        for stage in &f[..2] {
            assert!(stage.low >= 140 && stage.high >= 240);
        }
        assert!(f[2].high < f[1].high * 3 / 4);
        assert!(f[3].high < f[1].high / 2);
        assert_eq!(f[3].limit, 2);
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Read-only smoke test on the current Windows host"]
    fn windows_probe() {
        let d = tempfile::tempdir().unwrap();
        let pc = hardware(d.path());
        println!(
            "{} {:?}, {} cores / {} threads, {} MHz, {} {:?}, {} MiB VRAM, {} MiB RAM, disk {}",
            pc.cpu, pc.c, pc.cores, pc.threads, pc.base, pc.gpu, pc.g, pc.vram, pc.ram, pc.disk
        );
        assert!(pc.ram > 0 && pc.threads > 0);
    }
}
