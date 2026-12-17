use crate::ui::mc_theme::mc_button;
use crate::{
    config_files::Document,
    locale::Text,
    registry::{Kind, Registry},
};
use eframe::egui::*;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_EDITOR: AtomicU64 = AtomicU64::new(0);

pub struct Editor {
    id: Id,
    pub path: String,
    pub original: Option<Document>,
    pub text: String,
    pub line: Option<usize>,
    pub archive: bool,
    position: usize,
    find_open: bool,
    focus_find: bool,
    query: String,
    suggest: bool,
    highlight: Option<(String, bool, text::LayoutJob)>,
}

impl Editor {
    pub fn new(
        path: String,
        original: Option<Document>,
        line: Option<usize>,
        archive: bool,
    ) -> Self {
        Self {
            id: Id::new((
                "config_document",
                NEXT_EDITOR.fetch_add(1, Ordering::Relaxed),
            )),
            path,
            text: original
                .as_ref()
                .map_or_else(String::new, |doc| doc.text.clone()),
            original,
            line,
            archive,
            position: 0,
            find_open: false,
            focus_find: false,
            query: String::new(),
            suggest: false,
            highlight: None,
        }
    }

    pub fn dirty(&self) -> bool {
        !self.archive
            && self
                .original
                .as_ref()
                .is_none_or(|doc| self.text != doc.text)
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: &Text,
        writable: bool,
        busy: bool,
        registry: Option<&Registry>,
    ) -> Option<Command> {
        let id = self.id;
        ui.add(Label::new(RichText::new(&self.path).monospace().weak()).truncate())
            .on_hover_text(&self.path);
        let mut command = None;
        let dirty = self.dirty();
        let find_pressed = ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F));
        let can_suggest = writable && !busy && !self.archive && registry.is_some();
        let suggest_pressed = can_suggest
            && ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Space));
        ui.horizontal_wrapped(|ui| {
            if ui.add(mc_button(t.config_find)).clicked() || find_pressed {
                self.find_open = true;
                self.focus_find = true;
            }
            if self.archive {
                ui.weak(t.config_archive_readonly);
            } else {
                if can_suggest
                    && (ui
                        .add(mc_button(t.registry_suggest))
                        .on_hover_text("Ctrl+Space")
                        .clicked()
                        || suggest_pressed)
                {
                    self.suggest = !self.suggest;
                }
                let save = ui
                    .add_enabled(
                        writable && !busy && dirty,
                        mc_button(t.config_save).emerald(),
                    )
                    .clicked()
                    || writable
                        && !busy
                        && dirty
                        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
                if save {
                    command = Some(Command::Save);
                }
                if ui
                    .add_enabled(!busy && dirty, mc_button(t.config_discard).red())
                    .clicked()
                {
                    command = Some(Command::Discard);
                }
            }
        });
        if command.is_some() {
            return command;
        }
        let mut selection = None;
        if self.suggest
            && can_suggest
            && let Some(registry) = registry
        {
            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
                self.suggest = false;
                ui.memory_mut(|m| m.request_focus(id));
            } else {
                let (span, prefix) = resource_span(&self.text, self.position);
                let mut shown = Vec::new();
                for entry in registry
                    .entries
                    .iter()
                    .filter(|entry| !matches!(entry.kind, Kind::Recipe | Kind::LootTable))
                {
                    if !entry.id.starts_with(prefix) || shown.contains(&entry.id.as_str()) {
                        continue;
                    }
                    shown.push(entry.id.as_str());
                    if shown.len() == 8 {
                        break;
                    }
                }
                let mut choice = None;
                Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.weak(t.registry_suggest);
                        if ui.small_button("×").on_hover_text(t.config_close).clicked() {
                            self.suggest = false;
                        }
                    });
                    if shown.is_empty() {
                        ui.weak(t.registry_no_suggestions);
                    }
                    for suggestion in shown {
                        if ui
                            .add(Button::new(RichText::new(suggestion).monospace()).truncate())
                            .on_hover_text(suggestion)
                            .clicked()
                        {
                            choice = Some(suggestion);
                        }
                    }
                });
                if let Some(choice) = choice {
                    let position = self.text[..span.start].chars().count() + choice.chars().count();
                    self.text.replace_range(span, choice);
                    selection = Some(position..position);
                    self.suggest = false;
                }
            }
        }
        if self.find_open {
            ui.horizontal_wrapped(|ui| {
                let query = ui.add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text(t.config_find)
                        .desired_width(175.),
                );
                if self.focus_find {
                    query.request_focus();
                    self.focus_find = false;
                }
                let previous = ui
                    .small_button("<")
                    .on_hover_text(t.config_previous)
                    .clicked()
                    || ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F3));
                let next = ui.small_button(">").on_hover_text(t.config_next).clicked()
                    || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3))
                    || (query.has_focus() || query.lost_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter));
                if !self.query.is_empty() {
                    let count = self.text.match_indices(&self.query).count();
                    ui.weak(if count == 0 {
                        t.no_matches.to_owned()
                    } else {
                        count.to_string()
                    });
                    if previous || next || query.changed() {
                        selection = find_match(
                            &self.text,
                            &self.query,
                            self.position,
                            previous,
                            query.changed(),
                        );
                    }
                }
                if ui.small_button("×").on_hover_text(t.config_close).clicked()
                    || query.has_focus() && ui.input(|i| i.key_pressed(Key::Escape))
                {
                    self.find_open = false;
                    ui.memory_mut(|m| m.request_focus(id));
                }
            });
        }
        if let Some(line) = self.line.take() {
            let index = self
                .text
                .split_inclusive('\n')
                .take(line.saturating_sub(1))
                .map(|s| s.chars().count())
                .sum();
            selection = Some(index..index);
        }

        let format = FileFormat::from_path(&self.path);
        let height = (ui.available_height() - 25.).max(60.);
        let width = ui.available_width();
        let dark = ui.visuals().dark_mode;
        let line_count = self.text.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let gutter = 19. + line_count.ilog10() as f32 * 8.;
        Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .corner_radius(6)
            .show(ui, |ui| {
                ScrollArea::both()
                    .id_salt(id)
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(width, height));
                        ui.horizontal_top(|ui| {
                            let origin = ui.next_widget_position();
                            ui.add_space(gutter);
                            let painter = ui.painter().clone();
                            let line_background = painter.add(Shape::Noop);
                            let cache = &mut self.highlight;
                            let fallback = ui.visuals().text_color();
                            let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, _width: f32| {
                                let string = buffer.as_str();
                                if cache
                                    .as_ref()
                                    .is_none_or(|(last, theme, _)| last != string || *theme != dark)
                                {
                                    *cache = Some((
                                        string.to_owned(),
                                        dark,
                                        layout(string, format, dark, fallback),
                                    ));
                                }
                                ui.fonts_mut(|fonts| {
                                    fonts.layout_job(cache.as_ref().unwrap().2.clone())
                                })
                            };
                            let mut read_only = self.text.as_str();
                            let buffer: &mut dyn TextBuffer = if writable && !busy && !self.archive
                            {
                                &mut self.text
                            } else {
                                &mut read_only
                            };
                            let mut output = TextEdit::multiline(buffer)
                                .id(id)
                                .code_editor()
                                .frame(false)
                                .desired_width((width - gutter - 10.).max(50.))
                                .desired_rows(1)
                                .layouter(&mut layouter)
                                .show(ui);
                            if let Some(range) = selection {
                                let range = text::CCursorRange::two(
                                    text::CCursor::new(range.start),
                                    text::CCursor::new(range.end),
                                );
                                self.position = range.primary.index;
                                output.state.cursor.set_char_range(Some(range));
                                output.state.store(ui.ctx(), id);
                                output.response.request_focus();
                                let cursor = output
                                    .galley
                                    .pos_from_cursor(range.primary)
                                    .translate(output.galley_pos.to_vec2());
                                ui.scroll_to_rect(cursor, Some(Align::Center));
                            } else if let Some(range) = output.cursor_range {
                                self.position = range.primary.index;
                            }
                            let caret = output
                                .galley
                                .pos_from_cursor(text::CCursor::new(self.position))
                                .translate(output.galley_pos.to_vec2());
                            painter.set(
                                line_background,
                                Shape::rect_filled(
                                    Rect::from_min_max(
                                        pos2(origin.x, caret.top()),
                                        pos2(
                                            (origin.x + width).max(output.response.rect.right()),
                                            caret.bottom(),
                                        ),
                                    ),
                                    0,
                                    ui.visuals().faint_bg_color,
                                ),
                            );
                            let clip = ui.clip_rect();
                            let weak = ui.visuals().weak_text_color();
                            for (line, row) in
                                output
                                    .galley
                                    .rows
                                    .iter()
                                    .enumerate()
                                    .skip_while(|(_, row)| {
                                        row.pos.y + output.galley_pos.y + row.size.y < clip.top()
                                    })
                            {
                                let y = row.pos.y + output.galley_pos.y;
                                if y > clip.bottom() {
                                    break;
                                }
                                painter.text(
                                    pos2(origin.x + gutter - 3., y + row.size.y * 0.5),
                                    Align2::RIGHT_CENTER,
                                    (line + 1).to_string(),
                                    FontId::monospace(13.),
                                    weak,
                                );
                            }
                        });
                    });
            });
        let (line, col) = line_column(&self.text, self.position);
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!(
                "{} {line}  {} {col}",
                t.config_line, t.config_column
            ));
            ui.weak("·");
            ui.weak(format.label(t));
            ui.weak(self.original.as_ref().map_or("UTF-8", Document::encoding));
            ui.weak(self.original.as_ref().map_or("LF", Document::line_ending));
        });
        None
    }
}

pub enum Command {
    Save,
    Discard,
}

fn line_column(text: &str, position: usize) -> (usize, usize) {
    let mut line = 1;
    let mut column = 1;
    for ch in text.chars().take(position) {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

fn resource_span(text: &str, position: usize) -> (Range<usize>, &str) {
    let cursor = text
        .char_indices()
        .nth(position)
        .map_or(text.len(), |(byte, _)| byte);
    let id_byte = |byte: u8| {
        byte.is_ascii_lowercase()
            || byte.is_ascii_digit()
            || matches!(byte, b'_' | b'.' | b':' | b'/' | b'-' | b'#')
    };
    let start = text.as_bytes()[..cursor]
        .iter()
        .rposition(|byte| !id_byte(*byte))
        .map_or(0, |i| i + 1);
    let end = cursor
        + text.as_bytes()[cursor..]
            .iter()
            .position(|byte| !id_byte(*byte))
            .unwrap_or(text.len() - cursor);
    (start..end, &text[start..cursor])
}

fn find_match(
    text: &str,
    query: &str,
    position: usize,
    previous: bool,
    reset: bool,
) -> Option<Range<usize>> {
    let start = text
        .char_indices()
        .nth(position)
        .map_or(text.len(), |(byte, _)| byte);
    let count = query.chars().count();
    let mut matches = text.match_indices(query);
    let (byte, _) = if reset {
        matches.next()?
    } else if previous {
        matches
            .clone()
            .take_while(|(byte, _)| byte + query.len() < start)
            .last()
            .or_else(|| matches.last())?
    } else {
        matches
            .clone()
            .find(|(byte, _)| *byte >= start)
            .or_else(|| matches.next())?
    };
    let index = text[..byte].chars().count();
    Some(index..index + count)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileFormat {
    Toml,
    Json,
    Json5,
    Properties,
    Yaml,
    Script,
    Plain,
}
impl FileFormat {
    fn from_path(path: &str) -> Self {
        match path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "toml" => Self::Toml,
            "json" | "mcmeta" => Self::Json,
            "json5" => Self::Json5,
            "cfg" | "properties" | "ini" => Self::Properties,
            "yaml" | "yml" => Self::Yaml,
            "js" | "zs" | "ts" => Self::Script,
            _ => Self::Plain,
        }
    }
    fn label(self, t: &Text) -> &str {
        match self {
            Self::Toml => "TOML",
            Self::Json => "JSON",
            Self::Json5 => "JSON5",
            Self::Properties => "Properties",
            Self::Yaml => "YAML",
            Self::Script => "Script",
            Self::Plain => t.config_plain,
        }
    }
    fn hash_comments(self) -> bool {
        matches!(self, Self::Toml | Self::Properties | Self::Yaml)
    }
    fn slash_comments(self) -> bool {
        matches!(self, Self::Json5 | Self::Script)
    }
}

pub(crate) fn script_layout(source: &str, dark: bool, plain: Color32) -> text::LayoutJob {
    layout(source, FileFormat::Script, dark, plain)
}

fn layout(source: &str, format: FileFormat, dark: bool, plain: Color32) -> text::LayoutJob {
    const FONT: f32 = 13.;
    let theme = if dark {
        [
            [145, 151, 163],
            [165, 205, 157],
            [231, 179, 128],
            [185, 165, 245],
        ]
    } else {
        [[90, 100, 115], [36, 110, 66], [151, 80, 17], [95, 56, 147]]
    };
    let mut job = text::LayoutJob::default();
    let mut append = |value: &str, kind: Option<usize>| {
        let color = kind.map_or(plain, |index| {
            let [r, g, b] = theme[index];
            Color32::from_rgb(r, g, b)
        });
        job.append(
            value,
            0.,
            TextFormat {
                line_height: Some(19.),
                ..TextFormat::simple(FontId::monospace(FONT), color)
            },
        );
    };
    if format == FileFormat::Plain || source.len() > 128 * 1024 {
        append(source, None);
        return job;
    }
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let (size, kind) = if (first == '#' && format.hash_comments())
            || (format.slash_comments() && rest.starts_with("//"))
        {
            (rest.find('\n').unwrap_or(rest.len()), Some(0))
        } else if format.slash_comments() && rest.starts_with("/*") {
            (rest[2..].find("*/").map_or(rest.len(), |i| i + 4), Some(0))
        } else if matches!(first, '"' | '\'') {
            let mut escaped = false;
            let mut end = rest.len();
            for (index, ch) in rest.char_indices().skip(1) {
                if ch == first && !escaped {
                    end = index + ch.len_utf8();
                    break;
                }
                if ch == '\n' {
                    end = index;
                    break;
                }
                escaped = ch == '\\' && !escaped;
            }
            (end, Some(1))
        } else if first.is_ascii_digit() || first.is_alphabetic() || first == '_' {
            let end = rest
                .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-')))
                .unwrap_or(rest.len());
            let token = &rest[..end];
            let kind = if token.parse::<f64>().is_ok() {
                Some(2)
            } else if matches!(
                token,
                "true" | "false" | "null" | "const" | "let" | "function" | "return"
            ) || rest[end..]
                .trim_start_matches([' ', '\t'])
                .starts_with(['=', ':'])
            {
                Some(3)
            } else {
                None
            };
            (end, kind)
        } else {
            (first.len_utf8(), None)
        };
        append(&rest[..size], kind);
        rest = &rest[size..];
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_replaces_only_the_resource_id_at_the_cursor() {
        let text = "русский: \"#minecraft:log\"";
        let cursor = text
            .find("log")
            .map(|byte| text[..byte].chars().count() + 1)
            .unwrap();
        let (span, prefix) = resource_span(text, cursor);
        assert_eq!(prefix, "#minecraft:l");
        assert_eq!(&text[span.clone()], "#minecraft:log");
        let mut replaced = text.to_owned();
        replaced.replace_range(span, "#minecraft:logs");
        assert_eq!(replaced, "русский: \"#minecraft:logs\"");
    }
    #[test]
    fn search_wraps_and_uses_character_offsets() {
        let source = "ёж, ёж, ёж";
        assert_eq!(find_match(source, "ёж", 0, false, false), Some(0..2));
        assert_eq!(find_match(source, "ёж", 2, false, false), Some(4..6));
        assert_eq!(find_match(source, "ёж", 6, true, false), Some(0..2));
        assert_eq!(find_match(source, "ёж", 2, true, false), Some(8..10));
        assert_eq!(line_column("ёж\né", 4), (2, 2));
    }

    #[test]
    fn highlighting_preserves_every_character() {
        let source = "# Тест\nname = \"цитата\"
number = 123\nflag = true";
        let job = layout(source, FileFormat::Toml, true, Color32::WHITE);
        assert_eq!(job.text, source);
        assert!(
            job.sections
                .iter()
                .any(|span| span.format.color != Color32::WHITE)
        );
    }
}
