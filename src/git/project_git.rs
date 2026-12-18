use crate::{
    github,
    settings::{self, Settings},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const RULES: &[&str] = &[
    "mods/*.jar",
    "**/mods/*.jar",
    "**/mods/*.jar.disabled",
    "saves/",
    "logs/",
    "crash-reports/",
    "resourcepacks/",
    "shaderpacks/",
    "screenshots/",
    "cache/",
    ".cache/",
    "caches/",
    ".modklin/",
    "modklin/",
    "backups/",
    "libraries/",
    "assets/indexes/",
    "**/assets/objects/",
    "*.log",
    "*.tmp",
    "instance.cfg",
    "accounts.json",
    "launcher_accounts.json",
    "servers.dat",
    "options.txt",
    "command_history.txt",
    "usercache.json",
    "usernamecache.json",
    "local/",
    "**/kubejs/.cache/",
];
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Error {
    Missing,
    Io,
    Git,
    Empty,
    Identity,
    Message,
    Conflict,
    Dirty,
    Network,
    Remote,
    Login,
    Vault,
    Api,
    Protected,
    NoHead,
    Changed,
    Branch,
    InvalidBranch,
    InvalidLogin,
    InvitationFailed,
}
type Result<T> = std::result::Result<T, Error>;
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}
impl From<github::Error> for Error {
    fn from(e: github::Error) -> Self {
        match e {
            github::Error::Vault => Self::Vault,
            github::Error::Denied => Self::Login,
            github::Error::Network => Self::Network,
            _ => Self::Api,
        }
    }
}
fn ignore(root: &Path) -> Result<()> {
    append_rules(root, ".gitignore")
}
fn append_rules(root: &Path, file: &str) -> Result<()> {
    let path = root.join(file);
    let exists = path.try_exists()?;
    if exists {
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
            return Err(Error::Io);
        }
    }
    let old = if exists {
        fs::read_to_string(&path)?
    } else {
        String::new()
    };
    let missing: Vec<_> = RULES
        .iter()
        .copied()
        .filter(|rule| !old.lines().any(|line| line == *rule))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let nl = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let mut tmp = tempfile::NamedTempFile::new_in(root)?;
    tmp.write_all(old.as_bytes())?;
    if !old.is_empty() && !old.ends_with('\n') {
        tmp.write_all(nl.as_bytes())?
    }
    write!(tmp, "# Modklin{nl}{}{nl}", missing.join(nl))?;
    tmp.flush()?;
    if exists {
        if fs::read(&path)? != old.as_bytes() {
            return Err(Error::Changed);
        }
        tmp.persist(path).map_err(|_| Error::Io)?;
    } else {
        tmp.persist_noclobber(path).map_err(|_| Error::Io)?;
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub code: String,
    pub path: String,
    pub from: Option<String>,
}
fn parse(bytes: &[u8]) -> Result<Vec<Change>> {
    let mut entries = bytes.split(|b| *b == 0);
    let mut changes = Vec::new();
    loop {
        let Some(row) = entries.next() else { break };
        if row.is_empty() {
            break;
        }
        if row.len() < 4 || row[2] != b' ' {
            return Err(Error::Git);
        }
        let code = String::from_utf8_lossy(&row[..2]).into_owned();
        let path = String::from_utf8_lossy(&row[3..]).into_owned();
        let from = if code.contains(['R', 'C']) {
            Some(String::from_utf8_lossy(entries.next().ok_or(Error::Git)?).into_owned())
        } else {
            None
        };
        changes.push(Change { code, path, from });
    }
    Ok(changes)
}
fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}
fn github_url(full: &str) -> Result<String> {
    let (owner, repo) = full.split_once('/').ok_or(Error::Remote)?;
    if !valid_part(owner) || !valid_part(repo) {
        return Err(Error::Remote);
    }
    Ok(format!("https://github.com/{full}.git"))
}
fn clean_github(url: &str) -> bool {
    url.strip_prefix("https://github.com/")
        .is_some_and(|s| github_url(s.strip_suffix(".git").unwrap_or(s)).is_ok())
}
// Exclude untracked personal data even when automatic .gitignore is off.
// Changes already tracked by Git remain visible and block destructive actions.
const EXCLUSIONS: &[&str] = &[
    ":(exclude,glob,icase)**/saves/**",
    ":(exclude,glob,icase)**/.modklin/**",
    ":(exclude,glob,icase)**/modklin/**",
    ":(exclude,glob,icase)**/instance.cfg",
    ":(exclude,glob,icase)**/accounts.json",
    ":(exclude,glob,icase)**/launcher_accounts.json",
];
fn protected(path: &str) -> bool {
    path.split('/').any(|p| {
        matches!(
            p.to_ascii_lowercase().as_str(),
            "saves"
                | "instance.cfg"
                | "accounts.json"
                | "launcher_accounts.json"
                | ".modklin"
                | "modklin"
        )
    })
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub initialized: bool,
    pub branch: String,
    pub branches: Vec<Branch>,
    pub origin: Option<String>,
    pub changes: Vec<Change>,
    pub head: Option<String>,
}
impl State {
    pub fn github_repo(&self) -> Option<&str> {
        let url = self.origin.as_deref()?;
        let full = url
            .strip_prefix("https://github.com/")
            .or_else(|| url.strip_prefix("git@github.com:"))?;
        let full = full.strip_suffix(".git").unwrap_or(full);
        github_url(full).ok()?;
        Some(full)
    }
    fn check_pull(&self) -> Result<()> {
        // A newly initialized project may already contain an untracked .gitignore.
        // Git checks collisions during checkout. Never merge over staged or tracked edits.
        if self
            .changes
            .iter()
            .any(|c| self.head.is_some() || c.code != "??")
        {
            return Err(Error::Dirty);
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub name: String,
    pub remote: bool,
}
impl Branch {
    pub fn reference(&self) -> String {
        let prefix = if self.remote {
            "refs/remotes/origin/"
        } else {
            "refs/heads/"
        };
        format!("{prefix}{}", self.name)
    }
}
pub struct Revision {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}
#[derive(Clone)]
pub enum Action {
    Invite(String, String),
    Switch(Branch),
    NewBranch(String),
    Fetch,
    Status,
    Init,
    Connect(String),
    Send(String),
    Commit(String),
    Push,
    Pull,
    Revert,
    List,
    Bind(String),
    Create(String),
}
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done,
    Collisions(Vec<String>),
    Repositories(Vec<String>),
    Invitation(github::Invitation),
}
pub fn valid_login(login: &str) -> bool {
    (1..=39).contains(&login.len())
        && !login.starts_with('-')
        && !login.ends_with('-')
        && !login.contains("--")
        && login
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
pub struct Repo {
    root: PathBuf,
    settings: Settings,
    git: PathBuf,
}
impl Repo {
    pub fn new(root: PathBuf, settings: Settings) -> Self {
        let git = settings.git.clone();
        Self {
            root,
            settings,
            git,
        }
    }
    fn command(&self) -> Result<Command> {
        let git = if self.git.as_os_str().is_empty() {
            settings::git_path().ok_or(Error::Missing)?
        } else {
            self.git.clone()
        };
        let mut cmd = Command::new(git);
        if let Some(parent) = self.root.parent() {
            cmd.env("GIT_CEILING_DIRECTORIES", parent);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.current_dir(&self.root)
            .stdin(Stdio::null())
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "Never");
        for key in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        ] {
            cmd.env_remove(key);
        }
        Ok(cmd)
    }
    fn output(cmd: &mut Command) -> Result<Output> {
        cmd.output().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::Missing
            } else {
                Error::Io
            }
        })
    }
    fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        let out = Self::output(self.command()?.args(args))?;
        if !out.status.success() {
            return Err(Error::Git);
        }
        Ok(out.stdout)
    }
    fn value(&self, args: &[&str]) -> Option<String> {
        let b = self.run(args).ok()?;
        Some(String::from_utf8_lossy(&b).trim().to_owned()).filter(|s| !s.is_empty())
    }
    pub fn status(&self) -> Result<State> {
        if !self.root.join(".git").try_exists()? {
            return Ok(State::default());
        }
        if !self
            .run(&["rev-parse", "--show-prefix"])?
            .trim_ascii()
            .is_empty()
        {
            return Err(Error::Git);
        }
        let mut changes =
            parse(&self.run(&["status", "--porcelain=v1", "-z", "--untracked-files=all"])?)?;
        changes.retain(|c| c.code != "??" || !protected(&c.path));
        let branch = self
            .value(&["symbolic-ref", "--short", "HEAD"])
            .unwrap_or_default();
        let refs = self.run(&[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes/origin",
        ])?;
        let mut branches: Vec<Branch> = String::from_utf8_lossy(&refs)
            .lines()
            .filter_map(|line| {
                if let Some(name) = line.strip_prefix("refs/heads/") {
                    return Some(Branch {
                        name: name.into(),
                        remote: false,
                    });
                }
                let name = line.strip_prefix("refs/remotes/origin/")?;
                (name != "HEAD").then(|| Branch {
                    name: name.into(),
                    remote: true,
                })
            })
            .collect();
        // Keep local recency order independent of fetches that advance origin.
        branches.sort_by(|a, b| {
            a.remote.cmp(&b.remote).then_with(|| {
                if a.remote {
                    a.name.cmp(&b.name)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        });
        let origin = self.value(&["remote", "get-url", "origin"]).map(|url| {
            if clean_github(&url)
                || url
                    .strip_prefix("git@github.com:")
                    .is_some_and(|s| github_url(s).is_ok())
            {
                url
            } else {
                "origin".into()
            }
        });
        Ok(State {
            initialized: true,
            branches,
            branch,
            origin,
            changes,
            head: self.value(&["rev-parse", "--verify", "HEAD"]),
        })
    }
    fn commit(&self, message: &str) -> Result<()> {
        if message.trim().is_empty() {
            return Err(Error::Message);
        }
        let mut name = self.settings.name.clone();
        let mut email = self.settings.email.clone();
        if name.trim().is_empty() {
            name = self
                .value(&["config", "--get", "user.name"])
                .unwrap_or_default();
        }
        if email.trim().is_empty() {
            email = self
                .value(&["config", "--get", "user.email"])
                .unwrap_or_default();
        }
        if (name.is_empty() || email.is_empty())
            && let Ok(Some(token)) = github::vault::read()
            && let Ok(user) = github::profile(&token)
        {
            if name.is_empty() {
                name = user.name.unwrap_or(user.login);
            }
            if email.is_empty() {
                email = user.email.unwrap_or_default();
            }
        }
        if name.trim().is_empty() || email.trim().is_empty() {
            return Err(Error::Identity);
        }
        self.run(&[&["add", "-A", "--", "."][..], EXCLUSIONS].concat())?;
        let out = Self::output(self.command()?.args([
            "-c",
            &format!("user.name={name}"),
            "-c",
            &format!("user.email={email}"),
            "commit",
            "-m",
            message.trim(),
        ]))?;
        if !out.status.success() {
            return Err(Error::Git);
        }
        Ok(())
    }
    fn bind(&self, name: &str, exists: bool) -> Result<()> {
        let url = if clean_github(name) || (cfg!(test) && Path::new(name).is_absolute()) {
            name.to_owned()
        } else {
            github_url(name)?
        };
        // A separate push URL would keep sending commits to the previous destination.
        if exists
            && (self
                .value(&["config", "--get-all", "remote.origin.pushurl"])
                .is_some()
                || self
                    .value(&["config", "--get-all", "remote.origin.url"])
                    .is_some_and(|urls| urls.lines().count() > 1))
        {
            return Err(Error::Remote);
        }
        self.run(&[
            "remote",
            if exists { "set-url" } else { "add" },
            "origin",
            &url,
        ])?;
        Ok(())
    }
    pub fn history(
        &self,
        head: &str,
        compare: Option<&Branch>,
        skip: usize,
    ) -> Result<Vec<Revision>> {
        let range =
            compare.map_or_else(|| head.to_owned(), |b| format!("{}..{head}", b.reference()));
        let log = self.run(&[
            "log",
            "--no-show-signature",
            "--no-decorate",
            "-z",
            "--format=%H%x00%an%x00%as%x00%s",
            "-n",
            "51",
            &format!("--skip={skip}"),
            &range,
            "--",
        ])?;
        let fields = String::from_utf8_lossy(&log);
        Ok(fields
            .split_terminator('\0')
            .collect::<Vec<_>>()
            .chunks_exact(4)
            .map(|row| Revision {
                hash: row[0].into(),
                author: row[1].into(),
                date: row[2].into(),
                subject: row[3].into(),
            })
            .collect())
    }
    pub fn revision_files(&self, hash: &str) -> Result<Vec<String>> {
        let files = self.run(&[
            "diff-tree",
            "--root",
            "--no-commit-id",
            "--name-only",
            "--diff-merges=first-parent",
            "-r",
            "-z",
            hash,
            "--",
        ])?;
        Ok(String::from_utf8_lossy(&files)
            .split_terminator('\0')
            .map(String::from)
            .collect())
    }
    fn check_checkout(&self, target: &str) -> Result<()> {
        let paths = if self.value(&["rev-parse", "--verify", "HEAD"]).is_some() {
            self.run(&["diff", "--no-renames", "--name-only", "-z", "HEAD", target])?
        } else {
            self.run(&["ls-tree", "-rz", "--name-only", target])?
        };
        if paths
            .split(|b| *b == 0)
            .any(|p| protected(&String::from_utf8_lossy(p)))
        {
            return Err(Error::Protected);
        }
        Ok(())
    }
    fn switch(&self, state: &State, b: &Branch) -> Result<()> {
        if !state.branches.contains(b) || b.name.starts_with('-') {
            return Err(Error::InvalidBranch);
        }
        if !state.changes.is_empty() {
            return Err(Error::Dirty);
        }
        let target = b.reference();
        self.check_checkout(&target)?;
        let mut args = vec!["switch", "--no-overwrite-ignore", "--no-guess"];
        if b.remote {
            args.extend(["--track", "-c", &b.name, &target]);
        } else {
            args.push(&b.name);
        }
        self.run(&args).map_err(|_| Error::InvalidBranch)?;
        Ok(())
    }
    fn transfer(&self, branch: &str, action: &Action) -> Result<Vec<u8>> {
        let push = matches!(action, Action::Push);
        if branch.is_empty() && !matches!(action, Action::Fetch) {
            return Err(Error::Branch);
        }
        let url = if push {
            self.value(&["remote", "get-url", "--push", "--all", "origin"])
        } else {
            self.value(&["remote", "get-url", "origin"])
        }
        .ok_or(Error::Remote)?;
        let mut cmd = self.command()?;
        // Scope the header to this HTTPS repository. No token in argv, config or diagnostics.
        if clean_github(&url)
            && let Ok(Some(token)) = github::vault::read()
        {
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_TRACE") {
                    cmd.env_remove(key);
                }
            }
            cmd.env_remove("GIT_CURL_VERBOSE")
                .env(
                    "MODKLIN_AUTH",
                    format!(
                        "Authorization: Basic {}",
                        STANDARD.encode(format!("x-access-token:{token}"))
                    ),
                )
                .arg(format!("--config-env=http.{url}.extraHeader=MODKLIN_AUTH"))
                .args([
                    "-c",
                    "http.followRedirects=false",
                    "-c",
                    "credential.helper=",
                ]);
        }
        if push {
            cmd.args([
                "push",
                "--set-upstream",
                "origin",
                &format!("HEAD:refs/heads/{branch}"),
            ]);
        } else if matches!(action, Action::Connect(_)) {
            cmd.args(["ls-remote", "--symref", "origin", "HEAD"]);
        } else if matches!(action, Action::Fetch) {
            cmd.args([
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "origin",
                "+refs/heads/*:refs/remotes/origin/*",
            ]);
        } else {
            cmd.args([
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "origin",
                &format!("refs/heads/{branch}"),
            ]);
        }
        let out = Self::output(&mut cmd)?;
        if !out.status.success() {
            return Err(Error::Network);
        }
        if matches!(action, Action::Pull) {
            let fetched = self
                .value(&["rev-parse", "--verify", "FETCH_HEAD"])
                .ok_or(Error::Remote)?;
            self.check_checkout(&fetched)?;
            let current = self.status()?;
            if current.branch != branch {
                return Err(Error::Changed);
            }
            current.check_pull()?;
            self.run(&["merge", "--ff-only", "--no-overwrite-ignore", &fetched])
                .map_err(|_| Error::Conflict)?;
        }
        Ok(out.stdout)
    }
    fn connect(&self, state: &State, name: &str) -> Result<Outcome> {
        if state.head.is_some() {
            return Err(Error::Changed);
        }
        if !state.initialized {
            self.run(&["init", "-b", "main", "."])?;
        }
        if !self.run(&["ls-files", "-z"])?.is_empty() {
            return Err(Error::Dirty);
        }
        self.bind(name, state.origin.is_some())?;
        self.transfer("", &Action::Fetch)?;
        let refs = self.transfer("HEAD", &Action::Connect(name.into()))?;
        let branch = std::str::from_utf8(&refs)
            .map_err(|_| Error::Branch)?
            .lines()
            .find_map(|line| {
                line.strip_prefix("ref: refs/heads/")?
                    .strip_suffix("\tHEAD")
            })
            .ok_or(Error::Branch)?;
        if branch.starts_with('-') || branch == "HEAD" {
            return Err(Error::InvalidBranch);
        }
        let target = format!("refs/remotes/origin/{branch}");
        let mut conflicts = Vec::new();
        for entry in self
            .run(&["ls-tree", "-rz", "--name-only", &target])?
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
        {
            let path = std::str::from_utf8(entry).map_err(|_| Error::Conflict)?;
            let mut local = self.root.clone();
            for component in Path::new(path).components() {
                if !matches!(component, std::path::Component::Normal(_)) {
                    return Err(Error::Protected);
                }
                local.push(component);
                match fs::symlink_metadata(&local) {
                    Ok(meta)
                        if !meta.is_dir() || meta.is_symlink() || local == self.root.join(path) =>
                    {
                        conflicts.push(path.to_owned());
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(_) => return Err(Error::Io),
                    _ => {}
                }
            }
        }
        if !conflicts.is_empty() {
            return Ok(Outcome::Collisions(conflicts));
        }
        self.check_checkout(&target)?;
        self.run(&[
            "checkout",
            "--no-overwrite-ignore",
            "-b",
            branch,
            "--track",
            &target,
        ])
        .map_err(|_| Error::Conflict)?;
        // Joining a pack must not dirty its tracked .gitignore or block the first pull.
        if self.settings.ignore {
            let info = self.root.join(".git/info");
            if info.is_dir() {
                append_rules(&info, "exclude")?;
            }
        }
        Ok(Outcome::Done)
    }
    pub fn apply(&self, action: &Action, expected: &State) -> Result<Outcome> {
        if matches!(action, Action::List) {
            return Ok(Outcome::Repositories(github::repositories()?));
        }
        if matches!(action, Action::Status) {
            return Ok(Outcome::Done);
        }
        let state = self.status()?;
        if state != *expected {
            return Err(Error::Changed);
        }
        if let Action::Connect(name) = action {
            return self.connect(&state, name);
        }
        if let Action::Send(msg) = action {
            if state.origin.is_none() {
                return Err(Error::Remote);
            }
            if !state.changes.is_empty() {
                self.apply(
                    &Action::Commit(if msg.trim().is_empty() {
                        "Update modpack".into()
                    } else {
                        msg.clone()
                    }),
                    expected,
                )?;
            }
            return self.apply(&Action::Push, &self.status()?);
        }
        if matches!(action, Action::Init) {
            if state.initialized {
                return Err(Error::Changed);
            }
            self.run(&["--version"])?;
            if self.settings.ignore {
                ignore(&self.root)?;
            }
            self.run(&["init", "-b", "main", "."])?;
            return Ok(Outcome::Done);
        }
        if !state.initialized {
            return Err(Error::Git);
        }
        if matches!(action, Action::Revert | Action::Commit(_)) {
            if state.changes.is_empty() {
                return Err(Error::Empty);
            }
            for c in &state.changes {
                if c.code.contains('U') || matches!(c.code.as_str(), "AA" | "DD") {
                    return Err(Error::Conflict);
                }
                if protected(&c.path) || c.from.as_deref().is_some_and(protected) {
                    return Err(Error::Protected);
                }
            }
        }
        match action {
            Action::Invite(repo, login) => {
                if state.github_repo() != Some(repo.as_str()) {
                    return Err(Error::Remote);
                }
                if !valid_login(login) {
                    return Err(Error::InvalidLogin);
                }
                let result = github::invite(repo, login).map_err(|e| {
                    if e == github::Error::Service {
                        Error::InvitationFailed
                    } else {
                        e.into()
                    }
                })?;
                return Ok(Outcome::Invitation(result));
            }
            Action::NewBranch(name) => {
                if state.head.is_none() {
                    return Err(Error::NoHead);
                }
                if name.starts_with('-') || name.starts_with("@{") || name == "HEAD" {
                    return Err(Error::InvalidBranch);
                }
                self.run(&["check-ref-format", &format!("refs/heads/{name}")])
                    .map_err(|_| Error::InvalidBranch)?;
                self.run(&["switch", "--no-overwrite-ignore", "-c", name])
                    .map_err(|_| Error::InvalidBranch)?;
            }
            Action::Switch(branch) => self.switch(&state, branch)?,
            Action::Fetch => {
                self.transfer(&state.branch, action)?;
            }
            Action::Commit(message) => self.commit(message)?,
            Action::Revert => {
                if state.head.is_none() {
                    return Err(Error::NoHead);
                }
                self.run(
                    &[
                        &[
                            "stash",
                            "push",
                            "--include-untracked",
                            "-m",
                            "Modklin",
                            "--",
                            ".",
                        ][..],
                        EXCLUSIONS,
                    ]
                    .concat(),
                )?;
            }
            Action::Push => {
                if state.head.is_none() {
                    return Err(Error::NoHead);
                }
                self.transfer(&state.branch, action)?;
            }
            Action::Pull => {
                state.check_pull()?;
                self.transfer(&state.branch, action)?;
            }
            Action::Bind(name) => self.bind(name, state.origin.is_some())?,
            Action::Create(name) => {
                if !valid_part(name.trim()) {
                    return Err(Error::Api);
                }
                let full = github::create_repository(name.trim(), !self.settings.public)?;
                self.bind(&full, state.origin.is_some())?;
            }
            _ => unreachable!(),
        }
        Ok(Outcome::Done)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignore_is_additive() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join(".gitignore");
        fs::write(&file, "# user\r\nlogs/\r\ncustom")?;
        ignore(dir.path())?;
        let once = fs::read_to_string(&file)?;
        assert!(once.starts_with("# user\r\nlogs/\r\ncustom\r\n"));
        assert_eq!(once.matches("logs/").count(), 1);
        ignore(dir.path())?;
        assert_eq!(fs::read_to_string(file)?, once);
        Ok(())
    }
    #[test]
    fn porcelain() -> Result<()> {
        let rows =
            parse(" M config/Лес 1.toml\0?? new.txt\0D  deleted\0R  after\0before\0".as_bytes())?;
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].path, "config/Лес 1.toml");
        assert_eq!(rows[1].code, "??");
        assert_eq!(rows[2].code, "D ");
        assert_eq!(rows[3].from.as_deref(), Some("before"));
        Ok(())
    }
    #[test]
    fn invite_target_is_bound_to_github_origin() {
        let mut state = State::default();
        for url in [
            "https://github.com/user/repo.git",
            "git@github.com:user/repo.git",
        ] {
            state.origin = Some(url.into());
            assert_eq!(state.github_repo(), Some("user/repo"));
        }
        for url in [
            "https://example.com/user/repo",
            "https://github.com/owner/repo?x",
            "https://github.com/user/repo/extra",
        ] {
            state.origin = Some(url.into());
            assert!(state.github_repo().is_none());
        }
        assert!(valid_login("test-user"));
        for bad in ["", "../other", "a/b", "a?b", "-user", "a--b"] {
            assert!(!valid_login(bad));
        }
    }
    #[test]
    fn remote_has_no_credentials() {
        assert_eq!(
            github_url("owner/repo").unwrap(),
            "https://github.com/owner/repo.git"
        );
        for bad in [
            "secret@github.com/owner/repo",
            "owner/repo?token=secret",
            "owner/repo#secret",
            "owner/repo/extra",
        ] {
            assert!(github_url(bad).is_err());
        }
        assert!(!clean_github("https://secret@github.com/owner/repo.git"));
    }
    fn repo(root: &Path) -> Repo {
        let mut s = Settings::default();
        s.name = "Test".into();
        s.email = "test@example.invalid".into();
        Repo::new(root.to_owned(), s)
    }
    #[test]
    fn protected_without_ignore() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut r = repo(dir.path());
        r.settings.ignore = false;
        r.apply(&Action::Init, &State::default())?;
        let cfg = dir.path().join("instance.cfg");
        let text = dir.path().join("test.txt");
        fs::write(&cfg, "private")?;
        fs::write(&text, "initial")?;
        let s = r.status()?;
        assert_eq!(s.changes.len(), 1);
        r.apply(&Action::Commit("first".into()), &s)?;
        assert_eq!(r.value(&["ls-files"]).as_deref(), Some("test.txt"));
        fs::write(&text, "changed")?;
        r.apply(&Action::Revert, &r.status()?)?;
        assert_eq!(fs::read_to_string(text)?, "initial");
        assert_eq!(fs::read_to_string(cfg)?, "private");
        Ok(())
    }
    #[test]
    fn branches_history_and_protection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let r = repo(dir.path());
        r.apply(&Action::Init, &State::default())?;
        r.apply(&Action::Commit("initial".into()), &r.status()?)?;
        let main = Branch {
            name: "main".into(),
            remote: false,
        };
        let s = r.status()?;
        assert_eq!(
            r.apply(&Action::NewBranch("../bad".into()), &s),
            Err(Error::InvalidBranch)
        );
        r.apply(&Action::NewBranch("pack/1.21".into()), &s)?;
        let file = dir.path().join("пример.txt");
        fs::write(&file, "test")?;
        assert_eq!(
            r.apply(&Action::Switch(main.clone()), &r.status()?),
            Err(Error::Dirty)
        );
        assert!(file.exists());
        r.apply(&Action::Commit("новый файл".into()), &r.status()?)?;
        let state = r.status()?;
        assert_eq!(state.branch, "pack/1.21");
        let head = state.head.as_ref().unwrap();
        let log = r.history(head, None, 0)?;
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].subject, "новый файл");
        assert_eq!(log[1].author, "Test");
        assert_eq!(r.history(head, Some(&main), 0)?.len(), 1);
        assert_eq!(r.revision_files(head)?, vec!["пример.txt"]);
        r.apply(&Action::Switch(main), &state)?;
        assert!(!file.exists());
        assert_eq!(r.status()?.branch, "main");
        Ok(())
    }
    #[test]
    fn connect_and_send() -> Result<()> {
        let bare = tempfile::tempdir()?;
        let src = tempfile::tempdir()?;
        let dst = tempfile::tempdir()?;
        repo(bare.path()).run(&["init", "--bare", "-b", "pack", "."])?;
        let a = repo(src.path());
        let b = repo(dst.path());
        let url = bare.path().to_str().unwrap();
        a.run(&["init", "-b", "pack", "."])?;
        a.run(&["remote", "add", "origin", url])?;
        fs::write(a.root.join("config.txt"), "remote")?;
        a.apply(&Action::Send(String::new()), &a.status()?)?;
        assert_eq!(
            a.value(&["log", "-1", "--format=%s"]).unwrap(),
            "Update modpack"
        );
        fs::write(b.root.join("config.txt"), "local")?;
        fs::create_dir(b.root.join("mods"))?;
        fs::write(b.root.join("mods/a.jar"), "jar")?;
        let connect = Action::Connect(url.into());
        assert_eq!(
            b.apply(&connect, &b.status()?)?,
            Outcome::Collisions(vec!["config.txt".into()])
        );
        assert_eq!(fs::read(b.root.join("config.txt"))?, b"local");
        fs::rename(b.root.join("config.txt"), b.root.join("backup"))?;
        b.apply(&connect, &b.status()?)?;
        assert_eq!(b.status()?.branch, "pack");
        assert_eq!(
            b.status()?
                .changes
                .iter()
                .map(|c| c.path.as_str())
                .collect::<Vec<_>>(),
            ["backup"]
        );
        assert_eq!(
            b.value(&["rev-parse", "--abbrev-ref", "@{upstream}"])
                .as_deref(),
            Some("origin/pack")
        );
        assert_eq!(fs::read(b.root.join("mods/a.jar"))?, b"jar");
        for folder in ["minecraft", ".minecraft"] {
            for path in [
                "options.txt",
                "command_history.txt",
                "saves/a",
                "logs/a",
                "screenshots/a",
                "crash-reports/a",
                ".modklin/a",
            ] {
                b.run(&["check-ignore", &format!("{folder}/{path}")])?;
            }
        }
        Ok(())
    }
    #[test]
    fn sync_without_github() -> Result<()> {
        let remote = tempfile::tempdir()?;
        let first = tempfile::tempdir()?;
        let second = tempfile::tempdir()?;
        let mut a = repo(first.path());
        let b = repo(second.path());
        a.settings.ignore = false;
        repo(remote.path()).run(&["init", "--bare", "-b", "main", "."])?;
        for r in [&a, &b] {
            r.apply(&Action::Init, &State::default())?;
            r.run(&["remote", "add", "origin", remote.path().to_str().unwrap()])?;
        }
        let edit = |r: &Repo, text: &str| -> Result<()> {
            fs::write(r.root.join("readme.txt"), text)?;
            r.apply(&Action::Commit(text.into()), &r.status()?)?;
            Ok(())
        };
        assert!(!a.root.join(".gitignore").exists());
        assert!(b.root.join(".gitignore").exists());
        edit(&a, "first")?;
        a.apply(&Action::Push, &a.status()?)?;
        b.apply(&Action::Pull, &b.status()?)?;
        assert_eq!(a.status()?.head, b.status()?.head);
        edit(&b, "second")?;
        b.apply(&Action::Push, &b.status()?)?;
        a.apply(&Action::Pull, &a.status()?)?;
        assert_eq!(fs::read_to_string(a.root.join("readme.txt"))?, "second");
        a.run(&["branch", "other"])?;
        a.run(&["push", "origin", "other"])?;
        b.apply(&Action::Fetch, &b.status()?)?;
        let remote = Branch {
            name: "other".into(),
            remote: true,
        };
        let fetched = b.status()?;
        assert!(fetched.branches.contains(&remote));
        b.apply(&Action::Switch(remote), &fetched)?;
        assert_eq!(b.status()?.branch, "other");
        b.apply(
            &Action::Switch(Branch {
                name: "main".into(),
                remote: false,
            }),
            &b.status()?,
        )?;
        edit(&a, "local")?;
        edit(&b, "remote")?;
        b.apply(&Action::Push, &b.status()?)?;
        let before = a.status()?;
        assert_eq!(a.apply(&Action::Pull, &before), Err(Error::Conflict));
        assert_eq!(before, a.status()?);
        assert_eq!(fs::read_to_string(a.root.join("readme.txt"))?, "local");
        Ok(())
    }
    #[test]
    fn local_cycle() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let r = repo(dir.path());
        r.apply(&Action::Init, &State::default())?;
        let game = dir.path().join(".minecraft");
        for p in [
            "mods/a.jar",
            "saves/world/data",
            "logs/current",
            ".modklin/dump/meta.json",
            "config/demo.toml",
            "scripts/test.zs",
        ] {
            let file = game.join(p);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(file, "sample")?;
        }
        let s = r.status()?;
        assert_eq!(s.changes.len(), 3, "{:?}", s.changes);
        r.apply(&Action::Commit("first".into()), &s)?;
        let clean = r.status()?;
        assert!(clean.changes.is_empty());
        assert_eq!(
            r.apply(&Action::Commit("empty".into()), &clean),
            Err(Error::Empty)
        );
        let file = game.join("config/demo.toml");
        fs::write(&file, "update")?;
        fs::write(game.join("new.txt"), "new")?;
        fs::remove_file(game.join("scripts/test.zs"))?;
        let dirty = r.status()?;
        assert_eq!(dirty.changes.len(), 3);
        r.apply(&Action::Revert, &dirty)?;
        assert_eq!(r.status()?, clean);
        assert_eq!(fs::read_to_string(file)?, "sample");
        assert!(game.join("saves/world/data").exists());
        assert!(r.value(&["stash", "list"]).is_some());
        r.bind("owner/repo", false)?;
        assert_eq!(
            r.value(&["config", "--local", "remote.origin.url"])
                .unwrap(),
            "https://github.com/owner/repo.git"
        );
        Ok(())
    }
}
