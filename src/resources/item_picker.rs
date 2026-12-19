use crate::{
    locale::Text,
    project::ProjectFile,
    registry::{Entry, Kind, Registry},
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};

pub(crate) fn source_label<'a>(files: &'a [ProjectFile], source: &'a str) -> &'a str {
    if source.starts_with("kubejs/") {
        return "KubeJS";
    }
    if let Some(file) = files.iter().find(|file| file.key() == source) {
        return file.name();
    }
    if !source.starts_with("mods/") {
        return "Minecraft";
    }
    source.rsplit('/').next().unwrap_or(source)
}

// Owned by the registry so a project reload invalidates all cached indices.
pub(crate) struct RecipeSearch {
    needle: String,
    tags: bool,
    order: usize,
    indices: Vec<usize>,
}

#[derive(Clone, Default)]
struct PickerState {
    material: usize,
    query: String,
    page: usize,
    filter: usize,
    alphabetical: bool,
}

pub(crate) struct ItemPickerWidget<'a> {
    pub id: &'static str,
    pub registry: &'a Registry,
    pub files: &'a [ProjectFile],
    pub textures: &'a HashMap<String, Option<TextureHandle>>,
    pub height: f32,
    pub tags: bool,
    pub enabled: bool,
    pub selected: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ContextAction {
    Uses(String),
    ShowRecipes(String),
}

pub(crate) struct Selection<'a> {
    pub picked: Option<&'a Entry>,
    pub visible: Vec<&'a Entry>,
    pub page_changed: bool,
    pub context: Option<ContextAction>,
}

impl<'a> ItemPickerWidget<'a> {
    pub fn show(self, ui: &mut Ui, t: &Text) -> Selection<'a> {
        self.show_with_actions(ui, t, false)
    }

    pub fn show_with_actions(self, ui: &mut Ui, t: &Text, recipe_actions: bool) -> Selection<'a> {
        self.render(ui, t, recipe_actions, None, false)
    }
    pub fn tag_browser(
        self,
        ui: &mut Ui,
        t: &Text,
        extra: &'a Registry,
        fluid: bool,
    ) -> Selection<'a> {
        self.render(ui, t, true, Some(extra), fluid)
    }
    fn render(
        self,
        ui: &mut Ui,
        t: &Text,
        recipe_actions: bool,
        extra: Option<&'a Registry>,
        fluid: bool,
    ) -> Selection<'a> {
        let state_id = ui.make_persistent_id(self.id);
        let favorites_id = Id::new("recipe_item_favorites");
        let blocks = matches!(
            self.id,
            "worldgen_blocks" | "stage_blocks" | "startup_blocks"
        );
        let mut state = ui.data_mut(|data| {
            data.get_temp::<PickerState>(state_id)
                .unwrap_or_else(|| PickerState {
                    filter: usize::from(blocks),
                    ..Default::default()
                })
        });
        let mut favorites = ui.data_mut(|data| {
            data.get_persisted::<HashSet<String>>(favorites_id)
                .unwrap_or_default()
        });
        let mut reset = false;
        let tabs = self.id != "recipe_items" && extra.is_none() && !blocks;
        let compact = !tabs || self.height < 330.;
        let start_y = ui.cursor().top();
        if tabs {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                let width = (ui.available_width() - 6.) / 3.;
                for (idx, label) in t.resource_tabs.iter().enumerate() {
                    if ui
                        .add(
                            crate::ui::mc_theme::mc_button(label)
                                .fit(width)
                                .selected(state.material == idx),
                        )
                        .on_hover_text(*label)
                        .clicked()
                    {
                        state.material = idx;
                        state.filter = 0;
                        reset = true;
                    }
                }
            });
        }
        let material = if tabs { state.material } else { 0 };
        let height = (self.height - (ui.cursor().top() - start_y)).max(90.);
        let material_entries = material
            .checked_sub(1)
            .map(|idx| self.registry.materials[idx].as_slice());
        let top = ui.cursor().top();
        let wide = ui.available_width() >= 410. && material == 0;
        let sort = |ui: &mut Ui, alphabetical: &mut bool| {
            let before = *alphabetical;
            ComboBox::from_id_salt((self.id, "sort"))
                .width(112.)
                .selected_text(if before {
                    t.picker_sort_alpha
                } else {
                    t.picker_sort_emi
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(alphabetical, false, t.picker_sort_emi);
                    ui.selectable_value(alphabetical, true, t.picker_sort_alpha);
                });
            before != *alphabetical
        };
        ui.horizontal(|ui| {
            let (search_rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
            crate::design::paint_search(ui.painter(), search_rect, ui.visuals().weak_text_color());
            let reserved = if compact {
                34.
            } else if wide {
                160.
            } else {
                34.
            };
            let width = (ui.available_width() - reserved - 20.).max(40.);
            reset |= ui
                .add_sized(
                    [width, 30.],
                    TextEdit::singleline(&mut state.query).hint_text(
                        if self.id == "recipe_items" && width < 220. {
                            t.recipe_items_hint
                        } else {
                            t.recipe_search_name
                        },
                    ),
                )
                .on_hover_text(t.recipe_search_name)
                .changed();
            if crate::design::icon_box(ui, vec2(28., 28.), true, state.filter == 4, |p, r, c| {
                crate::design::paint_star(p, r, state.filter == 4, c)
            })
            .on_hover_text(t.recipe_favorites)
            .clicked()
            {
                state.filter = if state.filter == 4 {
                    usize::from(blocks)
                } else {
                    4
                };
                reset = true;
            }
            if wide && !compact {
                reset |= sort(ui, &mut state.alphabetical);
            }
        });
        if !compact && material == 0 {
            ui.horizontal_wrapped(|ui| {
                for (index, label) in [
                    t.recipe_filter_all,
                    t.recipe_filter_blocks,
                    t.registry_item,
                    t.recipe_filter_mods,
                    t.recipe_favorites,
                ]
                .into_iter()
                .enumerate()
                {
                    reset |= ui
                        .selectable_value(&mut state.filter, index, label)
                        .changed();
                }
                if !wide {
                    reset |= sort(ui, &mut state.alphabetical);
                }
            });
        }
        if reset {
            state.page = 0;
        }
        let needle = crate::item_names::normalize(&state.query);
        let mod_query = needle.strip_prefix('@').map(str::trim);
        let tag_query = needle.strip_prefix('#').map(str::trim);
        let mod_names: HashMap<_, _> = if mod_query.is_some() {
            self.files
                .iter()
                .map(|file| (file.key(), crate::item_names::normalize(file.name())))
                .collect()
        } else {
            HashMap::new()
        };
        let order = if !compact && state.alphabetical {
            1 + usize::from(t.russian)
        } else {
            0
        };
        let mut seen = HashSet::new();
        let width = ui.available_width();
        let (minimum, gap) = (37., 4.);
        let columns = ((width + gap) / (minimum + gap)).floor().max(1.) as usize;
        let slot = (width - columns.saturating_sub(1) as f32 * gap) / columns as f32;
        let remaining = height - (ui.cursor().top() - top) - 32.;
        let rows = (remaining / (slot + gap)).floor().clamp(1., 32.) as usize;
        let page_size = columns * rows;
        let mut accept = |entry: &'a Entry| {
            if entry.kind == Kind::Tag && (!self.tags || tag_query.is_none() && state.filter != 4) {
                return false;
            }
            let namespace = entry
                .id
                .trim_start_matches('#')
                .split_once(':')
                .map_or("", |(ns, _)| ns);
            let allowed = match state.filter {
                1 => entry.kind == Kind::Block,
                2 => entry.kind == Kind::Item,
                3 => namespace != "minecraft",
                4 => match material {
                    1 => favorites.contains(&format!("fluid/{}", entry.id)),
                    2 => favorites.contains(&format!("chemical/{}", entry.id)),
                    _ => favorites.contains(&entry.id),
                },
                _ => true,
            };
            if !allowed {
                return false;
            }
            let matched = if let Some(query) = mod_query {
                namespace.contains(query)
                    || mod_names
                        .get(entry.source.as_ref())
                        .is_some_and(|name| name.contains(query))
            } else if let Some(query) = tag_query {
                entry.kind == Kind::Tag && entry.search_score(query).is_some()
            } else {
                entry.search_score(&needle).is_some()
            };
            matched && seen.insert(entry.id.as_str())
        };
        let page = |len: usize| {
            let pages = len.div_ceil(page_size);
            let current = state.page.min(pages.saturating_sub(1));
            let start = current * page_size;
            (pages, current, start..(start + page_size).min(len))
        };
        // Favorites and @mod depend on external lists that can change between frames.
        let (pages, current, visible) = if material == 0
            && !blocks
            && extra.is_none()
            && state.filter == 0
            && mod_query.is_none()
        {
            let mut cached = self.registry.recipe_search.lock().unwrap();
            if cached
                .as_ref()
                .is_none_or(|c| c.needle != needle || c.tags != self.tags || c.order != order)
            {
                let indices = self.registry.picker_order[order]
                    .iter()
                    .copied()
                    .filter(|&i| accept(&self.registry.entries[i]))
                    .collect();
                *cached = Some(RecipeSearch {
                    needle: needle.clone(),
                    tags: self.tags,
                    order,
                    indices,
                });
            }
            let indices = &cached.as_ref().unwrap().indices;
            let (pages, current, range) = page(indices.len());
            (
                pages,
                current,
                indices[range]
                    .iter()
                    .map(|&i| &self.registry.entries[i])
                    .collect::<Vec<_>>(),
            )
        } else {
            let matches: Vec<_> = self.registry.picker_order[order]
                .iter()
                .map(|&index| &self.registry.entries[index])
                .take(if material == 0 { usize::MAX } else { 0 })
                .chain(material_entries.into_iter().flatten())
                .filter(|entry| extra.is_none() || entry.kind == Kind::Item)
                .filter(|entry| !blocks || entry.kind == Kind::Block)
                .chain(extra.into_iter().flat_map(|r| r.entries.iter()))
                .filter(|entry| accept(entry))
                .collect();
            let (pages, current, range) = page(matches.len());
            (pages, current, matches[range].to_vec())
        };
        state.page = current;
        let mut picked = None;
        let mut context = None;
        let mut favorites_changed = false;
        if visible.is_empty() {
            ui.weak(t.no_matches);
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = gap;
            for row in visible.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &entry in row {
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::splat(slot), Sense::click());
                        response.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                self.enabled,
                                entry.display_name(t.russian),
                            )
                        });
                        let favorite_key = match material {
                            1 => format!("fluid/{}", entry.id),
                            2 => format!("chemical/{}", entry.id),
                            _ => entry.id.clone(),
                        };
                        let marked = favorites.contains(&favorite_key);
                        let accent = crate::design::ACCENT;
                        let selected = self.selected == Some(entry.id.as_str());
                        crate::ui::mc_theme::mc_slot(
                            ui.painter(),
                            rect,
                            response.hovered() || response.has_focus(),
                            selected,
                        );
                        let fluid_key;
                        if let Some(Some(texture)) = self.textures.get(if fluid || material != 0 {
                            fluid_key = format!(
                                "{}/{}",
                                if material == 2 { "chemical" } else { "fluid" },
                                entry.id
                            );
                            &fluid_key
                        } else {
                            &entry.id
                        }) {
                            ui.painter().image(
                                texture.id(),
                                rect.shrink(5.),
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        } else {
                            if material != 0 {
                                crate::design::paint_sprite(
                                    ui.painter(),
                                    rect.shrink(2.),
                                    if material == 1 { "fluid" } else { "xp" },
                                );
                            } else {
                                let letters: String = entry
                                    .id
                                    .rsplit(':')
                                    .next()
                                    .unwrap_or("?")
                                    .chars()
                                    .take(2)
                                    .collect();
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    letters,
                                    FontId::monospace(12.),
                                    Color32::GRAY,
                                );
                            }
                        }
                        if material != 0 && response.clicked() {
                            ui.ctx().copy_text(entry.id.clone());
                        } else if self.enabled && response.clicked() {
                            picked = Some(entry);
                        }
                        if marked {
                            crate::design::paint_star(
                                ui.painter(),
                                Rect::from_min_size(
                                    rect.right_top() + vec2(-12., 3.),
                                    vec2(9., 9.),
                                ),
                                true,
                                accent,
                            );
                        }
                        if recipe_actions {
                            let hot = response.hovered() && !ui.ctx().wants_keyboard_input();
                            if response.secondary_clicked()
                                || hot && ui.input(|i| i.key_pressed(Key::U))
                            {
                                context = Some(ContextAction::Uses(entry.id.clone()));
                            }
                            if response.clicked() || hot && ui.input(|i| i.key_pressed(Key::R)) {
                                context = Some(ContextAction::ShowRecipes(entry.id.clone()));
                                picked = None;
                            }
                        } else {
                            response.context_menu(|ui| {
                                if ui
                                    .button(if marked {
                                        t.recipe_unbookmark
                                    } else {
                                        t.recipe_bookmark
                                    })
                                    .clicked()
                                {
                                    if marked {
                                        favorites.remove(&favorite_key);
                                    } else {
                                        favorites.insert(favorite_key.clone());
                                    }
                                    favorites_changed = true;
                                    ui.close();
                                }
                            });
                        }
                        response.on_hover_ui(|ui| {
                            if material != 0 {
                                ui.weak(t.registry_copy);
                            }
                            ui.strong(entry.display_name(t.russian));
                            ui.label(&entry.id);
                            if !entry.source.is_empty() {
                                ui.colored_label(accent, source_label(self.files, &entry.source));
                            }
                        });
                    }
                });
            }
        });
        ui.add_space((top + height - 30. - ui.cursor().top()).max(0.));
        let before = state.page;
        ui.horizontal(|ui| {
            if crate::design::icon_box(ui, vec2(26., 24.), state.page > 0, false, |p, r, c| {
                crate::design::paint_chevron(p, r, false, c)
            })
            .clicked()
            {
                state.page -= 1;
            }
            ui.label(format!(
                "{} / {pages}",
                if pages == 0 { 0 } else { state.page + 1 }
            ));
            if crate::design::icon_box(
                ui,
                vec2(26., 24.),
                state.page + 1 < pages,
                false,
                |p, r, c| crate::design::paint_chevron(p, r, true, c),
            )
            .clicked()
            {
                state.page += 1;
            }
        });
        let visible = if material == 0 { visible } else { Vec::new() };
        let page_changed = reset || before != state.page;
        ui.data_mut(|data| {
            data.insert_temp(state_id, state);
            if favorites_changed {
                data.insert_persisted(favorites_id, favorites);
            }
        });
        Selection {
            picked,
            visible,
            page_changed,
            context,
        }
    }
}

#[cfg(test)]
pub(crate) fn item_position(output: &FullOutput, label: &str) -> Option<Pos2> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update.nodes.iter().find_map(|(_, node)| {
        if node.label()? != label {
            return None;
        }
        let rect = node.bounds()?;
        Some(pos2(
            ((rect.x0 + rect.x1) * 0.5) as f32,
            ((rect.y0 + rect.y1) * 0.5) as f32,
        ))
    })
}
