use crate::model::Language;

/// Локализация интерфейса SoftVault (English по умолчанию, Русский на выбор).
#[derive(Debug, Clone, Copy)]
pub struct I18n {
    pub lang: Language,
}

impl I18n {
    pub const fn new(lang: Language) -> Self {
        Self { lang }
    }

    pub const fn t(&self, en: &'static str, ru: &'static str) -> &'static str {
        match self.lang {
            Language::En => en,
            Language::Ru => ru,
        }
    }

    // --- Window & Header ---
    pub fn window_title(&self, portable: bool) -> String {
        if portable {
            self.t(
                "SoftVault — Portable Installer",
                "SoftVault — Портативный установщик",
            )
            .to_string()
        } else {
            self.t(
                "SoftVault — Personal Software Manager",
                "SoftVault — Менеджер пакетов программ",
            )
            .to_string()
        }
    }

    pub fn header_subtitle(&self, portable: bool, installed: usize, total: usize) -> String {
        match (portable, self.lang) {
            (true, Language::En) => {
                format!("Portable mode — {} of {} programs installed", installed, total)
            }
            (true, Language::Ru) => {
                format!("Портативный режим — установлено {} из {} программ", installed, total)
            }
            (false, Language::En) => {
                format!("Workspace mode — {} of {} programs installed", installed, total)
            }
            (false, Language::Ru) => {
                format!("Рабочий режим — установлено {} из {} программ", installed, total)
            }
        }
    }

    pub fn tab_all(&self, n: usize) -> String {
        match self.lang {
            Language::En => format!("All ({})", n),
            Language::Ru => format!("Все ({})", n),
        }
    }

    pub fn tab_installed(&self, n: usize) -> String {
        match self.lang {
            Language::En => format!("Installed ({})", n),
            Language::Ru => format!("Установленные ({})", n),
        }
    }

    pub fn tab_not_installed(&self, n: usize) -> String {
        match self.lang {
            Language::En => format!("Not installed ({})", n),
            Language::Ru => format!("Не установленные ({})", n),
        }
    }

    pub fn tab_hidden(&self, n: usize) -> String {
        match self.lang {
            Language::En => format!("Hidden ({})", n),
            Language::Ru => format!("Скрытые ({})", n),
        }
    }

    pub fn tab_new_on_pc(&self, n: usize) -> String {
        match self.lang {
            Language::En => format!("New on PC ({})", n),
            Language::Ru => format!("Новые на ПК ({})", n),
        }
    }

    pub fn new_programs_banner(&self, n: usize) -> String {
        match self.lang {
            Language::En => format!(
                "Found {} new installed programs on this PC — add them to your vault?",
                n
            ),
            Language::Ru => format!(
                "Обнаружено {} новых установленных программ на этом компьютере — добавить их в список?",
                n
            ),
        }
    }

    // --- Dynamic messages ---
    pub fn files_selected(&self, n: usize) -> String {
        match self.lang {
            Language::En => format!("Files selected: {}", n),
            Language::Ru => format!("Выбрано файлов: {}", n),
        }
    }

    pub fn busy_install(&self, name: &str, compressed: bool) -> String {
        match (compressed, self.lang) {
            (true, Language::En) => format!("Installing / extracting \"{}\"...", name),
            (false, Language::En) => format!("Installing / copying \"{}\"...", name),
            (true, Language::Ru) => format!("Установка / распаковка «{}»...", name),
            (false, Language::Ru) => format!("Установка / копирование «{}»...", name),
        }
    }

    pub fn busy_repack(&self, name: &str, level: u32) -> String {
        match self.lang {
            Language::En => format!("Repacking \"{}\" to .7z (LZMA2 level {})...", name, level),
            Language::Ru => format!("Перепаковка «{}» в .7z (LZMA2 уровень {})...", name, level),
        }
    }

    pub fn busy_toggle_compression(&self, name: &str, currently_compressed: bool, level: u32) -> String {
        match (currently_compressed, self.lang) {
            (true, Language::En) => format!("Unpacking \"{}\" from .7z (uncompressed)...", name),
            (false, Language::En) => format!("Packing \"{}\" to .7z (LZMA2 level {})...", name, level),
            (true, Language::Ru) => format!("Распаковка «{}» из 7z (без сжатия)...", name),
            (false, Language::Ru) => format!("Упаковка «{}» в 7z (LZMA2 уровень {})...", name, level),
        }
    }

    pub fn busy_saving(&self, name: &str, will_compress: bool) -> String {
        match (will_compress, self.lang) {
            (true, Language::En) => format!("Saving and compressing \"{}\" to .7z...", name),
            (false, Language::En) => format!("Saving \"{}\"...", name),
            (true, Language::Ru) => format!("Сохранение и сжатие «{}» в .7z...", name),
            (false, Language::Ru) => format!("Сохранение «{}»...", name),
        }
    }

    pub fn busy_export(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("Exporting configuration ({} programs) with LZMA2...", count),
            Language::Ru => format!("Сохранение конфигурации ({} программ) в LZMA2...", count),
        }
    }

    pub fn busy_build_sfx(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("Building portable .exe installer ({} programs)...", count),
            Language::Ru => format!("Сборка портативного .exe установщика ({} программ)...", count),
        }
    }

    pub fn toast_deleted(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Program \"{}\" deleted.", name),
            Language::Ru => format!("Программа «{}» удалена.", name),
        }
    }

    pub fn toast_repacked(&self, name: &str, before: &str, after: &str) -> String {
        match self.lang {
            Language::En => format!("\"{}\" repacked: {} -> {} (LZMA2)", name, before, after),
            Language::Ru => format!("«{}» перепакована: {} -> {} (LZMA2)", name, before, after),
        }
    }

    pub fn toast_compressed(&self, name: &str, before: &str, after: &str) -> String {
        match self.lang {
            Language::En => format!("\"{}\" packed into .7z: {} -> {}", name, before, after),
            Language::Ru => format!("«{}» упакована в 7z: {} -> {}", name, before, after),
        }
    }

    pub fn toast_decompressed(&self, name: &str, size: &str) -> String {
        match self.lang {
            Language::En => format!("\"{}\" unpacked from .7z ({} — instant launch)", name, size),
            Language::Ru => format!("«{}» распакована из 7z ({} — запуск без распаковки)", name, size),
        }
    }

    pub fn toast_saved_compressed(&self, name: &str, before: &str, after: &str) -> String {
        match self.lang {
            Language::En => format!("\"{}\" saved! LZMA2 compression: {} -> {}", name, before, after),
            Language::Ru => format!("«{}» сохранена! Сжатие LZMA2: {} -> {}", name, before, after),
        }
    }

    pub fn toast_saved(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("\"{}\" saved to vault.", name),
            Language::Ru => format!("«{}» сохранена в каталоге.", name),
        }
    }

    pub fn toast_added_list(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("\"{}\" added to list.", name),
            Language::Ru => format!("«{}» добавлена в список.", name),
        }
    }

    pub fn toast_exported(&self, path: &str, size: &str) -> String {
        match self.lang {
            Language::En => format!("Configuration saved: {} ({})", path, size),
            Language::Ru => format!("Конфигурация сохранена: {} ({})", path, size),
        }
    }

    pub fn toast_imported(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("Imported {} programs.", count),
            Language::Ru => format!("Импортировано программ: {}.", count),
        }
    }

    pub fn toast_sfx_built(&self, path: &str, size: &str) -> String {
        match self.lang {
            Language::En => format!("Portable installer built: {} ({})", path, size),
            Language::Ru => format!("Собран портативный установщик: {} ({})", path, size),
        }
    }

    pub fn modal_new_programs_title(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("New programs on this PC ({})", count),
            Language::Ru => format!("Новые программы на компьютере ({})", count),
        }
    }

    pub fn publisher_version(&self, publisher: &str, version: &str) -> String {
        match self.lang {
            Language::En => format!("{} — version {}", publisher, version),
            Language::Ru => format!("{} — версия {}", publisher, version),
        }
    }

    pub fn registry_key_label(&self, key: &str) -> String {
        match self.lang {
            Language::En => format!("Registry key: {}", key),
            Language::Ru => format!("Ключ реестра: {}", key),
        }
    }

    pub fn settings_ignored_count(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("Hidden programs in scanner filter: {}", count),
            Language::Ru => format!("Скрытых программ в фильтре сканера: {}", count),
        }
    }

    pub fn install_target_title(&self, name: &str, is_packed: bool) -> String {
        match (is_packed, self.lang) {
            (true, Language::En) => format!("Where to unpack \"{}\"?", name),
            (false, Language::En) => format!("Where to place \"{}\"?", name),
            (true, Language::Ru) => format!("Куда распаковать «{}»?", name),
            (false, Language::Ru) => format!("Куда поместить «{}»?", name),
        }
    }

    pub fn install_target_subtitle(&self, name: &str, is_packed: bool) -> String {
        match (is_packed, self.lang) {
            (true, Language::En) => {
                "The packed program archive (LZMA2) will be extracted to the selected folder."
                    .to_string()
            }
            (false, Language::En) => format!(
                "If the package contains multiple files or folders, a \"{}\" subfolder will be created automatically.",
                name
            ),
            (true, Language::Ru) => {
                "Архив установленной программы (LZMA2) будет распакован в указанную папку."
                    .to_string()
            }
            (false, Language::Ru) => format!(
                "Если в пакете несколько файлов или папок, внутри выбранной папки автоматически создастся подпапка «{}».",
                name
            ),
        }
    }

    pub fn convert_extract_desc(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!(
                "All {} programs, their icons, and packages will be extracted into a data\\ folder next to this .exe file.",
                count
            ),
            Language::Ru => format!(
                "Все {} программ, их иконки и архивы будут извлечены в папку data\\ рядом с этим .exe файлом.",
                count
            ),
        }
    }

    pub fn err_prefix(&self, en_prefix: &str, ru_prefix: &str, err: &str) -> String {
        match self.lang {
            Language::En => format!("{}: {}", en_prefix, err),
            Language::Ru => format!("{}: {}", ru_prefix, err),
        }
    }
}
