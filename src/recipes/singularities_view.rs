//! UI tool for creating and editing custom AvaritiaNeo JSON singularities.
use super::{RecipeView, Source};
use crate::{
    locale::Text,
    singularities::{CustomSingularity, SingularityProject},
    ui::mc_theme::{choice, mc_button},
};
use eframe::egui::*;
use std::path::PathBuf;

#[derive(Default)]
pub struct SingularitiesView {
    pub open: bool,
    root: PathBuf,
    project: SingularityProject,
    saved: SingularityProject,
    selected: usize,
    preview: bool,
    error: String,
    just_saved: bool,
    lang_locale: String,
}

fn paint_singularity(p: &Painter, rect: Rect, outer: [u8; 3], inner: [u8; 3]) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.45;
    let out_col = Color32::from_rgb(outer[0], outer[1], outer[2]);
    let in_col = Color32::from_rgb(inner[0], inner[1], inner[2]);
    p.circle_filled(c, r, out_col);
    p.circle_stroke(c, r, Stroke::new(1.5_f32, Color32::from_white_alpha(60)));
    p.circle_filled(c, r * 0.58, in_col);
    p.circle_filled(c, r * 0.24, Color32::from_rgb(16, 18, 22));
}

impl SingularitiesView {
    fn ensure_loaded(&mut self, game: &PathBuf) {
        if &self.root == game {
            return;
        }
        self.root = game.clone();
        match SingularityProject::load(game) {
            Ok(p) => {
                self.saved = p.clone();
                self.project = p;
                self.error.clear();
            }
            Err(e) => {
                self.project = SingularityProject::default();
                self.saved = SingularityProject::default();
                self.error = e.to_string();
            }
        }
        self.selected = 0;
        self.just_saved = false;
        if self.lang_locale.is_empty() {
            self.lang_locale = "ru_ru".into();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        view: &RecipeView,
        assets: &Source,
        writable: bool,
    ) -> bool {
        let profile = view.profile;
        self.ensure_loaded(&assets.game);
        let l = t.singularities();
        let common = t.stages();
        let dirty = self.project != self.saved;
        let all_valid = self
            .project
            .singularities
            .iter()
            .filter(|s| s.enabled)
            .all(|s| s.validate().is_ok());

        let (back, save) =
            crate::config_editor::tool_header(ui, t, l.title, dirty, writable && all_valid);
        if dirty {
            self.just_saved = false;
        }
        if save {
            match self.project.save(&assets.game, profile) {
                Ok(()) => {
                    self.saved = self.project.clone();
                    self.error.clear();
                    self.just_saved = true;
                }
                Err(e) => self.error = e.to_string(),
            }
        }

        ui.horizontal_wrapped(|ui| {
            choice(ui, &mut self.preview, false, common.editor);
            choice(ui, &mut self.preview, true, common.preview);
            if self.just_saved {
                ui.weak(l.saved);
            }
            if !self.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &self.error);
            }
        });
        ui.separator();

        if self.preview {
            let files = self.project.plan_files(profile);
            if files.is_empty() {
                ui.weak(l.preview_empty);
            } else {
                ScrollArea::vertical()
                    .id_salt("singularity_preview")
                    .show(ui, |ui| {
                        for (path, body) in files {
                            ui.strong(path);
                            ui.add(
                                Label::new(RichText::new(body).monospace().size(12.))
                                    .selectable(true),
                            );
                            ui.separator();
                        }
                    });
            }
            return back;
        }

        let (mut left, mut right, _) = crate::config_editor::list_layout(ui, t, false, l.add);
        left.scope(|ui| {
            if ui.add(mc_button(l.add).emerald()).clicked() {
                let mut n = self.project.singularities.len() + 1;
                let mut slug = format!("custom_{n}_singularity");
                while self.project.singularities.iter().any(|s| s.id == slug) {
                    n += 1;
                    slug = format!("custom_{n}_singularity");
                }
                self.project.singularities.push(CustomSingularity {
                    id: slug,
                    ..Default::default()
                });
                self.selected = self.project.singularities.len() - 1;
            }
            ui.add_space(6.);
            let mut remove_idx = None;
            ScrollArea::vertical()
                .id_salt("singularity_list")
                .show(ui, |ui| {
                    for (i, s) in self.project.singularities.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let (sr, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                            paint_singularity(ui.painter(), sr, s.color_outer, s.color_inner);
                            let selected = i == self.selected;
                            if ui
                                .add(mc_button(&s.id).selected(selected))
                                .on_hover_text(&s.id)
                                .clicked()
                            {
                                self.selected = i;
                            }
                            if ui.add(mc_button("×").red()).clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                });
            if let Some(i) = remove_idx {
                self.project.singularities.remove(i);
                self.selected = self
                    .selected
                    .min(self.project.singularities.len().saturating_sub(1));
            }
        });

        right.scope(|ui| {
            let Some(s) = self.project.singularities.get_mut(self.selected) else {
                crate::config_editor::empty_card(ui, 120., |ui| {
                    ui.label(l.empty);
                });
                return;
            };
            ScrollArea::vertical()
                .id_salt("singularity_editor")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (pr, _) = ui.allocate_exact_size(Vec2::splat(52.), Sense::hover());
                        paint_singularity(ui.painter(), pr, s.color_outer, s.color_inner);
                        ui.vertical(|ui| {
                            ui.checkbox(&mut s.enabled, l.enabled);
                            ui.weak(format!("item.avaritia.{}", s.id));
                        });
                    });
                    ui.add_space(6.);

                    ui.label(l.id);
                    ui.add(
                        TextEdit::singleline(&mut s.id)
                            .hint_text("steel_singularity")
                            .desired_width(300.),
                    );

                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        ui.label(l.color_outer);
                        ui.color_edit_button_srgb(&mut s.color_outer);
                        ui.add_space(12.);
                        ui.label(l.color_inner);
                        ui.color_edit_button_srgb(&mut s.color_inner);
                    });

                    ui.add_space(6.);
                    ui.label(l.ingredient);
                    ui.add(
                        TextEdit::singleline(&mut s.ingredient)
                            .hint_text("#c:storage_blocks/steel")
                            .desired_width(340.),
                    );

                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        ui.label(l.cost);
                        ui.add(DragValue::new(&mut s.cost).range(1..=100_000));
                    });

                    ui.add_space(6.);
                    ui.label(l.mod_condition);
                    ui.add(
                        TextEdit::singleline(&mut s.mod_condition)
                            .hint_text("mekanism")
                            .desired_width(220.),
                    );

                    ui.add_space(6.);
                    ui.label(l.name);
                    ui.horizontal(|ui| {
                        for loc in ["ru_ru", "en_us"] {
                            choice(ui, &mut self.lang_locale, loc.to_owned(), loc);
                        }
                    });
                    let name_val = s.names.entry(self.lang_locale.clone()).or_default();
                    ui.add(TextEdit::singleline(name_val).desired_width(300.));

                    if let Err(field) = s.validate() {
                        ui.add_space(6.);
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("{}: {field}", l.invalid),
                        );
                    }
                });
        });

        back
    }
}
