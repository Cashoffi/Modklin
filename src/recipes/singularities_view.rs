//! UI tool for creating and editing custom AvaritiaNeo JSON singularities.
use super::{RecipeView, Source};
use crate::{
    item_picker::ItemPickerWidget,
    locale::Text,
    project::ProjectFile,
    registry::Registry,
    singularities::{
        CustomSingularity, SingularityProject, sample_icon_colors, suggest_names, suggest_slug,
    },
    ui::mc_theme::{choice, mc_button},
};
use eframe::egui::*;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const LAYER_0: &str = "assets/avaritia/textures/item/singularity/singularity_layer_0.png";
const LAYER_1: &str = "assets/avaritia/textures/item/singularity/singularity_layer_1.png";
const UV: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));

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
    layers_loaded: bool,
    layers: Option<(TextureHandle, TextureHandle)>,
}

fn decode_first_frame(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let frame_h = h.min(w);
    let cropped = image::imageops::crop_imm(&img, 0, 0, w, frame_h).to_image();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, frame_h as usize],
        cropped.as_raw(),
    ))
}

fn load_layers_from_mods(game: &Path) -> Option<(ColorImage, ColorImage)> {
    let mods_dir = game.join("mods");
    let entries = fs::read_dir(mods_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jar") {
            continue;
        }
        let Ok(file) = fs::File::open(&path) else {
            continue;
        };
        let Ok(mut zip) = zip::ZipArchive::new(file) else {
            continue;
        };
        let mut read_entry = |name: &str| -> Option<ColorImage> {
            let mut z = zip.by_name(name).ok()?;
            if z.size() > 2 * 1024 * 1024 {
                return None;
            }
            let mut buf = Vec::new();
            z.read_to_end(&mut buf).ok()?;
            decode_first_frame(&buf)
        };
        if let (Some(l0), Some(l1)) = (read_entry(LAYER_0), read_entry(LAYER_1)) {
            return Some((l0, l1));
        }
    }
    None
}

fn paint_singularity(
    p: &Painter,
    rect: Rect,
    outer: [u8; 3],
    inner: [u8; 3],
    layers: Option<&(TextureHandle, TextureHandle)>,
) {
    let out_col = Color32::from_rgb(outer[0], outer[1], outer[2]);
    let in_col = Color32::from_rgb(inner[0], inner[1], inner[2]);
    if let Some((l0, l1)) = layers {
        p.image(l0.id(), rect, UV, out_col);
        p.image(l1.id(), rect, UV, in_col);
        return;
    }
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.45;
    p.circle_filled(c, r, out_col);
    p.circle_stroke(c, r, Stroke::new(1.5_f32, Color32::from_white_alpha(60)));
    p.circle_filled(c, r * 0.58, in_col);
    p.circle_filled(c, r * 0.24, Color32::from_rgb(16, 18, 22));
}

impl SingularitiesView {
    fn ensure_loaded(&mut self, ctx: &Context, game: &PathBuf) {
        if &self.root != game {
            self.root = game.clone();
            self.layers = None;
            self.layers_loaded = false;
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
        if !self.layers_loaded {
            self.layers_loaded = true;
            if let Some((l0, l1)) = load_layers_from_mods(game) {
                let t0 = ctx.load_texture("avaritia_sing_layer_0", l0, TextureOptions::NEAREST);
                let t1 = ctx.load_texture("avaritia_sing_layer_1", l1, TextureOptions::NEAREST);
                self.layers = Some((t0, t1));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        view: &mut RecipeView,
        assets: &Source,
        registry: Option<&Registry>,
        files: &[ProjectFile],
        writable: bool,
    ) -> bool {
        let profile = view.profile;
        view.poll(ui.ctx());
        self.ensure_loaded(ui.ctx(), &assets.game);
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

        let layers = self.layers.as_ref();
        let mut visible_icons: Vec<(String, String)> = Vec::new();
        let (mut left, mut center, _add_empty) =
            crate::config_editor::list_layout(ui, t, self.project.singularities.is_empty(), l.add);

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
                            paint_singularity(
                                ui.painter(),
                                sr,
                                s.color_outer,
                                s.color_inner,
                                layers,
                            );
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

        center.scope(|ui| {
            let Some(s) = self.project.singularities.get_mut(self.selected) else {
                crate::config_editor::empty_card(ui, 120., |ui| {
                    ui.label(l.empty);
                });
                return;
            };
            let wide = registry.is_some() && ui.available_width() >= 680.;
            let draw_form = |ui: &mut Ui,
                             s: &mut CustomSingularity,
                             visible_icons: &mut Vec<(String, String)>,
                             lang_locale: &mut String| {
                ScrollArea::vertical()
                    .id_salt("singularity_editor")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (pr, _) = ui.allocate_exact_size(Vec2::splat(64.), Sense::hover());
                            paint_singularity(
                                ui.painter(),
                                pr,
                                s.color_outer,
                                s.color_inner,
                                layers,
                            );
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
                            if ui
                                .add_enabled(
                                    !s.ingredient.is_empty() && !s.ingredient.starts_with('#'),
                                    mc_button(l.auto_color),
                                )
                                .clicked()
                            {
                                let src = registry
                                    .and_then(|r| {
                                        r.entries
                                            .iter()
                                            .find(|e| e.id == s.ingredient)
                                            .map(|e| e.source.to_string())
                                    })
                                    .unwrap_or_default();
                                if let Some((_, Some(icon))) = assets
                                    .icons(vec![(s.ingredient.clone(), src)])
                                    .into_iter()
                                    .next()
                                    && let Some((outer, inner)) = sample_icon_colors(&icon.rgba)
                                {
                                    s.color_outer = outer;
                                    s.color_inner = inner;
                                }
                            }
                        });

                        ui.add_space(6.);
                        ui.label(l.ingredient);
                        ui.horizontal(|ui| {
                            let (slot, _) =
                                ui.allocate_exact_size(Vec2::splat(32.), Sense::hover());
                            crate::ui::mc_theme::mc_slot(ui.painter(), slot, false, false);
                            if !s.ingredient.is_empty() && !s.ingredient.starts_with('#') {
                                visible_icons.push((s.ingredient.clone(), String::new()));
                                if let Some(Some(tex)) = view.textures.get(&s.ingredient) {
                                    ui.painter().image(
                                        tex.id(),
                                        slot.shrink(3.),
                                        UV,
                                        Color32::WHITE,
                                    );
                                }
                            }
                            ui.add(
                                TextEdit::singleline(&mut s.ingredient)
                                    .hint_text("#c:storage_blocks/steel")
                                    .desired_width(260.),
                            );
                        });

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
                        ui.horizontal(|ui| {
                            ui.label(l.name);
                            if ui
                                .add_enabled(!s.ingredient.is_empty(), mc_button(l.auto_name))
                                .clicked()
                            {
                                let (en, ru) = registry
                                    .and_then(|r| r.entries.iter().find(|e| e.id == s.ingredient))
                                    .map(|e| {
                                        suggest_names(
                                            &s.ingredient,
                                            e.names.display(false),
                                            e.names.display(true),
                                        )
                                    })
                                    .unwrap_or_else(|| suggest_names(&s.ingredient, None, None));
                                if let Some(v) = en {
                                    s.names.insert("en_us".into(), v);
                                }
                                if let Some(v) = ru {
                                    s.names.insert("ru_ru".into(), v);
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            for loc in ["ru_ru", "en_us"] {
                                choice(ui, lang_locale, loc.to_owned(), loc);
                            }
                        });
                        let name_val = s.names.entry(lang_locale.clone()).or_default();
                        ui.add(TextEdit::singleline(name_val).desired_width(300.));

                        if let Err(field) = s.validate() {
                            ui.add_space(6.);
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!("{}: {field}", l.invalid),
                            );
                        }
                    });
            };
            let draw_picker = |ui: &mut Ui,
                               reg: &Registry,
                               s: &mut CustomSingularity,
                               visible_icons: &mut Vec<(String, String)>,
                               picker_h: f32| {
                let selection = ItemPickerWidget {
                    id: "singularity_item_picker",
                    registry: reg,
                    files,
                    textures: &view.textures,
                    height: picker_h,
                    tags: true,
                    enabled: writable,
                    selected: Some(s.ingredient.as_str()),
                }
                .show(ui, t);
                let picked = selection.picked.map(|entry| {
                    (
                        entry.id.clone(),
                        entry.source.to_string(),
                        entry.names.display(false).map(str::to_owned),
                        entry.names.display(true).map(str::to_owned),
                    )
                });
                for entry in selection.visible {
                    visible_icons.push((entry.id.clone(), entry.source.to_string()));
                }
                if let Some((id, src, en_name, ru_name)) = picked {
                    s.ingredient = id.clone();
                    if s.id.is_empty()
                        || (s.id.starts_with("custom_") && s.id.ends_with("_singularity"))
                    {
                        s.id = suggest_slug(&id);
                    }
                    if s.mod_condition.is_empty()
                        && !id.starts_with('#')
                        && let Some((ns, _)) = id.split_once(':')
                        && ns != "minecraft"
                    {
                        s.mod_condition = ns.to_owned();
                    }
                    let (en, ru) = suggest_names(&id, en_name.as_deref(), ru_name.as_deref());
                    if s.names.get("en_us").is_none_or(|v| v.trim().is_empty())
                        && let Some(v) = en
                    {
                        s.names.insert("en_us".into(), v);
                    }
                    if s.names.get("ru_ru").is_none_or(|v| v.trim().is_empty())
                        && let Some(v) = ru
                    {
                        s.names.insert("ru_ru".into(), v);
                    }
                    if !id.starts_with('#')
                        && let Some((_, Some(icon))) =
                            assets.icons(vec![(id, src)]).into_iter().next()
                        && let Some((outer, inner)) = sample_icon_colors(&icon.rgba)
                    {
                        s.color_outer = outer;
                        s.color_inner = inner;
                    }
                }
            };
            if wide && let Some(reg) = registry {
                let h = (ui.available_height() - 12.).max(280.);
                ui.columns(2, |cols| {
                    draw_form(&mut cols[0], s, &mut visible_icons, &mut self.lang_locale);
                    draw_picker(&mut cols[1], reg, s, &mut visible_icons, h);
                });
            } else {
                draw_form(ui, s, &mut visible_icons, &mut self.lang_locale);
                if let Some(reg) = registry {
                    ui.separator();
                    draw_picker(ui, reg, s, &mut visible_icons, 240.);
                }
            }
        });

        view.load_icons(ui.ctx(), assets, visible_icons);
        back
    }
}
