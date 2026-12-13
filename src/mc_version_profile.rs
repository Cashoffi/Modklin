#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct McVersion(pub u32, pub u32, pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModLoader {
    Forge,
    NeoForge,
    Fabric,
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
    pub format: Format,
    pub string_inputs: bool,
    pub smithing_template: bool,
    pub kube: Option<u8>,
}
impl Default for VersionProfile {
    fn default() -> Self {
        Self::detect(None, None)
    }
}
impl VersionProfile {
    pub fn detect(mc: Option<&str>, loader: Option<&str>) -> Self {
        let mut parts = mc.unwrap_or("").split('.');
        let version = match (
            parts.next().and_then(|x| x.parse().ok()),
            parts.next().and_then(|x| x.parse().ok()),
        ) {
            (Some(a), Some(b)) => {
                McVersion(a, b, parts.next().and_then(|x| x.parse().ok()).unwrap_or(0))
            }
            _ => McVersion(1, 21, 1),
        };
        let name = loader.unwrap_or("").to_ascii_lowercase();
        let loader = if name.contains("fabric") {
            ModLoader::Fabric
        } else if name.contains("neo") {
            ModLoader::NeoForge
        } else if name.contains("forge") || version < McVersion(1, 20, 2) {
            ModLoader::Forge
        } else {
            ModLoader::NeoForge
        };
        let format = if version < McVersion(1, 13, 0) {
            Format::Ore
        } else if version < McVersion(1, 20, 5) {
            Format::Stack
        } else {
            Format::Components
        };
        let kube = if version >= McVersion(1, 21, 0) {
            Some(7)
        } else if (McVersion(1, 19, 2)..=McVersion(1, 20, 4)).contains(&version) {
            Some(6)
        } else if (McVersion(1, 16, 5)..=McVersion(1, 18, 2)).contains(&version) {
            Some(5)
        } else {
            None
        };
        Self {
            version,
            loader,
            format,
            string_inputs: version >= McVersion(1, 21, 2),
            smithing_template: version >= McVersion(1, 20, 0),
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
