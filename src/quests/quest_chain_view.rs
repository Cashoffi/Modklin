//! Modal preview window for building an FTB Quests dependency chain from recipes.
use super::{CARD, LINE, RED, Resources, mc_button};
use crate::{
    design,
    ftb_quests::Chapter,
    locale::QuestChainText,
    quest_chain::{
        self, ChainDirection, ChainNode, ChainOptions, ChainPlan, RecipeGraph, RecipeOrigin,
    },
};
use eframe::egui::*;
use std::collections::HashSet;

pub(super) struct ChainModal {
    pub graph: RecipeGraph,
    pub plan: ChainPlan,
    pub loading: bool,
}

impl ChainModal {
    pub fn rebuild(&mut self, chapter: &Chapter, options: ChainOptions) {
        self.plan = ChainPlan::build(
            self.plan.root_quest_id.clone(),
            self.plan.root_item_id.clone(),
            chapter,
            &self.graph,
            options,
        );
    }

    /// Render the modal window. Returns `(should_close, apply_requested)`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        chapter: &Chapter,
        res: &mut Resources,
        l: &QuestChainText,
    ) -> (bool, bool) {
        let mut close = false;
        let mut apply = false;
        let max = (area.size() - Vec2::splat(32.)).max(vec2(380., 320.));
        let size = vec2(780., 560.).min(max);
        let frame = Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.5_f32, LINE))
            .corner_radius(0)
            .inner_margin(12);

        Window::new(l.title)
            .id(Id::new("ftb_quest_chain_builder"))
            .collapsible(false)
            .resizable(true)
            .frame(frame)
            .default_pos(area.center() - size * 0.5)
            .default_size(size)
            .min_size(vec2(480., 340.).min(max))
            .max_size(max)
            .constrain_to(area)
            .show(ui.ctx(), |ui| {
                // Keep header and footer pinned while letting the middle tree scroll & resize cleanly.
                let mut actions: Vec<TreeAction> = Vec::new();
                ui.vertical(|ui| {
                    // Header / root item summary
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                        res.item(ui.painter(), icon_rect, &self.plan.root_item_id);
                        ui.strong(&self.plan.root_item_id);
                        if self.loading {
                            ui.spinner();
                            ui.weak(l.loading);
                        }
                    });
                    ui.add_space(4.);

                    // Controls bar
                    let mut opts = self.plan.options.clone();
                    let mut changed = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(l.depth);
                        for d in quest_chain::MIN_DEPTH..=quest_chain::MAX_DEPTH {
                            let sel = opts.max_depth == d;
                            if ui.add(mc_button(&d.to_string()).selected(sel)).clicked() && !sel {
                                opts.max_depth = d;
                                changed = true;
                            }
                        }
                        ui.separator();
                        ui.label(l.direction);
                        for (dir, label) in [
                            (ChainDirection::LeftToRight, l.left_to_right),
                            (ChainDirection::BottomToTop, l.bottom_to_top),
                        ] {
                            if ui
                                .add(mc_button(label).selected(opts.direction == dir))
                                .clicked()
                                && opts.direction != dir
                            {
                                opts.direction = dir;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .checkbox(&mut opts.reuse_existing, l.reuse_existing)
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .checkbox(&mut opts.include_stations, l.include_stations)
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .checkbox(&mut opts.skip_basic_resources, l.skip_basic)
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    if changed {
                        self.rebuild(chapter, opts);
                    } else {
                        self.plan.options = opts;
                    }

                    ui.separator();

                    // Reserve space for the bottom separator + action buttons.
                    let footer_reserve = 52.;
                    let scroll_h = (ui.available_height() - footer_reserve).max(96.);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), scroll_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ScrollArea::both()
                                .id_salt("quest_chain_tree")
                                .max_height(scroll_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if self.plan.root.recipes.is_empty() && !self.loading {
                                        ui.add_space(16.);
                                        ui.weak(l.no_recipes);
                                        return;
                                    }
                                    render_node(ui, &self.plan.root, 0, res, l, &mut actions);
                                });
                        },
                    );

                    ui.separator();
                    let new_count = self.plan.root.count_enabled_new();
                    let reused_count = self.plan.root.count_reused();
                    ui.horizontal(|ui| {
                        ui.weak(format!(
                            "{}: {new_count} · {}: {reused_count}",
                            l.new_quests, l.reused_quests
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let can_apply = !self.loading && (new_count > 0 || reused_count > 0);
                            if ui
                                .add_enabled(can_apply, mc_button(l.apply).emerald())
                                .clicked()
                            {
                                apply = true;
                            }
                            if ui.add(mc_button(l.cancel)).clicked() {
                                close = true;
                            }
                        });
                    });
                });

                for action in actions {
                    match action {
                        TreeAction::ToggleEnabled(key, val) => self.plan.set_enabled(&key, val),
                        TreeAction::SelectRecipe(key, idx) => {
                            self.plan.select_recipe(&key, idx, &self.graph)
                        }
                        TreeAction::ToggleFork(key, idx) => {
                            self.plan.toggle_fork_recipe(&key, idx, &self.graph)
                        }
                    }
                }
            });

        if ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        (close, apply)
    }
}

enum TreeAction {
    ToggleEnabled(String, bool),
    SelectRecipe(String, usize),
    ToggleFork(String, usize),
}

fn badge(ui: &mut Ui, text: &str, fill: Color32, fg: Color32) {
    Frame::new()
        .fill(fill)
        .corner_radius(3)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.).color(fg));
        });
}

fn render_node(
    ui: &mut Ui,
    node: &ChainNode,
    indent: usize,
    res: &mut Resources,
    l: &QuestChainText,
    actions: &mut Vec<TreeAction>,
) {
    ui.push_id(&node.key, |ui| {
        ui.horizontal(|ui| {
            let pad = indent as f32 * 20.;
            if pad > 0. {
                let (line_rect, _) = ui.allocate_exact_size(vec2(pad, 24.), Sense::hover());
                let x = line_rect.right() - 10.;
                let y = line_rect.center().y;
                let p = ui.painter();
                p.vline(
                    x,
                    line_rect.top()..=line_rect.bottom(),
                    Stroke::new(1_f32, LINE),
                );
                p.hline(x..=line_rect.right() - 2., y, Stroke::new(1_f32, LINE));
            }

            if node.is_root {
                ui.add_space(22.);
            } else {
                let mut enabled = node.enabled;
                if ui.checkbox(&mut enabled, "").changed() {
                    actions.push(TreeAction::ToggleEnabled(node.key.clone(), enabled));
                }
            }

            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
            res.item(ui.painter(), icon_rect, &node.item_id);

            let label_color = if node.enabled || node.is_root {
                Color32::WHITE
            } else {
                Color32::from_gray(125)
            };
            let title = if node.count > 1 {
                format!("{} ×{}", node.item_id, node.count)
            } else {
                node.item_id.clone()
            };
            let text =
                ui.add(Label::new(RichText::new(title).color(label_color).size(12.5)).truncate());
            if let Some(tag) = &node.tag_label {
                text.on_hover_text(tag);
                badge(
                    ui,
                    tag,
                    Color32::from_rgb(45, 51, 68),
                    Color32::from_rgb(168, 186, 232),
                );
            }

            if node.existing_quest_id.is_some() {
                badge(
                    ui,
                    l.reused,
                    Color32::from_rgb(42, 72, 50),
                    Color32::from_rgb(162, 232, 178),
                );
            }
            if node.is_station {
                badge(
                    ui,
                    l.station,
                    Color32::from_rgb(66, 56, 36),
                    Color32::from_rgb(240, 206, 134),
                );
            }
            if node.cycle {
                badge(ui, l.cycle, Color32::from_rgb(76, 40, 44), RED);
            } else if node.basic {
                badge(
                    ui,
                    l.basic,
                    Color32::from_rgb(48, 56, 66),
                    Color32::from_rgb(176, 198, 218),
                );
            } else if node.truncated {
                badge(
                    ui,
                    l.max_depth,
                    Color32::from_rgb(56, 54, 62),
                    Color32::from_gray(190),
                );
            }

            if node.fork_mode {
                badge(
                    ui,
                    l.fork_active,
                    Color32::from_rgb(52, 66, 92),
                    Color32::from_rgb(168, 208, 255),
                );
            }

            if !node.recipes.is_empty() && node.existing_quest_id.is_none() {
                let active_idx = node.selected_recipes.first().copied().unwrap_or(0);
                let active_recipe = &node.recipes[active_idx];
                if active_recipe.gated {
                    badge(
                        ui,
                        l.later_stage,
                        Color32::from_rgb(78, 52, 34),
                        Color32::from_rgb(255, 198, 128),
                    );
                }

                let btn_label = if node.recipes.len() > 1 {
                    format!("{} {}", node.recipes.len(), l.recipes_short)
                } else {
                    l.recipe_short.into()
                };
                ui.menu_button(btn_label, |ui| {
                    ui.set_min_width(400.);
                    ScrollArea::vertical()
                        .id_salt(("chain_recipes", &node.key))
                        .max_height(320.)
                        .show(ui, |ui| {
                            for (idx, r) in node.recipes.iter().enumerate() {
                                let is_selected = node.selected_recipes.contains(&idx);
                                let origin_label = match r.origin {
                                    RecipeOrigin::Custom => l.origin_custom,
                                    RecipeOrigin::Modified => l.origin_modified,
                                    RecipeOrigin::Dump => l.origin_dump,
                                };
                                let tooltip = {
                                    let ins: Vec<String> = r
                                        .inputs
                                        .iter()
                                        .map(|i| {
                                            if i.count > 1 {
                                                format!("{} ×{}", i.raw_id, i.count)
                                            } else {
                                                i.raw_id.clone()
                                            }
                                        })
                                        .collect();
                                    format!(
                                        "{}\n{} → {} ×{}",
                                        r.id,
                                        ins.join(" + "),
                                        r.output_item,
                                        r.output_count
                                    )
                                };
                                ui.horizontal(|ui| {
                                    if let Some(st) = r.station_item.as_deref() {
                                        let (sr, _) = ui
                                            .allocate_exact_size(Vec2::splat(16.), Sense::hover());
                                        res.item(ui.painter(), sr, st);
                                    } else {
                                        let (sr, _) = ui
                                            .allocate_exact_size(Vec2::splat(16.), Sense::hover());
                                        design::paint_gear(
                                            ui.painter(),
                                            sr.shrink(2.),
                                            Color32::GRAY,
                                        );
                                    }
                                    let mut checked = is_selected;
                                    if node.recipes.len() > 1
                                        && ui
                                            .checkbox(&mut checked, "")
                                            .on_hover_text(l.fork_hint)
                                            .changed()
                                    {
                                        actions.push(TreeAction::ToggleFork(node.key.clone(), idx));
                                        ui.close();
                                    }
                                    let title = format!("{} · {}", r.station_id, origin_label);
                                    if ui
                                        .selectable_label(is_selected, title)
                                        .on_hover_text(&tooltip)
                                        .clicked()
                                    {
                                        actions
                                            .push(TreeAction::SelectRecipe(node.key.clone(), idx));
                                        ui.close();
                                    }
                                    if r.gated {
                                        badge(
                                            ui,
                                            l.later_stage,
                                            Color32::from_rgb(78, 52, 34),
                                            Color32::from_rgb(255, 198, 128),
                                        );
                                    }
                                });
                                // Compact inline ingredient -> output icon preview.
                                ui.horizontal(|ui| {
                                    ui.add_space(if node.recipes.len() > 1 { 42. } else { 22. });
                                    let limit = 5usize;
                                    for (pos, inp) in r.inputs.iter().take(limit).enumerate() {
                                        if pos > 0 {
                                            ui.weak("+");
                                        }
                                        let (ir, _) = ui
                                            .allocate_exact_size(Vec2::splat(18.), Sense::hover());
                                        res.item(ui.painter(), ir, &inp.item_id);
                                        if inp.count > 1 {
                                            ui.small(format!("×{}", inp.count));
                                        }
                                    }
                                    if r.inputs.len() > limit {
                                        ui.weak(format!("+{}", r.inputs.len() - limit));
                                    }
                                    ui.weak("→");
                                    let (or, _) =
                                        ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                                    res.item(ui.painter(), or, &r.output_item);
                                    if r.output_count > 1 {
                                        ui.small(format!("×{}", r.output_count));
                                    }
                                })
                                .response
                                .on_hover_text(&tooltip);
                                if idx + 1 < node.recipes.len() {
                                    ui.separator();
                                }
                            }
                        });
                });
            }
        });
    });

    if node.enabled || node.is_root {
        for child in &node.children {
            render_node(ui, child, indent + 1, res, l, actions);
        }
    }
}

pub(super) fn used_ids(doc: &crate::ftb_quests::FtbQuests) -> HashSet<String> {
    doc.ids().map(str::to_ascii_uppercase).collect()
}
