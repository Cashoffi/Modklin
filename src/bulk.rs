use crate::{
    Project, Text,
    prism::{Action, Edit},
};
use eframe::egui::*;
use std::collections::HashSet;

#[derive(Default)]
pub struct Bar {
    last_count: usize,
    confirming: bool,
}

const RED: Color32 = Color32::from_rgb(224, 93, 93);
const FG: Color32 = Color32::from_gray(236);

impl Bar {
    pub fn cancel_confirmation(&mut self) {
        self.confirming = false;
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        anchor: Pos2,
        text: &Text,
        project: &Project,
        checked: &mut HashSet<String>,
        can_edit: bool,
    ) -> Option<Edit> {
        let id = Id::new("bulk_actions");
        let visible = !checked.is_empty();
        let opacity = ctx.animate_bool_with_time(id.with("visible"), visible, 0.16);
        if opacity <= 0. {
            return None;
        }
        if visible {
            self.last_count = checked.len();
        }
        let count = format!("{}: {}", text.selected, self.last_count);
        let editable = project.prism_game.is_some()
            && project
                .files
                .iter()
                .filter(|f| checked.contains(&f.path))
                .all(|f| f.editable);
        let mut action = None;
        Area::new(id)
            .movable(false)
            .fade_in(false)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(anchor + vec2(0., (1. - opacity) * 6.))
            .default_size(vec2(410., 44.))
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                if !visible || self.confirming {
                    ui.disable();
                }
                Frame::new()
                    .fill(Color32::from_gray(37))
                    .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(26)))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(12, 6))
                    .shadow(epaint::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(115),
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.spacing_mut().interact_size.y = 30.;
                        ui.horizontal(|ui| {
                            ui.add(Label::new(RichText::new(&count).size(13.).color(FG)).extend());
                            ui.add_space(8.);
                            for (label, cmd) in [
                                (text.enable, Action::SetEnabled(true)),
                                (text.disable, Action::SetEnabled(false)),
                                (text.delete, Action::Delete),
                            ] {
                                let button = bulk_button(
                                    ui,
                                    label,
                                    cmd == Action::Delete,
                                    editable && can_edit,
                                );
                                if !editable {
                                    button.on_disabled_hover_text(text.read_only);
                                } else if button.clicked() {
                                    if cmd == Action::Delete {
                                        self.confirming = true;
                                    } else {
                                        action = Some(cmd);
                                    }
                                }
                            }
                            let (r, close) =
                                ui.allocate_exact_size(Vec2::splat(30.), Sense::click());
                            close.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, text.clear_selection)
                            });
                            let color = if close.hovered() || close.has_focus() {
                                FG
                            } else {
                                Color32::from_rgb(142, 142, 147)
                            };
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                "×",
                                FontId::proportional(16.),
                                color,
                            );
                            if close.on_hover_text(text.clear_selection).clicked() {
                                checked.clear();
                            }
                        });
                    });
            });
        if self.confirming {
            let modal = Modal::new(id.with("delete")).show(ctx, |ui| {
                ui.set_width(380.);
                ui.heading(&count);
                ui.label(text.delete_hint);
                ScrollArea::vertical().max_height(150.).show(ui, |ui| {
                    for file in &project.files {
                        if checked.contains(&file.path) {
                            ui.label(&file.path);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(text.cancel).clicked() {
                        self.confirming = false;
                    }
                    if ui
                        .add_enabled(
                            can_edit && editable,
                            Button::new(RichText::new(text.delete).color(RED)),
                        )
                        .clicked()
                    {
                        self.confirming = false;
                        action = Some(Action::Delete);
                    }
                });
            });
            if modal.should_close() {
                self.confirming = false;
            }
        }
        action.map(|action| Edit {
            action,
            paths: checked.iter().cloned().collect(),
        })
    }
}

fn bulk_button(ui: &mut Ui, label: &str, danger: bool, enabled: bool) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(10., 0.);
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        let hover = if danger {
            Color32::from_rgba_unmultiplied(224, 93, 93, 31)
        } else {
            Color32::from_white_alpha(20)
        };
        widgets.hovered.weak_bg_fill = hover;
        widgets.active.weak_bg_fill = hover;
        ui.add_enabled(
            enabled,
            Button::new(
                RichText::new(label)
                    .size(13.)
                    .color(if danger { RED } else { FG }),
            )
            .min_size(vec2(0., 30.))
            .corner_radius(6)
            .stroke(Stroke::NONE)
            .wrap_mode(TextWrapMode::Extend),
        )
    })
    .inner
}
