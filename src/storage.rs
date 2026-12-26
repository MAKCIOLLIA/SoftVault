use crate::model::{AppSettings, Catalog, IgnoredList};
use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Управляет рабочей директорией данных (`catalog.json`, `settings.json`, `icons/`, `packages/`).
#[derive(Debug, Clone)]
pub struct DataStore {
    root: PathBuf,
}

impl DataStore {
    /// Определяет директорию данных:
    /// всегда хранит данные в папке `data` рядом с исполняемым файлом программы.
    pub fn resolve_default() -> Result<Self> {
        let base = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));

        Self::new(base.join("data"))
    }

    pub fn new(root: PathBuf) -> Result<Self> {
        let store = Self { root };
        store.ensure_dirs()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn icons_dir(&self) -> PathBuf {
        self.root.join("icons")
    }

    pub fn packages_dir(&self) -> PathBuf {
        self.root.join("packages")
    }

    #[allow(dead_code)]
    pub fn temp_dir(&self) -> PathBuf {
        self.root.join("temp")
    }

    pub fn catalog_path(&self) -> PathBuf {
        self.root.join("catalog.json")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn ignored_path(&self) -> PathBuf {
        self.root.join("ignored.json")
    }

    pub fn icon_path(&self, filename: &str) -> PathBuf {
        self.icons_dir().join(filename)
    }

    pub fn package_path(&self, id: &str) -> PathBuf {
        self.packages_dir().join(format!("{}.7z", id))
    }

    pub fn package_raw_path(&self, id: &str) -> PathBuf {
        self.packages_dir().join(format!("{}.raw", id))
    }

    pub fn package_file_path(&self, id: &str, compressed: bool) -> PathBuf {
        if compressed {
            self.package_path(id)
        } else {
            self.package_raw_path(id)
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.root)
            .with_context(|| format!("Не удалось создать папку данных: {}", self.root.display()))?;
        fs::create_dir_all(self.icons_dir())?;
        fs::create_dir_all(self.packages_dir())?;
        Ok(())
    }

    pub fn load_catalog(&self) -> Result<Catalog> {
        load_json_or_default(&self.catalog_path())
    }

    pub fn save_catalog(&self, catalog: &Catalog) -> Result<()> {
        save_json_atomic(&self.catalog_path(), catalog)
    }

    pub fn load_settings(&self) -> Result<AppSettings> {
        load_json_or_default(&self.settings_path())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        save_json_atomic(&self.settings_path(), settings)
    }

    pub fn load_ignored(&self) -> Result<IgnoredList> {
        load_json_or_default(&self.ignored_path())
    }

    pub fn save_ignored(&self, ignored: &IgnoredList) -> Result<()> {
        save_json_atomic(&self.ignored_path(), ignored)
    }

    /// Удаляет связанные файлы (иконку и .7z / .raw пакет) при удалении программы из каталога.
    pub fn delete_program_assets(&self, id: &str, icon_file: Option<&str>) {
        let pkg = self.package_path(id);
        if pkg.exists() {
            let _ = fs::remove_file(pkg);
        }
        let raw = self.package_raw_path(id);
        if raw.exists() {
            let _ = fs::remove_file(raw);
        }
        if let Some(icon) = icon_file {
            let icon_p = self.icon_path(icon);
            if icon_p.exists() {
                let _ = fs::remove_file(icon_p);
            }
        }
    }
}

fn load_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.exists() {
        return Ok(T::default());
    }
    let data = fs::read_to_string(path)
        .with_context(|| format!("Ошибка чтения файла {}", path.display()))?;
    let parsed = serde_json::from_str(&data)
        .with_context(|| format!("Ошибка разбора JSON в {}", path.display()))?;
    Ok(parsed)
}

/// Атомарная запись JSON через временный файл + переименование.
fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(value)?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json.as_bytes())
        .with_context(|| format!("Ошибка записи временного файла {}", tmp_path.display()))?;

    // На Windows rename может не перезаписать существующий файл, поэтому аккуратно заменяем.
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp_path, path)
        .with_context(|| format!("Ошибка сохранения файла {}", path.display()))?;
    Ok(())
}
