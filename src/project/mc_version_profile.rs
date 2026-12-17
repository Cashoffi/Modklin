#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct McVersion(pub u32, pub u32, pub u32);
impl McVersion {
    pub fn loaders(self) -> &'static [ModLoader] {
        use ModLoader::*;
        if self == McVersion(1, 20, 1) {
            &[Forge, Fabric]
        } else if self < McVersion(1, 21, 1) {
            &[Forge, Fabric, Unknown]
        } else {
            &[Forge, NeoForge, Fabric, Unknown]
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ModLoader {
    Forge,
    NeoForge,
    Fabric,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Ore,
    Stack,
    Components,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionProfile {
    pub version: McVersion,
    pub loader: ModLoader,
    pub script_backend: ScriptBackend,
    pub kubejs: KubeJsDialect,
    pub crafttweaker: CraftTweakerDialect,
    pub capabilities: ProfileCapabilities,
    pub tag_system: TagSystem,
    pub lang_format: LangFormat,
    pub format: Format,
    pub string_inputs: bool,
    pub smithing_has_template: bool,
    pub kube: Option<u8>,
}
impl Default for VersionProfile {
    fn default() -> Self {
        Self::detect(Some("1.21.1"), Some("NeoForge"))
    }
}
impl VersionProfile {
    pub fn ct(self) -> bool {
        self.script_backend == ScriptBackend::CraftTweaker
    }
    pub fn legacy_js(self) -> bool {
        self.script_backend == ScriptBackend::KubeJS
            && matches!(
                self.kubejs,
                KubeJsDialect::Legacy16 | KubeJsDialect::Legacy18
            )
    }
    pub fn disabled(self) -> bool {
        self.script_backend == ScriptBackend::DatapackOnly
    }
    pub fn detect(mc: Option<&str>, loader: Option<&str>) -> Self {
        Self::new(
            mc.and_then(parse_version).unwrap_or(McVersion(0, 0, 0)),
            ModLoader::parse(loader.unwrap_or("")),
            None,
        )
    }
    pub fn new(version: McVersion, loader: ModLoader, choice: Option<ScriptBackend>) -> Self {
        use CraftTweakerDialect as C;
        use KubeJsDialect as K;
        use ModLoader::*;
        use ScriptBackend::*;
        // Keep missing metadata unknown, but migrate legacy NeoForge profiles.
        let loader = if loader == NeoForge
            && version != McVersion(0, 0, 0)
            && !version.loaders().contains(&loader)
        {
            Forge
        } else {
            loader
        };
        let (kubejs, crafttweaker) = match (version, loader) {
            (McVersion(1, 12, 2), Forge) => (K::None, C::Ct4Legacy),
            (McVersion(1, 16, 5), Forge) => (K::Legacy16, C::Ct7_16),
            (McVersion(1, 16, 5), Fabric) => (K::Legacy16, C::None),
            (McVersion(1, 18, 2), Forge | Fabric) => (K::Legacy18, C::Ct9_18),
            (McVersion(1, 19, 2), Forge | Fabric) => (K::Modern19_20, C::Ct10_19),
            (McVersion(1, 20, 1), Forge | Fabric) => (K::Modern19_20, C::Ct14_20),
            (McVersion(1, 21, 1), NeoForge) => (K::Neo21, C::Ct21_21),
            (McVersion(1, 21, 1), Fabric) => (K::None, C::Ct21_21),
            (McVersion(26, 1, 2), NeoForge) => (K::Neo26, C::None),
            _ => (K::None, C::None),
        };
        let supports_kubejs = kubejs != K::None;
        let supports_crafttweaker = crafttweaker != C::None;
        let script_backend = match choice {
            Some(DatapackOnly) => DatapackOnly,
            Some(CraftTweaker) if supports_crafttweaker => CraftTweaker,
            _ if supports_kubejs => KubeJS,
            _ if supports_crafttweaker => CraftTweaker,
            _ => DatapackOnly,
        };
        let js = script_backend == KubeJS;
        let ct = script_backend == CraftTweaker;
        let forge = loader == Forge;
        let biome_modifier_registry = match loader {
            Forge if (McVersion(1, 19, 2)..=McVersion(1, 20, 1)).contains(&version) => {
                Some("forge:biome_modifier")
            }
            NeoForge if (McVersion(1, 21, 1)..=McVersion(26, 4, 0)).contains(&version) => {
                Some("neoforge:biome_modifier")
            }
            Fabric if version >= McVersion(26, 4, 0) => Some("fabric:biome_modifier"),
            _ => None,
        };
        let jei = js && loader != Fabric || ct && (forge || crafttweaker != C::Ct9_18);
        let rei = js && kubejs != K::Neo26 && !(forge && kubejs == K::Legacy16);
        let capabilities = ProfileCapabilities {
            supports_kubejs,
            supports_crafttweaker,
            supports_datapacks: version >= McVersion(1, 13, 0),
            supports_astages: js
                && loader != Fabric
                && matches!(kubejs, K::Legacy18 | K::Modern19_20 | K::Neo21),
            supports_jei: jei,
            supports_rei: rei,
            supports_viewer_hiding: jei || rei,
            supports_viewer_info: jei || rei,
            requires_jeitweaker: ct && jei && crafttweaker != C::Ct4Legacy,
            supports_loot_scripts: js && (forge || kubejs != K::Legacy16) || ct,
            requires_loottweaker: ct && crafttweaker == C::Ct4Legacy,
            supports_loot_table_id_condition: ct
                && (crafttweaker == C::Ct21_21
                    || forge && matches!(crafttweaker, C::Ct9_18 | C::Ct10_19 | C::Ct14_20)),
            supports_recipe_output_replacement: js
                || ct && matches!(crafttweaker, C::Ct10_19 | C::Ct14_20 | C::Ct21_21),
            supports_exact_input_replacement: js && matches!(kubejs, K::Legacy16 | K::Legacy18),
            supports_biome_modifiers: biome_modifier_registry.is_some(),
            biome_modifier_registry,
            requires_external_lang_pack: ct,
        };
        let format = if version < McVersion(1, 13, 0) {
            Format::Ore
        } else if version < McVersion(1, 20, 5) {
            Format::Stack
        } else {
            Format::Components
        };
        let kube = match kubejs {
            K::None => None,
            K::Legacy16 | K::Legacy18 => Some(5),
            K::Modern19_20 => Some(6),
            K::Neo21 | K::Neo26 => Some(7),
        };
        Self {
            script_backend,
            kubejs,
            crafttweaker,
            capabilities,
            tag_system: if format == Format::Ore {
                TagSystem::OreDictionary
            } else if version < McVersion(1, 21, 0) {
                TagSystem::RegistryTagsPlural
            } else {
                TagSystem::RegistryTagsSingular
            },
            lang_format: if format == Format::Ore {
                LangFormat::LegacyLang
            } else {
                LangFormat::JsonLang
            },
            version,
            loader,
            format,
            string_inputs: version >= McVersion(1, 21, 2),
            smithing_has_template: version >= McVersion(1, 20, 0),
            kube,
        }
    }
    pub fn paths(self) -> [(&'static str, &'static str); 3] {
        let mut paths = [
            ("data", "recipe"),
            ("data", "recipes"),
            ("assets", "recipes"),
        ];
        paths.swap(
            0,
            match self.format {
                Format::Ore => 2,
                Format::Stack => 1,
                Format::Components => 0,
            },
        );
        paths
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScriptBackend {
    KubeJS,
    CraftTweaker,
    DatapackOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TagSystem {
    OreDictionary,
    RegistryTagsPlural,
    RegistryTagsSingular,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LangFormat {
    LegacyLang,
    JsonLang,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum KubeJsDialect {
    None,
    Legacy16,
    Legacy18,
    Modern19_20,
    Neo21,
    Neo26,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CraftTweakerDialect {
    None,
    Ct4Legacy,
    Ct7_16,
    Ct9_18,
    Ct10_19,
    Ct14_20,
    Ct21_21,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileCapabilities {
    pub supports_kubejs: bool,
    pub supports_crafttweaker: bool,
    pub supports_datapacks: bool,
    pub supports_astages: bool,
    pub supports_jei: bool,
    pub supports_rei: bool,
    pub supports_viewer_hiding: bool,
    pub supports_viewer_info: bool,
    pub requires_jeitweaker: bool,
    pub supports_loot_scripts: bool,
    pub requires_loottweaker: bool,
    pub supports_loot_table_id_condition: bool,
    pub supports_recipe_output_replacement: bool,
    pub supports_exact_input_replacement: bool,
    pub supports_biome_modifiers: bool,
    pub requires_external_lang_pack: bool,
    pub biome_modifier_registry: Option<&'static str>,
}

pub fn parse_version(s: &str) -> Option<McVersion> {
    let mut it = s.split('.');
    let v = McVersion(
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next().unwrap_or("0").parse().ok()?,
    );
    it.next().is_none().then_some(v)
}
impl ModLoader {
    pub fn parse(s: &str) -> Self {
        let s = s.to_ascii_lowercase();
        if s.contains("fabric") {
            Self::Fabric
        } else if s.contains("neoforge") {
            Self::NeoForge
        } else if s.contains("forge") {
            Self::Forge
        } else {
            Self::Unknown
        }
    }
}
#[test]
fn profile_loader_choices() {
    use ModLoader::*;
    assert_eq!(McVersion(1, 20, 1).loaders(), &[Forge, Fabric]);
    for version in [
        McVersion(1, 19, 2),
        McVersion(1, 20, 1),
        McVersion(1, 21, 0),
    ] {
        assert!(!version.loaders().contains(&NeoForge));
        assert_eq!(
            VersionProfile::new(version, NeoForge, None),
            VersionProfile::new(version, Forge, None)
        );
    }
    for version in [McVersion(1, 21, 1), McVersion(26, 1, 2)] {
        assert!(version.loaders().contains(&NeoForge));
        assert_eq!(
            VersionProfile::new(version, NeoForge, None).loader,
            NeoForge
        );
    }
}

#[test]
fn matrix() {
    use ModLoader::*;
    use ScriptBackend::*;
    for (v, l, b, ct, stages) in [
        ("1.12.2", Forge, CraftTweaker, true, false),
        ("1.16.5", Forge, KubeJS, true, false),
        ("1.16.5", Fabric, KubeJS, false, false),
        ("1.18.2", Forge, KubeJS, true, true),
        ("1.18.2", Fabric, KubeJS, true, false),
        ("1.19.2", Forge, KubeJS, true, true),
        ("1.19.2", Fabric, KubeJS, true, false),
        ("1.20.1", Forge, KubeJS, true, true),
        ("1.20.1", Fabric, KubeJS, true, false),
        ("1.21.1", NeoForge, KubeJS, true, true),
        ("1.21.1", Fabric, CraftTweaker, true, false),
        ("1.21.4", NeoForge, DatapackOnly, false, false),
        ("26.1.2", NeoForge, KubeJS, false, false),
        ("26.4", NeoForge, DatapackOnly, false, false),
        ("26.4", Fabric, DatapackOnly, false, false),
        ("26.4.1", NeoForge, DatapackOnly, false, false),
        ("1.15.2", Forge, DatapackOnly, false, false),
    ] {
        let p = VersionProfile::new(parse_version(v).unwrap(), l, None);
        assert_eq!(
            (
                p.script_backend,
                p.capabilities.supports_crafttweaker,
                p.capabilities.supports_astages
            ),
            (b, ct, stages),
            "{v} {l:?}"
        );
        let c = VersionProfile::new(p.version, l, Some(CraftTweaker)).capabilities;
        assert_eq!(c.requires_external_lang_pack, ct);
        assert!(!c.supports_astages);
        assert_eq!(
            p.capabilities.supports_biome_modifiers,
            matches!(l, NeoForge) && v != "26.4.1"
                || l == Forge && matches!(v, "1.19.2" | "1.20.1")
                || l == Fabric && v == "26.4"
        );
    }
}

#[test]
fn dialect_features() {
    use ModLoader::*;
    use ScriptBackend::*;
    let profile = |v: &str, l, b| VersionProfile::new(parse_version(v).unwrap(), l, Some(b));
    let legacy = profile("1.12.2", Forge, CraftTweaker);
    assert_eq!(legacy.tag_system, TagSystem::OreDictionary);
    assert_eq!(legacy.lang_format, LangFormat::LegacyLang);
    assert!(!legacy.capabilities.supports_datapacks && legacy.capabilities.requires_loottweaker);
    for v in ["1.16.5", "1.18.2", "1.19.2", "1.20.1"] {
        let js = profile(v, Fabric, KubeJS);
        assert!(js.capabilities.supports_rei && !js.capabilities.supports_jei);
        assert_eq!(js.capabilities.supports_loot_scripts, v != "1.16.5");
        assert_eq!(
            js.capabilities.supports_exact_input_replacement,
            matches!(v, "1.16.5" | "1.18.2")
        );
        assert_eq!(js.smithing_has_template, v == "1.20.1");
        let ct = profile(v, Forge, CraftTweaker).capabilities;
        assert_eq!(
            ct.supports_recipe_output_replacement,
            matches!(v, "1.19.2" | "1.20.1")
        );
        assert_eq!(ct.supports_loot_table_id_condition, v != "1.16.5");
    }
    let ct = profile("1.21.1", Fabric, CraftTweaker);
    assert_eq!(ct.tag_system, TagSystem::RegistryTagsSingular);
    assert!(
        ct.capabilities.supports_loot_table_id_condition && ct.capabilities.requires_jeitweaker
    );
    let neo = profile("26.1.2", NeoForge, KubeJS).capabilities;
    assert!(neo.supports_jei && !neo.supports_rei);
    assert_eq!(VersionProfile::detect(None, None).loader, Unknown);
}
