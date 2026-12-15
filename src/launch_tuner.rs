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
    pub fn memory(&self, ram: u32, shader: bool) -> (u32, u32) {
        let need = 2048
            + self.jars.min(10000) as u32 * 16
            + self.heavy.len() as u32 * 256
            + self.hd.min(4) as u32 * 512
            + u32::from(shader) * 1024;
        let cap = (ram * 3 / 4).min(ram.saturating_sub(4096)) / 256 * 256;
        (need.next_multiple_of(512), cap)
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
pub fn flags(mode: usize, j: u32, max: u32) -> Option<&'static str> {
    match mode {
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
    pub boost: u32,
    pub ram: u32,
    pub free: u32,
    pub vram: u32,
    pub disk: usize,
    pub c: usize,
    pub g: usize,
}
impl Pc {
    pub fn preset(i: usize) -> Self {
        let (cores, ram, vram, c, g, gpu) = match i {
            1 => (4, 8, 1, 0, 0, "iGPU"),
            2 => (6, 16, 12, 2, 2, "RTX 3060"),
            _ => (8, 32, 12, 3, 3, "RTX 4070+"),
        };
        Self {
            cores,
            threads: cores * 2,
            ram: ram * 1024,
            vram: vram * 1024,
            c,
            g,
            gpu: gpu.into(),
            disk: 1,
            ..Default::default()
        }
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
    pub fn fps(&self, pc: &Pc, res: usize, quality: usize, max: u32) -> [Estimate; 4] {
        let gain = |ids: &str, x: f32| if self.has(ids) { x } else { 1. };
        let weight = self.jars as f32 / 500.;
        let heavy = self.heavy.len() as f32;
        let single = [75., 135., 215., 310.][pc.c]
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
        let graphics = [50., 130., 245., 390.][pc.g] * gain("sodium embeddium rubidium", 1.45)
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
        std::array::from_fn(|i| {
            let shaders = i == 3;
            let (shader_rate, extra_vram) = if shaders {
                [(0.56, 2048.), (0.32, 4096.), (0.17, 6144.)][quality]
            } else {
                (1., 0.)
            };
            let required = pixels * 1024. + self.hd as f32 * 600. + extra_vram;
            let vram = (pc.vram as f32 / required).clamp(0.35, 1.);
            let budget = heap / self.memory(pc.ram, shaders).0 as f32;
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
                        + [0., 0.15, 0.8 + machines * 0.16, 0.15][i]),
                parallel * [0.52, 1.3, 2., 1.3][i] / (1. + weight + heavy * 0.04),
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
        })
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
fn get<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.lines()
        .filter_map(key)
        .find(|(name, _)| *name == k)
        .map(|p| p.1)
}
pub struct Config {
    path: PathBuf,
    raw: String,
}
pub type Changes = Vec<(&'static str, String)>;
pub fn changes(max: u32, args: &str, path: Option<&str>) -> Changes {
    let mut v = vec![
        ("OverrideMemory", "true".into()),
        ("MinMemAlloc", (max / 2).min(2048).to_string()),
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
        for line in self
            .raw
            .trim_start_matches('\u{feff}')
            .split_inclusive('\n')
        {
            if let Some((name, _)) = key(line)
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
        }
        for (k, v) in changes {
            if v.contains(['\r', '\n']) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if !seen.contains(k) {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push_str(eol)
                }
                out.push_str(&format!("{k}={v}{eol}"));
            }
        }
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
        self.raw = next;
        Ok(())
    }
}
fn runtime(path: &Path) -> Option<u32> {
    if !path.is_file() {
        return None;
    }
    let release = small(&path.parent()?.parent()?.join("release")).ok()?;
    let v = get(&release, "JAVA_VERSION")?.trim_matches('"');
    v.strip_prefix("1.")
        .unwrap_or(v)
        .split(['.', '-', '_', '+'])
        .next()?
        .parse()
        .ok()
}
#[derive(Default)]
pub struct Report {
    pub folders: (usize, usize),
    pub pc: Pc,
    pub cfg: Option<Config>,
    pub current: Option<u32>,
    pub jvms: Vec<(u32, String)>,
    pub prism: bool,
}
pub fn probe(source: PathBuf, game: Option<PathBuf>) -> Report {
    use std::env;
    let root = game.as_deref().and_then(Path::parent);
    let cfg = root.and_then(|r| {
        let path = r.join("instance.cfg");
        Some(Config {
            raw: small(&path).ok()?,
            path,
        })
    });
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
        let path = bin.join("java.exe");
        if let Some(j) = runtime(&path) {
            if i < env_bins && env_java.is_none() {
                env_java = Some(j)
            }
            let entry = (j, path.to_string_lossy().into_owned());
            if !jvms.contains(&entry) {
                jvms.push(entry)
            }
        }
    }
    let current = match configured {
        Some(path) => {
            let path = path.trim_matches('"').replace("\\\\", "\\");
            let ver = runtime(Path::new(&path));
            if let Some(j) = ver
                && !jvms.contains(&(j, path.clone()))
            {
                jvms.push((j, path))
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
        jvms,
        prism: root.is_some(),
    }
}
fn hardware(path: &Path) -> Pc {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let mut pc = Pc {
        threads: std::thread::available_parallelism().map_or(0, |n| n.get() as u32),
        ..Default::default()
    };
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut info = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: info is writable and dwLength matches the Win32 structure.
        if unsafe { GlobalMemoryStatusEx(&mut info) } != 0 {
            pc.ram = (info.ullTotalPhys >> 20) as u32;
            pc.free = (info.ullAvailPhys >> 20) as u32;
        }
    }
    let mut cmd = Command::new("powershell.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let script = r#"
 [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
 $ErrorActionPreference='SilentlyContinue'
 $cpu=Get-CimInstance Win32_Processor | Select-Object -First 1
 if(!$cpu){$reg=Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0'; $cpu=@{Name=$reg.ProcessorNameString;MaxClockSpeed=$reg.'~MHz'}}
 $os=Get-CimInstance Win32_OperatingSystem
 $gpu=Get-CimInstance Win32_VideoController | Sort-Object AdapterRAM -Descending | Select-Object -First 1
 $cards=Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\*' | Where-Object DriverDesc | Sort-Object 'HardwareInformation.qwMemorySize' -Descending
 $card=$cards | Select-Object -First 1
 $mem=$card.'HardwareInformation.qwMemorySize'
 $disk=Get-Partition -DriveLetter $env:MODKLIN_DRIVE | Select-Object -First 1
 $media=Get-PhysicalDisk | Where-Object DeviceId -eq $disk.DiskNumber | Select-Object -First 1
 $boost=(Get-CimInstance Win32_PerfFormattedData_Counters_ProcessorInformation | Where-Object Name -eq '_Total').PercentProcessorPerformance
 @{cpu=$cpu.Name;cores=$cpu.NumberOfCores;threads=$cpu.NumberOfLogicalProcessors;base=$cpu.MaxClockSpeed;
 boost=if($boost -gt 100){[int]($cpu.MaxClockSpeed*$boost/100)}else{0};
 ram=[int]($os.TotalVisibleMemorySize/1024);free=[int]($os.FreePhysicalMemory/1024);
 gpu=if($mem){$card.DriverDesc}else{$gpu.Name};vram=if($mem){[int]($mem/1MB)}else{[int]($gpu.AdapterRAM/1MB)};
 disk=if($media.BusType -eq 'NVMe' -or $media.MediaType -eq 'SSD'){1}elseif($media.MediaType -eq 'HDD'){2}else{0}} | ConvertTo-Json -Compress
 "#;
    let Ok(mut child) = cmd
        .env(
            "MODKLIN_DRIVE",
            path.to_string_lossy().chars().take(1).collect::<String>(),
        )
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return pc;
    };
    let start = Instant::now();
    while !matches!(child.try_wait(), Ok(Some(_))) {
        if start.elapsed() > Duration::from_secs(8) {
            let _ = child.kill();
            let _ = child.wait();
            return pc;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let Some(v) = child
        .wait_with_output()
        .ok()
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
    else {
        return pc;
    };
    let num = |key: &str| v[key].as_u64().unwrap_or(0) as u32;
    pc.cpu = v["cpu"].as_str().unwrap_or("").trim().into();
    pc.gpu = v["gpu"].as_str().unwrap_or("").into();
    pc.cores = num("cores");
    if pc.cores == 0 {
        pc.cores = pc
            .cpu
            .split_whitespace()
            .find_map(|s| s.strip_suffix("-Core")?.parse().ok())
            .unwrap_or_default();
    }
    if num("threads") > 0 {
        pc.threads = num("threads");
    }
    pc.base = num("base");
    pc.boost = num("boost");
    if pc.ram == 0 {
        pc.ram = num("ram");
        pc.free = num("free");
    }
    pc.vram = num("vram");
    pc.disk = num("disk").min(2) as usize;
    let contains = |s: &str, tokens: &[&str]| tokens.iter().any(|t| s.contains(t));
    pc.c = if contains(&pc.cpu, &["X3D", "Ultra 9", "i9-13", "i9-14"]) {
        3
    } else if contains(&pc.cpu, &["Ryzen", "Ultra", "-12", "-13", "-14"]) && pc.threads >= 10 {
        2
    } else {
        usize::from(pc.threads >= 6 || pc.base >= 3200)
    };
    pc.g = if contains(
        &pc.gpu,
        &[
            "RTX 407", "RTX 408", "RTX 409", "RTX 507", "RTX 508", "RTX 509", "RX 79",
        ],
    ) {
        3
    } else if pc.vram >= 6144 {
        2
    } else {
        usize::from(pc.vram >= 3072)
    };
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
            assert_eq!(runtime(&exe), Some(j));
        }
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
        assert_eq!(a.memory(32768, false).1, 24576);
        assert_eq!(a.memory(2048, false).1, 0);
        let pc = Pc::preset(2);
        let normal = a.fps(&pc, 0, 1, 8192);
        assert!(normal.iter().all(|e| e.low < e.high));
        assert!(a.fps(&pc, 2, 2, 8192)[3].high < normal[1].high);
        assert_eq!(a.fps(&pc, 0, 1, 1024)[1].limit, 3);
        a.opt.insert("c2me".into());
        assert!(a.fps(&pc, 0, 1, 8192)[0].low > normal[0].low);
        Ok(())
    }

    #[test]
    fn heap_limits_and_gc_warning() {
        let a = Audit {
            jars: 900,
            ..Default::default()
        };
        for (ram, expected) in [(8192, 4096), (16384, 12288), (32768, 24576)] {
            let (need, cap) = a.memory(ram, true);
            assert_eq!(cap, expected);
            assert!(need.min(cap) <= ram - 4096);
            assert!(need.min(cap) <= ram * 3 / 4);
        }
        assert!(!excessive_heap(12288, 0));
        assert!(excessive_heap(12544, 2));
        assert!(!excessive_heap(16384, 1));
    }
    #[test]
    fn bases_and_shader_quality() {
        let pc = Pc::preset(2);
        let mut a = Audit {
            jars: 180,
            ..Default::default()
        };
        a.heavy.insert("create".into());
        let base = a.fps(&pc, 0, 1, 8192);
        a.opt.extend(["sodium".into(), "lithium".into()]);
        let tuned = a.fps(&pc, 0, 1, 8192);
        for i in [1, 2] {
            assert!(tuned[i].low > base[i].low && tuned[i].high > base[i].high);
        }
        let light = a.fps(&pc, 2, 0, 8192);
        let medium = a.fps(&pc, 2, 1, 8192);
        let high = a.fps(&pc, 2, 2, 8192);
        assert_eq!(high[3].limit, 2);
        assert!(light[3].high > medium[3].high && medium[3].high > high[3].high);
        for i in 0..3 {
            assert_eq!(light[i].high, high[i].high);
        }
        assert!(low_vram(4096, 0) && low_vram(6144, 2) && !low_vram(8192, 2));
    }
}
