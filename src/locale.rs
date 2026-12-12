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
    pub projects: &'static str,
    pub recent: &'static str,
    pub no_recent: &'static str,
    pub forget: &'static str,
    pub settings: &'static str,
    pub interface_language: &'static str,
    pub theme: &'static str,
    pub dark: &'static str,
    pub light: &'static str,
    pub enable: &'static str,
    pub disable: &'static str,
    pub edit_failed: &'static str,
    pub refresh_failed: &'static str,
    pub prism_edit_hint: &'static str,
    pub opening: &'static str,
    pub failed: &'static str,
    pub unsupported: &'static str,
    pub worker_failed: &'static str,
    pub watch_failed: &'static str,
    pub search: &'static str,
    pub name: &'static str,
    pub source: &'static str,
    pub side: &'static str,
    pub status: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub close_details: &'static str,
    pub channel: &'static str,
    pub authors: &'static str,
    pub license: &'static str,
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
    intro: "Open a Prism Launcher instance, a modpack folder, or a Modrinth archive.",
    projects: "Projects",
    recent: "Recently opened",
    no_recent: "Opened modpacks appear here.",
    forget: "Remove from list",
    settings: "Settings",
    interface_language: "Interface language",
    theme: "Theme",
    dark: "Dark",
    light: "Light",
    enable: "Enable",
    disable: "Disable",
    edit_failed: "Couldn't change the mod's state.",
    refresh_failed: "The mod was changed, but the instance couldn't be reloaded.",
    prism_edit_hint: "Changes apply to this Prism instance. Close Minecraft before editing.",
    opening: "Reading modpack…",
    failed: "Couldn't open the modpack.",
    unsupported: "This modpack format isn't supported.",
    worker_failed: "The background task ended unexpectedly.",
    watch_failed: "Couldn't refresh the open folder. Modklin will retry.",
    search: "Filter files by name",
    name: "Name",
    source: "Source",
    side: "Side",
    status: "Status",
    on: "On",
    off: "Off",
    close_details: "Close details",
    channel: "Release channel",
    authors: "Authors",
    license: "License",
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
    intro: "Откройте экземпляр Prism Launcher, папку сборки или архив Modrinth.",
    projects: "Проекты",
    recent: "Недавно открытые",
    no_recent: "Здесь появятся открытые сборки.",
    forget: "Убрать из списка",
    settings: "Настройки",
    interface_language: "Язык интерфейса",
    theme: "Тема",
    dark: "Тёмная",
    light: "Светлая",
    enable: "Включить",
    disable: "Выключить",
    edit_failed: "Не удалось изменить состояние мода.",
    refresh_failed: "Состояние мода изменено, но сборку не удалось перечитать.",
    prism_edit_hint: "Изменения применяются к этому экземпляру Prism. Закройте Minecraft перед редактированием.",
    opening: "Читаем сборку…",
    failed: "Не удалось открыть сборку.",
    unsupported: "Этот формат сборки пока не поддерживается.",
    worker_failed: "Фоновая задача неожиданно завершилась.",
    watch_failed: "Не удалось обновить открытую папку. Modklin повторит попытку.",
    search: "Поиск файлов по имени",
    name: "Название",
    source: "Источник",
    side: "Сторона",
    status: "Статус",
    on: "Вкл.",
    off: "Выкл.",
    close_details: "Закрыть сведения",
    channel: "Канал выпуска",
    authors: "Авторы",
    license: "Лицензия",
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
