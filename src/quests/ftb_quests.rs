//! FTB Quests files, relative to a Minecraft game directory. No UI or game process.
use crate::{
    mc_version_profile::{McVersion, VersionProfile},
    pack_lang::{self, Entries, LocalizedText, Settings},
    snbt::{self, SnbtValue as V},
};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FtbQuestsProfile {
    V2101,
    V2001,
}
use FtbQuestsProfile as Profile;
impl From<VersionProfile> for Profile {
    fn from(p: VersionProfile) -> Self {
        if p.version >= McVersion(1, 21, 0) {
            Self::V2101
        } else {
            Self::V2001
        }
    }
}
pub type Fields = Vec<(String, V)>;
fn get<'a>(fields: &'a Fields, key: &str) -> Option<&'a V> {
    fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}
fn put(fields: &mut Fields, key: &str, value: V) {
    if let Some((_, v)) = fields.iter_mut().find(|(k, _)| k == key) {
        *v = value
    } else {
        fields.push((key.into(), value))
    }
}
trait Codec: Sized {
    fn absent(&self) -> bool {
        false
    }
    fn read(v: &V, p: Profile) -> Option<Self>;
    fn write(&self, p: Profile) -> V;
}
impl Codec for V {
    fn read(v: &V, _: Profile) -> Option<Self> {
        Some(v.clone())
    }
    fn write(&self, _: Profile) -> V {
        self.clone()
    }
}
macro_rules! scalar {
    ($ty:ty,$variant:ident) => {
        impl Codec for $ty {
            fn read(v: &V, _: Profile) -> Option<Self> {
                if let V::$variant(n) = v {
                    Some(n.clone())
                } else {
                    None
                }
            }
            fn write(&self, _: Profile) -> V {
                V::$variant(self.clone())
            }
        }
    };
}
scalar!(String, String);
scalar!(bool, Bool);
scalar!(i32, Int);
scalar!(f32, Float);
impl Codec for i64 {
    fn read(v: &V, _: Profile) -> Option<Self> {
        match v {
            V::Long(n) => Some(*n),
            V::Int(n) => Some((*n).into()),
            _ => None,
        }
    }
    fn write(&self, _: Profile) -> V {
        V::Long(*self)
    }
}
impl Codec for f64 {
    fn read(v: &V, _: Profile) -> Option<Self> {
        match v {
            V::Double(n) => Some(*n),
            V::Float(n) => Some((*n).into()),
            V::Int(n) => Some((*n).into()),
            _ => None,
        }
    }
    fn write(&self, _: Profile) -> V {
        V::Double(*self)
    }
}
impl Codec for [i32; 3] {
    fn read(v: &V, _: Profile) -> Option<Self> {
        if let V::IntArray(a) = v {
            a.as_slice().try_into().ok()
        } else {
            None
        }
    }
    fn write(&self, _: Profile) -> V {
        V::IntArray(self.to_vec())
    }
}
impl<T: Codec> Codec for Option<T> {
    fn absent(&self) -> bool {
        self.is_none()
    }
    fn read(v: &V, p: Profile) -> Option<Self> {
        T::read(v, p).map(Some)
    }
    fn write(&self, p: Profile) -> V {
        self.as_ref().expect("absent fields are omitted").write(p)
    }
}
impl<T: Codec> Codec for Vec<T> {
    fn read(v: &V, p: Profile) -> Option<Self> {
        let V::List(a) = v else { return None };
        a.iter().map(|x| T::read(x, p)).collect()
    }
    fn write(&self, p: Profile) -> V {
        V::List(self.iter().map(|x| x.write(p)).collect())
    }
}

// Each declaration describes the wire key, default and optional always-written fields.
// A value with an unrecognized representation stays in extra.
macro_rules! record {
    ($name:ident { $($f:ident:$t:ty $(=> $key:literal)? $(= $default:expr)?),* $(,)? }
        $([$($force:ident => $wire:literal),*])?) => {
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $(pub $f: $t,)*
            pub extra: Fields,
            /// Input order also distinguishes explicit default values from omitted fields.
            pub order_in_file: Vec<String>,
        }
        impl Default for $name {
            fn default() -> Self {
                Self {
                    $($f: record!(@default $($default)?),)*
                    extra: vec![],
                    order_in_file: vec![],
                }
            }
        }
        impl Codec for $name {
            fn read(v: &V, p: Profile) -> Option<Self> {
                let V::Compound(fields) = v else { return None };
                let mut out = Self::default();
                let opaque = record!(@opaque $name fields);
                for (k,v) in fields {
                    out.order_in_file.push(k.clone());
                    if !opaque || matches!(k.as_str(), "id" | "type" | "title") {
                        match k.as_str() {
                            $(record!(@key $f $($key)?) => {
                                if let Some(value) = <$t>::read(v,p) {
                                    out.$f = value;
                                    continue;
                                }
                            },)*
                            _ => {}
                        }
                    }
                    out.extra.push((k.clone(),v.clone()));
                }
                Some(out)
            }
            fn write(&self, p: Profile) -> V {
                let mut fields = Vec::new();
                let defaults = Self::default();
                $({
                    let key = record!(@key $f $($key)?);
                    if !self.$f.absent() && (self.$f != defaults.$f ||
                        self.order_in_file.iter().any(|k| k == key) && get(&self.extra,key).is_none()) {
                        put(&mut fields,key,self.$f.write(p));
                    }
                })*
                $($(put(&mut fields,$wire,self.$force.write(p));)*)?
                for (k,v) in &self.extra {
                    if get(&fields,k).is_none() {
                        fields.push((k.clone(),v.clone()));
                    }
                }
                fields.sort_by_cached_key(|(k,_)| {
                    self.order_in_file.iter().position(|s| s==k).unwrap_or(usize::MAX)
                });
                V::Compound(fields)
            }
        }
    };
    (@opaque Task $a:ident) => {matches!(get($a,"type"),Some(V::String(s)) if matches!(TaskKind::parse(s),TaskKind::Unknown(_)))};
    (@opaque Reward $a:ident) => {matches!(get($a,"type"),Some(V::String(s)) if matches!(RewardKind::parse(s),RewardKind::Unknown(_)))};
    (@opaque $name:ident $a:ident) => {false};
    (@default) => {Default::default()};
    (@default $d:expr) => {$d};
    (@key $f:ident) => {stringify!($f)};
    (@key $f:ident $k:literal) => {$k};
}

macro_rules! kinds {
    ($name:ident, $default:ident, $($variant:ident=$s:literal),*) => {
        #[derive(Debug, Clone, PartialEq)]
        pub enum $name { $($variant,)* Unknown(String) }
        impl Default for $name {
            fn default() -> Self { Self::$default }
        }
        impl $name {
            fn parse(s: &str) -> Self {
                match s { $($s => Self::$variant,)* _ => Self::Unknown(s.into()) }
            }
            pub(crate) fn name(&self) -> &str {
                match self { $(Self::$variant => $s,)* Self::Unknown(s) => s }
            }
        }
        impl Codec for $name {
            fn read(v: &V, _: Profile) -> Option<Self> {
                if let V::String(s) = v { Some(Self::parse(s)) } else { None }
            }
            fn write(&self, _: Profile) -> V { V::String(self.name().into()) }
        }
    }
}
kinds!(
    TaskKind,
    Item,
    Item = "item",
    Checkmark = "checkmark",
    Kill = "kill",
    Dimension = "dimension",
    Biome = "biome",
    Structure = "structure",
    Advancement = "advancement",
    Xp = "xp",
    Fluid = "fluid",
    Location = "location",
    Observation = "observation",
    Interaction = "interaction",
    Stat = "stat",
    Gamestage = "gamestage",
    Energy = "forge_energy",
    Custom = "custom"
);
kinds!(
    RewardKind,
    Item,
    Item = "item",
    Xp = "xp",
    XpLevels = "xp_levels",
    Choice = "choice",
    Random = "random",
    Loot = "loot",
    AllTable = "all_table",
    Command = "command",
    Advancement = "advancement",
    Gamestage = "gamestage",
    Toast = "toast",
    Custom = "custom",
    Currency = "currency"
);
kinds!(
    MatchComponents,
    None,
    None = "none",
    Fuzzy = "fuzzy",
    Strict = "strict"
);

#[derive(Clone, Debug, PartialEq)]
pub struct QuestItemStack {
    pub id: String,
    pub count: i32,
    pub components: Option<V>,
    pub tag: Option<V>,
    pub extra: Fields,
}
impl QuestItemStack {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            count: 1,
            components: None,
            tag: None,
            extra: vec![],
        }
    }
}
impl Codec for QuestItemStack {
    fn read(v: &V, p: Profile) -> Option<Self> {
        if let V::String(id) = v {
            return Some(Self::new(id));
        }
        let V::Compound(fields) = v else { return None };
        let mut stack = Self::new(String::read(get(fields, "id")?, p)?);
        for (k, v) in fields {
            match (p, k.as_str(), v) {
                (_, "id", _) => {}
                (Profile::V2101, "count", V::Int(n)) => stack.count = *n,
                (Profile::V2001, "Count", V::Byte(n)) => stack.count = (*n).into(),
                (Profile::V2101, "components", _) => stack.components = Some(v.clone()),
                (Profile::V2001, "tag", _) => stack.tag = Some(v.clone()),
                _ => stack.extra.push((k.clone(), v.clone())),
            }
        }
        Some(stack)
    }
    fn write(&self, p: Profile) -> V {
        let mut fields = self.extra.clone();
        put(&mut fields, "id", V::String(self.id.clone()));
        match p {
            Profile::V2101 => {
                put(&mut fields, "count", V::Int(self.count));
                if let Some(v) = &self.components {
                    put(&mut fields, "components", v.clone())
                }
            }
            Profile::V2001 => {
                put(
                    &mut fields,
                    "Count",
                    V::Byte(i8::try_from(self.count).expect("validated legacy stack")),
                );
                if let Some(v) = &self.tag {
                    put(&mut fields, "tag", v.clone())
                }
            }
        }
        V::Compound(fields)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum QuestIcon {
    Item(QuestItemStack),
    Custom(String),
}
impl Codec for QuestIcon {
    fn read(v: &V, p: Profile) -> Option<Self> {
        let stack = QuestItemStack::read(v, p)?;
        let (data, key) = match p {
            Profile::V2101 => (&stack.components, "ftbquests:icon"),
            Profile::V2001 => (&stack.tag, "Icon"),
        };
        if stack.id == "ftbquests:custom_icon"
            && stack.extra.is_empty()
            && stack.count == 1
            && let Some(V::Compound(a)) = data
            && a.len() == 1
            && let Some(V::String(path)) = get(a, key)
        {
            return Some(Self::Custom(path.clone()));
        }
        Some(Self::Item(stack))
    }
    fn write(&self, p: Profile) -> V {
        match self {
            Self::Item(stack) => stack.write(p),
            Self::Custom(path) => {
                let mut stack = QuestItemStack::new("ftbquests:custom_icon");
                let payload =
                    |k: &str| Some(V::Compound(vec![(k.into(), V::String(path.clone()))]));
                match p {
                    Profile::V2101 => stack.components = payload("ftbquests:icon"),
                    Profile::V2001 => stack.tag = payload("Icon"),
                }
                stack.write(p)
            }
        }
    }
}

record!(Data {
    fallback_locale:Option<String>,
    version: i32,
    default_quest_shape: String,
    default_hide_dependency_lines: Option<bool>,
    default_consume_items: Option<bool>,
    default_reward_team: Option<bool>,
});
record!(ChapterGroups {
    chapter_groups: Vec<ChapterGroup>,
});
record!(ChapterGroup {
    id: String,
    title: Option<String>,
    order_index: i32,
});
record!(Chapter {
    id: String,
    default_quest_shape: String,
    default_hide_dependency_lines: Option<bool>,
    filename: String,
    group: String,
    order_index: i32,
    title: Option<String>,
    subtitle: Option<Vec<String>>,
    icon: Option<QuestIcon>,
    hide_dependency_lines: Option<bool>,
    hide_until_deps_visible: Option<bool>,
    hide_until_deps_complete: Option<bool>,
    hide_text_until_complete: Option<bool>,
    can_repeat: Option<bool>,
    require_sequential_tasks: Option<bool>,
    consume_items: Option<bool>,
    only_from_crafting: Option<bool>,
    quests: Vec<Quest>,
    quest_links: Vec<QuestLink>,
    images: Vec<QuestImage>,
});
record!(Quest {
    id: String,
    title: Option<String>,
    subtitle: Option<String>,
    description: Option<Vec<String>>,
    x: f64,
    y: f64,
    size: f64 = 1.,
    shape: String,
    icon: Option<QuestIcon>,
    dependencies: Vec<String>,
    dependency_requirement: String,
    min_required_dependencies: i32,
    repeat_cooldown: Option<i32>,
    hide_dependency_lines: Option<bool>,
    hide_until_deps_visible: Option<bool>,
    hide_until_deps_complete: Option<bool>,
    hide_text_until_complete: Option<bool>,
    can_repeat: Option<bool>,
    require_sequential_tasks: Option<bool>,
    consume_items: Option<bool>,
    only_from_crafting: Option<bool>,
    invisible: Option<bool>,
    optional: Option<bool>,
    repeatable: Option<bool>,
    tasks: Vec<Task>,
    rewards: Vec<Reward>,
});
record!(QuestLink {
    id: String,
    linked_quest: String,
    x: f64,
    y: f64,
    size: f64 = 1.,
    shape: String,
});
record!(QuestImage {
    id: String,
    title: Option<String>,
    x: f64,
    y: f64,
    width: f64 = 1.,
    height: f64 = 1.,
    rotation: f64,
    image: String,
    color: i32 = 16777215,
    alpha: i32 = 255,
    order: i32,
    dev: bool,
    corner: bool,
    position_locked: bool,
    text_on_image: bool,
    text_shadow: bool,
    text_inset: f64,
    text_h_align: String,
    text_v_align: String,
    dependency: String,
    click_action: Option<V>,
} [width => "width",height => "height"]);
record!(Task {
    id: String,
    kind: TaskKind => "type",
    title: Option<String>,
    item: Option<QuestItemStack>,
    count: Option<i64>,
    match_components: Option<MatchComponents>,
    consume_items: Option<bool>,
    only_from_crafting: Option<bool>,
    entity: String,
    entity_type_tag: String => "entityTypeTag",
    value: Option<i64>,
    points: Option<bool>,
    dimension: String,
    biome: String,
    structure: String,
    advancement: String,
    fluid: Option<Fluid>,
    amount: Option<i64>,
    location: Option<[i32;3]>,
    position: Option<[i32;3]>,
    observe_type: String,
    observe: String => "to_observe",
    observation_type: String,
    block: String,
    stat: String,
    stat_type: String,
    stage: String,
    custom_id: String,
} [kind => "type"]);
record!(Reward {
    id: String,
    kind: RewardKind => "type",
    title: Option<String>,
    item: Option<QuestItemStack>,
    count: Option<i64>,
    xp: Option<i32>,
    levels: Option<i32> => "xp_levels",
    table_id: Option<i64>,
    command: String,
    permission_level: Option<i32>,
    advancement: String,
    stage: String,
    message: String,
    custom_id: String,
    currency: String,
    amount: Option<i64>,
    team_reward: Option<bool>,
    auto_claim: String,
    weight: f32 = 1.,
} [kind => "type"]);
#[derive(Clone, Debug, PartialEq)]
pub struct StageCommand {
    pub stage: String,
    pub remove: bool,
    pub silent: bool,
}
impl StageCommand {
    /// Keep nonstandard trailing arguments intact until the user changes notification mode.
    pub fn parse(command: &str) -> Option<(Self, &str)> {
        let (remove, tail) = if let Some(s) = command.strip_prefix("astages add @s ") {
            (false, s)
        } else {
            (true, command.strip_prefix("astages remove @s ")?)
        };
        let stage = tail.split_whitespace().next()?;
        let suffix = tail.strip_prefix(stage)?;
        let silent = suffix == " false false false";
        crate::astages::valid_stage(stage).then(|| {
            (
                Self {
                    stage: stage.into(),
                    remove,
                    silent,
                },
                if silent { "" } else { suffix },
            )
        })
    }
    pub fn apply(&self, r: &mut Reward, profile: Profile, title: &str) {
        r.kind = RewardKind::Command;
        r.command = format!(
            "astages {} @s {}{}",
            if self.remove { "remove" } else { "add" },
            self.stage,
            if self.silent {
                " false false false"
            } else {
                ""
            }
        );
        if profile == Profile::V2101 {
            r.permission_level = Some(2)
        }
        r.title = Some(format!("{title}: {}", self.stage));
    }
}
#[test]
fn astages_command_roundtrip() {
    for action in ["add", "remove"] {
        for suffix in ["", " false false false"] {
            let text = format!("astages {action} @s steel_2{suffix}");
            let (cmd, rest) = StageCommand::parse(&text).unwrap();
            assert!(rest.is_empty());
            assert_eq!(cmd.remove, action == "remove");
            assert_eq!(cmd.silent, !suffix.is_empty());
            let mut r = Reward::default();
            cmd.apply(&mut r, Profile::V2101, "Stage");
            let saved = Reward::read(&r.write(Profile::V2101), Profile::V2101).unwrap();
            assert_eq!(saved.command, text);
            assert_eq!(saved.permission_level, Some(2));
            assert_eq!(saved.kind, RewardKind::Command);
            assert_eq!(saved.title.as_deref(), Some("Stage: steel_2"));
        }
    }
    let (cmd, rest) = StageCommand::parse("astages add @s steel true false true").unwrap();
    assert_eq!(cmd.stage, "steel");
    assert_eq!(rest, " true false true");
    for text in [
        "astages add @a steel",
        "/astages remove @s steel",
        "astages add @s ",
    ] {
        assert!(StageCommand::parse(text).is_none());
    }
}
record!(RewardTable {
    id: String,
    title: Option<String>,
    loot_size: Option<i32>,
    empty_weight: Option<f32>,
    use_title: Option<bool>,
    hide_tooltip: Option<bool>,
    rewards: Vec<Reward>,
});

#[derive(Clone, Debug, PartialEq)]
pub enum Fluid {
    Stack(Fields),
    Legacy(String),
}
impl Codec for Fluid {
    fn read(v: &V, p: Profile) -> Option<Self> {
        match (p, v) {
            (Profile::V2101, V::Compound(a)) => Some(Self::Stack(a.clone())),
            (Profile::V2001, V::String(id)) => Some(Self::Legacy(id.clone())),
            _ => None,
        }
    }
    fn write(&self, _: Profile) -> V {
        match self {
            Self::Stack(a) => V::Compound(a.clone()),
            Self::Legacy(id) => V::String(id.clone()),
        }
    }
}
fn quest_root(game: &Path) -> PathBuf {
    game.join("config").join("ftbquests").join("quests")
}
#[derive(Clone, Debug)]
pub struct FtbQuests {
    pub profile: Profile,
    pub data: Data,
    pub groups: ChapterGroups,
    /// Keys are file stems, independent of the embedded filename field.
    pub chapters: BTreeMap<String, Chapter>,
    pub reward_tables: BTreeMap<String, RewardTable>,
    pub lang: BTreeMap<String, Fields>,
    pub settings: Settings,
    managed: HashSet<String>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum QuestValidationIssue {
    DuplicateId(String),
    MissingDependency(String, String),
    MissingLinkedQuest(String, String),
    MissingTable(String, i64),
    DependencyLimit(String, i32),
}
fn invalid(s: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.into())
}
fn read_file<T: Codec>(path: &Path, p: Profile) -> io::Result<T> {
    let text = file_io("read", path, || fs::read_to_string(path))?;
    let v = snbt::parse(&text).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    T::read(&v, p).ok_or_else(|| invalid(format!("invalid {}", path.display())))
}
fn read_dir<T: Codec>(path: &Path, p: Profile) -> io::Result<BTreeMap<String, T>> {
    let mut files = BTreeMap::new();
    if !file_io("read", path, || path.try_exists())? {
        return Ok(files);
    }
    for entry in file_io("read", path, || fs::read_dir(path))? {
        let path = entry
            .map_err(|err| io::Error::new(err.kind(), describe_error("read", path, &err)))?
            .path();
        if path.extension().is_some_and(|s| s == "snbt") {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| invalid("invalid filename"))?;
            files.insert(name.into(), read_file(&path, p)?);
        }
    }
    Ok(files)
}
impl Codec for Fields {
    fn read(v: &V, _: Profile) -> Option<Self> {
        if let V::Compound(a) = v {
            Some(a.clone())
        } else {
            None
        }
    }
    fn write(&self, _: Profile) -> V {
        V::Compound(self.clone())
    }
}
fn check_name(s: &str) -> io::Result<()> {
    if s.is_empty() || s == "." || s == ".." || s.contains(['/', '\\', ':', '\0']) {
        return Err(invalid("invalid filename"));
    }
    Ok(())
}
fn blocked(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock
    ) || matches!(e.raw_os_error(), Some(32 | 5))
}
fn describe_error(op: &str, path: &Path, err: &io::Error) -> String {
    let code = err
        .raw_os_error()
        .map(|n| format!(" [raw_os_error={n}]"))
        .unwrap_or_default();
    format!("{op} {}: {err}{code}", path.display())
}
fn file_io<T>(op_name: &str, path: &Path, mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut retries = 0;
    loop {
        match op() {
            Ok(v) => return Ok(v),
            Err(e) if retries < 5 && blocked(&e) => {
                std::thread::sleep(std::time::Duration::from_millis(50 + 20 * retries));
                retries += 1;
            }
            Err(e) => {
                return Err(io::Error::new(e.kind(), describe_error(op_name, path, &e)));
            }
        }
    }
}
fn persist(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut rename_error = None;
    file_io("write", path, || {
        rename_error = None;
        let parent = path.parent().unwrap();
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::Builder::new()
            .suffix(".tmp")
            .tempfile_in(parent)?;
        tmp.write_all(bytes)?;
        match tmp.persist(path) {
            Ok(_) => Ok(()),
            Err(e) if blocked(&e.error) => {
                rename_error = Some(e.error);
                drop(e.file);
                fs::write(path, bytes)
            }
            Err(e) => Err(io::Error::new(
                e.error.kind(),
                describe_error("rename", path, &e.error),
            )),
        }
    })
    .map_err(|err| match rename_error {
        Some(rename) => io::Error::new(
            err.kind(),
            format!("{}; {err}", describe_error("rename", path, &rename)),
        ),
        None => err,
    })
}
// Some pre-migration books store a single paragraph as a scalar.
fn inline_list(extra: &mut Fields, key: &str, target: &mut Option<Vec<String>>) {
    if let Some(i) = extra
        .iter()
        .position(|(k, v)| k == key && matches!(v, V::String(_)))
        && let V::String(s) = extra.remove(i).1
    {
        *target = Some(vec![s])
    }
}
fn normalize_paragraphs(value: &mut V) {
    const BREAK: &str = "{@pagebreak}";
    let V::List(lines) = value else { return };
    let needs_split =
        |v: &V| matches!(v,V::String(s) if s.contains('\n') || (s!=BREAK && s.contains(BREAK)));
    if !lines.iter().any(needs_split) {
        return;
    }
    for line in std::mem::take(lines) {
        let V::String(text) = line else {
            lines.push(line);
            continue;
        };
        for paragraph in text.split('\n') {
            if paragraph.is_empty() {
                lines.push(V::String(String::new()));
                continue;
            }
            for (i, s) in paragraph.split(BREAK).enumerate() {
                if i > 0 {
                    lines.push(V::String(BREAK.into()));
                }
                if !s.is_empty() {
                    lines.push(V::String(s.into()));
                }
            }
        }
    }
}
fn text_key(key: &str) -> Option<(&str, u64, &str)> {
    let mut parts = key.split('.');
    if let (Some(kind), Some(id), Some(field), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
        && matches!(
            (kind, field),
            (
                "chapter_group"
                    | "chapter"
                    | "quest"
                    | "image"
                    | "task"
                    | "reward"
                    | "reward_table",
                "title"
            ) | ("chapter", "chapter_subtitle")
                | ("quest", "quest_subtitle" | "quest_desc")
        )
        && id.len() <= 16
        && id.bytes().all(|c| c.is_ascii_hexdigit())
        && let Ok(n) = u64::from_str_radix(id, 16)
    {
        return Some((kind, n, field));
    }
    None
}
pub(crate) fn canonical(key: &str) -> String {
    match text_key(key) {
        Some((kind, n, field)) => format!("{kind}.{n:016X}.{field}"),
        None => key.into(),
    }
}
pub(crate) fn filled(v: &V) -> bool {
    match v {
        V::String(s) => !s.trim().is_empty(),
        V::List(lines) => lines.iter().any(filled),
        _ => false,
    }
}
fn as_lines(v: &V) -> Vec<String> {
    match v {
        V::String(s) => vec![s.clone()],
        V::List(lines) => lines
            .iter()
            .filter_map(|v| String::read(v, Profile::V2101))
            .collect(),
        _ => vec![],
    }
}
fn component(s: &str) -> Option<String> {
    if !s.starts_with('{') {
        return None;
    }
    let v = serde_json::from_str::<serde_json::Value>(s).ok()?;
    let k = v["translate"].as_str()?;
    (k.starts_with("modklin.ftb.") && v.as_object()?.len() == 1).then(|| k.to_owned())
}
type Assets = BTreeMap<String, BTreeMap<String, String>>;
fn legacy_assets(game: &Path) -> io::Result<Assets> {
    let mut out = Assets::new();
    let dir = "kubejs/assets/modklin/lang";
    let Some(path) = crate::tooltips::existing_safe_path(game, dir)? else {
        return Ok(out);
    };
    for file in fs::read_dir(path)? {
        let file = file?.path();
        if file.extension().is_none_or(|v| v != "json") {
            continue;
        }
        let Some(code) = file
            .file_stem()
            .and_then(|v| v.to_str())
            .filter(|v| pack_lang::valid(v))
        else {
            continue;
        };
        if let Some(raw) = pack_lang::read(game, &format!("{dir}/{code}.json"))? {
            let map: BTreeMap<String, serde_json::Value> = serde_json::from_slice(&raw)?;
            out.insert(
                code.into(),
                map.into_iter()
                    .filter(|(k, _)| k.starts_with("modklin.ftb."))
                    .filter_map(|(k, v)| Some((k, v.as_str()?.to_owned())))
                    .collect(),
            );
        }
    }
    Ok(out)
}

// Index once for the full book. Only fields visited below belong to the editor.
#[derive(Default)]
struct TextPass {
    fields: BTreeMap<String, BTreeMap<String, V>>,
    keys: HashSet<String>,
    fallback: String,
    assets: Option<Assets>,
    missing_component: Option<String>,
    saving: bool,
    inline: bool,
    multilingual: bool,
    entries: Entries,
}
impl TextPass {
    fn field<T: Codec>(&mut self, kind: &str, id: &str, name: &str, inline: &mut Option<T>) {
        let original = format!("{kind}.{id}.{name}");
        let key = canonical(&original);
        self.keys.insert(key.clone());
        let list = matches!(name, "chapter_subtitle" | "quest_desc");
        let value = |mut lines: Vec<String>| {
            if list {
                lines.write(Profile::V2101)
            } else {
                V::String(lines.pop().unwrap_or_default())
            }
        };
        for fields in self.fields.values_mut() {
            // Older Modklin builds used the literal object ID. Only migrate
            // aliases of objects we actually opened, never arbitrary manual keys.
            if original != key
                && let Some(v) = fields.remove(&original)
            {
                fields.entry(key.clone()).or_insert(v);
            }
            if let Some(v) = fields.get_mut(&key) {
                if !filled(v) {
                    fields.remove(&key);
                } else if list && matches!(v, V::String(_)) {
                    *v = value(as_lines(v))
                }
            }
        }
        if let Some(old) = inline.take() {
            let old = old.write(Profile::V2101);
            let lines = as_lines(&old);
            if let Some(assets) = &self.assets
                && lines.iter().any(|s| component(s).is_some())
            {
                for k in lines.iter().filter_map(|s| component(s)) {
                    if !assets.values().any(|m| m.contains_key(&k)) {
                        self.missing_component = Some(k);
                    }
                }
                for (code, map) in assets {
                    let translated: Vec<_> = lines
                        .iter()
                        .map(|s| match component(s) {
                            Some(k) => map.get(&k).cloned().unwrap_or_default(),
                            None => s.clone(),
                        })
                        .collect();
                    let v = value(translated);
                    if filled(&v) {
                        self.fields
                            .entry(code.clone())
                            .or_default()
                            .insert(key.clone(), v);
                    }
                }
            } else if filled(&old) && !self.fields.values().any(|m| m.contains_key(&key)) {
                self.fields
                    .entry(self.fallback.clone())
                    .or_default()
                    .insert(key.clone(), old);
            }
        }
        if name == "quest_desc" {
            for fields in self.fields.values_mut() {
                if let Some(v) = fields.get_mut(&key) {
                    normalize_paragraphs(v);
                }
            }
        }
        if !self.saving {
            return;
        }
        let Some(first) = self.fields.values().find_map(|m| m.get(&key)).cloned() else {
            return;
        };
        if !self.inline {
            self.fields
                .entry(self.fallback.clone())
                .or_default()
                .entry(key)
                .or_insert(first);
            return;
        }
        if !self.multilingual {
            *inline = T::read(&first, Profile::V2001);
            return;
        }
        let mut rows = Vec::<LocalizedText>::new();
        for (code, fields) in &self.fields {
            if let Some(v) = fields.get(&key) {
                for (i, s) in as_lines(v).into_iter().enumerate() {
                    if rows.len() <= i {
                        rows.push(LocalizedText::default())
                    }
                    rows[i].set(code, s)
                }
            }
        }
        let base = format!("modklin.ftb.{}", key.replace(".quest_desc", ".desc"));
        let mut components = vec![];
        for (i, row) in rows.into_iter().enumerate() {
            if row.is_empty() {
                components.push(String::new());
                continue;
            }
            let k = if list {
                format!("{base}.{}", i + 1)
            } else {
                base.clone()
            };
            components.push(serde_json::json!({"translate":k}).to_string());
            self.entries.insert(k, row);
        }
        *inline = T::read(&value(components), Profile::V2001);
    }
}
impl FtbQuests {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            data: Data::default(),
            groups: ChapterGroups::default(),
            chapters: BTreeMap::new(),
            reward_tables: BTreeMap::new(),
            lang: BTreeMap::new(),
            settings: Default::default(),
            managed: Default::default(),
        }
    }
    pub fn load(game: &Path, version: VersionProfile) -> io::Result<Self> {
        let root = quest_root(game);
        let p = Profile::from(version);
        let groups = root.join("chapter_groups.snbt");
        let mut project = Self {
            profile: p,
            data: read_file(&root.join("data.snbt"), p)?,
            groups: if file_io("read", &groups, || groups.try_exists())? {
                read_file(&groups, p)?
            } else {
                ChapterGroups::default()
            },
            chapters: read_dir(&root.join("chapters"), p)?,
            reward_tables: read_dir(&root.join("reward_tables"), p)?,
            lang: if p == Profile::V2101 {
                read_dir(&root.join("lang"), p)?
            } else {
                Default::default()
            },
            settings: Settings::load(game)?,
            managed: Default::default(),
        };
        project.ensure_ids();
        let assets = if p == Profile::V2001 {
            Some(legacy_assets(game)?)
        } else {
            None
        };
        project.localize(TextPass {
            assets,
            ..Default::default()
        })?;
        Ok(project)
    }
    #[cfg(test)]
    pub fn translation(&self, locale: &str, key: &str) -> Option<&V> {
        get(self.lang.get(locale)?, &canonical(key))
    }
    pub fn set_translation(&mut self, locale: &str, key: &str, value: V) {
        put(
            self.lang.entry(locale.into()).or_default(),
            &canonical(key),
            value,
        )
    }
    pub fn fallback(&self) -> &str {
        self.data
            .fallback_locale
            .as_deref()
            .filter(|v| pack_lang::valid(v))
            .unwrap_or("en_us")
    }
    fn translated_keys(&self) -> impl Iterator<Item = &str> {
        self.lang.values().flatten().filter_map(|(key, v)| {
            (filled(v)
                && text_key(key).is_some_and(|(_, id, _)| {
                    key.split('.')
                        .nth(1)
                        .is_some_and(|part| part.len() == 16 && id != 0)
                }))
            .then_some(key.as_str())
        })
    }
    pub fn output_locales(&self) -> Vec<&str> {
        let mut codes: Vec<_> = self.lang.keys().map(String::as_str).collect();
        if !codes.contains(&self.fallback()) && self.translated_keys().next().is_some() {
            codes.push(self.fallback())
        }
        codes
    }
    pub fn missing(&self, locale: &str) -> usize {
        let mut all: HashSet<_> = self.translated_keys().collect();
        if let Some(fields) = self.lang.get(locale) {
            for (key, v) in fields {
                if filled(v) {
                    all.remove(key.as_str());
                }
            }
        }
        all.len()
    }
    fn localize(&mut self, mut pass: TextPass) -> io::Result<Entries> {
        pass.fallback = self.fallback().into();
        self.settings.include(&pass.fallback);
        pass.fields = std::mem::take(&mut self.lang)
            .into_iter()
            .map(|(code, fields)| (code, fields.into_iter().collect()))
            .collect();
        for g in &mut self.groups.chapter_groups {
            pass.field("chapter_group", &g.id, "title", &mut g.title)
        }
        for c in self.chapters.values_mut() {
            inline_list(&mut c.extra, "subtitle", &mut c.subtitle);
            pass.field("chapter", &c.id, "title", &mut c.title);
            pass.field("chapter", &c.id, "chapter_subtitle", &mut c.subtitle);
            for im in &mut c.images {
                pass.field("image", &im.id, "title", &mut im.title)
            }
            for q in &mut c.quests {
                inline_list(&mut q.extra, "description", &mut q.description);
                pass.field("quest", &q.id, "title", &mut q.title);
                pass.field("quest", &q.id, "quest_subtitle", &mut q.subtitle);
                pass.field("quest", &q.id, "quest_desc", &mut q.description);
                for t in &mut q.tasks {
                    pass.field("task", &t.id, "title", &mut t.title)
                }
                for r in &mut q.rewards {
                    pass.field("reward", &r.id, "title", &mut r.title)
                }
            }
        }
        for table in self.reward_tables.values_mut() {
            pass.field("reward_table", &table.id, "title", &mut table.title);
            for r in &mut table.rewards {
                pass.field("reward", &r.id, "title", &mut r.title)
            }
        }

        let deleted: HashSet<_> = self.managed.difference(&pass.keys).collect();
        for (code, fields) in pass.fields {
            self.settings.include(&code);
            self.lang.insert(
                code,
                fields
                    .into_iter()
                    .filter(|(k, _)| !deleted.contains(k))
                    .collect(),
            );
        }
        self.managed = pass.keys;
        if let Some(k) = pass.missing_component {
            return Err(invalid(format!("kubejs/assets/modklin/lang: {k}")));
        }
        Ok(pass.entries)
    }
    pub(crate) fn ids(&self) -> impl Iterator<Item = &str> {
        self.groups
            .chapter_groups
            .iter()
            .map(|g| g.id.as_str())
            .chain(self.chapters.values().flat_map(|c| {
                std::iter::once(c.id.as_str())
                    .chain(c.images.iter().map(|i| i.id.as_str()))
                    .chain(c.quest_links.iter().map(|l| l.id.as_str()))
                    .chain(c.quests.iter().flat_map(|q| {
                        std::iter::once(q.id.as_str())
                            .chain(q.tasks.iter().map(|t| t.id.as_str()))
                            .chain(q.rewards.iter().map(|r| r.id.as_str()))
                    }))
            }))
            .chain(self.reward_tables.values().flat_map(|t| {
                std::iter::once(t.id.as_str()).chain(t.rewards.iter().map(|r| r.id.as_str()))
            }))
            .filter(|s| !s.is_empty())
    }
    pub fn validate(&self) -> Vec<QuestValidationIssue> {
        use QuestValidationIssue::*;
        let mut issues = vec![];
        let mut seen = HashSet::new();
        for id in self.ids() {
            if !seen.insert(id.to_ascii_uppercase()) {
                issues.push(DuplicateId(id.into()))
            }
        }
        let quests: HashSet<_> = self
            .chapters
            .values()
            .flat_map(|c| &c.quests)
            .map(|q| q.id.to_ascii_uppercase())
            .collect();
        let tables: HashSet<_> = self
            .reward_tables
            .values()
            .filter_map(|t| snbt::parse_id(&t.id))
            .collect();
        for c in self.chapters.values() {
            for l in &c.quest_links {
                if !quests.contains(&l.linked_quest.to_ascii_uppercase()) {
                    issues.push(MissingLinkedQuest(l.id.clone(), l.linked_quest.clone()))
                }
            }
            for q in &c.quests {
                if q.min_required_dependencies > 127 {
                    issues.push(DependencyLimit(q.id.clone(), q.min_required_dependencies))
                }
                for dep in &q.dependencies {
                    if !quests.contains(&dep.to_ascii_uppercase()) {
                        issues.push(MissingDependency(q.id.clone(), dep.clone()))
                    }
                }
            }
        }
        for r in self
            .chapters
            .values()
            .flat_map(|c| &c.quests)
            .flat_map(|q| &q.rewards)
            .chain(self.reward_tables.values().flat_map(|t| &t.rewards))
        {
            if let Some(id) = r.table_id
                && !tables.contains(&id)
            {
                issues.push(MissingTable(r.id.clone(), id))
            }
        }
        issues
    }

    fn check_profile(&self) -> io::Result<()> {
        let stack = |s: &QuestItemStack| match self.profile {
            Profile::V2001 if i8::try_from(s.count).is_err() || s.components.is_some() => {
                Err(invalid(format!("invalid legacy stack: {}", s.id)))
            }
            Profile::V2101 if s.tag.is_some() => Err(invalid(format!("legacy tag: {}", s.id))),
            _ => Ok(()),
        };
        let icon = |i: &Option<QuestIcon>| {
            if let Some(QuestIcon::Item(s)) = i {
                stack(s)?
            }
            Ok::<_, io::Error>(())
        };
        for c in self.chapters.values() {
            icon(&c.icon)?;
            for q in &c.quests {
                icon(&q.icon)?;
                for t in &q.tasks {
                    if let Some(s) = &t.item {
                        stack(s)?
                    }
                    if matches!(
                        (self.profile, &t.fluid),
                        (Profile::V2001, Some(Fluid::Stack(_)))
                            | (Profile::V2101, Some(Fluid::Legacy(_)))
                    ) {
                        return Err(invalid(format!("incorrect fluid format: {}", t.id)));
                    }
                }
            }
        }
        for r in self
            .chapters
            .values()
            .flat_map(|c| &c.quests)
            .flat_map(|q| &q.rewards)
            .chain(self.reward_tables.values().flat_map(|t| &t.rewards))
        {
            if let Some(s) = &r.item {
                stack(s)?
            }
        }
        Ok(())
    }

    /// Explicit save. Keep generated entry IDs on the model for subsequent saves.
    pub fn reindex(&mut self) {
        for (i, g) in self.groups.chapter_groups.iter_mut().enumerate() {
            g.order_index = i as i32;
        }
        let mut chapters: Vec<_> = self.chapters.values_mut().collect();
        chapters.sort_by_key(|c| c.order_index);
        let mut counts = BTreeMap::new();
        for c in chapters {
            let index = counts.entry(&c.group).or_insert(0);
            c.order_index = *index;
            *index += 1;
        }
    }
    pub fn move_chapter(&mut self, key: &str, group: String) {
        if let Some(c) = self.chapters.get_mut(key)
            && c.group != group
        {
            c.group = group;
            c.order_index = i32::MAX;
            self.reindex();
        }
    }
    #[allow(dead_code)]
    pub fn save(&mut self, game: &Path) -> io::Result<()> {
        self.write_files(game, &mut ChapterFiles::default())
    }
    fn ensure_ids(&mut self) {
        let mut ids = self.ids().map(str::to_ascii_uppercase).collect();
        let mut ensure_id = |id: &mut String| {
            if id.is_empty() {
                *id = snbt::new_id(&mut ids);
            }
        };
        for g in &mut self.groups.chapter_groups {
            ensure_id(&mut g.id)
        }
        for c in self.chapters.values_mut() {
            ensure_id(&mut c.id);
            for i in &mut c.images {
                ensure_id(&mut i.id)
            }
            for q in &mut c.quests {
                ensure_id(&mut q.id);
                for t in &mut q.tasks {
                    ensure_id(&mut t.id)
                }
                for r in &mut q.rewards {
                    ensure_id(&mut r.id)
                }
            }
        }
        for table in self.reward_tables.values_mut() {
            ensure_id(&mut table.id)
        }
        for r in self.reward_tables.values_mut().flat_map(|t| &mut t.rewards) {
            if r.id.is_empty() {
                r.id = snbt::new_id(&mut ids)
            }
        }
    }
    fn write_files(&mut self, game: &Path, files: &mut ChapterFiles) -> io::Result<()> {
        let p = self.profile;
        self.check_profile()?;
        for name in self
            .chapters
            .keys()
            .chain(self.reward_tables.keys())
            .chain(self.lang.keys())
        {
            check_name(name)?
        }
        self.ensure_ids();
        for t in self
            .chapters
            .values_mut()
            .flat_map(|c| &mut c.quests)
            .flat_map(|q| &mut q.tasks)
        {
            if t.kind == TaskKind::Kill {
                t.entity_type_tag = t.entity_type_tag.trim_start_matches('#').into()
            }
        }
        if p == Profile::V2001 {
            self.localize(TextPass::default())?;
            let mut wire = self.clone();
            let multilingual = self
                .lang
                .iter()
                .any(|(code, fields)| code != "en_us" && fields.iter().any(|(_, v)| filled(v)));
            let entries = wire.localize(TextPass {
                saving: true,
                inline: true,
                multilingual,
                ..Default::default()
            })?;
            pack_lang::sync_modklin_lang_files(
                game,
                &self.settings,
                pack_lang::Export {
                    ftb: Some(entries),
                    ..Default::default()
                },
            )?;
            wire.lang.clear();
            return wire.persist_book(game, files);
        }
        self.localize(TextPass {
            saving: true,
            ..Default::default()
        })?;
        self.settings.save_settings(game)?;
        self.persist_book(game, files)
    }
    fn persist_book(&self, game: &Path, files: &mut ChapterFiles) -> io::Result<()> {
        let root = quest_root(game);
        let p = self.profile;
        persist(
            &root.join("data.snbt"),
            format!("{}\n", self.data.write(p)).as_bytes(),
        )?;
        files.initialized = true;
        persist(
            &root.join("chapter_groups.snbt"),
            format!("{}\n", self.groups.write(p)).as_bytes(),
        )?;
        let mut stale: std::collections::BTreeSet<_> = files.originals.keys().cloned().collect();
        let mut save = |dir: &str, name: &str, value: V| -> io::Result<()> {
            let relative = Path::new(dir).join(format!("{name}.snbt"));
            let bytes = format!("{value}\n").into_bytes();
            persist(&root.join(&relative), &bytes)?;
            stale.remove(&relative);
            files.originals.insert(relative, bytes);
            Ok(())
        };
        for (name, c) in &self.chapters {
            save("chapters", name, c.write(p))?
        }
        for (name, t) in &self.reward_tables {
            save("reward_tables", name, t.write(p))?
        }
        for (name, l) in &self.lang {
            save("lang", name, l.write(p))?
        }
        // Only remove files we opened or wrote, after every replacement succeeded.
        for relative in stale {
            let path = root.join(&relative);
            verify_original(&path, &files.originals[&relative], "delete")?;
            remove_if_present(&path)?;
            files.originals.remove(&relative);
        }
        Ok(())
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    file_io("delete", path, || match fs::remove_file(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    })
}
fn verify_original(path: &Path, original: &[u8], operation: &str) -> io::Result<()> {
    match file_io("read", path, || fs::read(path)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
        Ok(bytes) if bytes != original => Err(invalid(format!(
            "{operation} {}: file changed on disk since opening",
            path.display()
        ))),
        Ok(_) => Ok(()),
    }
}

#[derive(Clone, Default)]
pub struct ChapterFiles {
    pub initialized: bool,
    originals: BTreeMap<PathBuf, Vec<u8>>,
}
impl ChapterFiles {
    pub fn open(game: &Path, version: VersionProfile) -> io::Result<(FtbQuests, Self)> {
        let root = quest_root(game);
        let data = root.join("data.snbt");
        let initialized = file_io("read", &data, || data.try_exists())?;
        let doc = if initialized {
            FtbQuests::load(game, version)?
        } else {
            if file_io("read", &root, || root.try_exists())?
                && file_io("read", &root, || fs::read_dir(&root)?.next().transpose())?.is_some()
            {
                return Err(invalid(format!(
                    "read {}: missing data.snbt in non-empty quest directory",
                    data.display()
                )));
            }
            let mut doc = FtbQuests::new(version.into());
            doc.settings = Settings::load(game)?;
            doc.data.version = 13;
            doc
        };
        let mut originals = BTreeMap::new();
        for (dir, name) in doc
            .chapters
            .keys()
            .map(|n| ("chapters", n))
            .chain(doc.reward_tables.keys().map(|n| ("reward_tables", n)))
            .chain(
                doc.lang
                    .keys()
                    .filter(|_| doc.profile == Profile::V2101)
                    .map(|n| ("lang", n)),
            )
        {
            check_name(name)?;
            let relative = Path::new(dir).join(format!("{name}.snbt"));
            let path = root.join(&relative);
            match file_io("read", &path, || fs::read(&path)) {
                // Localization can create en_us in memory before its first save.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                result => {
                    originals.insert(relative, result?);
                }
            }
        }
        Ok((
            doc,
            Self {
                initialized,
                originals,
            },
        ))
    }
    pub fn save(&mut self, game: &Path, doc: &mut FtbQuests) -> io::Result<()> {
        let root = quest_root(game);
        for (relative, original) in &self.originals {
            verify_original(&root.join(relative), original, "save")?;
        }
        doc.write_files(game, self)
    }
}

pub fn texture(game: &Path, resource: &str) -> Option<image::RgbaImage> {
    let (ns, path) = resource.split_once(':')?;
    if !path.ends_with(".png")
        || std::iter::once(ns).chain(path.split('/')).any(|part| {
            check_name(part).is_err()
                || !part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
    {
        return None;
    }
    let relative = path
        .split('/')
        .fold(Path::new("assets").join(ns), |dir, part| dir.join(part));
    let read = |base: PathBuf| {
        let file = base.join(&relative);
        read_png(file)
    };
    read(game.join("kubejs")).or_else(|| {
        fs::read_dir(game.join("resourcepacks"))
            .ok()?
            .flatten()
            .find_map(|d| read(d.path()))
    })
}

pub(crate) fn read_png(file: PathBuf) -> Option<image::RgbaImage> {
    if fs::metadata(&file).ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::open(file).ok()?;
    reader.set_format(image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    Some(
        if decoded.width().max(decoded.height()) > 1536 {
            decoded.thumbnail(1536, 1536)
        } else {
            decoded
        }
        .into_rgba8(),
    )
}

pub fn import_png(game: &Path, source: &Path, slug: &str, profile: Profile) -> io::Result<String> {
    check_name(slug)?;
    if !slug
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
    {
        return Err(invalid("invalid resource slug"));
    }
    let bytes = fs::read(source)?;
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| invalid(e.to_string()))?;
    let kube = game.join("kubejs");
    let base = if kube.is_dir() {
        kube
    } else {
        let pack = game.join("resourcepacks").join("ModklinQuests");
        let meta = pack.join("pack.mcmeta");
        if !meta.try_exists()? {
            let format = match profile {
                Profile::V2101 => 34,
                Profile::V2001 => 15,
            };
            let json =
                serde_json::json!({"pack":{"pack_format":format,"description":"Modklin Quests"}});
            persist(&meta, json.to_string().as_bytes())?;
        }
        pack
    };
    let path = base
        .join("assets")
        .join("modklin_quests")
        .join("textures")
        .join(format!("{slug}.png"));
    persist(&path, &bytes)?;
    Ok(format!("modklin_quests:textures/{slug}.png"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> io::Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        let root = quest_root(dir.path());
        for name in ["chapters", "lang", "reward_tables"] {
            fs::create_dir_all(root.join(name))?
        }
        fs::write(root.join("data.snbt"), "{version:13 future:[B;1b]}")?;
        fs::write(
            root.join("chapter_groups.snbt"),
            "{chapter_groups:[{id:'01' title:'Group'}]}",
        )?;
        fs::write(
            root.join("reward_tables").join("test.snbt"),
            "{id:'00000000000000A1' title:'Loot' rewards:[{weight:2f item:'minecraft:apple'}]}",
        )?;
        Ok(dir)
    }
    fn version(mc: &str) -> VersionProfile {
        VersionProfile::detect(Some(mc), None)
    }
    #[test]
    fn multilingual_2101() -> io::Result<()> {
        let tmp = fixture()?;
        let game = tmp.path();
        let root = quest_root(game);
        let chapter = root.join("chapters/main.snbt");
        fs::write(
            &chapter,
            r#"{id:'00000000000000aa' title:'Intro' subtitle:['First']
 quests:[{id:'00000000000000bb' title:'Quest' subtitle:'Sub' description:'One'
 tasks:[{id:'00000000000000cc' type:'item' title:'Collect'}]
 rewards:[{id:'00000000000000dd' type:'xp' title:'Points'}]}]}"#,
        )?;
        fs::write(
            root.join("lang/ru_ru.snbt"),
            "{manual:'Ручной' quest.00000000000000BB.quest_subtitle:'' quest.00000000000000BB.quest_desc:[]}",
        )?;
        fs::write(
            root.join("lang/de_de.snbt"),
            "{other:7s quest.dead.title:'Manual'}",
        )?;
        let v = version("1.21.1");
        let (mut doc, mut files) = ChapterFiles::open(game, v)?;
        assert!(doc.settings.locales.contains(&"de_de".into()));
        assert!(!game.join(".modklin/pack_lang.json").exists());
        for (k, t) in [
            ("chapter.aa.title", "Начало"),
            ("quest.bb.title", "Квест"),
            ("task.cc.title", "Собрать"),
            ("reward.dd.title", "Очки"),
        ] {
            doc.set_translation("ru_ru", k, V::String(t.into()));
        }
        let lines =
            vec!["Первая".to_owned(), "{@pagebreak}".into(), "Вторая".into()].write(Profile::V2101);
        doc.set_translation("ru_ru", "quest.bb.quest_desc", lines.clone());
        doc.set_translation("ru_ru", "chapter.aa.chapter_subtitle", V::List(vec![]));
        doc.set_translation("ru_ru", "quest.bb.quest_subtitle", V::String("".into()));
        files.save(game, &mut doc)?;
        let saved = FtbQuests::load(game, v)?;
        assert_eq!(doc.lang, saved.lang);
        assert_eq!(
            saved.translation("ru_ru", "manual"),
            Some(&V::String("Ручной".into()))
        );
        assert_eq!(saved.translation("de_de", "other"), Some(&V::Short(7)));
        assert_eq!(
            get(&saved.lang["de_de"], "quest.dead.title"),
            Some(&V::String("Manual".into()))
        );
        assert!(Settings::load(game)?.locales.contains(&"de_de".into()));
        let ru = &saved.lang["ru_ru"];
        let en = &saved.lang["en_us"];
        for key in [
            "chapter.00000000000000AA.title",
            "quest.00000000000000BB.title",
            "task.00000000000000CC.title",
            "reward.00000000000000DD.title",
        ] {
            assert!(get(ru, key).is_some() && get(en, key).is_some());
        }
        assert_eq!(get(ru, "quest.00000000000000BB.quest_desc"), Some(&lines));
        assert_eq!(
            get(en, "quest.00000000000000BB.quest_desc"),
            Some(&V::List(vec![V::String("One".into())]))
        );
        assert_eq!(
            get(en, "quest.00000000000000BB.quest_subtitle"),
            Some(&V::String("Sub".into()))
        );
        assert!(matches!(
            get(en, "chapter.00000000000000AA.chapter_subtitle"),
            Some(V::List(_))
        ));
        assert!(get(ru, "chapter.00000000000000AA.chapter_subtitle").is_none());
        assert!(get(ru, "quest.00000000000000BB.quest_subtitle").is_none());
        for path in [
            chapter,
            root.join("chapter_groups.snbt"),
            root.join("reward_tables/test.snbt"),
        ] {
            let text = fs::read_to_string(path)?;
            for field in ["title:", "subtitle:", "description:"] {
                assert!(!text.contains(field))
            }
        }
        assert!(!root.join("lang/en_us").exists());
        doc.chapters.clear();
        files.save(game, &mut doc)?;
        assert_eq!(
            doc.lang["ru_ru"],
            vec![("manual".into(), V::String("Ручной".into()))]
        );
        Ok(())
    }
    #[test]
    fn energy_task_roundtrip() {
        for profile in [Profile::V2001, Profile::V2101] {
            let task = Task {
                kind: TaskKind::Energy,
                value: Some(12000),
                id: "000000000000000A".into(),
                ..Default::default()
            };
            let raw = task.write(profile);
            let parsed = Task::read(&raw, profile).unwrap();
            assert_eq!(parsed.kind.name(), "forge_energy");
            assert_eq!(parsed.value, Some(12000));
            assert_eq!(parsed.write(profile), raw);
        }
    }
    #[test]
    fn page_breaks_are_standalone() {
        let mut value = V::List(vec![V::String("A{@pagebreak}B\n\nC".into())]);
        normalize_paragraphs(&mut value);
        assert_eq!(as_lines(&value), ["A", "{@pagebreak}", "B", "", "C"]);
    }
    #[test]
    fn configured_fallback() -> io::Result<()> {
        let tmp = fixture()?;
        let game = tmp.path();
        let root = quest_root(game);
        fs::write(root.join("data.snbt"), "{fallback_locale:'de_de'}")?;
        fs::write(root.join("chapters/a.snbt"), "{id:'AA' title:'Legacy'}")?;
        fs::write(
            root.join("lang/ru_ru.snbt"),
            "{chapter.00000000000000AA.title:'Только русский'}",
        )?;
        let mut doc = FtbQuests::load(game, version("1.21.1"))?;
        doc.save(game)?;
        assert_eq!(
            doc.translation("de_de", "chapter.AA.title"),
            Some(&V::String("Только русский".into()))
        );
        assert!(!root.join("lang/en_us.snbt").exists());
        Ok(())
    }
    #[test]
    fn multilingual_2001() -> io::Result<()> {
        let tmp = fixture()?;
        let game = tmp.path();
        let root = quest_root(game);
        let path = root.join("chapters/a.snbt");
        fs::write(
            &path,
            "{id:'A' title:'Start' quests:[{id:'B' title:'Hello' subtitle:'Read' description:['One','Two']}]}",
        )?;
        let v = version("1.20.1");
        let mut doc = FtbQuests::load(game, v)?;
        doc.set_translation("ru_ru", "quest.b.title", V::String("Привет".into()));
        doc.set_translation(
            "ru_ru",
            "quest.b.quest_desc",
            V::List(vec![V::String("Раз".into()), V::String("Два".into())]),
        );
        doc.save(game)?;
        let raw: Chapter = read_file(&path, Profile::V2001)?;
        let q = &raw.quests[0];
        let base = "modklin.ftb.quest.000000000000000B";
        assert_eq!(
            component(q.title.as_ref().unwrap()),
            Some(format!("{base}.title"))
        );
        for (i, s) in q.description.as_ref().unwrap().iter().enumerate() {
            assert_eq!(component(s), Some(format!("{base}.desc.{}", i + 1)))
        }
        assert!(!root.join("lang/ru_ru.snbt").exists());
        crate::astages::StageProject::default().save(game)?;
        for (code, t) in [("ru_ru", "Два"), ("en_us", "Two")] {
            let bytes = fs::read(game.join(format!("kubejs/assets/modklin/lang/{code}.json")))?;
            let values: serde_json::Value = serde_json::from_slice(&bytes)?;
            assert_eq!(values[format!("{base}.desc.2")], t);
        }
        let mut loaded = FtbQuests::load(game, v)?;
        assert_eq!(loaded.lang, doc.lang);
        loaded.save(game)?;
        assert_eq!(FtbQuests::load(game, v)?.lang, doc.lang);
        Ok(())
    }
    #[test]
    fn modern_tree() -> io::Result<()> {
        let dir = fixture()?;
        let game = dir.path();
        let root = quest_root(game);
        let path = root.join("chapters").join("main.snbt");
        fs::write(
            &path,
            r#"{
 id:'02' title:'Chapter' subtitle:['Line']
 icon:{id:'ftbquests:custom_icon' components:{'ftbquests:icon':'modklin_quests:textures/test.png'}}
 images:[{id:'03' title:'Map' image:'example:textures/a.png' rotation:30d custom:5s}]
 quest_links:[{id:'04' linked_quest:'05'}]
 quests:[{
 id:'05' title:'Legacy' subtitle:'Sub' description:['One','Two']
 shape:'addon:star' hide_dependency_lines:false
 tasks:[
 {id:'06' title:'Task' type:'item' count:4294967296L match_components:'strict' item:{id:'minecraft:stick' count:1 components:{x:1b}}}
 {id:'07' type:'modded:scan' count:1b new_field:{a:[L;3L]}}
 {id:'08' type:'location' position:[I;1,2,-3]}
 {id:'09' type:'fluid' fluid:{id:'minecraft:water' amount:1000}}
 {id:'10' type:'kill' entityTypeTag:'#test:mob' value:10L}
 ]
 rewards:[{id:'11' title:'Reward' type:'all_table' table_id:161L} {id:'12' type:'mod:bonus' amount:3s}]
 extra_field:[I;1,2]
 }]
 }"#,
        )?;
        fs::write(
            root.join("lang").join("en_us.snbt"),
            "{quest.05.title:'English'}",
        )?;
        fs::write(root.join("lang").join("de_de.snbt"), "{foo:['Hallo']}")?;
        let mut project = FtbQuests::load(game, version("1.21.1"))?;
        project.set_translation("ru_ru", "quest.05.title", V::String("Название".into()));
        assert_eq!(project.profile, Profile::V2101);
        assert!(project.validate().is_empty());
        project.save(game)?;
        let text = fs::read_to_string(&path)?;
        for k in ["title:", "description:", "subtitle:"] {
            assert!(!text.contains(k))
        }
        for k in [
            "width: 1.0d",
            "height: 1.0d",
            "table_id: 161L",
            "ftbquests:custom_icon",
            "ftbquests:icon",
        ] {
            assert!(text.contains(k), "{text}")
        }
        let table = project.reward_tables["test"].rewards[0].id.clone();
        assert!(snbt::parse_id(&table).is_some());
        let mut loaded = FtbQuests::load(game, version("1.21.1"))?;
        for key in [
            "quest.05.title",
            "quest.05.quest_subtitle",
            "quest.05.quest_desc",
            "chapter.02.title",
            "chapter.02.chapter_subtitle",
            "chapter_group.01.title",
            "reward_table.00000000000000A1.title",
            "task.06.title",
            "reward.11.title",
            "image.03.title",
        ] {
            assert!(loaded.translation("en_us", key).is_some(), "{key}")
        }
        assert_eq!(
            loaded.translation("en_us", "quest.05.title"),
            Some(&V::String("English".into()))
        );
        assert_eq!(
            loaded.translation("ru_ru", "quest.05.title"),
            Some(&V::String("Название".into()))
        );
        assert_eq!(loaded.lang, project.lang);
        assert_eq!(loaded.data.extra, project.data.extra);
        let c = &loaded.chapters["main"];
        assert!(matches!(c.icon, Some(QuestIcon::Custom(_))));
        assert_eq!(get(&c.images[0].extra, "custom"), Some(&V::Short(5)));
        let q = &c.quests[0];
        assert_eq!(q.hide_dependency_lines, Some(false));
        assert_eq!(q.can_repeat, None);
        assert_eq!(q.shape, "addon:star");
        assert_eq!(q.extra, project.chapters["main"].quests[0].extra);
        assert_eq!(q.tasks[0].count, Some(4294967296));
        assert_eq!(q.tasks[0].match_components, Some(MatchComponents::Strict));
        assert!(matches!(q.tasks[1].kind, TaskKind::Unknown(_)));
        assert_eq!(get(&q.tasks[1].extra, "count"), Some(&V::Byte(1)));
        assert_eq!(q.tasks[2].position, Some([1, 2, -3]));
        assert!(matches!(q.tasks[3].fluid, Some(Fluid::Stack(_))));
        assert_eq!(q.tasks[4].entity_type_tag, "test:mob");
        assert_eq!(get(&q.rewards[1].extra, "amount"), Some(&V::Short(3)));
        loaded.save(game)?;
        assert_eq!(loaded.reward_tables["test"].rewards[0].id, table);
        Ok(())
    }
    #[test]
    fn legacy_tree() -> io::Result<()> {
        let dir = fixture()?;
        let game = dir.path();
        let path = quest_root(game).join("chapters").join("old.snbt");
        fs::write(
            &path,
            r#"{id:'a' title:'Old' quests:[{id:'b' title:'Q' subtitle:'Sub' description:['Line']
 icon:{id:'ftbquests:custom_icon' Count:1b tag:{Icon:'test:textures/logo.png'}}
 tasks:[{type:'fluid' fluid:'minecraft:water' amount:1000L}
 {type:'item' item:{id:'minecraft:apple' Count:2b tag:{foo:3s}}}]
 }]}"#,
        )?;
        let mut project = FtbQuests::load(game, version("1.20.1"))?;
        assert_eq!(project.profile, Profile::V2001);
        project.save(game)?;
        let text = fs::read_to_string(&path)?;
        for k in [
            "Count: 2b",
            "Icon:",
            "tag:",
            "subtitle:",
            "description:",
            "title:",
            "amount: 1000L",
        ] {
            assert!(text.contains(k))
        }
        let loaded = FtbQuests::load(game, version("1.20.1"))?;
        let q = &loaded.chapters["old"].quests[0];
        assert_eq!(
            loaded.translation("en_us", "quest.b.title"),
            Some(&V::String("Q".into()))
        );
        assert!(matches!(q.icon, Some(QuestIcon::Custom(_))));
        assert!(matches!(q.tasks[0].fluid, Some(Fluid::Legacy(_))));
        assert_eq!(
            q.tasks[1].item,
            project.chapters["old"].quests[0].tasks[1].item
        );
        assert!(!quest_root(game).join("lang/en_us.snbt").exists());
        let before = fs::read(&path)?;
        project.chapters.get_mut("old").unwrap().quests[0].tasks[1]
            .item
            .as_mut()
            .unwrap()
            .count = 128;
        assert!(project.save(game).is_err());
        assert_eq!(before, fs::read(&path)?);
        Ok(())
    }
    #[test]
    fn references() -> io::Result<()> {
        let dir = fixture()?;
        let mut project = FtbQuests::load(dir.path(), version("1.21.1"))?;
        let v=snbt::parse("{id:'01' quest_links:[{id:'02' linked_quest:'missing'}] quests:[{id:'03' dependencies:['unknown'] min_required_dependencies:128 rewards:[{type:'choice' table_id:42L}]}]}").unwrap();
        project
            .chapters
            .insert("c".into(), Chapter::read(&v, project.profile).unwrap());
        use QuestValidationIssue::*;
        assert_eq!(
            project.validate(),
            vec![
                DuplicateId("01".into()),
                MissingLinkedQuest("02".into(), "missing".into()),
                DependencyLimit("03".into(), 128),
                MissingDependency("03".into(), "unknown".into()),
                MissingTable("".into(), 42)
            ]
        );
        Ok(())
    }
    #[test]
    fn png_paths() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path();
        let src = game.join("icon.png");
        image::RgbaImage::new(1, 1).save(&src).unwrap();
        let pack = game.join("resourcepacks").join("ModklinQuests");
        import_png(game, &src, "test", Profile::V2001)?;
        assert!(pack.join("pack.mcmeta").is_file());
        let kube = game.join("kubejs");
        fs::create_dir(&kube)?;
        assert_eq!(
            import_png(game, &src, "test", Profile::V2101)?,
            "modklin_quests:textures/test.png"
        );
        for base in [pack, kube] {
            assert_eq!(
                fs::read(
                    base.join("assets")
                        .join("modklin_quests")
                        .join("textures")
                        .join("test.png")
                )?,
                fs::read(&src)?
            )
        }
        assert!(import_png(game, &src, "../outside", Profile::V2101).is_err());
        fs::write(&src, "bad")?;
        assert!(import_png(game, &src, "test", Profile::V2101).is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn windows_sharing_and_temp_cleanup() -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("data.snbt");
        persist(&path, b"old")?;
        // Allow reads and writes but deny replacement while the file is open.
        let shared = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)?;
        persist(&path, b"updated")?;
        drop(shared);
        assert_eq!(fs::read(&path)?, b"updated");
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)?;
        let err = persist(&path, b"blocked").unwrap_err().to_string();
        assert!(
            err.contains("os error 32") && err.contains("data.snbt"),
            "{err}"
        );
        assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
        let unlock = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(80));
            drop(locked);
        });
        persist(&path, b"retry")?;
        unlock.join().unwrap();
        assert_eq!(fs::read(&path)?, b"retry");
        let no_delete = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)?;
        let err = remove_if_present(&path).unwrap_err().to_string();
        assert!(
            err.contains("delete") && err.contains("raw_os_error=") && err.contains("data.snbt"),
            "{err}"
        );
        drop(no_delete);
        remove_if_present(&path)?;
        remove_if_present(&path)?;
        Ok(())
    }
    #[test]
    fn save_again_after_missing_directory_and_group_move() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path();
        let root = quest_root(game);
        let (mut doc, mut files) = ChapterFiles::open(game, version("1.21.1"))?;
        for id in ["01", "02"] {
            doc.groups.chapter_groups.push(ChapterGroup {
                id: id.into(),
                ..Default::default()
            });
        }
        for (key, id, group) in [("a", "03", "01"), ("b", "04", "01"), ("c", "05", "02")] {
            doc.chapters.insert(
                key.into(),
                Chapter {
                    id: id.into(),
                    filename: key.into(),
                    group: group.into(),
                    ..Default::default()
                },
            );
        }
        for (locale, title) in [("ru_ru", "Начало"), ("en_us", "Start")] {
            doc.set_translation(locale, "chapter.03.title", V::String(title.into()));
        }
        doc.reindex();
        files.save(game, &mut doc)?;
        files.save(game, &mut doc)?;
        fs::remove_dir_all(root.join("chapters"))?;
        doc.move_chapter("a", "02".into());
        files.save(game, &mut doc)?;
        let loaded = FtbQuests::load(game, version("1.21.1"))?;
        assert_eq!(loaded.chapters["a"].group, "02");
        assert_eq!(loaded.chapters["a"].order_index, 1);
        assert_eq!(loaded.chapters["b"].order_index, 0);
        assert_eq!(loaded.chapters["c"].order_index, 0);
        assert_eq!(loaded.lang, doc.lang);
        Ok(())
    }
    #[test]
    fn retry_after_partial_save_keeps_old_chapter() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path();
        let root = quest_root(game);
        let (mut doc, mut files) = ChapterFiles::open(game, version("1.21.1"))?;
        for key in ["old", "keep"] {
            doc.chapters.insert(key.into(), Chapter::default());
        }
        files.save(game, &mut doc)?;
        doc.chapters.remove("old");
        doc.chapters.get_mut("keep").unwrap().order_index = 7;
        doc.set_translation("en_us", "test", V::String("test".into()));
        let lang = root.join("lang");
        fs::write(&lang, b"blocked")?;
        let error = files.save(game, &mut doc).unwrap_err().to_string();
        assert!(
            error.contains(&lang.display().to_string()) && error.contains("os error"),
            "{error}"
        );
        let old = root.join("chapters").join("old.snbt");
        assert!(old.is_file());
        fs::remove_file(lang)?;
        files.save(game, &mut doc)?;
        assert!(!old.exists());
        Ok(())
    }
    #[test]
    fn save_after_deleting_all_chapters() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path();
        let root = quest_root(game);
        let v = version("1.21.1");
        let (mut doc, mut files) = ChapterFiles::open(game, v)?;
        assert!(!files.initialized);
        doc.chapters.insert("first".into(), Chapter::default());
        doc.set_translation("ru_ru", "message", V::String("Текст".into()));
        files.save(game, &mut doc)?;
        let first = root.join("chapters").join("first.snbt");
        assert!(first.is_file());
        doc.chapters.insert("second".into(), Chapter::default());
        doc.chapters.remove("second");
        doc.chapters.clear();
        files.save(game, &mut doc)?;
        assert!(!first.exists());
        remove_if_present(&first)?;
        assert!(root.join("data.snbt").is_file());
        assert!(root.join("chapter_groups.snbt").is_file());
        assert!(root.join("lang").join("ru_ru.snbt").is_file());
        let (empty, opened) = ChapterFiles::open(game, v)?;
        assert!(opened.initialized && empty.chapters.is_empty());
        assert_eq!(doc.lang, empty.lang);
        Ok(())
    }
    #[test]
    fn remove_only_tracked_tables_and_languages() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path();
        let root = quest_root(game);
        let v = version("1.21.1");
        let (mut doc, mut files) = ChapterFiles::open(game, v)?;
        doc.reward_tables
            .insert("old".into(), RewardTable::default());
        doc.set_translation("de_de", "message", V::String("Hallo".into()));
        files.save(game, &mut doc)?;
        let (mut doc, mut files) = ChapterFiles::open(game, v)?;
        let external = root.join("lang").join("external.snbt");
        fs::write(&external, b"{}")?;
        doc.reward_tables.clear();
        doc.lang.clear();
        files.save(game, &mut doc)?;
        assert!(!root.join("reward_tables").join("old.snbt").exists());
        assert!(!root.join("lang").join("de_de.snbt").exists());
        assert!(external.is_file());
        Ok(())
    }
    #[test]
    fn remove_only_unchanged_chapter() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let game = tmp.path();
        let (mut doc, mut opened) = ChapterFiles::open(game, version("1.21.1"))?;
        doc.chapters.insert("start".into(), Chapter::default());
        opened.save(game, &mut doc)?;
        let path = quest_root(game).join("chapters").join("start.snbt");
        let original = fs::read(&path)?;
        doc.chapters.clear();
        fs::write(&path, "{external:true}")?;
        assert!(opened.save(game, &mut doc).is_err());
        assert_eq!(fs::read_to_string(&path)?, "{external:true}");
        fs::write(&path, original)?;
        opened.save(game, &mut doc)?;
        assert!(!path.exists());
        Ok(())
    }
}
