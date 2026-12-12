#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Russian,
}

pub struct Text {
    pub open_folder: &'static str,
    pub open_archive: &'static str,
    pub heading: &'static str,
    pub intro: &'static str,
    pub opening: &'static str,
    pub failed: &'static str,
    pub unsupported: &'static str,
    pub worker_failed: &'static str,
    pub search: &'static str,
    pub file: &'static str,
    pub size: &'static str,
    pub files: &'static str,
    pub empty: &'static str,
    pub no_matches: &'static str,
}

impl Language {
    pub fn text(self) -> &'static Text {
        match self {
            Self::English => &ENGLISH,
            Self::Russian => &RUSSIAN,
        }
    }
}

const ENGLISH: Text = Text {
    open_folder: "Open modpack folder",
    open_archive: "Open .mrpack",
    heading: "Open a modpack",
    intro: "Choose an instance folder with mods, or preview a Modrinth archive.",
    opening: "Reading modpack…",
    failed: "Couldn't open the modpack.",
    unsupported: "This modpack format isn't supported.",
    worker_failed: "The background task ended unexpectedly.",
    search: "Filter files by name",
    file: "File",
    size: "Size",
    files: "Files",
    empty: "This modpack has no listed files.",
    no_matches: "No files match the filter.",
};

const RUSSIAN: Text = Text {
    open_folder: "Открыть папку сборки",
    open_archive: "Открыть .mrpack",
    heading: "Откройте сборку",
    intro: "Выберите папку экземпляра с модами или откройте архив Modrinth для просмотра.",
    opening: "Читаем сборку…",
    failed: "Не удалось открыть сборку.",
    unsupported: "Этот формат сборки пока не поддерживается.",
    worker_failed: "Фоновая задача неожиданно завершилась.",
    search: "Поиск файлов по имени",
    file: "Файл",
    size: "Размер",
    files: "Файлы",
    empty: "В списке сборки нет файлов.",
    no_matches: "Нет файлов, подходящих под фильтр.",
};

#[cfg(test)]
mod tests {
    use eframe::egui;

    #[test]
    fn default_ui_fonts_cover_russian() {
        let context = egui::Context::default();
        let _ = context.run(egui::RawInput::default(), |context| {
            context.fonts_mut(|fonts| {
                let font = egui::FontId::proportional(14.0);
                for letter in 'А'..='я' {
                    assert!(fonts.has_glyph(&font, letter), "Missing {letter}");
                }
                for letter in ['Ё', 'ё'] {
                    assert!(fonts.has_glyph(&font, letter), "Missing {letter}");
                }
            });
        });
    }
}
