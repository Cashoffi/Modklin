use crate::{locale::Text, project::Project};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

const LIMIT: usize = 6 << 20;
const HEAD: usize = 128 << 10;
const TAIL: usize = 2 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Crash,
    Kube,
    Jvm,
    Latest,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Plain,
    Info,
    Warn,
    Error,
    Fatal,
    Noise,
}

#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub errors: usize,
    pub warnings: usize,
}

fn prefix(mut s: &str) -> (Level, &str) {
    // Only inspect header fields. A message may quote a different log level.
    while let Some((field, rest)) = s.strip_prefix('[').and_then(|v| v.split_once(']')) {
        s = rest.trim_start();
        let token = field.rsplit('/').next().unwrap_or_default().trim();
        if let Some(level) = parse_level(token).or_else(|| parse_level(field.split('/').next()?)) {
            return (level, s);
        }
    }
    let token = s.split([' ', ':', '\t']).next().unwrap_or_default();
    if let Some(level) = parse_level(token) {
        (level, s[token.len()..].trim_start())
    } else {
        (Level::Plain, s)
    }
}
fn parse_level(token: &str) -> Option<Level> {
    if token.eq_ignore_ascii_case("INFO")
        || token.eq_ignore_ascii_case("DEBUG")
        || token.eq_ignore_ascii_case("TRACE")
    {
        Some(Level::Info)
    } else if token.eq_ignore_ascii_case("WARN") || token.eq_ignore_ascii_case("WARNING") {
        Some(Level::Warn)
    } else if token.eq_ignore_ascii_case("ERROR") {
        Some(Level::Error)
    } else if token.eq_ignore_ascii_case("FATAL") {
        Some(Level::Fatal)
    } else {
        None
    }
}
fn mixin_noise(l: &str) -> bool {
    (l.contains("reference map") && l.contains("could not be read"))
        || (l.contains("mixin")
            && l.contains("error loading class:")
            && l.contains("classnotfoundexception"))
        || (l.contains("@mixin target") && l.contains("was not found"))
}

fn fallback(l: &str) -> Option<(&str, &str)> {
    if !l.contains("falling back to vanilla") {
        return None;
    }
    let id = l
        .split_once("failed to parse recipe")?
        .1
        .trim_start()
        .trim_start_matches(['\'', '"'])
        .split(['\'', '"', ' '])
        .next()?;
    let (namespace, path) = id.split_once(':')?;
    if namespace.is_empty() || path.is_empty() {
        return None;
    }
    Some((namespace, id))
}

pub struct RecipeGroup {
    pub namespace: String,
    pub count: usize,
}

pub struct Log {
    pub path: PathBuf,
    pub kind: Kind,
    pub date: String,
    pub count: Option<Counts>,
}

fn date(time: SystemTime) -> String {
    let seconds = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // Gregorian calendar with March as the first month (civil_from_days).
    let days = seconds / 86400 + 719468;
    let era = days / 146097;
    let d = days % 146097;
    let y = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let day = d - (365 * y + y / 4 - y / 100);
    let m = (5 * day + 2) / 153;
    let year = y + era * 400 + u64::from(m >= 10);
    format!(
        "{year}-{:02}-{:02} {:02}:{:02} UTC",
        (m + 2) % 12 + 1,
        day - (153 * m + 2) / 5 + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60
    )
}

pub fn discover(root: &Path, game: &Path) -> io::Result<Vec<Log>> {
    let mut files = vec![];
    if !game.is_dir() {
        return Ok(vec![]);
    }
    for (dir, kind) in [
        (game.join("crash-reports"), Kind::Crash),
        (game.join("logs/kubejs"), Kind::Kube),
        (game.join("logs"), Kind::Latest),
        (game.to_owned(), Kind::Jvm),
        (root.to_owned(), Kind::Jvm),
    ] {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if match kind {
                Kind::Crash => name.starts_with("crash-") && name.ends_with(".txt"),
                Kind::Kube => matches!(name.as_str(), "startup.log" | "server.log" | "client.log"),
                Kind::Latest => name == "latest.log",
                Kind::Jvm => name.starts_with("hs_err_pid") && name.ends_with(".log"),
            } && entry.file_type()?.is_file()
            {
                files.push((entry.metadata()?.modified()?, entry.path(), kind));
            }
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    files.dedup_by(|a, b| a.1 == b.1);
    Ok(files
        .into_iter()
        .map(|(time, path, kind)| Log {
            path,
            kind,
            date: date(time),
            count: None,
        })
        .collect())
}

pub fn read(path: &Path) -> io::Result<(String, bool)> {
    let mut file = File::open(path)?;
    let large = file.metadata()?.len() > LIMIT as u64;
    let mut bytes = Vec::new();
    if large {
        file.by_ref().take(HEAD as u64).read_to_end(&mut bytes)?;
        bytes.extend_from_slice(b"\n...\n");
        file.seek(SeekFrom::End(-(TAIL as i64)))?;
        file.take(TAIL as u64).read_to_end(&mut bytes)?;
    } else {
        file.take(LIMIT as u64).read_to_end(&mut bytes)?;
    }
    Ok((String::from_utf8_lossy(&bytes).into_owned(), large))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cause {
    Heap,
    Meta,
    Direct,
    Memory,
    Java,
    Native,
    Graphics,
    Mixin,
    Duplicate,
    Dependency,
    Loading,
    Script,
    Unknown,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Confidence {
    Indirect,
    Medium,
    High,
}
#[derive(Debug)]
pub struct Suspect {
    pub id: String,
    pub jar: Option<String>,
    pub confidence: Confidence,
}
#[derive(Debug)]
pub struct Script {
    pub path: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub generated: bool,
}
impl Script {
    pub fn location(&self) -> String {
        let mut s = self.path.clone();
        for n in [self.line, self.column].into_iter().flatten() {
            s.push_str(&format!(":{n}"))
        }
        if self.generated {
            s.push_str(" · Modklin")
        }
        s
    }
    pub fn open(&self, game: &Path) -> io::Result<()> {
        let invalid = io::ErrorKind::InvalidInput;
        if !["server_scripts", "client_scripts", "startup_scripts"]
            .iter()
            .any(|d| self.path.starts_with(&format!("kubejs/{d}/")))
            || !self.path.ends_with(".js")
        {
            return Err(invalid.into());
        }
        let mut path = game.to_owned();
        for part in self.path.split('/') {
            if part.is_empty() || part.ends_with(['.', ' ']) || part.contains(['\\', ':']) {
                return Err(invalid.into());
            }
            path.push(part);
            if path.symlink_metadata()?.is_symlink() {
                return Err(invalid.into());
            }
        }
        if !path.is_file() || !path.canonicalize()?.starts_with(game.canonicalize()?) {
            return Err(invalid.into());
        }
        std::process::Command::new("notepad.exe")
            .arg(path)
            .spawn()?;
        Ok(())
    }
}
pub struct CrashIssue {
    pub cause: Cause,
    pub fatal: bool,
    pub evidence: String,
    pub script: Option<Script>,
    pub detail: String,
    pub suspects: Vec<Suspect>,
    pub stack: Vec<String>,
}
#[derive(Default)]
pub struct CrashReportAnalysis {
    pub meta: Vec<String>,
    pub issues: Vec<CrashIssue>,
    pub raw: String,
    pub truncated: bool,
    pub lines: Vec<usize>,
    pub keys: Vec<usize>,
    pub stack: Vec<usize>,
    pub counts: Counts,
    pub levels: Vec<Level>,
    pub recipes: Vec<RecipeGroup>,
}

pub type Mods = BTreeMap<String, Vec<String>>;
pub fn index(project: &Project) -> Mods {
    let mut map = Mods::new();
    for file in &project.files {
        if file.key().starts_with("mods/") && file.key().to_ascii_lowercase().ends_with(".jar") {
            for m in &file.mods {
                map.entry(m.id.clone()).or_default().push(file.path.clone());
            }
        }
    }
    map
}

// Compile each literal once. Missing optional groups are empty strings.
macro_rules! groups {
    ($pattern:literal,$line:expr) => {{
        static RE: std::sync::LazyLock<regex_automata::meta::Regex> =
            std::sync::LazyLock::new(|| regex_automata::meta::Regex::new($pattern).unwrap());
        let line = $line;
        let mut caps = RE.create_captures();
        RE.captures(line, &mut caps);
        caps.is_match()
            .then(|| move |i| caps.get_group(i).map_or("", |s| &line[s.start..s.end]))
    }};
}

fn script(line: &str, source: &str) -> Option<Script> {
    let normalized = line.replace('\\', "/");
    let g = groups!(
        r"(?i)(?:kubejs/)?((?:(?:server|startup|client)_scripts/)?[\w./-]+\.js)\b(?:[:#( ]+(\d+)(?:[:, ]+(\d+))?)?",
        normalized.as_str()
    )?;
    let matched = g(1);
    let mut path = matched
        .rsplit_once("kubejs/")
        .map_or(matched, |(_, s)| s)
        .to_owned();
    if !path.contains("_scripts/") {
        let stem = source.strip_suffix(".log")?;
        if !matches!(stem, "server" | "client" | "startup") {
            return None;
        }
        path = format!("{stem}_scripts/{path}")
    }
    Some(Script {
        generated: path.rsplit('/').next()?.starts_with("modklin-"),
        path: format!("kubejs/{path}"),
        line: g(2).parse().ok(),
        column: g(3).parse().ok(),
    })
}

fn classify(line: &str) -> Option<(Cause, String)> {
    use Cause::*;
    let cause = if line.contains("outofmemoryerror") {
        if line.contains("heap space") {
            Heap
        } else if line.contains("metaspace") {
            Meta
        } else if line.contains("direct buffer") || line.contains("direct memory") {
            Direct
        } else {
            Memory
        }
    } else if line.contains("unsupportedclassversionerror") {
        let java = groups!(r"class file version\s+(\d+)", line)
            .and_then(|g| g(1).parse::<u32>().ok())
            .and_then(|n| n.checked_sub(44));
        return Some((Java, java.map_or(String::new(), |j| format!("Java {j}"))));
    } else if [
        "mixintransformererror",
        "invalidinjectionexception",
        "mixinapplyerror",
        "mixin apply failed",
        "mixin apply for mod",
        "invalidmixinexception",
    ]
    .iter()
    .any(|s| line.contains(s))
    {
        Mixin
    } else if line.contains("duplicate mod") || line.contains("duplicatemods") {
        Duplicate
    } else if [
        "missing or unsupported",
        "missing mandatory",
        "missing dependenc",
        "incompatible mod",
        "requires version",
        "requires any version",
        "depends on",
        "incompatible with",
        "missing mods",
        "requires mod",
        "incompatible versions",
    ]
    .iter()
    .any(|s| line.contains(s))
        || line.contains(" requires ") && (line.contains("mod ") || line.contains("mandatory"))
    {
        Dependency
    } else if line.contains("modloadingexception") || line.contains("failed to load mod") {
        Loading
    } else if line.contains("exception_access_violation")
        || line.contains("fatal error has been detected")
    {
        Native
    } else if line.contains("glfw error") || line.contains("opengl error") {
        Graphics
    } else {
        return None;
    };
    Some((cause, String::new()))
}

fn clipped(s: &str) -> String {
    s.chars().take(512).collect()
}

pub fn analyze(
    mut raw: String,
    mut truncated: bool,
    source: &str,
    mods: &Mods,
) -> CrashReportAnalysis {
    if raw.len() > LIMIT {
        raw = format!("{}\n...\n", &raw[..raw.floor_char_boundary(HEAD)])
            + &raw[raw.ceil_char_boundary(raw.len() - TAIL)..];
        truncated = true;
    }
    let mut report = CrashReportAnalysis {
        truncated,
        ..Default::default()
    };
    let mut candidates = BTreeMap::<String, Confidence>::new();
    let mut suspected = false;
    let mut frame = false;
    let mut exception = None;
    let mut loader = "";
    let mut offset = 0;
    let mut mixin = String::new();
    let mut driver = "";
    let mut recipes = BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    let mut tagged = false;
    let mut untagged_errors = 0;
    let mut fatal = false;
    let mut timestamp = None;
    let mut mc = None;
    let mut java = None;
    for (i, line) in raw.split_inclusive('\n').enumerate() {
        report.lines.push(offset);
        offset += line.len();
        let s = line.trim();
        let (level, _) = prefix(s);
        report.levels.push(level);
        tagged |= level != Level::Plain;
        if s.is_empty() {
            suspected = false;
            continue;
        }
        let lower = s.to_ascii_lowercase();
        let l = lower.as_str();
        if report.meta.len() < 8
            && [
                "Time:",
                "Minecraft Version:",
                "Java Version:",
                "Description:",
                "JRE version:",
                "# JRE version:",
                "Date:",
            ]
            .iter()
            .any(|p| s.starts_with(p))
        {
            report.meta.push(clipped(s))
        }
        if timestamp.is_none()
            && s.starts_with('[')
            && let Some(g) = groups!(r"^\[([\d/ .-]*\d\d:\d\d:\d\d)", s)
        {
            timestamp = Some(g(1).to_owned())
        }
        if mc.is_none()
            && l.contains("minecraft ")
            && let Some(g) = groups!(
                r"(?i)(?:loading |starting .*?version )?minecraft (\d+\.\d+(?:\.\d+)?)",
                s
            )
        {
            mc = Some(format!("Minecraft {}", g(1)))
        }
        if java.is_none()
            && l.contains("java ")
            && let Some(g) = groups!(r"(?i)java (?:version )?([\d.]+)", s)
        {
            java = Some(format!("Java {}", g(1)))
        }
        if l.contains("neoforge") {
            loader = "NeoForge"
        } else if loader.is_empty() {
            if l.contains("fabric loader")
                || l.contains("fabricloader")
                || l.contains("fabric mods:")
            {
                loader = "Fabric"
            } else if l.contains("minecraftforge")
                || l.starts_with("forge:")
                || l.contains("forge mod loader")
            {
                loader = "Forge"
            }
        }
        if level == Level::Info {
            continue;
        }
        let hard_mixin = l.contains("mixinapplyerror")
            || l.contains("mixintransformererror")
            || l.contains("invalidinjectionexception");
        if level != Level::Fatal && !hard_mixin {
            if mixin_noise(l) {
                report.levels[i] = Level::Noise;
                report.keys.push(i);
                continue;
            }
            if let Some((namespace, id)) = fallback(l) {
                recipes
                    .entry(namespace.to_owned())
                    .or_default()
                    .insert(id.to_owned());
                report.levels[i] = Level::Warn;
                report.counts.warnings += 1;
                report.keys.push(i);
                continue;
            }
            if level == Level::Warn {
                report.counts.warnings += 1;
                report.keys.push(i);
                continue;
            }
            if level == Level::Plain && l.contains("disabling ") && l.contains("incompatible with")
            {
                report.levels[i] = Level::Info;
                continue;
            }
        }
        let trace = s.starts_with("at ")
            || s.contains("] at ")
            || s.starts_with("Caused by:")
            || s.starts_with("Suppressed:")
            || s.contains("] ... at ");
        if trace {
            report.stack.push(i)
        }
        let error = matches!(level, Level::Fatal | Level::Error)
            || hard_mixin
            || l.contains("error:")
            || l.contains("exception:")
            || l.contains("caused by:");
        fatal |= level == Level::Fatal;
        if exception.is_none()
            && (l.contains("exception") || l.contains("error"))
            && !s.starts_with("at ")
        {
            if let Some(g) = groups!(r"([\w.$]+(?:Exception|Error)\b.*)", s) {
                exception = Some(clipped(g(1)))
            }
        }
        if l.starts_with("suspected mod") {
            suspected = true
        }
        if suspected && (s.starts_with("--") || s.starts_with("at ") || s.ends_with("Stacktrace:"))
        {
            suspected = false
        }
        let mut add = |id: &str, confidence: Confidence| {
            if id.is_empty()
                || matches!(
                    id,
                    "none"
                        | "unknown"
                        | "minecraft"
                        | "forge"
                        | "neoforge"
                        | "java"
                        | "mixin"
                        | "mixins"
                )
                || id.len() > 100
                || candidates.len() >= 64
            {
                return;
            }
            candidates
                .entry(id.to_owned())
                .and_modify(|v| *v = (*v).max(confidence))
                .or_insert(confidence);
        };
        if suspected {
            if let Some(g) = groups!(r"\(([a-z][\w-]*)\)", l) {
                add(g(1), Confidence::High)
            } else if l.starts_with("suspected mod")
                && let Some((_, ids)) = l.split_once(':')
            {
                for id in ids.split(',').map(str::trim).filter(|id| !id.contains(' ')) {
                    add(id, Confidence::High)
                }
            }
        }
        if l.starts_with("mod id:") || l.starts_with("modid:") {
            add(
                l.split_once(':')
                    .unwrap()
                    .1
                    .trim()
                    .trim_matches(['\'', '"']),
                Confidence::High,
            );
        }
        if trace {
            for part in l.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-') {
                if mods.contains_key(part) {
                    add(part, Confidence::Indirect)
                }
            }
        }
        if l.contains("modloadingexception")
            || l.starts_with("-- mod ")
            || l.contains("failed to load mod")
            || l.contains(" requires ")
        {
            if let Some(g) = groups!(
                r#"(?:(?:-- mod |failed to load mod[: ]+|mod id[: ]+|modloadingexception:\s*(?:mod )?|mod )['"]?)([a-z][\w-]*)"#,
                l
            ) {
                if mods.contains_key(g(1)) || l.starts_with("-- mod ") {
                    add(g(1), Confidence::High)
                }
            }
        }
        if l.contains("mixin")
            && !s.starts_with("at ")
            && (error
                || l.contains("fail")
                || l.contains("exception")
                || l.contains(" -> ")
                || l.contains("mixinapplyerror"))
        {
            if let Some(g) = groups!(r"(?i)([\w.-]*mixins?[\w.-]*\.json(?::[\w.$]+)?)", s) {
                mixin = clipped(g(1));
                let config = g(1)
                    .split(':')
                    .next()
                    .unwrap()
                    .trim_end_matches(".json")
                    .to_ascii_lowercase();
                let id = config
                    .trim_start_matches("mixins.")
                    .trim_end_matches(".mixins")
                    .trim_end_matches(".mixin")
                    .trim_end_matches("-mixins");
                add(id, Confidence::Medium);
            }
            if let Some(g) = groups!(r"(?:from mod|for mod)\s+([\w-]+)", l) {
                add(g(1), Confidence::High)
            }
            if let Some(g) = groups!(
                r"(?:->|[Tt]arget(?: class)?|[Ii]nto|[Ff]ailed for)\s+([\w.$/]+)",
                s
            ) {
                mixin = format!("{} → {}", mixin.split(" → ").next().unwrap(), clipped(g(1)))
            }
        }
        if frame
            || l.contains("problematic frame")
            || l.contains("exception_access_violation")
            || l.contains("opengl error")
            || l.contains("glfw error")
        {
            for (dll, vendor) in [
                ("nvoglv64.dll", "NVIDIA"),
                ("atio6axx.dll", "AMD"),
                ("amdxc64.dll", "AMD"),
                ("igxelpicd64.dll", "Intel"),
                ("glfw", "GLFW"),
                ("lwjgl", "LWJGL"),
            ] {
                if l.contains(dll) {
                    driver = vendor;
                    report.keys.push(i);
                    break;
                }
            }
        }
        frame = l.contains("problematic frame");
        let js = if l.contains(".js")
            && (error
                || l.contains("syntaxerror")
                || l.contains("referenceerror")
                || l.contains("typeerror"))
        {
            script(s, source)
        } else {
            None
        };
        let found = if js.is_some() {
            Some((Cause::Script, String::new()))
        } else {
            classify(l)
        };
        if error || found.is_some() {
            report.keys.push(i);
            if level == Level::Plain {
                untagged_errors += 1
            } else {
                report.counts.errors += 1
            }
            if level != Level::Fatal {
                report.levels[i] = Level::Error
            }
        } else if l.contains("suspected mod") || l.contains("mixins.json") {
            report.keys.push(i)
        }
        if let Some((cause, detail)) = found
            && report.issues.len() < 64
            && (cause == Cause::Script || !report.issues.iter().any(|x| x.cause == cause))
        {
            report.issues.push(CrashIssue {
                cause,
                detail,
                evidence: clipped(s),
                script: js,
                fatal: level == Level::Fatal
                    || matches!(
                        cause,
                        Cause::Native
                            | Cause::Heap
                            | Cause::Meta
                            | Cause::Memory
                            | Cause::Direct
                            | Cause::Java
                    ),
                suspects: vec![],
                stack: vec![],
            });
        }
    }
    for (prefix, value) in [
        ("Time:", timestamp),
        ("Minecraft Version:", mc),
        ("Java Version:", java),
    ] {
        if let Some(value) = value
            && !report.meta.iter().any(|s| s.starts_with(prefix))
        {
            report.meta.push(value)
        }
    }
    if !loader.is_empty() {
        report.meta.push(loader.into())
    }
    if let Some(e) = exception {
        report.meta.push(e)
    }
    report.lines.push(raw.len());
    report.keys.dedup();
    report.raw = raw;
    report.recipes = recipes
        .into_iter()
        .map(|(namespace, ids)| RecipeGroup {
            namespace,
            count: ids.len(),
        })
        .collect();
    report.recipes.sort_by_key(|g| std::cmp::Reverse(g.count));
    if !tagged {
        report.counts.errors = untagged_errors
    }
    if report.issues.is_empty()
        && (report.counts.errors > 0
            || source.starts_with("crash-")
            || report.meta.iter().any(|m| m.starts_with("Description:")))
    {
        report.issues.push(CrashIssue {
            cause: Cause::Unknown,
            detail: String::new(),
            evidence: report
                .keys
                .iter()
                .find(|&&i| matches!(report.levels[i], Level::Error | Level::Fatal))
                .map_or(String::new(), |&i| clipped(report.line(i))),
            script: None,
            fatal,
            suspects: vec![],
            stack: vec![],
        });
    }
    let mut suspects = vec![];
    for (id, confidence) in candidates {
        let paths = mods.get(&id);
        if let Some(paths) = paths {
            for path in paths.iter().take(8) {
                suspects.push((
                    id.clone(),
                    Some(path.clone()),
                    if paths.len() == 1 {
                        confidence
                    } else {
                        Confidence::Indirect
                    },
                ));
            }
        } else {
            suspects.push((id, None, confidence))
        }
    }
    suspects.sort_by_key(|x| std::cmp::Reverse(x.2));
    let stack: Vec<_> = report
        .stack
        .iter()
        .take(5)
        .map(|&i| clipped(report.line(i)))
        .collect();
    for issue in &mut report.issues {
        if issue.cause == Cause::Mixin {
            issue.detail = mixin.clone()
        }
        if matches!(issue.cause, Cause::Native | Cause::Graphics) && !driver.is_empty() {
            issue.cause = Cause::Graphics;
            issue.detail = driver.into()
        }
        if issue.cause != Cause::Script {
            issue.suspects = suspects
                .iter()
                .take(10)
                .map(|(id, jar, c)| Suspect {
                    id: id.clone(),
                    jar: jar.clone(),
                    confidence: *c,
                })
                .collect()
        }
        issue.stack = stack.clone();
    }
    report
        .issues
        .sort_by_key(|x| (!x.fatal, matches!(x.cause, Cause::Loading)));
    report
}
impl CrashReportAnalysis {
    pub fn repeat_key(&self, i: usize) -> std::borrow::Cow<'_, str> {
        let message = prefix(self.line(i).trim()).1;
        if !self.recipes.is_empty() {
            let lower = message.to_ascii_lowercase();
            if let Some((namespace, _)) = fallback(&lower) {
                return std::borrow::Cow::Owned(format!("KubeRecipe:{namespace}"));
            }
        }
        std::borrow::Cow::Borrowed(message)
    }
    pub fn recipe_summary(&self, t: &Text) -> String {
        let l = t.logs();
        let mut lines = vec![l.recipe_title.to_owned()];
        lines.extend(
            self.recipes
                .iter()
                .map(|g| format!("{} · {} {}", g.namespace, l.recipe_count, g.count)),
        );
        lines.push(l.recipe_hint.to_owned());
        lines.join("\n")
    }
    pub fn line(&self, i: usize) -> &str {
        self.raw[self.lines[i]..self.lines[i + 1]].trim_end()
    }
    pub fn format_markdown_summary(&self, t: &Text) -> String {
        let mut out = format!("## {}\n{}\n", t.logs().tab, self.meta.join(" · "));
        if self.truncated {
            out.push_str(t.logs().cut);
            out.push('\n')
        }
        if self.issues.is_empty() {
            out.push_str(t.logs().none)
        }
        if !self.recipes.is_empty() {
            out.push_str(&format!("\n\n{}\n", self.recipe_summary(t)))
        }
        for issue in self.issues.iter().take(10) {
            let (title, why, steps) = t.verdict(issue.cause);
            out.push_str(&format!(
                "\n### {title} {}\n{why}\n- {steps}\n\n    {}\n",
                issue.detail, issue.evidence
            ));
            if let Some(js) = &issue.script {
                out.push_str(&format!("- {}\n", js.location()))
            }
            for m in &issue.suspects {
                out.push_str(&format!(
                    "- {} ({}) {}\n",
                    m.id,
                    t.confidence(m.confidence),
                    m.jar.as_deref().unwrap_or("")
                ))
            }
        }
        for s in self.issues.first().into_iter().flat_map(|x| &x.stack) {
            out.push_str(&format!("\n    {s}"))
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        locale::Language,
        prism::{self, Action, Edit},
        project,
    };
    use std::io::Write;
    fn parse(raw: &str) -> CrashReportAnalysis {
        analyze(raw.into(), false, "server.log", &Mods::new())
    }
    #[test]
    fn neoforge_suspect_uses_project_metadata_and_reversible_edit()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let game = root.join("minecraft");
        let mods = game.join("mods");
        fs::create_dir_all(&mods)?;
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        let mut zip = zip::ZipWriter::new(File::create(mods.join("Different.jar"))?);
        zip.start_file(
            "META-INF/neoforge.mods.toml",
            zip::write::SimpleFileOptions::default(),
        )?;
        zip.write_all(b"license=\"MIT\"\n[[mods]]\nmodId=\"example\"\nversion=\"1.0\"")?;
        drop(zip.finish()?);
        let p = project::open(root.to_owned())?;
        let r=analyze("Time: 12:00\nDescription: Test\njava.lang.RuntimeException: boom\nSuspected Mods:\n Example (example), Version: 1\nStacktrace:\n at org.example.Main.run(Main.java:1)\nMinecraft Version: 1.21.1\nJava Version: 21\nNeoForge: 21".into(),false,"crash-test.txt",&index(&p));
        let m = &r.issues[0].suspects[0];
        assert_eq!(m.confidence, Confidence::High);
        assert_eq!(m.jar.as_deref(), Some("mods/Different.jar"));
        assert!(r.meta.contains(&"NeoForge".into()));
        assert!(
            r.format_markdown_summary(Language::English.text())
                .contains("RuntimeException: boom")
        );
        #[cfg(windows)]
        {
            let toggle = |enable| {
                prism::apply(
                    &game,
                    &Edit {
                        action: Action::SetEnabled(enable),
                        paths: vec![
                            if enable {
                                "mods/Different.jar.disabled"
                            } else {
                                "mods/Different.jar"
                            }
                            .into(),
                        ],
                    },
                )
            };
            toggle(false)?;
            let p = project::open(root.to_owned())?;
            assert_eq!(index(&p)["example"], ["mods/Different.jar.disabled"]);
            toggle(true)?;
            fs::write(mods.join("Different.jar.disabled"), b"keep")?;
            assert!(toggle(false).is_err());
            assert_eq!(fs::read(mods.join("Different.jar.disabled"))?, b"keep");
        }
        Ok(())
    }
    #[test]
    fn mixin_target_and_dependency() {
        let r = parse(
            "org.spongepowered.MixinTransformerError: boom\nCaused by: InvalidInjectionException: demo.mixins.json:RenderMixin -> net.minecraft.Render",
        );
        assert_eq!(r.issues[0].cause, Cause::Mixin);
        assert_eq!(
            r.issues[0].detail,
            "demo.mixins.json:RenderMixin → net.minecraft.Render"
        );
        assert_eq!(r.issues[0].suspects[0].id, "demo");
        assert_eq!(
            parse("ModLoadingException: Mod example requires library 2.0").issues[0].cause,
            Cause::Dependency
        );
        assert_eq!(
            parse("Duplicate mods found").issues[0].cause,
            Cause::Duplicate
        );
    }
    #[test]
    fn java_and_native() {
        for (s, c) in [
            ("Java heap space", Cause::Heap),
            ("Metaspace", Cause::Meta),
            ("Direct buffer memory", Cause::Direct),
        ] {
            assert_eq!(
                parse(&format!("java.lang.OutOfMemoryError: {s}")).issues[0].cause,
                c
            )
        }
        for v in [61, 65, 69] {
            assert_eq!(parse(&format!("UnsupportedClassVersionError: X (class file version {v}.0), supports class file versions up to 60.0")).issues[0].detail,format!("Java {}",v-44))
        }
        let r =
            parse("# EXCEPTION_ACCESS_VIOLATION\n# Problematic frame:\n# C [nvoglv64.dll+0x1234]");
        assert_eq!(r.issues[0].detail, "NVIDIA");
    }
    #[test]
    fn create_plus_compatibility_and_optional_mixins() {
        let log = r#"[12:10:01] [main/INFO] [BadOptimizations/]: Disabling feature because mod "test" is incompatible with it (built-in)
[main/INFO] [C2ME Config System/]: Disabling config option: Incompatible with test
[main/WARN] [mixin/]: Reference map 'test' for mixins.json could not be read. If this is a development environment you can ignore this message
[main/WARN] [mixin/]: Error loading class: org.iris.Test (java.lang.ClassNotFoundException)
[main/WARN] [mixin/]: @Mixin target org.iris.Test was not found
[main/WARN] other warning"#;
        let r = analyze(log.into(), false, "latest.log", &Mods::new());
        assert_eq!((r.counts.errors, r.counts.warnings), (0, 1));
        assert!(r.issues.is_empty());
        assert_eq!(
            r.levels,
            [
                Level::Info,
                Level::Info,
                Level::Noise,
                Level::Noise,
                Level::Noise,
                Level::Warn
            ]
        );
        let r = parse(&format!(
            "{log}\n[main/FATAL] [mixin/]: MixinApplyError: @Mixin target X was not found\nCaused by: java.lang.Exception: foo\n[main/ERROR] failure"
        ));
        assert_eq!(r.counts.errors, 2);
        assert_eq!(r.issues[0].cause, Cause::Mixin);
        assert!(r.issues[0].fatal);
    }
    #[test]
    fn create_plus_kube_recipe_fallbacks() {
        let raw=(0..42).map(|i|format!("[12:20:00] [WARN] KubeRecipe.java#90: Failed to parse recipe 'brick_and_mortar:r{i}'! Falling back to vanilla\n")).collect::<String>();
        let r = parse(&raw);
        assert_eq!((r.counts.errors, r.counts.warnings), (0, 42));
        assert!(r.issues.is_empty());
        assert_eq!(r.recipes.len(), 1);
        assert_eq!(r.recipes[0].namespace, "brick_and_mortar");
        assert_eq!(r.recipes[0].count, 42);
        assert_eq!(r.repeat_key(0), r.repeat_key(41));
        for lang in [Language::Russian, Language::English] {
            let md = r.format_markdown_summary(lang.text());
            assert!(md.contains(lang.text().logs().recipe_title) && md.contains("42"));
        }
    }
    #[test]
    fn fabric_and_non_errors() {
        let r = parse(
            "[18:10:22] [main/INFO] Loading Minecraft 1.21.1 with Fabric Loader 0.16\n[main/INFO] Applying demo.mixins.json\n[main/INFO] Java 21.0.2",
        );
        assert!(r.issues.is_empty());
        for v in ["18:10:22", "Minecraft 1.21.1", "Fabric", "Java 21.0.2"] {
            assert!(r.meta.iter().any(|s| s == v))
        }
        assert_eq!(
            parse("Mod 'Example' (example) requires version 1 of library, which is missing!")
                .issues[0]
                .cause,
            Cause::Dependency
        );
        let r = parse(
            r"[ERROR] C:\Games\Test\kubejs\server_scripts\modklin-a.js:9:4: ReferenceError: x",
        );
        assert_eq!(
            r.issues[0].script.as_ref().unwrap().path,
            "kubejs/server_scripts/modklin-a.js"
        );
    }
    #[test]
    fn kubejs_locations() {
        for s in [
            "[ERROR] kubejs/server_scripts/modklin-loot.js:42:7 TypeError: bad",
            "[12:00] [ERROR] modklin-loot.js#42:7: bad",
        ] {
            let r = parse(s);
            let js = r.issues[0].script.as_ref().unwrap();
            assert_eq!(js.path, "kubejs/server_scripts/modklin-loot.js");
            assert!(js.generated);
            assert_eq!((js.line, js.column), (Some(42), Some(7)));
        }
    }
    #[test]
    fn bounded_lossy_files_and_sources() -> io::Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let game = root.join("minecraft");
        fs::create_dir_all(game.join("logs/kubejs"))?;
        fs::create_dir(game.join("crash-reports"))?;
        for path in [
            "logs/kubejs/server.log",
            "logs/kubejs/startup.log",
            "logs/kubejs/client.log",
            "crash-reports/crash-1.txt",
            "hs_err_pid1.log",
            "logs/other.log",
        ] {
            fs::write(game.join(path), b"")?
        }
        fs::write(root.join("hs_err_pid2.log"), b"")?;
        let path = game.join("logs/latest.log");
        let mut file = File::create(&path)?;
        file.write_all(b"\xffheader")?;
        file.seek(SeekFrom::Start(LIMIT as u64))?;
        file.write_all(b"tail")?;
        drop(file);
        let (raw, cut) = read(&path)?;
        assert!(
            cut && raw.starts_with("\u{fffd}header") && raw.ends_with("tail") && raw.len() < LIMIT
        );
        assert_eq!(discover(root, &game)?.len(), 7);
        assert!(read(&game.join("missing")).is_err());
        Ok(())
    }
}
