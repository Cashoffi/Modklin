use crate::{
    design,
    locale::Text,
    loot_tables::{self, SaveMode},
    patchouli::{
        self, BookCategory, BookColor, BookEntry, BookLang, BookPage, PageKind, PatchouliBook,
    },
    project::Project,
    recipe_assets::{Icon, Source},
    recipe_view::item_pick_row,
    registry::{self, Kind as ResourceKind, Registry},
    starter_kit::{self, StarterItem},
};
use eframe::egui::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Icons = Vec<(String, Option<Icon>)>;

pub enum Action {
    Close,
    EnsureRegistry,
    Saved,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Selection {
    #[default]
    BookSettings,
    Category(usize),
    Entry(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickTarget {
    CategoryIcon(usize),
    EntryIcon(usize),
    PageRecipe(usize, usize),
}

#[derive(Default)]
pub struct PatchouliView {
    loaded_root: Option<PathBuf>,
    books: Vec<PatchouliBook>,
    active_book: usize,
    lang: BookLang,
    selection: Selection,
    pick_target: Option<PickTarget>,
    new_book_name: String,
    item_query: String,
    sort_draft: String,
    show_json: bool,
    kit_added: bool,
    dirty: bool,
    status: Option<(String, bool)>,
    textures: HashMap<String, Option<TextureHandle>>,
    icons: Option<Receiver<Icons>>,
}

impl PatchouliView {
    pub fn invalidate(&mut self) {
        self.loaded_root = None;
        self.dirty = false;
        self.status = None;
    }

    fn ensure_loaded(&mut self, root: &PathBuf) {
        if self.loaded_root.as_ref() == Some(root) {
            return;
        }
        match patchouli::load_all(root) {
            Ok(books) => {
                self.books = books;
                self.status = None;
            }
            Err(err) => {
                self.books.clear();
                self.status = Some((err.to_string(), true));
            }
        }
        self.active_book = 0;
        self.selection = Selection::BookSettings;
        self.pick_target = None;
        self.sort_draft.clear();
        self.kit_added = false;
        self.loaded_root = Some(root.clone());
        self.dirty = false;
    }

    fn poll_icons(&mut self, ctx: &Context) {
        if let Some(receiver) = &self.icons {
            match receiver.try_recv() {
                Ok(icons) => {
                    self.icons = None;
                    for (id, icon) in icons {
                        let tex = icon.map(|img| {
                            ctx.load_texture(
                                format!("pb_icon:{id}"),
                                ColorImage::from_rgba_unmultiplied(
                                    [img.width, img.height],
                                    &img.rgba,
                                ),
                                TextureOptions::NEAREST,
                            )
                        });
                        self.textures.insert(id, tex);
                    }
                }
                Err(TryRecvError::Disconnected) => self.icons = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn load_icons(&mut self, ctx: &Context, assets: &Source, visible: Vec<(String, String)>) {
        if self.icons.is_some() {
            return;
        }
        let mut seen = HashSet::new();
        let requests: Vec<_> = visible
            .into_iter()
            .filter(|(id, _)| !self.textures.contains_key(id) && seen.insert(id.clone()))
            .take(40)
            .collect();
        if requests.is_empty() {
            return;
        }
        let assets = assets.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        self.icons = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(assets.icons(requests));
            ctx.request_repaint();
        });
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
    ) -> Option<Action> {
        self.poll_icons(ctx);
        let root = project
            .prism_game
            .as_ref()
            .unwrap_or(&project.source)
            .clone();
        self.ensure_loaded(&root);

        let mut action = None;
        if registry.is_none() && !busy_registry {
            action = action.or(Some(Action::EnsureRegistry));
        }

        let assets = Source {
            game: root.clone(),
            asset_sources: registry
                .map(|index| index.asset_sources.clone())
                .unwrap_or_default(),
            client: registry::client_jar(
                project
                    .prism_game
                    .as_ref()
                    .map(|_| project.source.as_path()),
                project.minecraft.as_deref(),
            ),
        };
        let mode = loot_tables::save_mode(project);
        let mc_version = project.minecraft.as_deref().unwrap_or("1.21.1");

        let area = ctx.content_rect();
        let width = (area.width() - 48.).min(2160.);
        let height = (area.height() - 48.).min(1260.);
        let frame = Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10);
        let modal_id = Id::new("patchouli_modal");
        let modal_area = Modal::default_area(modal_id).order(Order::Middle);

        let mut visible_items = Vec::new();
        let response = Modal::new(modal_id)
            .area(modal_area)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((width - 32.).max(320.));

                ui.horizontal(|ui| {
                    ui.strong(RichText::new(t.pb_title).size(16.));
                });
                ui.separator();

                if self.books.is_empty() {
                    self.show_empty_state(ui, t);
                } else {
                    let footer_reserve = 56.;
                    let body_height = (height - footer_reserve - 44.).max(200.);
                    ui.scope(|ui| {
                        ui.set_min_height(body_height);
                        ui.set_max_height(body_height);
                        let wide = ui.available_width() >= 860.;
                        if wide {
                            let avail = ui.available_width();
                            let left_w = (avail * 0.21).clamp(220., 330.);
                            let right_w = (avail * 0.24).clamp(240., 400.);
                            let center_w = (avail - left_w - right_w - 24.).max(300.);
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, body_height),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(left_w);
                                        self.show_left_tree(ui, t, &mut visible_items, body_height);
                                    },
                                );
                                ui.separator();
                                ui.allocate_ui_with_layout(
                                    vec2(center_w, body_height),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(center_w);
                                        self.show_center_editor(
                                            ui,
                                            t,
                                            &root,
                                            mode,
                                            mc_version,
                                            registry,
                                            &mut visible_items,
                                            body_height,
                                        );
                                    },
                                );
                                ui.separator();
                                ui.allocate_ui_with_layout(
                                    vec2(right_w, body_height),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(right_w);
                                        self.show_item_picker(
                                            ui,
                                            t,
                                            project,
                                            registry,
                                            busy_registry,
                                            &mut visible_items,
                                            body_height,
                                        );
                                    },
                                );
                            });
                        } else {
                            ScrollArea::vertical()
                                .id_salt("pb_narrow_scroll")
                                .max_height(body_height)
                                .show(ui, |ui| {
                                    self.show_left_tree(ui, t, &mut visible_items, 200.);
                                    ui.add_space(8.);
                                    ui.separator();
                                    ui.add_space(6.);
                                    self.show_center_editor(
                                        ui,
                                        t,
                                        &root,
                                        mode,
                                        mc_version,
                                        registry,
                                        &mut visible_items,
                                        320.,
                                    );
                                    ui.add_space(8.);
                                    ui.separator();
                                    ui.add_space(6.);
                                    self.show_item_picker(
                                        ui,
                                        t,
                                        project,
                                        registry,
                                        busy_registry,
                                        &mut visible_items,
                                        240.,
                                    );
                                });
                        }
                    });
                }

                ui.add_space(8.);
                ui.separator();
                ui.add_space(6.);

                ui.horizontal(|ui| {
                    if let Some((msg, is_err)) = &self.status {
                        if *is_err {
                            ui.colored_label(ui.visuals().error_fg_color, msg);
                        } else {
                            ui.weak(msg);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let save_btn = if self.dirty {
                            Button::new(RichText::new(t.lt_save).color(Color32::from_gray(20)))
                                .fill(design::ACCENT)
                        } else {
                            Button::new(t.lt_save)
                        };
                        if ui.add_enabled(self.dirty, save_btn).clicked() {
                            match patchouli::save_all(&root, &self.books) {
                                Ok(()) => {
                                    self.dirty = false;
                                    self.status = Some((t.pb_saved.to_string(), false));
                                    action = Some(Action::Saved);
                                }
                                Err(err) => {
                                    self.status = Some((err.to_string(), true));
                                }
                            }
                        }
                        if ui.button(t.config_close).clicked() {
                            action = Some(Action::Close);
                        }
                    });
                });
            });

        self.load_icons(ctx, &assets, visible_items);

        if response.should_close() {
            action = Some(Action::Close);
        }
        action
    }

    fn show_empty_state(&mut self, ui: &mut Ui, t: &Text) {
        ui.add_space(40.);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("📖").size(24.));
            ui.add_space(6.);
            ui.strong(RichText::new(t.pb_empty_title).size(14.5));
            ui.add_space(4.);
            ui.add(
                Label::new(
                    RichText::new(t.pb_empty_desc)
                        .size(12.)
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
        });
        ui.add_space(18.);
        ui.horizontal(|ui| {
            let btn_w = 140.;
            let edit_w = (ui.available_width() - btn_w - 8.).max(120.);
            ui.add(
                TextEdit::singleline(&mut self.new_book_name)
                    .hint_text(t.pb_book_name_hint)
                    .desired_width(edit_w),
            );
            let can_create = !self.new_book_name.trim().is_empty();
            if ui
                .add_enabled(
                    can_create,
                    Button::new(t.pb_create_book).min_size(vec2(btn_w, 28.)),
                )
                .clicked()
            {
                self.create_book();
            }
        });
        ui.add_space(60.);
    }

    fn create_book(&mut self) {
        let name = self.new_book_name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let base_id = patchouli::sanitize_id(&name);
        let mut id = base_id.clone();
        let mut suffix = 2usize;
        while self.books.iter().any(|b| b.id == id) {
            id = format!("{base_id}_{suffix}");
            suffix += 1;
        }
        self.books.push(PatchouliBook::new(id, name));
        self.active_book = self.books.len() - 1;
        self.selection = Selection::BookSettings;
        self.pick_target = None;
        self.new_book_name.clear();
        self.kit_added = false;
        self.dirty = true;
    }

    fn add_category(&mut self, t: &Text) {
        let Some(book) = self.books.get_mut(self.active_book) else {
            return;
        };
        let lang = book.lang_mut(self.lang);
        let mut idx = lang.categories.len() + 1;
        let mut id = format!("category_{idx}");
        while lang.categories.iter().any(|c| c.id == id) {
            idx += 1;
            id = format!("category_{idx}");
        }
        let sortnum = lang.categories.len() as i32;
        lang.categories.push(BookCategory {
            id,
            name: t.pb_new_category.to_string(),
            description: String::new(),
            icon: "minecraft:book".to_string(),
            sortnum,
            extra: Default::default(),
        });
        let new_idx = lang.categories.len() - 1;
        self.selection = Selection::Category(new_idx);
        self.pick_target = Some(PickTarget::CategoryIcon(new_idx));
        self.sort_draft.clear();
        self.dirty = true;
    }

    fn add_entry(&mut self, cat_idx: usize, t: &Text) {
        let Some(book) = self.books.get_mut(self.active_book) else {
            return;
        };
        let lang = book.lang_mut(self.lang);
        let Some(cat) = lang.categories.get(cat_idx) else {
            return;
        };
        let cat_ref = format!("patchouli:{}", cat.id);
        let mut idx = lang.entries.len() + 1;
        let mut id = format!("entry_{idx}");
        while lang.entries.iter().any(|e| e.id == id) {
            idx += 1;
            id = format!("entry_{idx}");
        }
        let sortnum = lang.entries.len() as i32;
        lang.entries.push(BookEntry {
            id,
            name: t.pb_new_entry.to_string(),
            category: cat_ref,
            icon: "minecraft:paper".to_string(),
            sortnum,
            pages: vec![BookPage::default()],
            extra: Default::default(),
        });
        let new_idx = lang.entries.len() - 1;
        self.selection = Selection::Entry(new_idx);
        self.pick_target = Some(PickTarget::EntryIcon(new_idx));
        self.sort_draft.clear();
        self.dirty = true;
    }

    fn show_left_tree(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        visible_items: &mut Vec<(String, String)>,
        max_height: f32,
    ) {
        if self.active_book >= self.books.len() {
            self.active_book = 0;
        }
        let cur_book_name = self.books[self.active_book].name.clone();
        ComboBox::from_id_salt("pb_book_select")
            .width(ui.available_width())
            .selected_text(cur_book_name)
            .show_ui(ui, |ui| {
                for (idx, b) in self.books.iter().enumerate() {
                    if ui
                        .selectable_label(self.active_book == idx, &b.name)
                        .clicked()
                    {
                        self.active_book = idx;
                        self.selection = Selection::BookSettings;
                        self.pick_target = None;
                        self.kit_added = false;
                    }
                }
            });
        ui.add_space(4.);

        ComboBox::from_id_salt("pb_lang_select")
            .width(ui.available_width())
            .selected_text(lang_label(t, self.lang))
            .show_ui(ui, |ui| {
                for l in BookLang::ALL {
                    if ui
                        .selectable_label(self.lang == l, lang_label(t, l))
                        .clicked()
                    {
                        self.lang = l;
                        self.selection = Selection::BookSettings;
                        self.pick_target = None;
                    }
                }
            });
        ui.add_space(8.);

        let bottom_reserve = 72.;
        let tree_h = (max_height - bottom_reserve - 68.).max(80.);
        let mut add_entry_for_cat: Option<usize> = None;

        ScrollArea::vertical()
            .id_salt("pb_tree_scroll")
            .max_height(tree_h)
            .show(ui, |ui| {
                let settings_active = self.selection == Selection::BookSettings;
                let settings_btn =
                    Button::new(RichText::new(format!("⚙ {}", t.pb_book_settings)).size(12.5))
                        .fill(if settings_active {
                            ui.visuals().faint_bg_color
                        } else {
                            Color32::TRANSPARENT
                        })
                        .min_size(vec2(ui.available_width(), 28.));
                if ui.add(settings_btn).clicked() {
                    self.selection = Selection::BookSettings;
                    self.pick_target = None;
                }
                ui.add_space(4.);

                let (cats, entries) = {
                    let book = &self.books[self.active_book];
                    if let Some(content) = book.lang(self.lang) {
                        (content.categories.clone(), content.entries.clone())
                    } else {
                        (Vec::new(), Vec::new())
                    }
                };

                for (c_idx, cat) in cats.iter().enumerate() {
                    visible_items.push((cat.icon.clone(), "minecraft".into()));
                    let cat_active = self.selection == Selection::Category(c_idx);
                    Frame::new()
                        .fill(if cat_active {
                            ui.visuals().faint_bg_color
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let tex = self.textures.get(&cat.icon).and_then(Option::as_ref);
                                mini_icon(ui, tex, 18.);
                                let label_w = (ui.available_width() - 28.).max(40.);
                                let resp = ui.add_sized(
                                    vec2(label_w, 20.),
                                    Button::new(RichText::new(&cat.name).size(12.5))
                                        .fill(Color32::TRANSPARENT),
                                );
                                if resp.clicked() {
                                    self.selection = Selection::Category(c_idx);
                                    self.pick_target = Some(PickTarget::CategoryIcon(c_idx));
                                    self.sort_draft.clear();
                                }
                                if ui.small_button("+").clicked() {
                                    add_entry_for_cat = Some(c_idx);
                                }
                            });
                        });

                    for (e_idx, entry) in entries.iter().enumerate() {
                        let matches_cat = entry.category == cat.id
                            || entry.category == format!("patchouli:{}", cat.id);
                        if !matches_cat {
                            continue;
                        }
                        visible_items.push((entry.icon.clone(), "minecraft".into()));
                        let entry_active = self.selection == Selection::Entry(e_idx);
                        ui.horizontal(|ui| {
                            ui.add_space(16.);
                            let tex = self.textures.get(&entry.icon).and_then(Option::as_ref);
                            mini_icon(ui, tex, 16.);
                            let btn = Button::new(RichText::new(&entry.name).size(12.))
                                .fill(if entry_active {
                                    ui.visuals().faint_bg_color
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .min_size(vec2((ui.available_width() - 4.).max(40.), 22.));
                            if ui.add(btn).clicked() {
                                self.selection = Selection::Entry(e_idx);
                                self.pick_target = Some(PickTarget::EntryIcon(e_idx));
                                self.sort_draft.clear();
                            }
                        });
                    }
                }
            });

        if let Some(c_idx) = add_entry_for_cat {
            self.add_entry(c_idx, t);
        }

        ui.add_space(6.);
        if ui.button(t.pb_add_category).clicked() {
            self.add_category(t);
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            let edit_w = (ui.available_width() - 32.).max(60.);
            ui.add(
                TextEdit::singleline(&mut self.new_book_name)
                    .hint_text(t.pb_more_book_hint)
                    .desired_width(edit_w),
            );
            let can_create = !self.new_book_name.trim().is_empty();
            if ui.add_enabled(can_create, Button::new("+")).clicked() {
                self.create_book();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn show_center_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        root: &Path,
        mode: SaveMode,
        mc_version: &str,
        registry: Option<&Registry>,
        visible_items: &mut Vec<(String, String)>,
        max_height: f32,
    ) {
        ScrollArea::vertical()
            .id_salt("pb_center_scroll")
            .max_height(max_height)
            .show(ui, |ui| match self.selection {
                Selection::BookSettings => {
                    self.show_book_settings(ui, t, root, mode, mc_version);
                }
                Selection::Category(c_idx) => {
                    self.show_category_editor(ui, t, c_idx, registry, visible_items);
                }
                Selection::Entry(e_idx) => {
                    self.show_entry_editor(ui, t, e_idx, registry, visible_items);
                }
            });
    }

    fn show_book_settings(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        root: &Path,
        mode: SaveMode,
        mc_version: &str,
    ) {
        let mut delete_book = false;
        let book = &mut self.books[self.active_book];

        ui.weak(RichText::new(t.pb_name).size(11.5));
        if ui
            .add(TextEdit::singleline(&mut book.name).desired_width(ui.available_width()))
            .changed()
        {
            self.dirty = true;
        }
        ui.add_space(8.);

        ui.weak(RichText::new(t.pb_subtitle).size(11.5));
        if ui
            .add(TextEdit::singleline(&mut book.subtitle).desired_width(ui.available_width()))
            .changed()
        {
            self.dirty = true;
        }
        ui.add_space(8.);

        ui.weak(RichText::new(t.pb_landing_text).size(11.5));
        if ui
            .add(
                TextEdit::multiline(&mut book.landing_text)
                    .desired_rows(4)
                    .desired_width(ui.available_width()),
            )
            .changed()
        {
            self.dirty = true;
        }
        ui.add_space(4.);
        ui.add(
            Label::new(
                RichText::new(t.pb_markup_hint)
                    .size(11.)
                    .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );
        ui.add_space(10.);

        ui.weak(RichText::new(t.pb_book_color).size(11.5));
        ComboBox::from_id_salt("pb_book_color")
            .width(ui.available_width())
            .selected_text(color_label(t, book.color))
            .show_ui(ui, |ui| {
                for c in BookColor::ALL {
                    if ui
                        .selectable_value(&mut book.color, c, color_label(t, c))
                        .changed()
                    {
                        self.dirty = true;
                    }
                }
            });
        ui.add_space(10.);

        ui.horizontal(|ui| {
            ui.label(RichText::new(t.pb_show_progress).size(12.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.checkbox(&mut book.show_progress, "").changed() {
                    self.dirty = true;
                }
            });
        });
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.label(RichText::new(t.pb_pause_game).size(12.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.checkbox(&mut book.pause_game, "").changed() {
                    self.dirty = true;
                }
            });
        });
        ui.add_space(12.);

        let book_id = book.id.clone();
        let json_preview =
            serde_json::to_string_pretty(&book.book_json_value()).unwrap_or_default();

        // How player gets the book card
        Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(8)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong(RichText::new(t.pb_how_to_get).size(12.5));
                ui.add_space(4.);
                let cmd = patchouli::give_command(&book_id, mc_version);
                ui.add(
                    Label::new(
                        RichText::new(format!("{}: {cmd}", t.pb_test_cmd))
                            .size(11.5)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
                ui.add_space(6.);
                let label = if self.kit_added {
                    t.pb_added_to_kit
                } else {
                    t.pb_give_on_join
                };
                if ui
                    .add_sized(vec2(ui.available_width(), 26.), Button::new(label))
                    .clicked()
                    && !self.kit_added
                    && let Ok(mut kit) = starter_kit::load(root, mode)
                {
                    let item_id = patchouli::starter_item_id(&book_id, mc_version);
                    if !kit.items.iter().any(|i| i.id == item_id) {
                        kit.items.push(StarterItem {
                            id: item_id,
                            count: 1,
                        });
                    }
                    if starter_kit::save(root, mode, mc_version, &kit).is_ok() {
                        self.kit_added = true;
                    }
                }
                if mode == SaveMode::Datapack {
                    ui.add_space(4.);
                    ui.colored_label(ui.visuals().warn_fg_color, t.lt_no_datapack_mod);
                }
            });
        ui.add_space(10.);

        let toggle_txt = if self.show_json {
            format!("▼ {}", t.pb_full_json)
        } else {
            format!("▶ {}", t.pb_full_json)
        };
        if ui
            .add(Button::new(toggle_txt).fill(Color32::TRANSPARENT))
            .clicked()
        {
            self.show_json = !self.show_json;
        }
        if self.show_json {
            ui.add_space(4.);
            let mut preview = json_preview;
            ui.add(
                TextEdit::multiline(&mut preview)
                    .code_editor()
                    .desired_width(ui.available_width())
                    .desired_rows(6),
            );
        }

        ui.add_space(10.);
        if ui
            .button(
                RichText::new(format!("🗑 {}", t.pb_delete_book)).color(ui.visuals().error_fg_color),
            )
            .clicked()
        {
            delete_book = true;
        }

        if delete_book {
            self.books.remove(self.active_book);
            self.active_book = 0;
            self.selection = Selection::BookSettings;
            self.pick_target = None;
            self.dirty = true;
        }
    }

    fn show_category_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        c_idx: usize,
        registry: Option<&Registry>,
        visible_items: &mut Vec<(String, String)>,
    ) {
        let mut add_entry = false;
        let mut delete_cat = false;

        {
            let book = &mut self.books[self.active_book];
            let lang = book.lang_mut(self.lang);
            let Some(cat) = lang.categories.get_mut(c_idx) else {
                self.selection = Selection::BookSettings;
                return;
            };

            ui.weak(RichText::new(t.pb_name).size(11.5));
            if ui
                .add(TextEdit::singleline(&mut cat.name).desired_width(ui.available_width()))
                .changed()
            {
                self.dirty = true;
            }
            ui.add_space(8.);

            ui.weak(RichText::new(t.pb_description).size(11.5));
            if ui
                .add(
                    TextEdit::multiline(&mut cat.description)
                        .desired_rows(4)
                        .desired_width(ui.available_width()),
                )
                .changed()
            {
                self.dirty = true;
            }
            ui.add_space(8.);

            ui.weak(RichText::new(t.pb_icon).size(11.5));
            visible_items.push((cat.icon.clone(), "minecraft".into()));
            let focused = self.pick_target == Some(PickTarget::CategoryIcon(c_idx));
            if icon_picker_slot(ui, t, &cat.icon, registry, &self.textures, focused).clicked() {
                self.pick_target = Some(PickTarget::CategoryIcon(c_idx));
            }
            ui.add_space(8.);

            ui.weak(RichText::new(t.pb_sortnum).size(11.5));
            if self.sort_draft.is_empty() {
                self.sort_draft = cat.sortnum.to_string();
            }
            let resp = ui.add(TextEdit::singleline(&mut self.sort_draft).desired_width(72.));
            if resp.changed()
                && let Ok(parsed) = self.sort_draft.trim().parse::<i32>()
            {
                cat.sortnum = parsed;
                self.dirty = true;
            }
            ui.add_space(12.);

            ui.horizontal(|ui| {
                if ui.button(t.pb_add_entry).clicked() {
                    add_entry = true;
                }
                if ui
                    .button(
                        RichText::new(format!("🗑 {}", t.pb_delete_category))
                            .color(ui.visuals().error_fg_color),
                    )
                    .clicked()
                {
                    delete_cat = true;
                }
            });
        }

        if add_entry {
            self.add_entry(c_idx, t);
        } else if delete_cat {
            let book = &mut self.books[self.active_book];
            let lang = book.lang_mut(self.lang);
            let cat_id = lang.categories[c_idx].id.clone();
            lang.categories.remove(c_idx);
            lang.entries
                .retain(|e| e.category != cat_id && e.category != format!("patchouli:{cat_id}"));
            self.selection = Selection::BookSettings;
            self.pick_target = None;
            self.dirty = true;
        }
    }

    fn show_entry_editor(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        e_idx: usize,
        registry: Option<&Registry>,
        visible_items: &mut Vec<(String, String)>,
    ) {
        let mut delete_entry = false;

        {
            let book = &mut self.books[self.active_book];
            let lang = book.lang_mut(self.lang);
            let Some(entry) = lang.entries.get_mut(e_idx) else {
                self.selection = Selection::BookSettings;
                return;
            };

            ui.weak(RichText::new(t.pb_name).size(11.5));
            if ui
                .add(TextEdit::singleline(&mut entry.name).desired_width(ui.available_width()))
                .changed()
            {
                self.dirty = true;
            }
            ui.add_space(8.);

            ui.weak(RichText::new(t.pb_icon).size(11.5));
            visible_items.push((entry.icon.clone(), "minecraft".into()));
            let focused = self.pick_target == Some(PickTarget::EntryIcon(e_idx));
            if icon_picker_slot(ui, t, &entry.icon, registry, &self.textures, focused).clicked() {
                self.pick_target = Some(PickTarget::EntryIcon(e_idx));
            }
            ui.add_space(8.);

            ui.weak(RichText::new(t.pb_sortnum).size(11.5));
            if self.sort_draft.is_empty() {
                self.sort_draft = entry.sortnum.to_string();
            }
            let resp = ui.add(TextEdit::singleline(&mut self.sort_draft).desired_width(72.));
            if resp.changed()
                && let Ok(parsed) = self.sort_draft.trim().parse::<i32>()
            {
                entry.sortnum = parsed;
                self.dirty = true;
            }
            ui.add_space(12.);

            ui.horizontal(|ui| {
                ui.strong(RichText::new(t.pb_pages).size(12.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t.pb_add_page).clicked() {
                        entry.pages.push(BookPage::default());
                        self.dirty = true;
                    }
                });
            });
            ui.add_space(6.);

            let mut remove_page = None;
            for (p_idx, page) in entry.pages.iter_mut().enumerate() {
                Frame::new()
                    .fill(ui.visuals().faint_bg_color)
                    .corner_radius(6)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.weak(format!("#{}", p_idx + 1));
                            ComboBox::from_id_salt(("pb_page_type", e_idx, p_idx))
                                .selected_text(page_kind_label(t, page.kind))
                                .show_ui(ui, |ui| {
                                    for kind in PageKind::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut page.kind,
                                                kind,
                                                page_kind_label(t, kind),
                                            )
                                            .changed()
                                        {
                                            self.dirty = true;
                                        }
                                    }
                                });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("×").clicked() {
                                    remove_page = Some(p_idx);
                                }
                            });
                        });
                        ui.add_space(4.);

                        if page.kind != PageKind::Empty {
                            ui.weak(RichText::new(t.pb_page_title).size(11.));
                            if ui
                                .add(
                                    TextEdit::singleline(&mut page.title)
                                        .desired_width(ui.available_width()),
                                )
                                .changed()
                            {
                                self.dirty = true;
                            }
                            ui.add_space(4.);
                        }

                        match page.kind {
                            PageKind::Text => {
                                ui.weak(RichText::new(t.pb_page_text).size(11.));
                                if ui
                                    .add(
                                        TextEdit::multiline(&mut page.text)
                                            .desired_rows(4)
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                            }
                            PageKind::Crafting | PageKind::Smelting => {
                                ui.weak(RichText::new(t.pb_page_recipe).size(11.));
                                let r_resp = ui.add(
                                    TextEdit::singleline(&mut page.recipe)
                                        .desired_width(ui.available_width()),
                                );
                                if r_resp.changed() {
                                    self.dirty = true;
                                }
                                if r_resp.gained_focus() {
                                    self.pick_target = Some(PickTarget::PageRecipe(e_idx, p_idx));
                                }
                                ui.add_space(4.);
                                ui.weak(RichText::new(t.pb_page_text).size(11.));
                                if ui
                                    .add(
                                        TextEdit::multiline(&mut page.text)
                                            .desired_rows(2)
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                            }
                            PageKind::Image => {
                                ui.weak(RichText::new(t.pb_page_images).size(11.));
                                if ui
                                    .add(
                                        TextEdit::multiline(&mut page.image)
                                            .desired_rows(2)
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                                ui.add_space(4.);
                                ui.weak(RichText::new(t.pb_page_text).size(11.));
                                if ui
                                    .add(
                                        TextEdit::multiline(&mut page.text)
                                            .desired_rows(2)
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                            }
                            PageKind::Entity => {
                                ui.weak(RichText::new(t.pb_page_entity_id).size(11.));
                                if ui
                                    .add(
                                        TextEdit::singleline(&mut page.entity)
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                                ui.add_space(4.);
                                ui.weak(RichText::new(t.pb_page_text).size(11.));
                                if ui
                                    .add(
                                        TextEdit::multiline(&mut page.text)
                                            .desired_rows(2)
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                            }
                            PageKind::Empty => {}
                        }
                    });
                ui.add_space(6.);
            }
            if let Some(p_idx) = remove_page {
                entry.pages.remove(p_idx);
                self.dirty = true;
            }

            ui.add_space(8.);
            if ui
                .button(
                    RichText::new(format!("🗑 {}", t.pb_delete_entry))
                        .color(ui.visuals().error_fg_color),
                )
                .clicked()
            {
                delete_entry = true;
            }
        }

        if delete_entry {
            let book = &mut self.books[self.active_book];
            let lang = book.lang_mut(self.lang);
            lang.entries.remove(e_idx);
            self.selection = Selection::BookSettings;
            self.pick_target = None;
            self.dirty = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_item_picker(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        project: &Project,
        registry: Option<&Registry>,
        busy_registry: bool,
        visible_items: &mut Vec<(String, String)>,
        max_height: f32,
    ) {
        let Some(registry) = registry else {
            if busy_registry {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(t.registry_local);
                });
            } else {
                ui.weak(t.registry_hint);
            }
            return;
        };

        ui.add(
            TextEdit::singleline(&mut self.item_query)
                .hint_text(t.ip_search_item)
                .desired_width(ui.available_width()),
        );
        ui.add_space(4.);
        ui.add(
            Label::new(
                RichText::new(t.pb_pick_hint)
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );

        let needle = crate::item_names::normalize(&self.item_query);
        let mut ids = HashSet::new();
        let mut matches: Vec<_> = registry
            .entries
            .iter()
            .filter_map(|entry| {
                let allowed = matches!(entry.kind, ResourceKind::Item | ResourceKind::Block);
                if !allowed {
                    return None;
                }
                let score = entry.search_score(&needle)?;
                ids.insert(entry.id.as_str()).then_some((score, entry))
            })
            .collect();
        if !needle.is_empty() {
            matches.sort_unstable_by(|(a, left), (b, right)| {
                (a, !left.id.starts_with("minecraft:"), left.id.as_str()).cmp(&(
                    b,
                    !right.id.starts_with("minecraft:"),
                    right.id.as_str(),
                ))
            });
        }
        if matches.is_empty() {
            ui.weak(t.no_matches);
        }

        let mut picked = None;
        ScrollArea::vertical()
            .id_salt(("pb_picker", &needle))
            .max_height((max_height - 68.).max(80.))
            .show_rows(ui, 48., matches.len(), |ui, range| {
                for index in range {
                    let entry = matches[index].1;
                    visible_items.push((entry.id.clone(), entry.source.to_string()));
                    let icon = self.textures.get(&entry.id).and_then(Option::as_ref);
                    if item_pick_row(ui, t, entry, &project.files, icon, false, 34., 48.).clicked()
                    {
                        picked = Some(entry.id.clone());
                    }
                }
            });

        if let Some(id) = picked
            && let Some(target) = self.pick_target
            && let Some(book) = self.books.get_mut(self.active_book)
        {
            let lang = book.lang_mut(self.lang);
            match target {
                PickTarget::CategoryIcon(c_idx) => {
                    if let Some(cat) = lang.categories.get_mut(c_idx) {
                        cat.icon = id;
                        self.dirty = true;
                    }
                }
                PickTarget::EntryIcon(e_idx) => {
                    if let Some(entry) = lang.entries.get_mut(e_idx) {
                        entry.icon = id;
                        self.dirty = true;
                    }
                }
                PickTarget::PageRecipe(e_idx, p_idx) => {
                    if let Some(entry) = lang.entries.get_mut(e_idx)
                        && let Some(page) = entry.pages.get_mut(p_idx)
                    {
                        page.recipe = id;
                        self.dirty = true;
                    }
                }
            }
        }
    }
}

fn icon_picker_slot(
    ui: &mut Ui,
    t: &Text,
    id: &str,
    registry: Option<&Registry>,
    textures: &HashMap<String, Option<TextureHandle>>,
    focused: bool,
) -> Response {
    let title = registry
        .and_then(|r| {
            r.entries
                .iter()
                .find(|e| e.id == id && e.kind != ResourceKind::Tag)
        })
        .map(|e| e.display_name(t.russian))
        .unwrap_or(id);
    let tex = textures.get(id).and_then(Option::as_ref);

    let frame = Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(if focused {
            Stroke::new(1_f32, design::ACCENT)
        } else {
            Stroke::NONE
        })
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6));
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                mini_icon(ui, tex, 28.);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(12.5));
                    ui.label(
                        RichText::new(id)
                            .size(11.)
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            });
        })
        .response
        .interact(Sense::click())
}

fn mini_icon(ui: &mut Ui, tex: Option<&TextureHandle>, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter_at(rect);
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(rect, 4., ui.visuals().extreme_bg_color);
    }
}

fn lang_label(t: &Text, l: BookLang) -> &str {
    match l {
        BookLang::EnUs => t.pb_lang_default,
        BookLang::RuRu => t.pb_lang_ru,
    }
}

fn color_label(t: &Text, c: BookColor) -> &str {
    match c {
        BookColor::Brown => t.pb_color_brown,
        BookColor::Blue => t.pb_color_blue,
        BookColor::Red => t.pb_color_red,
        BookColor::Green => t.pb_color_green,
        BookColor::Purple => t.pb_color_purple,
        BookColor::Cyan => t.pb_color_cyan,
    }
}

fn page_kind_label(t: &Text, k: PageKind) -> &str {
    match k {
        PageKind::Text => t.pb_page_text,
        PageKind::Crafting => t.pb_page_crafting,
        PageKind::Smelting => t.pb_page_smelting,
        PageKind::Image => t.pb_page_image,
        PageKind::Entity => t.pb_page_entity,
        PageKind::Empty => t.pb_page_empty,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Language;
    use std::fs;
    use std::io;

    #[test]
    fn patchouli_modal_creates_book_category_entry_and_saves_in_both_languages() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("mmc-pack.json"), br#"{"components":[]}"#)?;
        fs::create_dir_all(root.join("minecraft"))?;
        let project = crate::project::open(root.into())?;

        let mut view = PatchouliView::default();
        for language in [Language::Russian, Language::English] {
            let t = language.text();
            for (size, light) in [(vec2(760., 460.), false), (vec2(1380., 840.), true)] {
                let ctx = Context::default();
                design::apply_theme(&ctx, light);
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = view.show(ctx, t, &project, None, false);
                    },
                );
            }
        }

        view.new_book_name = "My Guide".into();
        view.create_book();
        assert_eq!(view.books.len(), 1);
        view.add_category(Language::Russian.text());
        view.add_entry(0, Language::Russian.text());
        let save_root = project.prism_game.as_ref().unwrap_or(&project.source);
        patchouli::save_all(save_root, &view.books)?;
        assert!(
            save_root
                .join("patchouli_books/my_guide/book.json")
                .is_file()
        );
        assert!(
            save_root
                .join("patchouli_books/my_guide/en_us/categories/category_1.json")
                .is_file()
        );
        assert!(
            save_root
                .join("patchouli_books/my_guide/en_us/entries/entry_1.json")
                .is_file()
        );
        Ok(())
    }
}
