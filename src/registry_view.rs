use crate::{
    locale::Text,
    registry::{Kind, Registry},
};
use eframe::egui::*;

#[derive(Default)]
pub struct RegistryView {
    pub index: Option<Registry>,
    kind: Option<Kind>,
    query: String,
    copied: Option<String>,
}

fn kind_label(t: &Text, kind: Kind) -> &str {
    match kind {
        Kind::Item => t.registry_item,
        Kind::Block => t.registry_block,
        Kind::Tag => t.registry_tag,
        Kind::Recipe => t.registry_recipe,
        Kind::LootTable => t.gp_loot_tables,
    }
}

impl RegistryView {
    pub fn show(&mut self, ui: &mut Ui, t: &Text, busy: bool) -> bool {
        let rebuild = ui
            .add_enabled(
                !busy,
                Button::new(if self.index.is_none() {
                    t.registry_build
                } else {
                    t.registry_rebuild
                }),
            )
            .clicked();
        let Some(index) = &self.index else {
            ui.label(t.registry_hint);
            return rebuild;
        };
        ui.weak(t.registry_local);
        if index.missing_client {
            ui.weak(t.registry_no_client);
        }
        if index.limited {
            ui.weak(t.config_limited);
        }
        if !index.unreadable.is_empty() {
            ui.weak(format!(
                "{} · {}",
                t.registry_skipped,
                index.unreadable.len()
            ))
            .on_hover_text(
                index
                    .unreadable
                    .iter()
                    .take(12)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        let query = ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text(t.recipe_search_name)
                .desired_width(ui.available_width()),
        );
        if query.changed() {
            self.copied = None;
        }
        ComboBox::from_id_salt("registry_kind")
            .selected_text(self.kind.map_or(t.registry_all, |kind| kind_label(t, kind)))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.kind, None, t.registry_all);
                for kind in [
                    Kind::Item,
                    Kind::Block,
                    Kind::Tag,
                    Kind::Recipe,
                    Kind::LootTable,
                ] {
                    ui.selectable_value(&mut self.kind, Some(kind), kind_label(t, kind));
                }
            });
        let needle = crate::item_names::normalize(&self.query);
        let matches: Vec<_> = index
            .entries
            .iter()
            .filter(|entry| {
                self.kind.is_none_or(|kind| entry.kind == kind)
                    && entry.search_score(&needle).is_some()
            })
            .collect();
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("{} / {}", matches.len(), index.entries.len()));
            if self.copied.is_some() {
                ui.weak(t.registry_copied);
            }
        });
        if matches.is_empty() {
            ui.label(t.no_matches);
        }
        ScrollArea::vertical()
            .id_salt(("registry_ids", self.kind.map(|kind| kind as u8), &needle))
            .show_rows(ui, 38., matches.len(), |ui, range| {
                for index in range {
                    let entry = matches[index];
                    let mut kind = entry.tag_registry.as_ref().map_or_else(
                        || kind_label(t, entry.kind).to_owned(),
                        |registry| format!("{} · {registry}", kind_label(t, entry.kind)),
                    );
                    let name = entry.display_name(t.russian);
                    if name != entry.id {
                        kind = format!("{} · {kind}", entry.id);
                    }
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 38.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            let caption = RichText::new(name).size(12.);
                            if ui
                                .add(
                                    Button::selectable(
                                        self.copied.as_ref() == Some(&entry.id),
                                        caption,
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(format!(
                                    "{}\n{}\n{}",
                                    t.registry_copy, entry.id, entry.source
                                ))
                                .clicked()
                            {
                                ui.ctx().copy_text(entry.id.clone());
                                self.copied = Some(entry.id.clone());
                            }
                            ui.add(Label::new(RichText::new(kind).weak().size(11.)).truncate());
                        },
                    );
                }
            });
        rebuild
    }
}
