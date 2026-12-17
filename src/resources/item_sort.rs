const WOOD: &[&str] = &[
    "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "bamboo",
    "crimson", "warped",
];
const STONE: &[&str] = &[
    "stone",
    "cobblestone",
    "granite",
    "diorite",
    "andesite",
    "deepslate",
    "tuff",
    "bricks",
    "sandstone",
    "prismarine",
    "blackstone",
    "purpur",
    "quartz",
    "mud",
    "basalt",
];
const COLORS: &[&str] = &[
    "white",
    "light_gray",
    "gray",
    "black",
    "brown",
    "red",
    "orange",
    "yellow",
    "lime",
    "green",
    "cyan",
    "light_blue",
    "blue",
    "purple",
    "magenta",
    "pink",
];
const COLORED: &[&str] = &[
    "wool",
    "terracotta",
    "concrete",
    "concrete_powder",
    "glass",
    "stained_glass",
    "candle",
    "bed",
    "banner",
    "shulker_box",
];
const SHAPES: &[&str] = &[
    "log",
    "wood",
    "stem",
    "hyphae",
    "planks",
    "block",
    "bricks",
    "tiles",
    "pillar",
    "stairs",
    "slab",
    "wall",
    "fence",
    "fence_gate",
    "door",
    "trapdoor",
    "button",
    "pressure_plate",
    "sign",
    "hanging_sign",
    "boat",
];
const FINISH: &[&str] = &[
    "stripped",
    "polished",
    "chiseled",
    "cracked",
    "mossy",
    "smooth",
    "cut",
    "waxed",
    "oxidized",
    "weathered",
    "exposed",
];
const RESOURCE: &[&str] = &[
    "ore", "raw", "ingot", "nugget", "block", "plate", "sheet", "gem", "dust", "gear", "shaft",
];
const TOOLS: &[&str] = &[
    "sword",
    "pickaxe",
    "axe",
    "shovel",
    "hoe",
    "bow",
    "crossbow",
    "shield",
    "helmet",
    "chestplate",
    "leggings",
    "boots",
];
const MECHANISMS: &[&str] = &[
    "redstone",
    "piston",
    "repeater",
    "comparator",
    "hopper",
    "observer",
    "lever",
    "lamp",
    "rail",
    "cogwheel",
    "pipe",
    "belt",
    "press",
    "mixer",
];
const FOOD: &[&str] = &[
    "apple", "bread", "carrot", "potato", "beetroot", "stew", "soup", "potion", "cookie", "cake",
    "pie", "melon", "berries", "fish", "salmon", "cod", "beef", "porkchop", "chicken", "mutton",
    "rabbit", "steak", "kelp", "sandwich",
];
const METALS: &[&str] = &[
    "iron",
    "gold",
    "golden",
    "diamond",
    "netherite",
    "copper",
    "brass",
    "zinc",
    "andesite_alloy",
    "steel",
    "silver",
    "tin",
    "bronze",
    "lead",
    "nickel",
    "aluminum",
    "aluminium",
    "osmium",
    "uranium",
    "electrum",
    "invar",
];

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SortKey<'a> {
    modded: bool,
    namespace: &'a str,
    category: u8,
    family: &'a str,
    variant: usize,
    finish: usize,
    path: &'a str,
}

fn starts(path: &str, part: &str) -> bool {
    path == part
        || path
            .strip_prefix(part)
            .is_some_and(|tail| tail.starts_with('_'))
}

fn ends(path: &str, parts: &[&str]) -> Option<usize> {
    parts
        .iter()
        .enumerate()
        .filter(|(_, part)| {
            path == **part
                || path
                    .strip_suffix(**part)
                    .is_some_and(|head| head.ends_with('_'))
        })
        .max_by_key(|(_, part)| part.len())
        .map(|(index, _)| index)
}

pub(crate) fn emi_sort_key(id: &str) -> SortKey<'_> {
    let (namespace, path) = id
        .trim_start_matches('#')
        .split_once(':')
        .unwrap_or(("", id));
    let mut base = path;
    let mut finish = 0_usize;
    while let Some((index, prefix)) = FINISH
        .iter()
        .enumerate()
        .find(|(_, prefix)| starts(base, prefix) && base != **prefix)
    {
        finish = finish
            .saturating_mul(FINISH.len() + 1)
            .saturating_add(index + 1);
        base = &base[prefix.len() + 1..];
    }
    let shape = ends(base, SHAPES);
    let structure = shape
        .and_then(|index| base.strip_suffix(SHAPES[index])?.strip_suffix('_'))
        .unwrap_or(base);
    let material = base.strip_prefix("raw_").unwrap_or(base);
    let material = if base.ends_with("_ore") {
        material
            .strip_prefix("deepslate_")
            .or_else(|| material.strip_prefix("nether_"))
            .unwrap_or(material)
    } else {
        material
    };
    let metal = METALS
        .iter()
        .copied()
        .filter(|part| starts(material, part))
        .max_by_key(|part| part.len());
    let wood = WOOD
        .iter()
        .copied()
        .filter(|part| starts(structure, part))
        .max_by_key(|part| part.len());
    let stone = STONE
        .iter()
        .any(|part| starts(structure, part) || ends(structure, &[*part]).is_some());
    let color = COLORS
        .iter()
        .enumerate()
        .filter_map(|(rank, color)| {
            let kind = base.strip_prefix(color)?.strip_prefix('_')?;
            COLORED.contains(&kind).then_some((kind, rank))
        })
        .next();
    let resource = if base.starts_with("raw_") {
        Some(1)
    } else {
        ends(base, RESOURCE)
    };
    let tool = ends(base, TOOLS);
    let (category, family, variant) = if let Some(wood) = wood {
        (0, wood, shape.map_or(0, |rank| rank + 1))
    } else if stone && metal.is_none() && tool.is_none() && resource.is_none_or(|rank| rank == 4) {
        (
            1,
            structure
                .trim_end_matches("_brick")
                .trim_end_matches("_tile"),
            shape.map_or(0, |rank| rank + 1),
        )
    } else if let Some((kind, rank)) = color {
        (2, kind, rank)
    } else if let Some(rank) = resource {
        let family = metal
            .or_else(|| material.strip_suffix(RESOURCE[rank])?.strip_suffix('_'))
            .unwrap_or(material);
        (3, family, if rank == 6 { 5 } else { rank })
    } else if let Some(rank) = tool {
        let family = metal
            .or_else(|| base.strip_suffix(TOOLS[rank])?.strip_suffix('_'))
            .unwrap_or(base);
        (4, if family == "golden" { "gold" } else { family }, rank)
    } else if MECHANISMS
        .iter()
        .any(|part| starts(base, part) || ends(base, &[*part]).is_some())
    {
        (5, base, 0)
    } else if FOOD
        .iter()
        .any(|part| starts(base, part) || ends(base, &[*part]).is_some())
    {
        (6, base, 0)
    } else {
        (7, base, 0)
    };
    SortKey {
        modded: namespace != "minecraft",
        namespace,
        category,
        family,
        variant,
        finish,
        path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_namespaces_materials_shapes_and_colors() {
        let expected = [
            "minecraft:oak_log",
            "minecraft:stripped_oak_log",
            "minecraft:oak_planks",
            "minecraft:oak_slab",
            "minecraft:oak_fence",
            "minecraft:oak_fence_gate",
            "minecraft:stone",
            "minecraft:stone_bricks",
            "minecraft:mossy_stone_bricks",
            "minecraft:stone_brick_stairs",
            "minecraft:white_wool",
            "minecraft:light_gray_wool",
            "minecraft:black_wool",
            "minecraft:pink_wool",
            "minecraft:iron_ore",
            "minecraft:raw_iron",
            "minecraft:iron_ingot",
            "minecraft:iron_nugget",
            "minecraft:iron_block",
            "minecraft:stone_sword",
            "minecraft:redstone_torch",
            "minecraft:apple",
            "another:brick",
            "create:brass_ingot",
        ];
        let mut ids: Vec<_> = expected.into_iter().rev().collect();
        ids.sort_by_cached_key(|id| emi_sort_key(id));
        assert_eq!(ids, expected);
        let expected_colors: Vec<_> = COLORS
            .iter()
            .map(|color| format!("minecraft:{color}_wool"))
            .collect();
        let mut wool: Vec<_> = expected_colors.iter().rev().map(String::as_str).collect();
        wool.sort_by_cached_key(|id| emi_sort_key(id));
        assert_eq!(
            wool,
            expected_colors
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        );
        assert_eq!(emi_sort_key("minecraft:deepslate_iron_ore").family, "iron");
        assert_eq!(
            emi_sort_key("create:andesite_alloy_sheet").family,
            "andesite_alloy"
        );
        assert_eq!(emi_sort_key("minecraft:golden_helmet").family, "gold");
    }
}
