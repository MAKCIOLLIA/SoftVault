use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Режим хранения и установки программы.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PackageKind {
    /// Только запись в списке (с версией, описанием, иконкой, ссылкой и галочкой установки).
    ListOnly,

    /// Упакованная папка установленной программы в .7z (LZMA2).
    PackedInstalled {
        original_install_dir: String,
        main_executable: Option<String>,
        #[serde(default = "default_true")]
        create_desktop_shortcut: bool,
        #[serde(default = "default_true")]
        create_start_menu_shortcut: bool,
    },

    /// Прикреплённый оригинальный установщик (.exe, .msi и т.п.), сжатый в .7z (LZMA2).
    ExternalInstaller {
        original_filename: String,
        #[serde(default)]
        silent_args: Option<String>,
    },

    /// Автономный .exe или консольный скрипт (.ps1, .bat, .cmd, .py), сжатый в .7z (LZMA2).
    StandaloneOrScript {
        original_filename: String,
        mode: StandaloneMode,
    },
}

fn default_true() -> bool {
    true
}

impl PackageKind {
    pub fn label(&self, lang: Language) -> &'static str {
        match (self, lang) {
            (PackageKind::ListOnly, Language::En) => "List only",
            (PackageKind::PackedInstalled { .. }, Language::En) => "Packed app",
            (PackageKind::ExternalInstaller { .. }, Language::En) => "Installer",
            (PackageKind::StandaloneOrScript { .. }, Language::En) => "Portable / Script",
            (PackageKind::ListOnly, Language::Ru) => "Только в списке",
            (PackageKind::PackedInstalled { .. }, Language::Ru) => "Упакованная программа",
            (PackageKind::ExternalInstaller { .. }, Language::Ru) => "Установщик",
            (PackageKind::StandaloneOrScript { .. }, Language::Ru) => "Портативная / Скрипт",
        }
    }

    pub fn kind_slug(&self) -> &'static str {
        match self {
            PackageKind::ListOnly => "list-only",
            PackageKind::PackedInstalled { .. } => "packed",
            PackageKind::ExternalInstaller { .. } => "installer",
            PackageKind::StandaloneOrScript { .. } => "portable",
        }
    }

    pub fn has_package_archive(&self) -> bool {
        !matches!(self, PackageKind::ListOnly)
    }
}

/// Язык интерфейса приложения (по умолчанию английский).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ru,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Ru => "ru",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::Ru => "Русский",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "en" | "eng" | "english" => Some(Language::En),
            "ru" | "rus" | "russian" | "русский" => Some(Language::Ru),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum StandaloneMode {
    /// Портативный .exe — распаковывается в целевую папку и запускается оттуда.
    PortableApp {
        target_dir: String,
        #[serde(default = "default_true")]
        create_shortcut: bool,
    },
    /// Консольный скрипт — копируется в выбранную папку и при желании выполняется интерпретатором.
    ConsoleScript {
        #[serde(default)]
        target_dir: String,
        interpreter: ScriptInterpreter,
        #[serde(default)]
        args: Option<String>,
        #[serde(default = "default_true")]
        keep_console_open: bool,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScriptInterpreter {
    PowerShell,
    Cmd,
    Python,
    Direct,
}

impl ScriptInterpreter {
    #[allow(dead_code)]
    pub const ALL: [ScriptInterpreter; 4] = [
        ScriptInterpreter::PowerShell,
        ScriptInterpreter::Cmd,
        ScriptInterpreter::Python,
        ScriptInterpreter::Direct,
    ];

    #[allow(dead_code)]
    pub fn from_extension(filename: &str) -> Self {
        let lower = filename.to_lowercase();
        if lower.ends_with(".ps1") {
            ScriptInterpreter::PowerShell
        } else if lower.ends_with(".bat") || lower.ends_with(".cmd") {
            ScriptInterpreter::Cmd
        } else if lower.ends_with(".py") {
            ScriptInterpreter::Python
        } else {
            ScriptInterpreter::Direct
        }
    }
}

impl std::fmt::Display for ScriptInterpreter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScriptInterpreter::PowerShell => write!(f, "PowerShell (.ps1)"),
            ScriptInterpreter::Cmd => write!(f, "CMD (.bat / .cmd)"),
            ScriptInterpreter::Python => write!(f, "Python (.py)"),
            ScriptInterpreter::Direct => write!(f, "Прямой запуск (.exe)"),
        }
    }
}

/// Данные для автоматического сопоставления записи каталога с установленной в Windows программой.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct RegistryMatch {
    pub registry_key_name: Option<String>,
    pub display_name: Option<String>,
    pub install_location: Option<String>,
    pub executable_path: Option<String>,
}

/// Основная запись программы в каталоге.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgramEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub homepage_url: Option<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub icon_file: Option<String>,
    pub kind: PackageKind,
    #[serde(default)]
    pub registry_match: Option<RegistryMatch>,
    #[serde(default)]
    pub manual_installed: bool,
    #[serde(default)]
    pub package_size_bytes: Option<u64>,
    #[serde(default)]
    pub uncompressed_size_bytes: Option<u64>,
    /// Сжат ли локальный пакет в `.7z` (LZMA2) или хранится как исходный файл `.raw` без сжатия.
    /// Для совместимости со старыми каталогами по умолчанию при десериализации = `true`.
    #[serde(default = "default_true")]
    pub package_compressed: bool,
    pub added_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn default_category() -> String {
    "Utilities".to_string()
}

impl ProgramEntry {
    pub fn new(name: String, kind: PackageKind) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            description: String::new(),
            publisher: String::new(),
            version: None,
            category: default_category(),
            homepage_url: None,
            notes: String::new(),
            icon_file: None,
            kind,
            registry_match: None,
            manual_installed: false,
            package_size_bytes: None,
            uncompressed_size_bytes: None,
            package_compressed: true,
            added_at: now,
            updated_at: now,
        }
    }

    pub fn package_filename(&self) -> String {
        if self.package_compressed {
            format!("{}.7z", self.id)
        } else {
            format!("{}.raw", self.id)
        }
    }

    pub fn default_icon_filename(&self) -> String {
        format!("{}.png", self.id)
    }
}

/// Главный каталог программ (`catalog.json`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Catalog {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub programs: Vec<ProgramEntry>,
}

fn default_schema_version() -> u32 {
    1
}

/// Настройки приложения (`settings.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub language: Language,
    #[serde(default = "default_true")]
    pub scan_on_startup: bool,
    #[serde(default)]
    pub show_system_components: bool,
    #[serde(default = "default_portable_dir")]
    pub default_portable_dir: String,
    #[serde(default = "default_lzma2_level")]
    pub lzma2_level: u32,
}

fn default_portable_dir() -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        format!("{}\\Tools", profile)
    } else {
        "C:\\Tools".to_string()
    }
}

fn default_lzma2_level() -> u32 {
    9
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            scan_on_startup: true,
            show_system_components: false,
            default_portable_dir: default_portable_dir(),
            lzma2_level: default_lzma2_level(),
        }
    }
}

/// Список скрытых (игнорируемых) программ, чтобы сканер больше не предлагал их добавить.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct IgnoredList {
    #[serde(default)]
    pub keys: Vec<String>,
    /// Читаемые названия скрытых программ (`key -> display_name`) для вкладки «Скрытые».
    #[serde(default)]
    pub names: std::collections::HashMap<String, String>,
}

impl IgnoredList {
    pub fn contains(&self, key: &str) -> bool {
        let lower = key.to_lowercase();
        self.keys.iter().any(|k| k.to_lowercase() == lower)
    }

    pub fn add_with_name(&mut self, key: String, display_name: Option<String>) {
        if let Some(name) = display_name {
            self.names.insert(key.clone(), name);
        }
        if !self.contains(&key) {
            self.keys.push(key);
        }
    }

    pub fn remove(&mut self, key: &str) {
        let lower = key.to_lowercase();
        self.keys.retain(|k| k.to_lowercase() != lower);
        self.names.retain(|k, _| k.to_lowercase() != lower);
    }

    pub fn clear(&mut self) {
        self.keys.clear();
        self.names.clear();
    }
}

/// Программа, найденная в реестре Windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectedProgram {
    /// Уникальный ключ (источник + имя подключей реестра или нормализованное имя).
    pub key: String,
    pub display_name: String,
    pub display_version: Option<String>,
    pub publisher: Option<String>,
    pub install_location: Option<String>,
    pub display_icon: Option<String>,
    pub uninstall_string: Option<String>,
    pub url_info_about: Option<String>,
    pub estimated_size_kb: Option<u64>,
    pub is_system_component: bool,
}

/// Актуальный статус установленности программы на текущем ПК (вычисляется в рантайме).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallStatus {
    pub installed: bool,
    pub detected_version: Option<String>,
    #[allow(dead_code)]
    pub launch_path: Option<String>,
    pub install_dir: Option<String>,
}

/// Манифест экспортируемой конфигурации `.plcfg` / SFX-архива.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigManifest {
    pub format_version: u32,
    pub app_version: String,
    pub created_at: DateTime<Utc>,
    pub machine_name: String,
    pub program_count: usize,
}

/// Форматирует размер в байтах в человекочитаемый вид (как в ArtCraft: "28 MB", "139 MB").
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        if b >= 10.0 * MB {
            format!("{:.0} MB", b / MB)
        } else {
            format!("{:.1} MB", b / MB)
        }
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}
