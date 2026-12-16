use crate::{
    mc_version_profile::{McVersion, VersionProfile},
    pack_lang::{self, Entries, LocalizedText, Settings},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
};

const CONFIG: &str = ".modklin/startup_content.json";
const SCRIPT: &str = "kubejs/startup_scripts/modklin-content.js";
macro_rules! choices {
 ($ty:ident,$first:ident $(,$other:ident)*) => {
 #[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
 pub enum $ty {#[default] $first,$($other),*}
 impl $ty {
 pub const ALL:&'static[Self]=&[Self::$first,$(Self::$other),*];
 }
 };
}
macro_rules! js_key {
    ($($ty:ty),*) => { $(impl $ty {
        fn key(self)->String {format!("{self:?}").to_lowercase()}
    })* };
}
js_key!(ItemKind, BlockKind, Rarity, RenderType);
choices!(ItemKind, Basic, Sword, Pickaxe, Axe, Shovel, Hoe, Shears);
choices!(
    BlockKind, Basic, Slab, Stairs, Wall, Fence, Falling, Cardinal, Pillar
);
choices!(Rarity, Common, Uncommon, Rare, Epic);
choices!(RenderType, Solid, Cutout, Translucent);
choices!(TextureMode, All, TopBottomSide);
impl ItemKind {
    pub fn tool(self) -> bool {
        !matches!(self, Self::Basic | Self::Shears)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Content {
    pub items: Vec<CustomItemDef>,
    pub blocks: Vec<CustomBlockDef>,
    pub tab: CustomCreativeTabDef,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomItemDef {
    pub id: String,
    pub name: LocalizedText,
    pub kind: ItemKind,
    pub max_stack_size: Option<u32>,
    pub max_damage: Option<u32>,
    pub rarity: Rarity,
    pub glow: bool,
    pub fire_resistant: bool,
    pub burn_time: Option<u32>,
    pub tags: Vec<String>,
    pub food: CustomFoodDef,
    pub tool: CustomToolDef,
    pub texture_rel_path: Option<String>,
    pub creative_tab: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomFoodDef {
    pub enabled: bool,
    pub nutrition: u32,
    pub saturation: f32,
    pub always_edible: bool,
    pub fast_to_eat: bool,
    pub effects: Vec<FoodEffectDef>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FoodEffectDef {
    pub effect_id: String,
    pub duration_ticks: u32,
    pub amplifier: u32,
    pub probability: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomToolDef {
    pub tier: String,
    pub uses: Option<u32>,
    pub mining_speed: Option<f32>,
    pub attack_damage_baseline: Option<f32>,
    pub attack_damage_bonus: Option<f32>,
    pub attack_speed_baseline: Option<f32>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomBlockDef {
    pub id: String,
    pub name: LocalizedText,
    pub kind: BlockKind,
    pub sound_type: String,
    pub hardness: f32,
    pub resistance: f32,
    pub light_level: u8,
    pub requires_tool: bool,
    pub render_type: RenderType,
    pub not_solid: bool,
    pub no_collision: bool,
    pub map_color: Option<String>,
    pub block_tags: Vec<String>,
    pub item_tags: Vec<String>,
    pub item_max_stack_size: Option<u32>,
    pub item_burn_time: Option<u32>,
    pub texture_mode: TextureMode,
    pub textures: [Option<String>; 4],
    pub creative_tab: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomCreativeTabDef {
    pub enabled: bool,
    pub id: String,
    pub title: LocalizedText,
    pub icon_item: String,
}
impl Default for CustomToolDef {
    fn default() -> Self {
        Self {
            tier: "iron".into(),
            uses: None,
            mining_speed: None,
            attack_damage_baseline: None,
            attack_damage_bonus: None,
            attack_speed_baseline: None,
        }
    }
}
impl Default for CustomCreativeTabDef {
    fn default() -> Self {
        Self {
            enabled: false,
            id: "modklin:main".into(),
            title: Default::default(),
            icon_item: "minecraft:diamond".into(),
        }
    }
}
impl Default for CustomBlockDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: Default::default(),
            kind: BlockKind::Basic,
            sound_type: "stone".into(),
            hardness: 1.,
            resistance: 1.,
            light_level: 0,
            requires_tool: false,
            render_type: RenderType::Solid,
            not_solid: false,
            no_collision: false,
            map_color: None,
            block_tags: vec![],
            item_tags: vec![],
            item_max_stack_size: None,
            item_burn_time: None,
            texture_mode: TextureMode::All,
            textures: Default::default(),
            creative_tab: None,
        }
    }
}

pub const SOUNDS: [&str; 9] = [
    "stone",
    "metal",
    "wood",
    "glass",
    "sand",
    "grass",
    "gravel",
    "wool",
    "deepslate",
];
pub const SUFFIX: [&str; 4] = ["", "_top", "_bottom", "_side"];
pub fn texture(block: bool, id: &str, index: usize) -> String {
    let folder = if block { "block" } else { "item" };
    format!(
        "kubejs/assets/modklin/textures/{folder}/{id}{}.png",
        SUFFIX[index]
    )
}
fn valid(s: &str) -> bool {
    s.split('/').all(|p| {
        !p.is_empty()
            && !matches!(p, "." | "..")
            && p.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.-".contains(&c))
    })
}
fn resource(s: &str) -> bool {
    s.split_once(':')
        .is_some_and(|(ns, p)| valid(ns) && !ns.contains('/') && valid(p))
}
fn check(ok: bool, field: &str) -> io::Result<()> {
    if !ok {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            field.to_owned(),
        ));
    }
    Ok(())
}
fn stack(n: Option<u32>) -> bool {
    n.is_none_or(|v| (1..=99).contains(&v))
}
impl Content {
    pub fn load(root: &Path) -> io::Result<Self> {
        pack_lang::decode(root, CONFIG)
    }
    pub fn entries(&self) -> Entries {
        let mut e = Entries::new();
        for i in &self.items {
            e.insert(
                format!("item.modklin.{}", i.id.replace('/', ".")),
                i.name.clone(),
            );
        }
        for b in &self.blocks {
            e.insert(
                format!("block.modklin.{}", b.id.replace('/', ".")),
                b.name.clone(),
            );
        }
        if self.tab.enabled {
            e.insert(self.tab.key(), self.tab.title.clone());
        }
        e
    }
    pub fn validate(&self) -> io::Result<()> {
        let mut ids = BTreeSet::new();
        let mut paths = BTreeSet::new();
        for (id, tab) in self
            .items
            .iter()
            .map(|i| (&i.id, &i.creative_tab))
            .chain(self.blocks.iter().map(|b| (&b.id, &b.creative_tab)))
        {
            check(
                valid(id) && ids.insert(id.replace('/', ".")),
                &format!("ID modklin:{id}"),
            )?;
            check(tab.as_deref().is_none_or(resource), "creative_tab")?;
        }
        if self.tab.enabled {
            check(
                resource(&self.tab.id) && resource(&self.tab.icon_item),
                "creative_mode_tab / icon_item",
            )?;
        }
        for i in &self.items {
            check(
                stack(i.max_stack_size)
                    && i.max_damage != Some(0)
                    && (i.max_stack_size.unwrap_or(1) == 1
                        || i.kind == ItemKind::Basic && i.max_damage.is_none()),
                "max_stack_size / max_damage",
            )?;
            check(i.tags.iter().all(|s| resource(s)), "tag")?;
            if i.kind.tool() {
                check(
                    (valid(&i.tool.tier) || resource(&i.tool.tier))
                        && i.tool.uses != Some(0)
                        && i.tool.mining_speed.is_none_or(|v| v >= 0.),
                    "tier / uses / mining_speed",
                )?;
            }
            if i.food.enabled {
                check(
                    i.food.saturation >= 0.
                        && i.food
                            .effects
                            .iter()
                            .all(|e| resource(&e.effect_id) && (0.0..=1.).contains(&e.probability)),
                    "food / effect",
                )?;
            }
        }
        for b in &self.blocks {
            check(
                SOUNDS.contains(&b.sound_type.as_str()) && b.map_color.as_deref().is_none_or(valid),
                "sound_type / map_color",
            )?;
            check(
                b.light_level <= 15 && stack(b.item_max_stack_size),
                "light_level / item_max_stack_size",
            )?;
            check(
                b.block_tags.iter().chain(&b.item_tags).all(|s| resource(s)),
                "tagBlock / tagItem",
            )?;
            for k in b.slots() {
                check(paths.insert(texture(true, &b.id, k)), "textures/block")?;
            }
        }
        Ok(())
    }
    pub fn save(
        &mut self,
        root: &Path,
        profile: VersionProfile,
        settings: &Settings,
    ) -> io::Result<()> {
        let js = self.generate(profile)?;
        let mut changes = vec![];
        let mut next = self.clone();
        let mut relocate = |slot: &mut Option<String>, target: String| -> io::Result<()> {
            let Some(source) = slot else { return Ok(()) };
            check(safe_texture(source), "PNG")?;
            if source != &target {
                let bytes = pack_lang::read(root, source)?.ok_or(io::ErrorKind::NotFound)?;
                png(&bytes)?;
                if let Some(old) = pack_lang::read(root, &target)? {
                    if bytes != old {
                        return Err(io::Error::new(io::ErrorKind::AlreadyExists, target));
                    }
                } else {
                    changes.push((root.join(&target), bytes, None));
                }
                *source = target;
            }
            Ok(())
        };
        for i in &mut next.items {
            relocate(&mut i.texture_rel_path, texture(false, &i.id, 0))?;
        }
        for b in &mut next.blocks {
            for k in b.slots() {
                relocate(&mut b.textures[k], texture(true, &b.id, k))?;
            }
        }
        for (path, data) in [
            (CONFIG, serde_json::to_vec_pretty(&next)?),
            (SCRIPT, js.into_bytes()),
        ] {
            let old = pack_lang::read(root, path)?;
            changes.push((root.join(path), data, old));
        }
        pack_lang::sync_modklin_lang_files(
            root,
            settings,
            pack_lang::Export {
                content: Some(self.entries()),
                changes,
                ..Default::default()
            },
        )?;
        *self = next;
        Ok(())
    }
}
impl CustomBlockDef {
    pub fn slots(&self) -> std::ops::Range<usize> {
        match self.texture_mode {
            TextureMode::All => 0..1,
            TextureMode::TopBottomSide => 1..4,
        }
    }
}
impl CustomCreativeTabDef {
    fn key(&self) -> String {
        format!("modklin.tab.{}", self.id.replace(':', "."))
    }
}

pub fn png(bytes: &[u8]) -> io::Result<image::RgbaImage> {
    use image::ImageDecoder;
    let decoder =
        image::codecs::png::PngDecoder::new(io::Cursor::new(bytes)).map_err(io::Error::other)?;
    let (w, h) = decoder.dimensions();
    check(
        w <= 4096 && h <= 4096 && bytes.len() <= 16 * 1024 * 1024,
        "PNG ≤ 4096 × 4096 / 16 MiB",
    )?;
    Ok(image::DynamicImage::from_decoder(decoder)
        .map_err(io::Error::other)?
        .into_rgba8())
}
pub fn safe_texture(path: &str) -> bool {
    valid(path)
        && path.ends_with(".png")
        && ["item", "block"]
            .iter()
            .any(|dir| path.starts_with(&format!("kubejs/assets/modklin/textures/{dir}/")))
}
pub fn import(root: &Path, path: &str, file: &Path) -> io::Result<image::RgbaImage> {
    check(safe_texture(path), "PNG")?;
    use io::Read;
    let mut bytes = vec![];
    std::fs::File::open(file)?
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    let img = png(&bytes)?;
    crate::tooltips::existing_safe_path(root, path)?;
    crate::loot_rules::write_file(&root.join(path), &bytes)?;
    Ok(img)
}

fn array(tags: &[String]) -> String {
    format!(
        "[{}]",
        tags.iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}
fn tags(js: &mut String, old: bool, method: &str, list: &[String]) {
    if old {
        for t in list {
            *js += &format!(".{method}('{t}')")
        }
    } else if !list.is_empty() {
        *js += &format!(".{method}({})", array(list))
    }
}
fn number<T: std::fmt::Display>(js: &mut String, name: &str, v: Option<T>) {
    if let Some(n) = v {
        *js += &format!(".{name}({n})")
    }
}
fn create(id: &str, kind: &str) -> String {
    let arg = if kind == "basic" {
        String::new()
    } else {
        format!(", '{kind}'")
    };
    format!("    event.create('modklin:{id}'{arg})")
}
impl Content {
    pub fn generate(&self, p: VersionProfile) -> io::Result<String> {
        self.validate()?;
        let old = p.kube == Some(6);
        let modern = p.version >= McVersion(26, 1, 0);
        let mut js = String::from("(() => {\n");
        let mut mods = String::new();
        let mut tabs = BTreeMap::<&str, Vec<String>>::new();
        if !self.items.is_empty() {
            js += "  StartupEvents.registry('item', event => {\n";
            for i in &self.items {
                js += &create(&i.id, &i.kind.key());
                if let Some(tab) = &i.creative_tab {
                    tabs.entry(tab)
                        .or_default()
                        .push(format!("modklin:{}", i.id));
                }
                if i.texture_rel_path.is_some() {
                    js += &format!(".texture('modklin:item/{}')", i.id);
                }
                number(&mut js, "maxStackSize", i.max_stack_size);
                number(&mut js, "maxDamage", i.max_damage);
                number(&mut js, "burnTime", i.burn_time);
                if i.rarity != Rarity::Common {
                    js += &format!(".rarity('{}')", i.rarity.key())
                }
                if i.glow {
                    js += ".glow(true)"
                }
                if i.fire_resistant {
                    js += ".fireResistant(true)"
                }
                tags(&mut js, old, "tag", &i.tags);
                let food = &i.food;
                if food.enabled {
                    let method = if old { "hunger" } else { "nutrition" };
                    js += &format!(
                        "\n      .food(food => {{ food.{method}({}).saturation({})",
                        food.nutrition, food.saturation
                    );
                    if food.always_edible {
                        js += ".alwaysEdible()"
                    }
                    if food.fast_to_eat {
                        js += ".fastToEat()"
                    }
                    for e in &food.effects {
                        js += &format!(
                            ".effect('{}', {}, {}, {})",
                            e.effect_id, e.duration_ticks, e.amplifier, e.probability
                        )
                    }
                    js += "; })";
                }
                if i.kind.tool() {
                    let t = &i.tool;
                    if !modern {
                        js += &format!(".tier('{}')", t.tier);
                    }
                    let (uses, speed, bonus) = match t.tier.as_str() {
                        "wood" | "wooden" => (59, 2, 0.),
                        "stone" => (131, 4, 1.),
                        "gold" | "golden" => (32, 12, 0.),
                        "diamond" => (1561, 8, 3.),
                        "netherite" => (2031, 9, 4.),
                        "iron" => (250, 6, 2.),
                        _ if modern => {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "tier (26.1.2)",
                            ));
                        }
                        _ => (0, 0, 0.),
                    };
                    let durability = t.uses.or(i.max_damage).or(modern.then_some(uses));
                    let mining = t.mining_speed.or(modern.then_some(speed as f32));
                    if durability.is_some() || mining.is_some() {
                        js += "\n      .modifyTier(t => {";
                        if let Some(n) = durability {
                            js += &format!(" t.uses = {n};")
                        }
                        if let Some(n) = mining {
                            js += &format!(" t.speed = {n};")
                        }
                        if modern {
                            js += &format!(" t.attackDamageBonus = {bonus};")
                        }
                        js += " })";
                    }
                    if modern {
                        if i.kind == ItemKind::Sword {
                            number(&mut js, "maxDamage", durability);
                        }
                        let (base, rate) = match i.kind {
                            ItemKind::Sword => (3., -2.4),
                            ItemKind::Pickaxe => (1., -2.8),
                            ItemKind::Axe => (6., -3.1),
                            ItemKind::Shovel => (1.5, -3.),
                            _ => (-bonus, -1.),
                        };
                        let damage = t.attack_damage_baseline.unwrap_or(base)
                            + t.attack_damage_bonus.unwrap_or(bonus);
                        let speed = t.attack_speed_baseline.unwrap_or(rate);
                        mods += &format!(
                            "    event.modify('modklin:{}', item => {{ item.attackDamage = {damage}; item.attackSpeed = {speed}; }});\n",
                            i.id
                        );
                    } else {
                        number(&mut js, "attackDamageBaseline", t.attack_damage_baseline);
                        number(&mut js, "attackDamageBonus", t.attack_damage_bonus);
                        number(&mut js, "speedBaseline", t.attack_speed_baseline);
                    }
                }
                js += ";\n";
            }
            js += "  });\n";
        }
        if !self.blocks.is_empty() {
            js += "  StartupEvents.registry('block', event => {\n";
            for b in &self.blocks {
                js += &create(&b.id, &b.kind.key());
                if let Some(tab) = &b.creative_tab {
                    tabs.entry(tab)
                        .or_default()
                        .push(format!("modklin:{}", b.id));
                }
                js += &format!(
                    ".soundType('{}').hardness({}).resistance({}).lightLevel({:.3})",
                    b.sound_type,
                    b.hardness,
                    b.resistance,
                    b.light_level as f32 / 15.
                );
                if b.requires_tool {
                    js += ".requiresTool(true)"
                }
                js += &format!(".renderType('{}')", b.render_type.key());
                if b.not_solid {
                    js += ".notSolid()"
                }
                if b.no_collision {
                    js += ".noCollision()"
                }
                if let Some(color) = &b.map_color {
                    js += &format!(".mapColor('{color}')")
                }
                tags(&mut js, old, "tagBlock", &b.block_tags);
                tags(&mut js, old, "tagItem", &b.item_tags);
                let path = format!("modklin:block/{}", b.id);
                if b.texture_mode == TextureMode::TopBottomSide {
                    if old {
                        js += &format!(
                            "\n      .textureAll('{path}_side').textureSide('up', '{path}_top').textureSide('down', '{path}_bottom')"
                        )
                    } else {
                        js += &format!(
                            "\n      .textures({{ up: '{path}_top', down: '{path}_bottom', north: '{path}_side', south: '{path}_side', east: '{path}_side', west: '{path}_side', particle: '{path}_side' }})"
                        )
                    }
                } else if b.textures[0].is_some() {
                    js += &format!(".textureAll('{path}')")
                }
                if b.item_max_stack_size.is_some() || !old && b.item_burn_time.is_some() {
                    js += "\n      .item(i => { i";
                    number(&mut js, "maxStackSize", b.item_max_stack_size);
                    if !old {
                        number(&mut js, "burnTime", b.item_burn_time)
                    }
                    js += "; })";
                }
                if old && let Some(n) = b.item_burn_time {
                    mods += &format!(
                        "    event.modify('modklin:{}', item => {{ item.setBurnTime({n}); }});\n",
                        b.id
                    )
                }
                js += ";\n";
            }
            js += "  });\n";
        }
        if !mods.is_empty() {
            js += &format!("  ItemEvents.modification(event => {{\n{mods}  }});\n");
        }
        let tab = &self.tab;
        if tab.enabled {
            let content = tabs.remove(tab.id.as_str()).unwrap_or_default();
            js += &format!(
                "  StartupEvents.registry('creative_mode_tab', event => {{\n    event.create('{}').translationKey('{}').icon(() => Item.of('{}')).content(() => {});\n  }});\n",
                tab.id,
                tab.key(),
                tab.icon_item,
                array(&content)
            );
        }
        for (tab, items) in tabs {
            js += &format!(
                "  StartupEvents.modifyCreativeTab('{tab}', event => {{ event.add({}); }});\n",
                array(&items)
            );
        }
        js += "})();\n";
        Ok(js)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Content {
        let mut name = LocalizedText::default();
        name.set("ru_ru", "Медь".into());
        Content {
            items: vec![
                CustomItemDef {
                    id: "copper".into(),
                    name: name.clone(),
                    tags: vec!["c:ingots".into(), "c:metals".into()],
                    food: CustomFoodDef {
                        enabled: true,
                        nutrition: 4,
                        ..Default::default()
                    },
                    creative_tab: Some("minecraft:ingredients".into()),
                    ..Default::default()
                },
                CustomItemDef {
                    id: "blade".into(),
                    kind: ItemKind::Sword,
                    tool: CustomToolDef {
                        uses: Some(420),
                        attack_damage_baseline: Some(4.),
                        attack_damage_bonus: Some(2.),
                        attack_speed_baseline: Some(-2.2),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ],
            blocks: vec![CustomBlockDef {
                id: "cube".into(),
                name: name.clone(),
                texture_mode: TextureMode::TopBottomSide,
                light_level: 7,
                block_tags: vec!["minecraft:mineable/pickaxe".into()],
                item_tags: vec!["c:storage_blocks".into()],
                item_burn_time: Some(400),
                creative_tab: Some("modklin:main".into()),
                ..Default::default()
            }],
            tab: CustomCreativeTabDef {
                enabled: true,
                title: name,
                ..Default::default()
            },
        }
    }
    #[test]
    fn neo_2101() {
        let js = sample().generate(Default::default()).unwrap();
        assert!(js.starts_with("(() => {") && js.ends_with("})();\n"));
        for s in [
            "event.create('modklin:copper').",
            "event.create('modklin:cube').",
            ".tag(['c:ingots', 'c:metals'])",
            "food.nutrition(4)",
            ".textures({",
            ".lightLevel(0.467)",
            ".tagBlock([",
            ".tagItem([",
            ".tier('iron')",
            ".item(i => { i.burnTime(400)",
            ".content(() => ['modklin:cube'])",
            "modifyCreativeTab('minecraft:ingredients'",
        ] {
            assert!(js.contains(s), "{s}");
        }
        for key in ["up", "down", "north", "south", "west", "east", "particle"] {
            assert!(js.contains(&format!("{key}: 'modklin:block/cube_")));
        }
        assert!(!js.contains("'basic'") && !js.contains("displayName"));
    }
    #[test]
    fn legacy_2001() {
        for loader in ["Forge", "Fabric"] {
            let js = sample()
                .generate(VersionProfile::detect(Some("1.20.1"), Some(loader)))
                .unwrap();
            for s in [
                ".tag('c:ingots').tag('c:metals')",
                ".tagBlock('minecraft:mineable/pickaxe')",
                ".tagItem('c:storage_blocks')",
                "food.hunger(4)",
                ".textureAll('modklin:block/cube_side').textureSide('up'",
                ".textureSide('down'",
            ] {
                assert!(js.contains(s), "{s}");
            }
            assert!(!js.contains(".burnTime(400)"));
            assert!(
                js.split_once("ItemEvents.modification")
                    .unwrap()
                    .1
                    .contains("item.setBurnTime(400)")
            );
        }
    }
    #[test]
    fn neo_26() {
        let js = sample()
            .generate(VersionProfile::detect(Some("26.1.2"), None))
            .unwrap();
        assert!(
            !js.contains(".tier(") && js.contains(".maxDamage(420)") && js.contains("t.uses = 420")
        );
        let mods = js.split_once("ItemEvents.modification").unwrap().1;
        assert!(mods.contains("item.attackDamage = 6") && mods.contains("item.attackSpeed = -2.2"));
    }
    #[test]
    fn roundtrip_and_merge() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        use crate::astages::{RestrictionKind, StageDef, StageProject};
        let mut stages = StageProject {
            stages: vec![StageDef {
                id: "gate".into(),
                ..Default::default()
            }],
        };
        stages.add(0, RestrictionKind::Item);
        let restriction = &mut stages.stages[0].restrictions[0];
        restriction.targets.push("minecraft:stone".into());
        restriction.hidden_name = Some("Locked".into());
        stages.save(root)?;
        use crate::viewer_tooltips::{Catalog, Document, TooltipLine, TooltipRule};
        let mut viewer = Document::default();
        viewer.tooltips.push(TooltipRule {
            enabled: true,
            targets: vec!["minecraft:stone".into()],
            lines: vec![TooltipLine {
                text: "Stone".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        viewer.save(root, Default::default(), &Catalog::default())?;
        pack_lang::sync_modklin_lang_files(
            root,
            &Settings::default(),
            pack_lang::Export {
                ftb: Some(Entries::from([(
                    "modklin.ftb.quest.test".into(),
                    "Quest".into(),
                )])),
                ..Default::default()
            },
        )?;
        let mut d = sample();
        let settings = Settings::default();
        d.save(root, Default::default(), &settings)?;
        assert_eq!(Content::load(root)?, d);
        pack_lang::sync_modklin_lang_files(root, &settings, Default::default())?;
        let read = || -> io::Result<serde_json::Value> {
            Ok(serde_json::from_slice(&std::fs::read(
                root.join("kubejs/assets/modklin/lang/en_us.json"),
            )?)?)
        };
        let lang = read()?;
        for key in [
            "item.modklin.copper",
            "block.modklin.cube",
            "modklin.tab.modklin.main",
        ] {
            assert_eq!(lang[key], "Медь");
        }
        assert_eq!(lang["modklin.astages.modklin.gate_1.hidden_name"], "Locked");
        assert_eq!(lang["modklin.tooltip.1.line.1"], "Stone");
        assert_eq!(lang["modklin.ftb.quest.test"], "Quest");
        d.items.clear();
        d.save(root, Default::default(), &settings)?;
        assert!(read()?.get("item.modklin.copper").is_none());
        Ok(())
    }
    #[test]
    fn png_rename_and_validation() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let file = root.join("in.png");
        image::RgbaImage::new(17, 12).save(&file).unwrap();
        let mut d = sample();
        let path = texture(false, "old", 0);
        assert_eq!(import(root, &path, &file)?.dimensions(), (17, 12));
        d.items[0].texture_rel_path = Some(path);
        d.save(root, Default::default(), &Default::default())?;
        assert_eq!(
            std::fs::read(root.join(texture(false, "copper", 0)))?,
            std::fs::read(file)?
        );
        d.items[1].max_stack_size = Some(2);
        assert!(d.validate().is_err());
        d.items[1].max_stack_size = None;
        for id in ["../bad", "Bad", "a:b", "a//b", "cube"] {
            d.items[0].id = id.into();
            assert!(d.validate().is_err());
        }
        Ok(())
    }
}
