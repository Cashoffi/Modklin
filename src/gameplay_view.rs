use crate::{
    advancements_view::{self, AdvancementsView},
    custom_content_view::{self, CustomContentView},
    design,
    gameplay::{self, Feature, Requirement, ScanResult, Section},
    item_properties_view::{self, ItemPropertiesView},
    locale::Text,
    loot_table_view::{self, LootTableView},
    patchouli_view::{self, PatchouliView},
    project::Project,
    registry::Registry,
    starter_kit_view::{self, StarterKitView},
    tooltip_view::{self, TooltipView},
    trade_view::{self, TradeView},
    world_rules_view::{self, WorldRulesView},
    worldgen_view::{self, Tab as WorldgenTab, WorldgenView},
};
use eframe::egui::*;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub enum Action {
    OpenConfig(String),
    EnsureRegistry,
}

#[derive(Default)]
pub struct GameplayView {
    scanned_root: Option<PathBuf>,
    pending: Option<Receiver<io::Result<ScanResult>>>,
    scan: Option<ScanResult>,
    scan_error: Option<String>,
    selected: Option<Feature>,
    loot_open: bool,
    loot_tables: LootTableView,
    tooltips_open: bool,
    tooltips: TooltipView,
    trades_open: bool,
    trades: TradeView,
    custom_open: bool,
    custom: CustomContentView,
    props_open: bool,
    props: ItemPropertiesView,
    worldgen_open: bool,
    worldgen: WorldgenView,
    rules_open: bool,
    rules: WorldRulesView,
    starter_kit_open: bool,
    starter_kit: StarterKitView,
    patchouli_open: bool,
    patchouli: PatchouliView,
    advancements_open: bool,
    advancements: AdvancementsView,
}

impl GameplayView {
    pub fn invalidate(&mut self) {
        self.scanned_root = None;
        self.pending = None;
        self.scan = None;
        self.scan_error = None;
        self.loot_tables.invalidate();
        self.tooltips.invalidate();
        self.trades.invalidate();
        self.custom.invalidate();
        self.props.invalidate();
        self.worldgen.invalidate();
        self.rules.invalidate();
        self.starter_kit.invalidate();
        self.patchouli.invalidate();
        self.advancements.invalidate();
    }

    fn poll(&mut self) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(result)) => {
                self.scan = Some(result);
                self.scan_error = None;
                self.pending = None;
            }
            Ok(Err(error)) => {
                self.scan_error = Some(error.to_string());
                self.pending = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn ensure_scan(&mut self, ctx: &Context, root: &PathBuf) {
        if self.scanned_root.as_ref() == Some(root) || self.pending.is_some() {
            return;
        }
        self.scanned_root = Some(root.clone());
        self.scan = None;
        self.scan_error = None;
        let path = root.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(gameplay::scan(&path));
            ctx.request_repaint();
        });
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
    ) -> Option<Action> {
        self.poll();
        let mut action = None;
        ui.heading(RichText::new(t.gameplay).size(27.));
        ui.weak(&project.name);
        ui.add_space(10.);

        let root = project
            .prism_game
            .as_ref()
            .or_else(|| project.snapshot.as_ref().map(|_| &project.source));
        if let Some(root) = root {
            self.ensure_scan(ui.ctx(), root);
        } else {
            ui.weak(t.gp_unavailable);
        }
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(t.gp_scanning);
            });
        } else if let Some(error) = &self.scan_error {
            ui.weak(error);
        }

        if let Some(feature) = self.selected {
            action = self.detail_panel(ui, t, project, feature);
            ui.add_space(6.);
        }

        ScrollArea::vertical()
            .id_salt("gameplay_cards")
            .max_height(ui.available_height())
            .show(ui, |ui| {
                let content_width = ui.available_width().min(1020.);
                ui.set_width(content_width);
                let cols = if content_width >= 820. {
                    3
                } else if content_width >= 520. {
                    2
                } else {
                    1
                };
                let gap = 12.;
                let card_width =
                    ((content_width - gap * (cols as f32 - 1.)) / cols as f32).max(160.);
                for section in Section::ALL {
                    ui.add_space(10.);
                    ui.label(
                        RichText::new(section_title(t, section))
                            .size(13.)
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(6.);
                    let features = section.features();
                    for chunk in features.chunks(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for &feature in chunk {
                                ui.allocate_ui_with_layout(
                                    vec2(card_width, 0.),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        self.feature_card(
                                            ui,
                                            t,
                                            project,
                                            feature,
                                            card_width,
                                            cols > 1,
                                        );
                                    },
                                );
                            }
                        });
                        ui.add_space(10.);
                    }
                }
            });
        if self.loot_open {
            match self
                .loot_tables
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(loot_table_view::Action::Close) => self.loot_open = false,
                Some(loot_table_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(loot_table_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.tooltips_open {
            match self
                .tooltips
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(tooltip_view::Action::Close) => self.tooltips_open = false,
                Some(tooltip_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(tooltip_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.trades_open {
            match self
                .trades
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(trade_view::Action::Close) => self.trades_open = false,
                Some(trade_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(trade_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.custom_open {
            match self.custom.show(ui.ctx(), t, project) {
                Some(custom_content_view::Action::Close) => self.custom_open = false,
                Some(custom_content_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.props_open {
            match self
                .props
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(item_properties_view::Action::Close) => self.props_open = false,
                Some(item_properties_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(item_properties_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.worldgen_open {
            match self
                .worldgen
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(worldgen_view::Action::Close) => self.worldgen_open = false,
                Some(worldgen_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(worldgen_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.rules_open {
            match self.rules.show(ui.ctx(), t, project) {
                Some(world_rules_view::Action::Close) => self.rules_open = false,
                Some(world_rules_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.starter_kit_open {
            match self
                .starter_kit
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(starter_kit_view::Action::Close) => self.starter_kit_open = false,
                Some(starter_kit_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(starter_kit_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.patchouli_open {
            match self
                .patchouli
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(patchouli_view::Action::Close) => self.patchouli_open = false,
                Some(patchouli_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(patchouli_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        if self.advancements_open {
            match self
                .advancements
                .show(ui.ctx(), t, project, registry, busy_registry)
            {
                Some(advancements_view::Action::Close) => self.advancements_open = false,
                Some(advancements_view::Action::EnsureRegistry) => {
                    action = action.or(Some(Action::EnsureRegistry));
                }
                Some(advancements_view::Action::Saved) => self.invalidate(),
                None => {}
            }
        }
        action
    }

    fn feature_card(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        feature: Feature,
        card_width: f32,
        uniform_height: bool,
    ) {
        let selected = self.selected == Some(feature);
        let status = feature.status(project);
        let count = self.scan.as_ref().map_or(0, |scan| scan.count(feature));
        let bg = if ui.visuals().dark_mode {
            Color32::from_gray(35)
        } else {
            ui.visuals().extreme_bg_color
        };
        let border = if selected {
            design::ACCENT
        } else if ui.visuals().dark_mode {
            Color32::from_white_alpha(20)
        } else {
            Color32::from_black_alpha(20)
        };
        let (title, description) = feature_copy(t, feature);
        let inner_width = (card_width - 28.).max(120.);
        let frame = Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(8)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(inner_width);
                if uniform_height {
                    ui.set_min_height(104.);
                }
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
                    feature_icon(
                        ui.painter(),
                        feature,
                        icon_rect.min,
                        Stroke::new(
                            1.3_f32,
                            if selected {
                                design::ACCENT
                            } else {
                                ui.visuals().weak_text_color()
                            },
                        ),
                    );
                    ui.add(Label::new(RichText::new(title).strong()).wrap());
                    if count > 0 {
                        let badge_bg = if ui.visuals().dark_mode {
                            Color32::from_rgb(48, 44, 72)
                        } else {
                            Color32::from_rgb(233, 228, 252)
                        };
                        let badge_fg = if ui.visuals().dark_mode {
                            Color32::from_rgb(206, 198, 255)
                        } else {
                            Color32::from_rgb(76, 56, 152)
                        };
                        Frame::new()
                            .fill(badge_bg)
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(files_badge(t, count))
                                        .size(11.)
                                        .color(badge_fg),
                                );
                            });
                    }
                });
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    ui.add_space(24.);
                    ui.vertical(|ui| {
                        ui.set_max_width((inner_width - 24.).max(80.));
                        ui.add(
                            Label::new(
                                RichText::new(description)
                                    .size(12.5)
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.);
                        ui.horizontal(|ui| {
                            requirement_badge(ui, t, &status);
                        });
                    });
                });
            });
        let click = ui.interact(
            frame.response.rect,
            ui.id().with(("gameplay_card", feature as usize)),
            Sense::click(),
        );
        click.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, title)
        });
        if click.hovered() && !selected {
            let hover = if ui.visuals().dark_mode {
                Color32::from_white_alpha(40)
            } else {
                Color32::from_black_alpha(45)
            };
            ui.painter().rect_stroke(
                frame.response.rect,
                8,
                Stroke::new(1.0_f32, hover),
                StrokeKind::Inside,
            );
        }
        if click.clicked() {
            if feature == Feature::LootTables {
                self.loot_open = true;
                self.selected = None;
            } else if feature == Feature::Tooltips {
                self.tooltips_open = true;
                self.selected = None;
            } else if feature == Feature::VillagerTrades {
                self.trades_open = true;
                self.selected = None;
            } else if feature == Feature::CustomContent {
                self.custom_open = true;
                self.selected = None;
            } else if feature == Feature::ItemProperties {
                self.props_open = true;
                self.selected = None;
            } else if feature == Feature::OreGeneration {
                self.worldgen.open_tab(WorldgenTab::Ores);
                self.worldgen_open = true;
                self.selected = None;
            } else if feature == Feature::MobSpawns {
                self.worldgen.open_tab(WorldgenTab::Mobs);
                self.worldgen_open = true;
                self.selected = None;
            } else if feature == Feature::WorldRules {
                self.rules_open = true;
                self.selected = None;
            } else if feature == Feature::StarterKit {
                self.starter_kit_open = true;
                self.selected = None;
            } else if feature == Feature::PatchouliBooks {
                self.patchouli_open = true;
                self.selected = None;
            } else if feature == Feature::Advancements {
                self.advancements_open = true;
                self.selected = None;
            } else {
                self.selected = if selected { None } else { Some(feature) };
            }
        }
    }

    fn detail_panel(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        feature: Feature,
    ) -> Option<Action> {
        let mut action = None;
        let (title, _) = feature_copy(t, feature);
        let status = feature.status(project);
        let border = if ui.visuals().dark_mode {
            Color32::from_white_alpha(20)
        } else {
            Color32::from_black_alpha(20)
        };
        Frame::group(ui.style())
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(8)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width().min(1020.));
                ui.horizontal(|ui| {
                    ui.strong(RichText::new(title).size(15.));
                    requirement_badge(ui, t, &status);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button("×")
                            .on_hover_text(t.close_details)
                            .clicked()
                        {
                            self.selected = None;
                        }
                    });
                });
                ui.add_space(4.);
                ui.weak(t.gp_editor_soon);
                if !status.met {
                    ui.add_space(2.);
                    ui.weak(t.gp_add_in_prism);
                }
                let files = self
                    .scan
                    .as_ref()
                    .map_or(&[][..], |scan| scan.list(feature));
                ui.add_space(6.);
                ui.label(
                    RichText::new(t.gp_found_files)
                        .size(12.)
                        .color(ui.visuals().weak_text_color()),
                );
                if files.is_empty() {
                    ui.weak(t.gp_no_files);
                } else {
                    for path in files.iter().take(24) {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                Label::new(RichText::new(path).monospace().size(12.)).truncate(),
                            )
                            .on_hover_text(path);
                            if gameplay::can_open_in_configs(path)
                                && ui.small_button(t.gp_open_in_configs).clicked()
                            {
                                action = Some(Action::OpenConfig(path.clone()));
                            }
                        });
                    }
                }
            });
        action
    }
}

fn section_title(t: &Text, section: Section) -> &'static str {
    match section {
        Section::ItemsAndLoot => t.gameplay_section_items,
        Section::CustomContent => t.gameplay_section_content,
        Section::World => t.gameplay_section_world,
        Section::OnboardingAndProgress => t.gameplay_section_progress,
    }
}

fn feature_copy(t: &Text, feature: Feature) -> (&'static str, &'static str) {
    match feature {
        Feature::LootTables => (t.gp_loot_tables, t.gp_loot_tables_desc),
        Feature::Tooltips => (t.gp_tooltips, t.gp_tooltips_desc),
        Feature::VillagerTrades => (t.gp_villagers, t.gp_villagers_desc),
        Feature::CustomContent => (t.gp_custom_items, t.gp_custom_items_desc),
        Feature::ItemProperties => (t.gp_item_props, t.gp_item_props_desc),
        Feature::OreGeneration => (t.gp_ore_gen, t.gp_ore_gen_desc),
        Feature::MobSpawns => (t.gp_mob_spawns, t.gp_mob_spawns_desc),
        Feature::WorldRules => (t.gp_world_rules, t.gp_world_rules_desc),
        Feature::StarterKit => (t.gp_starter_kit, t.gp_starter_kit_desc),
        Feature::PatchouliBooks => (t.gp_patchouli, t.gp_patchouli_desc),
        Feature::Advancements => (t.gp_advancements, t.gp_advancements_desc),
    }
}

fn files_badge(t: &Text, count: usize) -> String {
    if !t.russian {
        return if count == 1 {
            "1 file".into()
        } else {
            format!("{count} files")
        };
    }
    let mod100 = count % 100;
    let mod10 = count % 10;
    let noun = if (11..=14).contains(&mod100) {
        "файлов"
    } else {
        match mod10 {
            1 => "файл",
            2..=4 => "файла",
            _ => "файлов",
        }
    };
    format!("{count} {noun}")
}

fn requirement_badge(ui: &mut Ui, t: &Text, status: &gameplay::FeatureStatus) {
    if status.requirement == Requirement::NeoForgeBiomeModifiers {
        if status.met {
            ui.weak(t.gp_via_neoforge);
        } else {
            let amber = if ui.visuals().dark_mode {
                Color32::from_rgb(225, 175, 85)
            } else {
                Color32::from_rgb(160, 100, 15)
            };
            pill(ui, t.gp_need_neoforge, amber, Some(t.gp_via_neoforge));
        }
        return;
    }
    if status.met {
        let color = if ui.visuals().dark_mode {
            Color32::from_rgb(122, 204, 156)
        } else {
            Color32::from_rgb(30, 128, 72)
        };
        let label = match status.provider {
            Some(name) => format!("{} · {name}", t.gp_ready),
            None => t.gp_ready.to_owned(),
        };
        pill(ui, &label, color, None);
        return;
    }
    let text = match status.requirement {
        Requirement::KubeJs => t.gp_need_kubejs,
        Requirement::KubeJsOrPaxi => t.gp_need_kubejs_paxi,
        Requirement::KubeJsAndMoreJs => t.gp_need_kubejs_morejs,
        Requirement::Patchouli => t.gp_need_patchouli,
        Requirement::NeoForgeBiomeModifiers => t.gp_need_neoforge,
    };
    let amber = if ui.visuals().dark_mode {
        Color32::from_rgb(225, 175, 85)
    } else {
        Color32::from_rgb(160, 100, 15)
    };
    pill(ui, text, amber, Some(t.gp_add_in_prism));
}

fn pill(ui: &mut Ui, label: &str, color: Color32, tooltip: Option<&str>) {
    let response = Frame::new()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            18,
        ))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110),
        ))
        .corner_radius(5)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).color(color));
        })
        .response;
    if let Some(tip) = tooltip {
        response.on_hover_text(tip);
    }
}

fn feature_icon(p: &Painter, feature: Feature, origin: Pos2, s: Stroke) {
    let pt = |x, y| origin + vec2(x, y);
    let line = |a, b| {
        p.line_segment([a, b], s);
    };
    match feature {
        Feature::LootTables | Feature::StarterKit => {
            p.rect_stroke(
                Rect::from_min_max(pt(2., 3.), pt(14., 13.)),
                2,
                s,
                StrokeKind::Inside,
            );
            line(pt(2., 7.), pt(14., 7.));
            line(pt(7., 7.), pt(9., 7.));
        }
        Feature::Tooltips => {
            p.circle_stroke(pt(8., 8.), 6., s);
            line(pt(8., 7.), pt(8., 11.5));
            p.circle_filled(pt(8., 4.8), 0.9, s.color);
        }
        Feature::VillagerTrades => {
            line(pt(3., 5.5), pt(13., 5.5));
            line(pt(10., 3.), pt(13., 5.5));
            line(pt(3., 10.5), pt(13., 10.5));
            line(pt(3., 10.5), pt(6., 13.));
        }
        Feature::CustomContent => {
            for x in [2., 9.] {
                for y in [2., 9.] {
                    p.rect_stroke(
                        Rect::from_min_size(pt(x, y), Vec2::splat(5.)),
                        1,
                        s,
                        StrokeKind::Inside,
                    );
                }
            }
        }
        Feature::ItemProperties => {
            for (x, y) in [(5., 5.), (11., 11.)] {
                line(pt(2., y), pt(x - 2., y));
                line(pt(x + 2., y), pt(14., y));
                p.circle_stroke(pt(x, y), 1.8, s);
            }
        }
        Feature::OreGeneration => {
            p.add(Shape::closed_line(
                vec![
                    pt(8., 2.),
                    pt(14., 6.),
                    pt(12., 13.),
                    pt(4., 13.),
                    pt(2., 6.),
                ],
                s,
            ));
        }
        Feature::MobSpawns => {
            p.circle_stroke(pt(8., 9.), 4., s);
            p.circle_stroke(pt(8., 4.), 2., s);
            line(pt(3., 7.), pt(5., 8.));
            line(pt(13., 7.), pt(11., 8.));
            line(pt(3., 12.), pt(5., 11.));
            line(pt(13., 12.), pt(11., 11.));
        }
        Feature::WorldRules | Feature::PatchouliBooks => {
            p.rect_stroke(
                Rect::from_min_max(pt(3., 2.), pt(13., 14.)),
                1,
                s,
                StrokeKind::Inside,
            );
            line(pt(6., 5.5), pt(10., 5.5));
            line(pt(6., 8.5), pt(10., 8.5));
        }
        Feature::Advancements => {
            p.circle_stroke(pt(8., 4.), 2., s);
            p.circle_stroke(pt(4., 12.), 2., s);
            p.circle_stroke(pt(12., 12.), 2., s);
            line(pt(8., 6.), pt(8., 9.));
            line(pt(4., 10.), pt(12., 10.));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs;
    use std::time::Duration;

    #[test]
    fn renders_all_cards_and_opens_found_file_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("mmc-pack.json"),
            br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1.268"}]}"#,
        )?;
        fs::create_dir_all(root.join("minecraft/kubejs/server_scripts"))?;
        fs::write(
            root.join("minecraft/kubejs/server_scripts/starter_kit.js"),
            b"// starter",
        )?;
        fs::create_dir_all(root.join("minecraft/kubejs/data/pack/loot_table"))?;
        fs::write(
            root.join("minecraft/kubejs/data/pack/loot_table/chest.json"),
            b"{}",
        )?;
        let project = crate::project::open(root.into())?;

        for language in [Language::Russian, Language::English] {
            let text = language.text();
            for (size, light, target_feature, target_label) in [
                (
                    vec2(760., 460.),
                    false,
                    Feature::LootTables,
                    text.gp_loot_tables,
                ),
                (
                    vec2(2200., 900.),
                    true,
                    Feature::StarterKit,
                    text.gp_starter_kit,
                ),
            ] {
                let context = Context::default();
                design::apply_theme(&context, light);
                let mut view = GameplayView::default();
                let frame = |view: &mut GameplayView, events| {
                    context.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default()
                                .show(ctx, |ui| view.show(ui, text, &project, None, false));
                        },
                    )
                };
                let position = |output: &FullOutput, label: &str| {
                    fn find(shape: &Shape, label: &str) -> Option<Pos2> {
                        match shape {
                            Shape::Text(text) if text.galley.text() == label => {
                                Some(text.pos + text.galley.size() * 0.5)
                            }
                            Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
                            _ => None,
                        }
                    }
                    output
                        .shapes
                        .iter()
                        .find_map(|clipped| find(&clipped.shape, label))
                };
                let click = |view: &mut GameplayView, point: Pos2| {
                    for pressed in [true, false] {
                        frame(
                            view,
                            vec![
                                Event::PointerMoved(point),
                                Event::PointerButton {
                                    pos: point,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                },
                            ],
                        );
                    }
                };

                let start = std::time::Instant::now();
                let badge = files_badge(text, 1);
                let mut target_pos = None;
                while start.elapsed() < Duration::from_secs(3) {
                    let output = frame(&mut view, vec![]);
                    if position(&output, &badge).is_some()
                        && let Some(pos) = position(&output, target_label)
                    {
                        target_pos = Some(pos);
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                let target_pos = target_pos.expect("feature card and count badge should appear");
                let third_col = position(&frame(&mut view, vec![]), text.gp_villagers);
                assert!(
                    third_col.is_some_and(|pos| pos.x < 1040.),
                    "third column should stay bounded on wide screens: {third_col:?}"
                );
                click(&mut view, target_pos);
                let output = frame(&mut view, vec![]);
                if target_feature == Feature::LootTables {
                    assert!(view.loot_open);
                    assert!(position(&output, text.lt_mobs).is_some());
                } else if target_feature == Feature::StarterKit {
                    assert!(view.starter_kit_open);
                    assert!(position(&output, text.sk_title).is_some());
                } else {
                    assert_eq!(view.selected, Some(target_feature));
                    assert!(position(&output, text.gp_open_in_configs).is_some());
                }
            }
        }
        Ok(())
    }
}
