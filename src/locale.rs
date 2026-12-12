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
    pub version: &'static str,
    pub diagnostics: &'static str,
    pub diagnostics_local_only: &'static str,
    pub recognized: &'static str,
    pub unrecognized: &'static str,
    pub unreadable: &'static str,
    pub possible_missing: &'static str,
    pub none_missing: &'static str,
    pub no_metadata: &'static str,
    pub dependency_scope: &'static str,
    pub requires: &'static str,
    pub both: &'static str,
    pub client: &'static str,
    pub server: &'static str,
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
    version: "Version",
    diagnostics: "Diagnostics",
    diagnostics_local_only: "Open an instance folder with installed JARs to check dependencies.",
    recognized: "JARs with NeoForge metadata",
    unrecognized: "JARs without recognized metadata",
    unreadable: "JARs that could not be read",
    possible_missing: "Possibly missing required dependencies",
    none_missing: "All checked dependency IDs were found.",
    no_metadata: "No NeoForge mods were recognized in this folder.",
    dependency_scope: "Checks for mod IDs in enabled JARs. Version compatibility is not checked.",
    requires: "requires",
    both: "Client and server",
    client: "Client",
    server: "Server",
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
    version: "Версия",
    diagnostics: "Диагностика",
    diagnostics_local_only: "Откройте папку установленной сборки с JAR-файлами, чтобы проверить зависимости.",
    recognized: "JAR с метаданными NeoForge",
    unrecognized: "JAR без распознанных метаданных",
    unreadable: "Не удалось прочитать JAR",
    possible_missing: "Возможно, отсутствуют обязательные зависимости",
    none_missing: "Все проверенные ID зависимостей найдены.",
    no_metadata: "В этой папке не распознано ни одного мода NeoForge.",
    dependency_scope: "Проверяется наличие ID модов во включённых JAR. Совместимость версий не проверяется.",
    requires: "требует",
    both: "Клиент и сервер",
    client: "Клиент",
    server: "Сервер",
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
