use crate::{config_files::regular, project::Project};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

const MAX_FILES: usize = 5_000;
const MAX_DEPTH: usize = 10;
const MAX_JSON: u64 = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Section {
    ItemsAndLoot,
    CustomContent,
    World,
    OnboardingAndProgress,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Feature {
    LootTables,
    Tooltips,
    VillagerTrades,
    CustomContent,
    ItemProperties,
    OreGeneration,
    MobSpawns,
    WorldRules,
    StarterKit,
    PatchouliBooks,
    Advancements,
}

impl Section {
    pub const ALL: [Self; 4] = [
        Self::ItemsAndLoot,
        Self::CustomContent,
        Self::World,
        Self::OnboardingAndProgress,
    ];

    pub fn features(self) -> &'static [Feature] {
        match self {
            Self::ItemsAndLoot => &[
                Feature::LootTables,
                Feature::Tooltips,
                Feature::VillagerTrades,
            ],
            Self::CustomContent => &[Feature::CustomContent, Feature::ItemProperties],
            Self::World => &[
                Feature::OreGeneration,
                Feature::MobSpawns,
                Feature::WorldRules,
            ],
            Self::OnboardingAndProgress => &[
                Feature::StarterKit,
                Feature::PatchouliBooks,
                Feature::Advancements,
            ],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Requirement {
    KubeJs,
    KubeJsOrPaxi,
    KubeJsAndMoreJs,
    Patchouli,
    NeoForgeBiomeModifiers,
}

pub struct FeatureStatus {
    pub requirement: Requirement,
    pub met: bool,
    pub provider: Option<&'static str>,
}

impl Feature {
    pub fn requirement(self) -> Requirement {
        match self {
            Self::LootTables | Self::WorldRules | Self::StarterKit | Self::Advancements => {
                Requirement::KubeJsOrPaxi
            }
            Self::Tooltips | Self::CustomContent | Self::ItemProperties => Requirement::KubeJs,
            Self::VillagerTrades => Requirement::KubeJsAndMoreJs,
            Self::OreGeneration | Self::MobSpawns => Requirement::NeoForgeBiomeModifiers,
            Self::PatchouliBooks => Requirement::Patchouli,
        }
    }

    pub fn status(self, project: &Project) -> FeatureStatus {
        let has_kubejs = has_mod(project, "kubejs");
        let has_paxi = has_mod(project, "paxi");
        let has_morejs = has_mod(project, "morejs");
        let has_patchouli = has_mod(project, "patchouli");
        let is_neoforge = project
            .loader
            .as_deref()
            .is_some_and(|loader| loader.to_ascii_lowercase().contains("neoforge"));
        let requirement = self.requirement();
        match requirement {
            Requirement::KubeJs => FeatureStatus {
                requirement,
                met: has_kubejs,
                provider: has_kubejs.then_some("KubeJS"),
            },
            Requirement::KubeJsOrPaxi => {
                let provider = if has_kubejs && has_paxi {
                    Some("KubeJS · Paxi")
                } else if has_kubejs {
                    Some("KubeJS")
                } else if has_paxi {
                    Some("Paxi")
                } else {
                    None
                };
                FeatureStatus {
                    requirement,
                    met: provider.is_some(),
                    provider,
                }
            }
            Requirement::KubeJsAndMoreJs => {
                let met = has_kubejs && has_morejs;
                FeatureStatus {
                    requirement,
                    met,
                    provider: met.then_some("KubeJS · MoreJS"),
                }
            }
            Requirement::Patchouli => FeatureStatus {
                requirement,
                met: has_patchouli,
                provider: has_patchouli.then_some("Patchouli"),
            },
            Requirement::NeoForgeBiomeModifiers => FeatureStatus {
                requirement,
                met: is_neoforge,
                provider: is_neoforge.then_some("NeoForge"),
            },
        }
    }
}

pub fn has_mod(project: &Project, mod_id: &str) -> bool {
    project
        .files
        .iter()
        .any(|file| file.enabled == Some(true) && file.mods.iter().any(|entry| entry.id == mod_id))
}

pub fn can_open_in_configs(path: &str) -> bool {
    path.starts_with("kubejs/")
        || path.starts_with("config/")
        || path.starts_with("scripts/")
        || path.starts_with("defaultconfigs/")
        || path.starts_with("configureddefaults/")
}

#[derive(Default)]
pub struct ScanResult {
    pub files: BTreeMap<Feature, Vec<String>>,
    pub limited: bool,
}

impl ScanResult {
    pub fn count(&self, feature: Feature) -> usize {
        self.files.get(&feature).map_or(0, Vec::len)
    }

    pub fn list(&self, feature: Feature) -> &[String] {
        self.files.get(&feature).map_or(&[], Vec::as_slice)
    }
}

const SCAN_ROOTS: &[&str] = &[
    "kubejs/server_scripts",
    "kubejs/startup_scripts",
    "kubejs/client_scripts",
    "kubejs/data",
    "config/paxi/datapacks",
    "datapacks",
    "patchouli_books",
];

pub fn scan(root: &Path) -> io::Result<ScanResult> {
    let mut result = ScanResult::default();
    let mut seen = 0usize;
    for rel in SCAN_ROOTS {
        if seen >= MAX_FILES {
            result.limited = true;
            break;
        }
        let Some(target) = safe_join(root, rel) else {
            continue;
        };
        if !target.exists() {
            continue;
        }
        walk(&target, rel, 0, &mut seen, &mut result);
    }
    for paths in result.files.values_mut() {
        paths.sort();
    }
    Ok(result)
}

fn safe_join(root: &Path, relative: &str) -> Option<std::path::PathBuf> {
    let mut current = root.to_path_buf();
    for part in relative.split('/') {
        current.push(part);
        let meta = current.symlink_metadata().ok()?;
        if !regular(&meta) || !meta.is_dir() {
            return None;
        }
    }
    Some(current)
}

fn walk(dir: &Path, prefix: &str, depth: usize, seen: &mut usize, result: &mut ScanResult) {
    if depth >= MAX_DEPTH || *seen >= MAX_FILES {
        if *seen >= MAX_FILES {
            result.limited = true;
        }
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *seen >= MAX_FILES {
            result.limited = true;
            return;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(link_meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !regular(&link_meta) {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let rel = format!("{prefix}/{name}");
        if meta.is_dir() {
            walk(&entry.path(), &rel, depth + 1, seen, result);
        } else if meta.is_file() {
            *seen += 1;
            if let Some(feature) = classify(&entry.path(), &rel) {
                result.files.entry(feature).or_default().push(rel);
            }
        }
    }
}

fn classify(full_path: &Path, rel: &str) -> Option<Feature> {
    let lower = rel.to_ascii_lowercase();
    if (lower.contains("/neoforge/biome_modifier/") || lower.contains("/forge/biome_modifier/"))
        && lower.ends_with(".json")
    {
        return classify_biome_modifier(full_path, &lower);
    }
    if (lower.contains("/loot_table/") || lower.contains("/loot_tables/"))
        && lower.ends_with(".json")
    {
        return Some(Feature::LootTables);
    }
    if (lower.ends_with(".mcfunction") || lower.ends_with(".json")) && lower.contains("starter_kit")
    {
        return Some(Feature::StarterKit);
    }
    if (lower.contains("/advancement/") || lower.contains("/advancements/"))
        && lower.ends_with(".json")
    {
        return Some(Feature::Advancements);
    }
    if (lower.ends_with(".mcfunction") || lower.ends_with(".json"))
        && (lower.contains("world_rules") || lower.contains("gamerule"))
    {
        return Some(Feature::WorldRules);
    }
    if lower.starts_with("patchouli_books/") || lower.contains("/patchouli_books/") {
        return Some(Feature::PatchouliBooks);
    }
    if lower.starts_with("kubejs/client_scripts/")
        && (lower.contains("tooltip")
            || lower.contains("jei")
            || lower.contains("emi")
            || lower.contains("rei"))
    {
        return Some(Feature::Tooltips);
    }
    if lower.starts_with("kubejs/startup_scripts/") {
        if lower.contains("prop")
            || lower.contains("stack")
            || lower.contains("food")
            || lower.contains("fuel")
        {
            return Some(Feature::ItemProperties);
        }
        return Some(Feature::CustomContent);
    }
    if lower.starts_with("kubejs/server_scripts/") {
        if lower.contains("loot") {
            return Some(Feature::LootTables);
        }
        if lower.contains("trade") || lower.contains("villager") {
            return Some(Feature::VillagerTrades);
        }
        if lower.contains("starter") || lower.contains("kit") {
            return Some(Feature::StarterKit);
        }
        if lower.contains("gamerule") || lower.contains("world_rule") {
            return Some(Feature::WorldRules);
        }
        if lower.contains("advancement") {
            return Some(Feature::Advancements);
        }
    }
    None
}

fn classify_biome_modifier(path: &Path, lower_rel: &str) -> Option<Feature> {
    if let Ok(file) = File::open(path)
        && let Ok(meta) = file.metadata()
        && meta.len() <= MAX_JSON
    {
        let mut bytes = Vec::new();
        if file.take(MAX_JSON + 1).read_to_end(&mut bytes).is_ok()
            && bytes.len() as u64 <= MAX_JSON
            && let Ok(value) = serde_json::from_slice::<Value>(
                bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
            )
            && let Some(kind) = value.get("type").and_then(Value::as_str)
        {
            let kind = kind.to_ascii_lowercase();
            if kind.contains("feature") {
                return Some(Feature::OreGeneration);
            }
            if kind.contains("spawn") {
                return Some(Feature::MobSpawns);
            }
        }
    }
    let name = lower_rel.rsplit('/').next().unwrap_or(lower_rel);
    if name.contains("ore") || name.contains("vein") {
        return Some(Feature::OreGeneration);
    }
    if name.contains("spawn") || name.contains("mob") || name.contains("entity") {
        return Some(Feature::MobSpawns);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn scans_biome_modifiers_loot_and_patchouli() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("kubejs/data/pack/neoforge/biome_modifier"))?;
        fs::write(
            root.join("kubejs/data/pack/neoforge/biome_modifier/add_zinc.json"),
            br#"{"type":"neoforge:add_features","biomes":"#,
        )?;
        fs::write(
            root.join("kubejs/data/pack/neoforge/biome_modifier/ores_valid.json"),
            br#"{"type":"neoforge:add_features"}"#,
        )?;
        fs::write(
            root.join("kubejs/data/pack/neoforge/biome_modifier/add_mobs.json"),
            br#"{"type":"neoforge:add_spawns"}"#,
        )?;
        fs::create_dir_all(root.join("config/paxi/datapacks/custom/data/pack/loot_table"))?;
        fs::write(
            root.join("config/paxi/datapacks/custom/data/pack/loot_table/chest.json"),
            b"{}",
        )?;
        fs::create_dir_all(root.join("patchouli_books/guide/en_us/entries"))?;
        fs::write(
            root.join("patchouli_books/guide/en_us/entries/intro.json"),
            b"{}",
        )?;

        let result = scan(root)?;
        assert_eq!(result.count(Feature::OreGeneration), 1);
        assert_eq!(result.count(Feature::MobSpawns), 1);
        assert_eq!(result.count(Feature::LootTables), 1);
        assert_eq!(result.count(Feature::PatchouliBooks), 1);
        assert!(can_open_in_configs(
            "kubejs/data/pack/neoforge/biome_modifier/ores_valid.json"
        ));
        assert!(can_open_in_configs(
            "config/paxi/datapacks/custom/data/pack/loot_table/chest.json"
        ));
        assert!(!can_open_in_configs(
            "patchouli_books/guide/en_us/entries/intro.json"
        ));
        Ok(())
    }

    #[test]
    fn evaluates_mod_and_loader_requirements() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("mmc-pack.json"),
            br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1.268"}]}"#,
        )?;
        fs::create_dir_all(root.join("minecraft/mods"))?;
        let file = File::create(root.join("minecraft/mods/kubejs.jar"))?;
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("META-INF/neoforge.mods.toml", SimpleFileOptions::default())?;
        zip.write_all(
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"kubejs\"\ndisplayName=\"KubeJS\"\n",
        )?;
        zip.finish()?;

        let project = crate::project::open(root.into())?;
        assert!(Feature::CustomContent.status(&project).met);
        assert!(Feature::LootTables.status(&project).met);
        assert!(!Feature::VillagerTrades.status(&project).met);
        assert!(!Feature::PatchouliBooks.status(&project).met);
        assert!(Feature::OreGeneration.status(&project).met);
        Ok(())
    }
}
