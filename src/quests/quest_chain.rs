//! Effective recipe graph and FTB Quests dependency-chain builder (no UI).
use crate::{
    astages::{RestrictionKind, StageProject},
    ftb_quests::{Chapter, Quest, QuestIcon, QuestItemStack, Task, TaskKind},
    recipe_dump::{self, Dump, Material, Tags},
    recipe_ir::{Ingredient, UniversalRecipe},
    recipes::{self, CustomRecipeEntry, CustomRecipeKind, Kind, RemoveFilter},
    snbt,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

pub const MIN_DEPTH: usize = 1;
pub const MAX_DEPTH: usize = 5;
const LAYER_DX: f64 = 2.0;
const LAYER_DY: f64 = 1.5;
const COLLISION_DIST: f64 = 1.25;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChainDirection {
    #[default]
    LeftToRight,
    BottomToTop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainOptions {
    pub max_depth: usize,
    pub reuse_existing: bool,
    pub include_stations: bool,
    pub skip_basic_resources: bool,
    pub direction: ChainDirection,
}

impl Default for ChainOptions {
    fn default() -> Self {
        Self {
            max_depth: 2,
            reuse_existing: true,
            include_stations: false,
            skip_basic_resources: true,
            direction: ChainDirection::LeftToRight,
        }
    }
}

impl ChainOptions {
    pub fn clamped_depth(&self) -> usize {
        self.max_depth.clamp(MIN_DEPTH, MAX_DEPTH)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecipeOrigin {
    Custom,
    Modified,
    Dump,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainInput {
    /// Original ingredient label (`item:id` or `#tag`).
    pub raw_id: String,
    /// Representative concrete item ID (resolved from tags when available).
    pub item_id: String,
    pub count: u64,
    pub is_tag: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectiveRecipe {
    pub id: String,
    pub origin: RecipeOrigin,
    pub recipe_type: String,
    pub station_id: String,
    pub station_item: Option<String>,
    pub output_item: String,
    pub output_count: u64,
    pub inputs: Vec<ChainInput>,
    pub gated: bool,
    pub stage_id: Option<String>,
    /// True when this recipe is a trivial 1-ingredient reverse of a recipe producing that ingredient
    /// (e.g. `9 × alloy → block` and `1 × block → 9 × alloy`, or `9 × crafting_table → compressed`).
    pub unpacking: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RecipeGraph {
    pub by_output: BTreeMap<String, Vec<EffectiveRecipe>>,
    pub station_items: HashMap<String, String>,
    pub tags: Tags,
}

fn recipe_rank(recipe: &EffectiveRecipe) -> u8 {
    if matches!(
        recipe.recipe_type.as_str(),
        "minecraft:crafting_shaped" | "minecraft:crafting_shapeless" | "minecraft:crafting"
    ) {
        0
    } else if namespace(&recipe.id) == namespace(&recipe.output_item) {
        1
    } else if recipe.recipe_type.starts_with("minecraft:") {
        2
    } else {
        3
    }
}

/// Items commonly obtained directly from worldgen/mining/chopping that usually
/// should remain leaf nodes in quest chains unless the user explicitly expands them.
pub fn is_basic_resource(item_id: &str, tags: &Tags) -> bool {
    const BASIC_IDS: &[&str] = &[
        "minecraft:stone",
        "minecraft:cobblestone",
        "minecraft:andesite",
        "minecraft:diorite",
        "minecraft:granite",
        "minecraft:deepslate",
        "minecraft:cobbled_deepslate",
        "minecraft:tuff",
        "minecraft:calcite",
        "minecraft:basalt",
        "minecraft:blackstone",
        "minecraft:netherrack",
        "minecraft:end_stone",
        "minecraft:sand",
        "minecraft:red_sand",
        "minecraft:gravel",
        "minecraft:dirt",
        "minecraft:clay",
        "minecraft:clay_ball",
        "minecraft:obsidian",
        "minecraft:sandstone",
        "minecraft:red_sandstone",
        "minecraft:ice",
        "minecraft:snow",
        "minecraft:snowball",
        "minecraft:stick",
        "minecraft:coal",
        "minecraft:charcoal",
        "minecraft:flint",
        "minecraft:quartz",
        "minecraft:amethyst_shard",
        "minecraft:glowstone_dust",
        "minecraft:redstone",
        "minecraft:lapis_lazuli",
        "minecraft:diamond",
        "minecraft:emerald",
        "minecraft:iron_ingot",
        "minecraft:gold_ingot",
        "minecraft:copper_ingot",
        "minecraft:iron_nugget",
        "minecraft:gold_nugget",
    ];
    if BASIC_IDS.contains(&item_id) {
        return true;
    }
    const BASIC_TAGS: &[&str] = &[
        "c:stones",
        "forge:stones",
        "c:cobblestones",
        "forge:cobblestones",
        "minecraft:logs",
        "minecraft:planks",
        "minecraft:sand",
        "c:sands",
        "forge:sand",
        "c:gravels",
        "forge:gravel",
        "minecraft:dirt",
        "c:raw_materials",
        "forge:raw_materials",
        "c:ores",
        "forge:ores",
    ];
    BASIC_TAGS
        .iter()
        .any(|tag| recipe_dump::members(tags, tag).is_some_and(|m| m.iter().any(|x| x == item_id)))
}

fn namespace(id: &str) -> &str {
    id.split_once(':').map_or(id, |(ns, _)| ns)
}

fn resolve_tag_rep(id: &str, tags: &Tags) -> (String, bool) {
    if !id.starts_with('#') {
        return (id.to_owned(), false);
    }
    if let Some(members) = recipe_dump::members(tags, id)
        && let Some(first) = members
            .iter()
            .find(|m| !m.is_empty() && !m.starts_with('#'))
    {
        return (first.clone(), true);
    }
    (id.to_owned(), true)
}

fn push_input(inputs: &mut Vec<ChainInput>, raw_id: &str, count: u64, tags: &Tags) {
    let raw_id = raw_id.trim();
    if raw_id.is_empty() || matches!(raw_id, "minecraft:air" | "minecraft:empty") {
        return;
    }
    let (item_id, is_tag) = resolve_tag_rep(raw_id, tags);
    let count = count.max(1);
    if let Some(existing) = inputs
        .iter_mut()
        .find(|i| i.raw_id == raw_id && i.item_id == item_id)
    {
        existing.count = existing.count.saturating_add(count);
    } else {
        inputs.push(ChainInput {
            raw_id: raw_id.to_owned(),
            item_id,
            count,
            is_tag,
        });
    }
}

fn matches_remove_filter(filter: &RemoveFilter, recipe: &EffectiveRecipe, tags: &Tags) -> bool {
    let has_any = filter.recipe_id.is_some()
        || filter.recipe_type.is_some()
        || filter.mod_id.is_some()
        || filter.output.is_some()
        || filter.input.is_some();
    if !has_any {
        return false;
    }
    if let Some(rid) = filter.recipe_id.as_deref()
        && recipe.id != rid
    {
        return false;
    }
    if let Some(ty) = filter.recipe_type.as_deref()
        && recipe.recipe_type != ty
    {
        return false;
    }
    if let Some(mod_id) = filter.mod_id.as_deref()
        && namespace(&recipe.id) != mod_id
        && namespace(&recipe.output_item) != mod_id
    {
        return false;
    }
    if let Some(out) = filter.output.as_deref() {
        let out_match = if out.starts_with('#') {
            recipe_dump::members(tags, out)
                .is_some_and(|members| members.contains(&recipe.output_item))
        } else {
            recipe.output_item == out
        };
        if !out_match {
            return false;
        }
    }
    if let Some(inp) = filter.input.as_deref() {
        let in_match = recipe.inputs.iter().any(|i| {
            i.raw_id == inp
                || i.item_id == inp
                || (inp.starts_with('#')
                    && recipe_dump::members(tags, inp)
                        .is_some_and(|members| members.contains(&i.item_id)))
        });
        if !in_match {
            return false;
        }
    }
    true
}

fn recipe_stage(recipe: &EffectiveRecipe, stages: &StageProject) -> Option<String> {
    for stage in &stages.stages {
        for r in &stage.restrictions {
            let hit = match r.kind {
                RestrictionKind::Recipe => {
                    let type_ok = r.recipe_type.is_empty() || r.recipe_type == recipe.recipe_type;
                    type_ok && r.targets.iter().any(|t| t == &recipe.id)
                }
                RestrictionKind::ModRecipe => r
                    .targets
                    .iter()
                    .any(|t| t == namespace(&recipe.id) || t == namespace(&recipe.output_item)),
                RestrictionKind::Item => r.targets.iter().any(|t| {
                    t == &recipe.output_item
                        || recipe.station_item.as_deref().is_some_and(|st| st == t)
                }),
                RestrictionKind::Mod => r.targets.iter().any(|t| {
                    t == namespace(&recipe.output_item)
                        || recipe
                            .station_item
                            .as_deref()
                            .is_some_and(|st| namespace(st) == t)
                }),
                _ => false,
            };
            if hit {
                return Some(stage.id.clone());
            }
        }
    }
    None
}

fn parse_custom_add(
    entry: &CustomRecipeEntry,
    station_items: &HashMap<String, String>,
    tags: &Tags,
) -> Option<(EffectiveRecipe, Option<String>)> {
    let payload = entry.payload.as_ref()?;
    let mut recipe_type = entry.station.clone();
    let mut inputs = Vec::new();
    let mut output_item = entry.result_item.clone().unwrap_or_default();
    let mut output_count = payload.count.max(1) as u64;

    if payload.kind == Kind::Custom {
        let raw: Value = serde_json::from_str(&payload.custom).ok()?;
        let parsed = UniversalRecipe::parse(entry.id.clone(), raw);
        if !parsed.recipe_type.is_empty() && parsed.recipe_type != "unknown" {
            recipe_type = parsed.recipe_type;
        }
        if let Some(out) = parsed.outputs.first() {
            let label = match &out.value {
                Ingredient::Alternatives(xs) => xs
                    .first()
                    .map(Ingredient::label)
                    .unwrap_or_else(|| out.value.label()),
                _ => out.value.label(),
            };
            if !label.is_empty() {
                output_item = label;
            }
            output_count = out.count.max(1);
        }
        for inp in &parsed.inputs {
            let label = match &inp.value {
                Ingredient::Alternatives(xs) => xs
                    .first()
                    .map(Ingredient::label)
                    .unwrap_or_else(|| inp.value.label()),
                _ => inp.value.label(),
            };
            push_input(&mut inputs, &label, inp.count, tags);
        }
    } else {
        if let Some(out) = payload.output.as_deref()
            && !out.is_empty()
        {
            output_item = out.to_owned();
        }
        for ing in payload.ingredients.iter().flatten() {
            push_input(&mut inputs, ing, 1, tags);
        }
        if recipe_type.is_empty() {
            recipe_type = format!("minecraft:{}", payload.kind.method());
        }
    }

    if output_item.is_empty() || output_item.starts_with('#') {
        return None;
    }

    let station_item = station_items
        .get(&recipe_type)
        .or_else(|| station_items.get(&entry.station))
        .cloned();
    let replaces_id = if payload.replaces {
        payload
            .template_origin
            .clone()
            .or_else(|| Some(entry.id.clone()))
    } else {
        None
    };
    let origin = if payload.replaces {
        RecipeOrigin::Modified
    } else {
        RecipeOrigin::Custom
    };
    Some((
        EffectiveRecipe {
            id: entry.id.clone(),
            origin,
            station_id: if entry.station.is_empty() {
                recipe_type.clone()
            } else {
                entry.station.clone()
            },
            recipe_type,
            station_item,
            output_item,
            output_count,
            inputs,
            gated: false,
            stage_id: None,
            unpacking: false,
        },
        replaces_id,
    ))
}

impl RecipeGraph {
    /// Load dump, `.modklin/custom_recipes.json`, and `.modklin/astages.json` from `game`.
    pub fn load(game: &Path) -> Self {
        let dump = recipe_dump::load(game).ok();
        let custom = recipes::load_custom_recipes(game).unwrap_or_default();
        let stages = StageProject::load(game).unwrap_or_default();
        Self::build(dump.as_ref(), &custom, &stages)
    }

    /// Build the effective recipe graph from in-memory data (used by both runtime and tests).
    pub fn build(dump: Option<&Dump>, custom: &[CustomRecipeEntry], stages: &StageProject) -> Self {
        let tags = dump.map(|d| d.tags.clone()).unwrap_or_default();
        let mut station_items = HashMap::new();
        if let Some(dump) = dump {
            for c in &dump.categories {
                if let Some(icon) = c
                    .icon_item
                    .as_deref()
                    .or_else(|| c.workstations.first().map(String::as_str))
                    .filter(|s| !s.is_empty())
                {
                    station_items.insert(c.id.clone(), icon.to_owned());
                }
            }
        }

        let removes: Vec<&RemoveFilter> = custom
            .iter()
            .filter(|e| e.enabled && e.kind == CustomRecipeKind::Remove)
            .filter_map(|e| e.remove_filter.as_ref())
            .collect();

        let mut all_recipes: Vec<EffectiveRecipe> = Vec::new();
        let mut replaced_ids: HashSet<String> = HashSet::new();

        for entry in custom
            .iter()
            .filter(|e| e.enabled && e.kind == CustomRecipeKind::Add)
        {
            if let Some((recipe, replaces_id)) = parse_custom_add(entry, &station_items, &tags) {
                if let Some(orig) = replaces_id {
                    replaced_ids.insert(orig);
                }
                replaced_ids.insert(recipe.id.clone());
                all_recipes.push(recipe);
            }
        }

        if let Some(dump) = dump {
            for category in &dump.categories {
                for r in &category.recipes {
                    if replaced_ids.contains(&r.id) {
                        continue;
                    }
                    let Some(out_slot) = r
                        .slots
                        .iter()
                        .find(|s| s.output() && s.material() == Material::Item)
                    else {
                        continue;
                    };
                    let Some(output_item) = out_slot
                        .entries
                        .iter()
                        .find(|e| !e.is_empty() && !e.starts_with('#'))
                        .cloned()
                    else {
                        continue;
                    };
                    let mut inputs = Vec::new();
                    for s in r
                        .slots
                        .iter()
                        .filter(|s| s.role == "input" && s.material() == Material::Item)
                    {
                        let raw = s.entries.first().map(String::as_str).unwrap_or_default();
                        if !raw.is_empty() {
                            push_input(&mut inputs, raw, s.count.max(1), &tags);
                        }
                    }
                    let recipe_type = r
                        .raw_json
                        .as_ref()
                        .and_then(|v| v["type"].as_str())
                        .unwrap_or(&category.id)
                        .to_owned();
                    let station_item = station_items
                        .get(&recipe_type)
                        .or_else(|| station_items.get(&category.id))
                        .cloned();
                    let recipe = EffectiveRecipe {
                        id: r.id.clone(),
                        origin: RecipeOrigin::Dump,
                        station_id: category.id.clone(),
                        recipe_type,
                        station_item,
                        output_item,
                        output_count: out_slot.count.max(1),
                        inputs,
                        gated: false,
                        stage_id: None,
                        unpacking: false,
                    };
                    if removes
                        .iter()
                        .any(|filter| matches_remove_filter(filter, &recipe, &tags))
                    {
                        continue;
                    }
                    all_recipes.push(recipe);
                }
            }
        }

        let mut by_output: BTreeMap<String, Vec<EffectiveRecipe>> = BTreeMap::new();
        for mut recipe in all_recipes {
            if let Some(stage_id) = recipe_stage(&recipe, stages) {
                recipe.gated = true;
                recipe.stage_id = Some(stage_id);
            }
            by_output
                .entry(recipe.output_item.clone())
                .or_default()
                .push(recipe);
        }
        // Detect trivial reversible 1-ingredient compression/decompression cycles
        // (e.g. ingot <-> block, nugget <-> ingot, crafting_table <-> compressed_crafting_table).
        let single_input_pairs: HashSet<(String, String)> = by_output
            .iter()
            .flat_map(|(out, list)| {
                list.iter()
                    .filter(|r| r.inputs.len() == 1)
                    .map(move |r| (out.clone(), r.inputs[0].item_id.clone()))
            })
            .collect();

        for list in by_output.values_mut() {
            for r in list.iter_mut() {
                if r.inputs.len() == 1 {
                    let inp = &r.inputs[0];
                    let has_reverse =
                        single_input_pairs.contains(&(inp.item_id.clone(), r.output_item.clone()));
                    let classic_unpack = (r.output_count == 9 && inp.count == 1)
                        || (r.output_count == 1 && inp.count == 9);
                    r.unpacking = has_reverse || classic_unpack;
                }
            }
            list.sort_by(|a, b| {
                a.gated
                    .cmp(&b.gated)
                    .then_with(|| a.origin.cmp(&b.origin))
                    .then_with(|| a.unpacking.cmp(&b.unpacking))
                    .then_with(|| recipe_rank(a).cmp(&recipe_rank(b)))
                    .then_with(|| a.inputs.len().cmp(&b.inputs.len()))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }

        Self {
            by_output,
            station_items,
            tags,
        }
    }

    pub fn recipes_for(&self, item_id: &str) -> &[EffectiveRecipe] {
        self.by_output.get(item_id).map_or(&[], Vec::as_slice)
    }
}

#[derive(Clone, Debug)]
pub struct ChainNode {
    pub key: String,
    pub item_id: String,
    pub tag_label: Option<String>,
    pub count: u64,
    pub depth: usize,
    pub is_root: bool,
    pub is_station: bool,
    pub enabled: bool,
    pub existing_quest_id: Option<String>,
    pub recipes: Vec<EffectiveRecipe>,
    pub selected_recipes: Vec<usize>,
    pub fork_mode: bool,
    pub children: Vec<ChainNode>,
    pub cycle: bool,
    pub truncated: bool,
    pub basic: bool,
}

impl ChainNode {
    pub fn find_mut(&mut self, key: &str) -> Option<&mut ChainNode> {
        if self.key == key {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(key) {
                return Some(found);
            }
        }
        None
    }

    pub fn count_enabled_new(&self) -> usize {
        let self_count =
            usize::from(!self.is_root && self.enabled && self.existing_quest_id.is_none());
        self_count
            + self
                .children
                .iter()
                .map(Self::count_enabled_new)
                .sum::<usize>()
    }

    pub fn count_reused(&self) -> usize {
        let self_count =
            usize::from(!self.is_root && self.enabled && self.existing_quest_id.is_some());
        self_count + self.children.iter().map(Self::count_reused).sum::<usize>()
    }
}

/// Extract the primary item ID from a quest's item tasks (falling back to item icon).
pub fn quest_target_item(quest: &Quest) -> Option<String> {
    quest
        .tasks
        .iter()
        .find(|t| t.kind == TaskKind::Item)
        .and_then(|t| t.item.as_ref().map(|i| i.id.clone()))
        .or_else(|| match quest.icon.as_ref()? {
            QuestIcon::Item(stack) if stack.id != "ftbquests:custom_icon" => Some(stack.id.clone()),
            _ => None,
        })
        .filter(|id| !id.is_empty())
}

/// Map item IDs to existing quest IDs in a chapter (first quest with that item task wins).
pub fn chapter_item_quests(chapter: &Chapter, exclude_quest_id: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for q in &chapter.quests {
        if q.id == exclude_quest_id {
            continue;
        }
        for task in &q.tasks {
            if task.kind == TaskKind::Item
                && let Some(item) = &task.item
                && !item.id.is_empty()
            {
                map.entry(item.id.clone()).or_insert_with(|| q.id.clone());
            }
        }
    }
    map
}

#[derive(Clone, Debug)]
pub struct ChainPlan {
    pub root_quest_id: String,
    pub root_item_id: String,
    pub options: ChainOptions,
    pub root: ChainNode,
    pub existing_by_item: HashMap<String, String>,
}

impl ChainPlan {
    pub fn build(
        root_quest_id: String,
        root_item_id: String,
        chapter: &Chapter,
        graph: &RecipeGraph,
        options: ChainOptions,
    ) -> Self {
        let existing_by_item = if options.reuse_existing {
            chapter_item_quests(chapter, &root_quest_id)
        } else {
            HashMap::new()
        };
        let mut visited = HashSet::new();
        visited.insert(root_item_id.clone());
        let recipes = graph.recipes_for(&root_item_id).to_vec();
        let selected_recipes = if recipes.is_empty() { vec![] } else { vec![0] };
        let mut root = ChainNode {
            key: "0".into(),
            item_id: root_item_id.clone(),
            tag_label: None,
            count: 1,
            depth: 0,
            is_root: true,
            is_station: false,
            enabled: true,
            existing_quest_id: None,
            recipes,
            selected_recipes,
            fork_mode: false,
            children: Vec::new(),
            cycle: false,
            truncated: false,
            basic: false,
        };
        expand_children(&mut root, graph, &existing_by_item, &options, &visited);
        Self {
            root_quest_id,
            root_item_id,
            options,
            root,
            existing_by_item,
        }
    }

    pub fn select_recipe(&mut self, node_key: &str, recipe_idx: usize, graph: &RecipeGraph) {
        let path_visited = collect_ancestor_items(&self.root, node_key);
        let Some(node) = self.root.find_mut(node_key) else {
            return;
        };
        if recipe_idx >= node.recipes.len() {
            return;
        }
        node.selected_recipes = vec![recipe_idx];
        node.fork_mode = false;
        // User explicitly picked a recipe for this node, so expand it even if it is a basic resource.
        node.basic = false;
        let mut visited = path_visited;
        visited.insert(node.item_id.clone());
        expand_children(node, graph, &self.existing_by_item, &self.options, &visited);
    }

    pub fn toggle_fork_recipe(&mut self, node_key: &str, recipe_idx: usize, graph: &RecipeGraph) {
        let path_visited = collect_ancestor_items(&self.root, node_key);
        let Some(node) = self.root.find_mut(node_key) else {
            return;
        };
        if recipe_idx >= node.recipes.len() {
            return;
        }
        if let Some(pos) = node.selected_recipes.iter().position(|&i| i == recipe_idx) {
            if node.selected_recipes.len() > 1 {
                node.selected_recipes.remove(pos);
            }
        } else {
            node.selected_recipes.push(recipe_idx);
            node.selected_recipes.sort_unstable();
        }
        node.fork_mode = node.selected_recipes.len() > 1;
        let mut visited = path_visited;
        visited.insert(node.item_id.clone());
        expand_children(node, graph, &self.existing_by_item, &self.options, &visited);
    }

    pub fn set_enabled(&mut self, node_key: &str, enabled: bool) {
        if let Some(node) = self.root.find_mut(node_key)
            && !node.is_root
        {
            node.enabled = enabled;
        }
    }
}

fn collect_ancestor_items(root: &ChainNode, target_key: &str) -> HashSet<String> {
    let mut visited = HashSet::new();
    fn dfs(node: &ChainNode, target: &str, visited: &mut HashSet<String>) -> bool {
        if node.key == target {
            return true;
        }
        visited.insert(node.item_id.clone());
        for child in &node.children {
            if dfs(child, target, visited) {
                return true;
            }
        }
        visited.remove(&node.item_id);
        false
    }
    dfs(root, target_key, &mut visited);
    visited
}

fn pick_default_recipe(recipes: &[EffectiveRecipe], visited: &HashSet<String>) -> Vec<usize> {
    if recipes.is_empty() {
        return vec![];
    }
    let idx = recipes
        .iter()
        .position(|r| !r.unpacking && r.inputs.iter().all(|i| !visited.contains(&i.item_id)))
        .or_else(|| {
            recipes
                .iter()
                .position(|r| r.inputs.iter().all(|i| !visited.contains(&i.item_id)))
        })
        .unwrap_or(0);
    vec![idx]
}

fn expand_children(
    node: &mut ChainNode,
    graph: &RecipeGraph,
    existing: &HashMap<String, String>,
    options: &ChainOptions,
    visited: &HashSet<String>,
) {
    node.children.clear();
    node.truncated = false;
    if node.recipes.is_empty() || node.selected_recipes.is_empty() {
        return;
    }
    if node.existing_quest_id.is_some() || node.basic {
        return;
    }
    let max_depth = options.clamped_depth();
    if node.depth >= max_depth {
        node.truncated = true;
        return;
    }

    let mut seen_station = HashSet::new();
    for &r_idx in &node.selected_recipes {
        let Some(recipe) = node.recipes.get(r_idx) else {
            continue;
        };
        if options.include_stations
            && let Some(station_item) = recipe.station_item.as_deref()
            && station_item != node.item_id
            && station_item != "minecraft:crafting_table"
            && seen_station.insert(station_item.to_owned())
        {
            let cycle = visited.contains(station_item);
            let existing_quest_id = existing.get(station_item).cloned();
            let station_recipes = if cycle || existing_quest_id.is_some() {
                vec![]
            } else {
                graph.recipes_for(station_item).to_vec()
            };
            let selected_recipes = if station_recipes.is_empty() {
                vec![]
            } else {
                let mut st_visited = visited.clone();
                st_visited.insert(station_item.to_owned());
                pick_default_recipe(&station_recipes, &st_visited)
            };
            let mut st_node = ChainNode {
                key: format!("{}/r{r_idx}/st", node.key),
                item_id: station_item.to_owned(),
                tag_label: None,
                count: 1,
                depth: node.depth + 1,
                is_root: false,
                is_station: true,
                enabled: true,
                existing_quest_id,
                recipes: station_recipes,
                selected_recipes,
                fork_mode: false,
                children: Vec::new(),
                cycle,
                truncated: false,
                basic: false,
            };
            if !cycle && st_node.existing_quest_id.is_none() {
                let mut next_visited = visited.clone();
                next_visited.insert(station_item.to_owned());
                expand_children(&mut st_node, graph, existing, options, &next_visited);
            }
            node.children.push(st_node);
        }

        for (i, inp) in recipe.inputs.iter().enumerate() {
            let cycle = visited.contains(&inp.item_id);
            let existing_quest_id = existing.get(&inp.item_id).cloned();
            let child_recipes = if cycle || existing_quest_id.is_some() {
                vec![]
            } else {
                graph.recipes_for(&inp.item_id).to_vec()
            };
            let selected_recipes = if child_recipes.is_empty() {
                vec![]
            } else {
                let mut child_visited = visited.clone();
                child_visited.insert(inp.item_id.clone());
                pick_default_recipe(&child_recipes, &child_visited)
            };
            let basic =
                options.skip_basic_resources && is_basic_resource(&inp.item_id, &graph.tags);
            let mut child = ChainNode {
                key: format!("{}/r{r_idx}/{i}", node.key),
                item_id: inp.item_id.clone(),
                tag_label: inp.is_tag.then(|| inp.raw_id.clone()),
                count: inp.count,
                depth: node.depth + 1,
                is_root: false,
                is_station: false,
                enabled: true,
                existing_quest_id,
                recipes: child_recipes,
                selected_recipes,
                fork_mode: false,
                children: Vec::new(),
                cycle,
                truncated: false,
                basic,
            };
            if !cycle && !basic && child.existing_quest_id.is_none() {
                let mut next_visited = visited.clone();
                next_visited.insert(inp.item_id.clone());
                expand_children(&mut child, graph, existing, options, &next_visited);
            }
            node.children.push(child);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplyResult {
    pub created_quests: usize,
    pub reused_quests: usize,
    pub added_dependencies: usize,
}

fn collides(candidate: (f64, f64), occupied: &[(f64, f64)]) -> bool {
    occupied.iter().any(|&(ox, oy)| {
        (candidate.0 - ox).abs() < COLLISION_DIST && (candidate.1 - oy).abs() < COLLISION_DIST
    })
}

fn place_free(
    base: (f64, f64),
    direction: ChainDirection,
    occupied: &mut Vec<(f64, f64)>,
) -> (f64, f64) {
    let step = match direction {
        ChainDirection::LeftToRight => (0.0, LAYER_DY),
        ChainDirection::BottomToTop => (LAYER_DX, 0.0),
    };
    for ring in 0i32..200 {
        let offsets: &[i32] = if ring == 0 { &[0] } else { &[ring, -ring] };
        for &k in offsets {
            let cand = (base.0 + step.0 * k as f64, base.1 + step.1 * k as f64);
            if !collides(cand, occupied) {
                occupied.push(cand);
                return cand;
            }
        }
    }
    occupied.push(base);
    base
}

/// Apply the preview plan to `chapter`, creating new quests, wiring dependencies,
/// and placing all new quests without overlapping existing or newly created quests.
pub fn apply_to_chapter(
    plan: &ChainPlan,
    chapter: &mut Chapter,
    used_ids: &mut HashSet<String>,
) -> ApplyResult {
    let Some(root_idx) = chapter
        .quests
        .iter()
        .position(|q| q.id == plan.root_quest_id)
    else {
        return ApplyResult::default();
    };
    let root_pos = (chapter.quests[root_idx].x, chapter.quests[root_idx].y);
    let mut occupied: Vec<(f64, f64)> = chapter.quests.iter().map(|q| (q.x, q.y)).collect();
    let mut created_by_item: HashMap<String, String> = HashMap::new();
    let mut reused_set: HashSet<String> = HashSet::new();
    let mut layer_counts: BTreeMap<usize, usize> = BTreeMap::new();
    let mut layer_totals: BTreeMap<usize, usize> = BTreeMap::new();
    let mut new_quests: Vec<Quest> = Vec::new();
    let mut created_count = 0usize;

    // First pass: count how many unique new quests will be created per layer for centered layout.
    fn count_layers(
        node: &ChainNode,
        seen: &mut HashSet<String>,
        totals: &mut BTreeMap<usize, usize>,
    ) {
        if !node.is_root && node.enabled {
            if node.existing_quest_id.is_some() {
                return;
            }
            if seen.insert(node.item_id.clone()) {
                *totals.entry(node.depth).or_default() += 1;
            }
        }
        for child in &node.children {
            count_layers(child, seen, totals);
        }
    }
    let mut seen_for_count = HashSet::new();
    count_layers(&plan.root, &mut seen_for_count, &mut layer_totals);

    struct Ctx<'a> {
        direction: ChainDirection,
        root_pos: (f64, f64),
        used_ids: &'a mut HashSet<String>,
        occupied: &'a mut Vec<(f64, f64)>,
        created_by_item: &'a mut HashMap<String, String>,
        reused_set: &'a mut HashSet<String>,
        layer_counts: &'a mut BTreeMap<usize, usize>,
        layer_totals: &'a BTreeMap<usize, usize>,
        new_quests: &'a mut Vec<Quest>,
        created_count: &'a mut usize,
        added_deps: &'a mut usize,
    }

    fn resolve(node: &ChainNode, ctx: &mut Ctx<'_>) -> Vec<String> {
        if node.is_root {
            return node.children.iter().flat_map(|c| resolve(c, ctx)).collect();
        }
        if !node.enabled {
            // Disabled node: skip creating it, but keep its enabled children connected.
            return node.children.iter().flat_map(|c| resolve(c, ctx)).collect();
        }
        if let Some(existing_id) = &node.existing_quest_id {
            ctx.reused_set.insert(existing_id.clone());
            return vec![existing_id.clone()];
        }
        if let Some(existing_new_id) = ctx.created_by_item.get(&node.item_id) {
            return vec![existing_new_id.clone()];
        }

        let mut child_deps: Vec<String> = Vec::new();
        for child in &node.children {
            for dep in resolve(child, ctx) {
                if !child_deps.contains(&dep) {
                    child_deps.push(dep);
                }
            }
        }

        let id = snbt::new_id(ctx.used_ids);
        child_deps.retain(|d| d != &id);
        let depth = node.depth.max(1);
        let total = ctx.layer_totals.get(&depth).copied().unwrap_or(1);
        let slot = ctx.layer_counts.entry(depth).or_default();
        let idx = *slot;
        *slot += 1;
        let offset = idx as f64 - (total.saturating_sub(1) as f64) * 0.5;
        let base = match ctx.direction {
            ChainDirection::LeftToRight => (
                ctx.root_pos.0 - depth as f64 * LAYER_DX,
                ctx.root_pos.1 + offset * LAYER_DY,
            ),
            ChainDirection::BottomToTop => (
                ctx.root_pos.0 + offset * LAYER_DX,
                ctx.root_pos.1 + depth as f64 * LAYER_DY,
            ),
        };
        let (x, y) = place_free(base, ctx.direction, ctx.occupied);

        let task = Task {
            id: snbt::new_id(ctx.used_ids),
            kind: TaskKind::Item,
            item: Some(QuestItemStack::new(&node.item_id)),
            count: (node.count > 1).then_some(node.count as i64),
            ..Default::default()
        };
        let min_required_dependencies =
            if node.fork_mode && node.selected_recipes.len() > 1 && child_deps.len() >= 2 {
                1
            } else {
                0
            };
        *ctx.added_deps += child_deps.len();
        let quest = Quest {
            id: id.clone(),
            x,
            y,
            size: 1.0,
            icon: Some(QuestIcon::Item(QuestItemStack::new(&node.item_id))),
            dependencies: child_deps,
            min_required_dependencies,
            tasks: vec![task],
            ..Default::default()
        };
        ctx.created_by_item.insert(node.item_id.clone(), id.clone());
        ctx.new_quests.push(quest);
        *ctx.created_count += 1;
        vec![id]
    }

    let mut added_deps = 0usize;
    let root_deps = {
        let mut ctx = Ctx {
            direction: plan.options.direction,
            root_pos,
            used_ids,
            occupied: &mut occupied,
            created_by_item: &mut created_by_item,
            reused_set: &mut reused_set,
            layer_counts: &mut layer_counts,
            layer_totals: &layer_totals,
            new_quests: &mut new_quests,
            created_count: &mut created_count,
            added_deps: &mut added_deps,
        };
        resolve(&plan.root, &mut ctx)
    };

    let root = &mut chapter.quests[root_idx];
    let root_id = root.id.clone();
    let mut newly_added_root_deps = 0usize;
    for dep in root_deps {
        if dep != root_id && !root.dependencies.contains(&dep) {
            root.dependencies.push(dep);
            newly_added_root_deps += 1;
        }
    }
    added_deps += newly_added_root_deps;
    if plan.root.fork_mode && plan.root.selected_recipes.len() > 1 && root.dependencies.len() >= 2 {
        root.min_required_dependencies = 1;
    }
    chapter.quests.extend(new_quests);

    ApplyResult {
        created_quests: created_count,
        reused_quests: reused_set.len(),
        added_dependencies: added_deps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        astages::{StageDef, StageRestriction},
        recipe_dump::{Category, Recipe, Slot, Source},
        recipes::RecipePayload,
    };
    use serde_json::json;

    fn slot(role: &str, id: &str, count: u64) -> Slot {
        Slot {
            x: 0,
            y: 0,
            width: 18,
            height: 18,
            role: role.into(),
            kind: "item".into(),
            entries: vec![id.into()],
            count,
            chance: 1.0,
            extra: Default::default(),
        }
    }

    fn dump_recipe(id: &str, inputs: &[(&str, u64)], out: &str, out_count: u64) -> Recipe {
        let mut slots: Vec<_> = inputs.iter().map(|(i, c)| slot("input", i, *c)).collect();
        slots.push(slot("output", out, out_count));
        Recipe {
            id: id.into(),
            category_id: "minecraft:crafting".into(),
            source: Source::RecipeManager,
            layout_match: None,
            station_type: None,
            raw_json: Some(json!({"type": "minecraft:crafting_shaped"})).into(),
            raw_json_error: None,
            width: 116,
            height: 54,
            grid_fallback: false,
            slots,
        }
    }

    fn mk_dump(recipes: Vec<Recipe>) -> Dump {
        Dump {
            enchantments: Default::default(),
            schema_version: 2,
            mods: vec![],
            game: Default::default(),
            notes: vec![],
            viewer: String::new(),
            categories: vec![Category {
                id: "minecraft:crafting".into(),
                title: "Crafting".into(),
                width: 116,
                height: 54,
                icon_item: Some("minecraft:crafting_table".into()),
                workstations: vec![],
                background_png: None,
                recipes,
                frame_slots: vec![],
            }],
            tags: Default::default(),
            resources: [Default::default(), Default::default()],
            fluids: Default::default(),
        }
    }

    fn root_chapter(item: &str) -> (Chapter, String) {
        let id = "0000000000000001".to_owned();
        let chapter = Chapter {
            id: "0000000000000010".into(),
            quests: vec![Quest {
                id: id.clone(),
                x: 0.0,
                y: 0.0,
                size: 1.0,
                tasks: vec![Task {
                    id: "0000000000000002".into(),
                    kind: TaskKind::Item,
                    item: Some(QuestItemStack::new(item)),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        (chapter, id)
    }

    #[test]
    fn respects_modified_and_removed_constructor_recipes() {
        let dump = mk_dump(vec![
            dump_recipe(
                "create:crushing_wheel",
                &[("create:andesite_alloy", 8)],
                "create:crushing_wheel",
                1,
            ),
            dump_recipe(
                "demo:deleted_recipe",
                &[("demo:old_ingot", 1)],
                "demo:target",
                1,
            ),
        ]);
        let custom = vec![
            CustomRecipeEntry {
                id: "demo:deleted_recipe".into(),
                kind: CustomRecipeKind::Remove,
                enabled: true,
                station: "minecraft:crafting".into(),
                result_item: None,
                title: String::new(),
                target_file: String::new(),
                payload: None,
                remove_filter: Some(RemoveFilter {
                    recipe_id: Some("demo:deleted_recipe".into()),
                    ..Default::default()
                }),
                kubejs_fragment: String::new(),
            },
            CustomRecipeEntry {
                id: "create:crushing_wheel".into(),
                kind: CustomRecipeKind::Add,
                enabled: true,
                station: "minecraft:crafting".into(),
                result_item: Some("create:crushing_wheel".into()),
                title: String::new(),
                target_file: String::new(),
                payload: Some(RecipePayload {
                    kind: Kind::Shaped,
                    ingredients: [
                        Some("demo:custom_part".into()),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ],
                    output: Some("create:crushing_wheel".into()),
                    count: 1,
                    experience: 0.0,
                    ticks: 0,
                    id: "create:crushing_wheel".into(),
                    replaces: true,
                    original_furnace: None,
                    custom: String::new(),
                    template_origin: Some("create:crushing_wheel".into()),
                }),
                remove_filter: None,
                kubejs_fragment: String::new(),
            },
        ];

        let graph = RecipeGraph::build(Some(&dump), &custom, &StageProject::default());
        assert!(graph.recipes_for("demo:target").is_empty());
        let wheel_recipes = graph.recipes_for("create:crushing_wheel");
        assert_eq!(wheel_recipes.len(), 1);
        assert_eq!(wheel_recipes[0].origin, RecipeOrigin::Modified);
        assert_eq!(wheel_recipes[0].inputs[0].item_id, "demo:custom_part");
    }

    #[test]
    fn protects_against_cycles_and_respects_depth_limit() {
        let dump = mk_dump(vec![
            dump_recipe("demo:a_from_b", &[("demo:b", 1)], "demo:a", 1),
            dump_recipe("demo:b_from_a", &[("demo:a", 1)], "demo:b", 1),
            dump_recipe("demo:b_from_c", &[("demo:c", 1)], "demo:b", 1),
            dump_recipe("demo:c_from_d", &[("demo:d", 1)], "demo:c", 1),
        ]);
        let graph = RecipeGraph::build(Some(&dump), &[], &StageProject::default());
        let (chapter, root_id) = root_chapter("demo:a");
        let plan = ChainPlan::build(
            root_id,
            "demo:a".into(),
            &chapter,
            &graph,
            ChainOptions {
                max_depth: 2,
                ..Default::default()
            },
        );
        // Root (demo:a, depth 0) -> demo:b (depth 1) automatically avoids the cycle (picks b_from_c)
        // and hits max_depth = 2 at demo:c.
        let b = &plan.root.children[0];
        assert_eq!(b.item_id, "demo:b");
        assert!(
            b.children
                .iter()
                .any(|c| c.item_id == "demo:c" && c.truncated)
        );
        // Manually picking the cyclic recipe (b_from_a) still flags demo:a as a cycle.
        let cyclic_idx = b
            .recipes
            .iter()
            .position(|r| r.id == "demo:b_from_a")
            .unwrap();
        let b_key = b.key.clone();
        let mut plan = plan;
        plan.select_recipe(&b_key, cyclic_idx, &graph);
        assert!(
            plan.root.children[0]
                .children
                .iter()
                .any(|c| c.item_id == "demo:a" && c.cycle)
        );
    }

    #[test]
    fn prioritizes_custom_and_deprioritizes_staged_recipes() {
        let dump = mk_dump(vec![dump_recipe(
            "demo:default_recipe",
            &[("demo:iron", 1)],
            "demo:gear",
            1,
        )]);
        let custom = vec![
            CustomRecipeEntry {
                id: "pack:custom_fast".into(),
                kind: CustomRecipeKind::Add,
                enabled: true,
                station: "minecraft:crafting".into(),
                result_item: Some("demo:gear".into()),
                title: String::new(),
                target_file: String::new(),
                payload: Some(RecipePayload {
                    kind: Kind::Shapeless,
                    ingredients: [
                        Some("demo:bronze".into()),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ],
                    output: Some("demo:gear".into()),
                    count: 1,
                    experience: 0.0,
                    ticks: 0,
                    id: "pack:custom_fast".into(),
                    replaces: false,
                    original_furnace: None,
                    custom: String::new(),
                    template_origin: None,
                }),
                remove_filter: None,
                kubejs_fragment: String::new(),
            },
            CustomRecipeEntry {
                id: "pack:custom_gated".into(),
                kind: CustomRecipeKind::Add,
                enabled: true,
                station: "minecraft:crafting".into(),
                result_item: Some("demo:gear".into()),
                title: String::new(),
                target_file: String::new(),
                payload: Some(RecipePayload {
                    kind: Kind::Shapeless,
                    ingredients: [
                        Some("demo:netherite".into()),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ],
                    output: Some("demo:gear".into()),
                    count: 1,
                    experience: 0.0,
                    ticks: 0,
                    id: "pack:custom_gated".into(),
                    replaces: false,
                    original_furnace: None,
                    custom: String::new(),
                    template_origin: None,
                }),
                remove_filter: None,
                kubejs_fragment: String::new(),
            },
        ];
        let stages = StageProject {
            stages: vec![StageDef {
                id: "chapter_3".into(),
                note: String::new(),
                restrictions: vec![StageRestriction {
                    kind: RestrictionKind::Recipe,
                    targets: vec!["pack:custom_gated".into()],
                    ..Default::default()
                }],
            }],
        };

        let graph = RecipeGraph::build(Some(&dump), &custom, &stages);
        let list = graph.recipes_for("demo:gear");
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].id, "pack:custom_fast");
        assert!(!list[0].gated);
        assert_eq!(list[1].id, "demo:default_recipe");
        assert!(!list[1].gated);
        assert_eq!(list[2].id, "pack:custom_gated");
        assert!(list[2].gated);
        assert_eq!(list[2].stage_id.as_deref(), Some("chapter_3"));
    }

    #[test]
    fn switching_recipe_rebuilds_subtree() {
        let dump = mk_dump(vec![
            dump_recipe("demo:r1", &[("demo:x", 1)], "demo:target", 1),
            dump_recipe("demo:r2", &[("demo:y", 1)], "demo:target", 1),
            dump_recipe("demo:y_recipe", &[("demo:z", 2)], "demo:y", 1),
        ]);
        let graph = RecipeGraph::build(Some(&dump), &[], &StageProject::default());
        let (chapter, root_id) = root_chapter("demo:target");
        let mut plan = ChainPlan::build(
            root_id,
            "demo:target".into(),
            &chapter,
            &graph,
            ChainOptions {
                max_depth: 3,
                ..Default::default()
            },
        );
        assert_eq!(plan.root.children[0].item_id, "demo:x");
        plan.select_recipe("0", 1, &graph);
        assert_eq!(plan.root.children[0].item_id, "demo:y");
        assert_eq!(plan.root.children[0].children[0].item_id, "demo:z");
        assert_eq!(plan.root.children[0].children[0].count, 2);
    }

    #[test]
    fn reuses_existing_quest_and_wires_fork_min_required() {
        let dump = mk_dump(vec![
            dump_recipe("demo:alt_a", &[("demo:existing", 1)], "demo:root", 1),
            dump_recipe("demo:alt_b", &[("demo:new_leaf", 3)], "demo:root", 1),
        ]);
        let graph = RecipeGraph::build(Some(&dump), &[], &StageProject::default());
        let (mut chapter, root_id) = root_chapter("demo:root");
        let existing_id = "0000000000000099".to_owned();
        chapter.quests.push(Quest {
            id: existing_id.clone(),
            x: -2.0,
            y: 0.0,
            size: 1.0,
            tasks: vec![Task {
                id: "0000000000000098".into(),
                kind: TaskKind::Item,
                item: Some(QuestItemStack::new("demo:existing")),
                ..Default::default()
            }],
            ..Default::default()
        });

        let mut plan = ChainPlan::build(
            root_id.clone(),
            "demo:root".into(),
            &chapter,
            &graph,
            ChainOptions {
                max_depth: 2,
                reuse_existing: true,
                ..Default::default()
            },
        );
        plan.toggle_fork_recipe("0", 1, &graph);
        assert!(plan.root.fork_mode);

        let mut used: HashSet<String> = chapter.quests.iter().map(|q| q.id.clone()).collect();
        let result = apply_to_chapter(&plan, &mut chapter, &mut used);
        assert_eq!(result.created_quests, 1);
        assert_eq!(result.reused_quests, 1);

        let root = chapter.quests.iter().find(|q| q.id == root_id).unwrap();
        assert_eq!(root.dependencies.len(), 2);
        assert!(root.dependencies.contains(&existing_id));
        assert_eq!(root.min_required_dependencies, 1);
        let new_q = chapter
            .quests
            .iter()
            .find(|q| {
                q.tasks
                    .iter()
                    .any(|t| t.item.as_ref().is_some_and(|i| i.id == "demo:new_leaf"))
            })
            .unwrap();
        assert_eq!(new_q.tasks[0].count, Some(3));
        assert!(new_q.title.is_none());
        assert!(new_q.description.is_none());
    }

    #[test]
    fn disabled_intermediate_node_preserves_dependency_link() {
        let dump = mk_dump(vec![
            dump_recipe("demo:root_r", &[("demo:mid", 1)], "demo:root", 1),
            dump_recipe("demo:mid_r", &[("demo:leaf", 1)], "demo:mid", 1),
        ]);
        let graph = RecipeGraph::build(Some(&dump), &[], &StageProject::default());
        let (mut chapter, root_id) = root_chapter("demo:root");
        let mut plan = ChainPlan::build(
            root_id.clone(),
            "demo:root".into(),
            &chapter,
            &graph,
            ChainOptions {
                max_depth: 3,
                ..Default::default()
            },
        );
        let mid_key = plan.root.children[0].key.clone();
        plan.set_enabled(&mid_key, false);

        let mut used: HashSet<String> = chapter.quests.iter().map(|q| q.id.clone()).collect();
        let result = apply_to_chapter(&plan, &mut chapter, &mut used);
        assert_eq!(result.created_quests, 1);

        let root = chapter.quests.iter().find(|q| q.id == root_id).unwrap();
        assert_eq!(root.dependencies.len(), 1);
        let leaf = chapter
            .quests
            .iter()
            .find(|q| q.id == root.dependencies[0])
            .unwrap();
        assert_eq!(leaf.tasks[0].item.as_ref().unwrap().id, "demo:leaf");
    }

    #[test]
    fn layout_avoids_overlaps_in_both_directions() {
        let dump = mk_dump(vec![dump_recipe(
            "demo:root_r",
            &[("demo:a", 1), ("demo:b", 1), ("demo:c", 1), ("demo:d", 1)],
            "demo:root",
            1,
        )]);
        let graph = RecipeGraph::build(Some(&dump), &[], &StageProject::default());
        for direction in [ChainDirection::LeftToRight, ChainDirection::BottomToTop] {
            let (mut chapter, root_id) = root_chapter("demo:root");
            // Occupy one expected position to force collision avoidance.
            chapter.quests.push(Quest {
                id: "00000000000000AA".into(),
                x: if direction == ChainDirection::LeftToRight {
                    -2.0
                } else {
                    0.0
                },
                y: if direction == ChainDirection::LeftToRight {
                    0.0
                } else {
                    1.5
                },
                size: 1.0,
                ..Default::default()
            });
            let plan = ChainPlan::build(
                root_id,
                "demo:root".into(),
                &chapter,
                &graph,
                ChainOptions {
                    direction,
                    ..Default::default()
                },
            );
            let mut used: HashSet<String> = chapter.quests.iter().map(|q| q.id.clone()).collect();
            apply_to_chapter(&plan, &mut chapter, &mut used);
            for i in 0..chapter.quests.len() {
                for j in (i + 1)..chapter.quests.len() {
                    let a = &chapter.quests[i];
                    let b = &chapter.quests[j];
                    let overlaps =
                        (a.x - b.x).abs() < COLLISION_DIST && (a.y - b.y).abs() < COLLISION_DIST;
                    assert!(
                        !overlaps,
                        "{direction:?}: quests {} ({}, {}) and {} ({}, {}) overlap",
                        a.id, a.x, a.y, b.id, b.x, b.y
                    );
                }
            }
        }
    }

    #[test]
    fn stops_at_basic_resources_and_prefers_vanilla_crafting() {
        let mut ars = dump_recipe(
            "ars_nouveau:andesite_from_essence",
            &[
                ("minecraft:granite", 8),
                ("ars_nouveau:manipulation_essence", 1),
            ],
            "minecraft:andesite",
            8,
        );
        ars.raw_json = Some(json!({"type": "ars_nouveau:enchanting_apparatus"})).into();
        let vanilla = dump_recipe(
            "minecraft:andesite",
            &[("minecraft:diorite", 1), ("minecraft:cobblestone", 1)],
            "minecraft:andesite",
            2,
        );
        let wheel = dump_recipe(
            "create:crushing_wheel",
            &[("minecraft:andesite", 1)],
            "create:crushing_wheel",
            1,
        );
        let dump = mk_dump(vec![ars, vanilla, wheel]);
        let graph = RecipeGraph::build(Some(&dump), &[], &StageProject::default());

        // Vanilla crafting must rank above cross-mod Ars Nouveau alchemy.
        assert_eq!(
            graph.recipes_for("minecraft:andesite")[0].id,
            "minecraft:andesite"
        );

        let (chapter, root_id) = root_chapter("create:crushing_wheel");
        let mut plan = ChainPlan::build(
            root_id,
            "create:crushing_wheel".into(),
            &chapter,
            &graph,
            ChainOptions {
                max_depth: 3,
                skip_basic_resources: true,
                ..Default::default()
            },
        );
        let andesite = &plan.root.children[0];
        assert!(andesite.basic);
        assert!(andesite.children.is_empty());

        // Manually picking a recipe expands even a basic resource.
        let key = andesite.key.clone();
        plan.select_recipe(&key, 0, &graph);
        assert!(!plan.root.children[0].basic);
        assert!(!plan.root.children[0].children.is_empty());
    }

    #[test]
    fn avoids_unpacking_cycles_by_default() {
        let dump = mk_dump(vec![
            dump_recipe(
                "create:andesite_alloy_from_block",
                &[("create:andesite_alloy_block", 1)],
                "create:andesite_alloy",
                9,
            ),
            dump_recipe(
                "create:andesite_alloy_block",
                &[("create:andesite_alloy", 9)],
                "create:andesite_alloy_block",
                1,
            ),
            dump_recipe(
                "create:andesite_alloy",
                &[("minecraft:andesite", 1), ("minecraft:iron_nugget", 1)],
                "create:andesite_alloy",
                1,
            ),
            dump_recipe(
                "avaritia:crafting_table_from_compressed",
                &[("avaritia:compressed_crafting_table", 1)],
                "minecraft:crafting_table",
                9,
            ),
            dump_recipe(
                "avaritia:compressed_crafting_table",
                &[("minecraft:crafting_table", 9)],
                "avaritia:compressed_crafting_table",
                1,
            ),
            dump_recipe(
                "minecraft:crafting_table",
                &[("minecraft:oak_planks", 4)],
                "minecraft:crafting_table",
                1,
            ),
        ]);
        let graph = RecipeGraph::build(Some(&dump), &[], &StageProject::default());

        let alloy_list = graph.recipes_for("create:andesite_alloy");
        assert_eq!(alloy_list[0].id, "create:andesite_alloy");
        assert!(!alloy_list[0].unpacking);
        assert!(
            alloy_list
                .iter()
                .any(|r| r.id == "create:andesite_alloy_from_block" && r.unpacking)
        );

        let table_list = graph.recipes_for("minecraft:crafting_table");
        assert_eq!(table_list[0].id, "minecraft:crafting_table");
        assert!(!table_list[0].unpacking);
        assert!(
            table_list
                .iter()
                .any(|r| r.id == "avaritia:crafting_table_from_compressed" && r.unpacking)
        );
    }
}
