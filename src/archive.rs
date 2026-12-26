use crate::model::{Catalog, ConfigManifest};
use crate::storage::DataStore;
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use sevenz_rust2::lzma::LZMA2Options;
use sevenz_rust2::{SeqReader, SevenZArchiveEntry, SevenZWriter, SourceReader};
use std::fs::{self, File};
use std::path::Path;
use walkdir::WalkDir;

/// Результат сжатия: (сжатый размер в байтах, исходный размер в байтах).
#[derive(Debug, Clone, Copy)]
pub struct PackStats {
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
}

/// Вычисляет суммарный размер файла или директории.
pub fn compute_path_size(path: &Path) -> u64 {
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let mut total = 0u64;
    for entry in WalkDir::new(path).into_iter().flatten() {
        if entry.file_type().is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    total
}

/// Упаковывает один файл в .7z архив с максимальным сжатием LZMA2, сохраняя его внутри под именем `entry_name`.
pub fn compress_file_as_lzma2(
    source_file: &Path,
    entry_name: &str,
    dest_7z: &Path,
    level: u32,
) -> Result<PackStats> {
    if !source_file.is_file() {
        return Err(anyhow!("Исходный файл не найден: {}", source_file.display()));
    }
    if let Some(parent) = dest_7z.parent() {
        fs::create_dir_all(parent)?;
    }

    let uncompressed_bytes = fs::metadata(source_file)?.len();
    let mut writer = SevenZWriter::create(dest_7z)
        .with_context(|| format!("Не удалось создать 7z архив: {}", dest_7z.display()))?;
    writer.set_content_methods(vec![LZMA2Options::with_preset(level.clamp(1, 9)).into()]);

    let entry = SevenZArchiveEntry::from_path(source_file, entry_name.to_string());
    let file = File::open(source_file)?;
    writer.push_archive_entry(entry, Some(file))?;
    writer.finish()?;

    let compressed_bytes = fs::metadata(dest_7z)?.len();
    Ok(PackStats {
        compressed_bytes,
        uncompressed_bytes,
    })
}

/// Упаковывает один файл в .7z архив с максимальным сжатием LZMA2.
pub fn compress_file_lzma2(source_file: &Path, dest_7z: &Path, level: u32) -> Result<PackStats> {
    let file_name = source_file
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!("Некорректное имя файла"))?;
    compress_file_as_lzma2(source_file, file_name, dest_7z, level)
}

/// Переключает состояние сжатия одиночного пакета (`raw` <-> `.7z`).
/// Возвращает `(новое_состояние_compressed, новый_размер, исходный_размер)`.
pub fn toggle_single_file_compression(
    store: &DataStore,
    id: &str,
    original_filename: &str,
    currently_compressed: bool,
    lzma2_level: u32,
) -> Result<(bool, u64, u64)> {
    let path_7z = store.package_path(id);
    let path_raw = store.package_raw_path(id);

    if currently_compressed {
        // Распаковываем .7z -> .raw (только если внутри 1 файл)
        if !path_7z.is_file() {
            return Err(anyhow!("Архив {} не найден", path_7z.display()));
        }
        if archive_has_multiple_items(&path_7z) {
            return Err(anyhow!(
                "Внутри архива несколько файлов или папок — распаковать его в один файл без .7z нельзя."
            ));
        }
        let tmp_dir = std::env::temp_dir().join(format!("sv_unpack_{}", uuid::Uuid::new_v4()));
        decompress_7z(&path_7z, &tmp_dir)?;

        let extracted = fs::read_dir(&tmp_dir)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_file())
            .ok_or_else(|| anyhow!("Внутри архива не найден файл"))?;

        let raw_size = fs::metadata(&extracted)?.len();
        fs::copy(&extracted, &path_raw)?;
        let _ = fs::remove_dir_all(&tmp_dir);
        let _ = fs::remove_file(&path_7z);

        Ok((false, raw_size, raw_size))
    } else {
        // Упаковываем .raw -> .7z (LZMA2)
        if !path_raw.is_file() {
            return Err(anyhow!("Исходный файл {} не найден", path_raw.display()));
        }
        let entry_name = if original_filename.trim().is_empty() {
            "program.exe"
        } else {
            original_filename.trim()
        };
        let stats = compress_file_as_lzma2(&path_raw, entry_name, &path_7z, lzma2_level)?;
        let _ = fs::remove_file(&path_raw);
        Ok((true, stats.compressed_bytes, stats.uncompressed_bytes))
    }
}

/// Упаковывает несколько выбранных файлов в один solid .7z архив (LZMA2).
pub fn compress_files_lzma2(
    source_files: &[std::path::PathBuf],
    dest_7z: &Path,
    level: u32,
) -> Result<PackStats> {
    if source_files.is_empty() {
        return Err(anyhow!("Не выбрано ни одного файла для упаковки"));
    }
    if source_files.len() == 1 {
        return compress_file_lzma2(&source_files[0], dest_7z, level);
    }
    if let Some(parent) = dest_7z.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut uncompressed_bytes = 0u64;
    let mut entries: Vec<SevenZArchiveEntry> = Vec::new();
    let mut readers: Vec<SourceReader<File>> = Vec::new();

    for path in source_files {
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        uncompressed_bytes += fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if let Ok(file) = File::open(path) {
            entries.push(SevenZArchiveEntry::from_path(path, name.to_string()));
            readers.push(SourceReader::new(file));
        }
    }

    if entries.is_empty() {
        return Err(anyhow!("Указанные файлы не найдены на диске"));
    }

    let mut writer = SevenZWriter::create(dest_7z)
        .with_context(|| format!("Не удалось создать 7z архив: {}", dest_7z.display()))?;
    writer.set_content_methods(vec![LZMA2Options::with_preset(level.clamp(1, 9)).into()]);
    writer.push_archive_entries(entries, SeqReader::new(readers))?;
    writer.finish()?;

    let compressed_bytes = fs::metadata(dest_7z)?.len();
    Ok(PackStats {
        compressed_bytes,
        uncompressed_bytes,
    })
}

/// Упаковывает всю папку (например, установленную программу) в solid .7z архив с LZMA2.
pub fn compress_dir_lzma2(source_dir: &Path, dest_7z: &Path, level: u32) -> Result<PackStats> {
    if !source_dir.is_dir() {
        return Err(anyhow!("Исходная папка не найдена: {}", source_dir.display()));
    }
    if let Some(parent) = dest_7z.parent() {
        fs::create_dir_all(parent)?;
    }

    let uncompressed_bytes = compute_path_size(source_dir);

    let mut writer = SevenZWriter::create(dest_7z)
        .with_context(|| format!("Не удалось создать 7z архив: {}", dest_7z.display()))?;
    writer.set_content_methods(vec![LZMA2Options::with_preset(level.clamp(1, 9)).into()]);

    push_dir_solid(&mut writer, source_dir)?;
    writer.finish()?;

    let compressed_bytes = fs::metadata(dest_7z)?.len();
    Ok(PackStats {
        compressed_bytes,
        uncompressed_bytes,
    })
}

/// Добавляет содержимое директории в solid-блок LZMA2 для максимального сжатия.
fn push_dir_solid<W: std::io::Write + std::io::Seek>(
    writer: &mut SevenZWriter<W>,
    source_dir: &Path,
) -> Result<()> {
    let mut entries: Vec<SevenZArchiveEntry> = Vec::new();
    let mut readers: Vec<SourceReader<File>> = Vec::new();

    for item in WalkDir::new(source_dir).into_iter().flatten() {
        let path = item.path();
        if path == source_dir {
            continue;
        }
        let Ok(rel) = path.strip_prefix(source_dir) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str.is_empty() {
            continue;
        }

        if item.file_type().is_file() {
            if let Ok(file) = File::open(path) {
                entries.push(SevenZArchiveEntry::from_path(path, rel_str));
                readers.push(SourceReader::new(file));
            }
        }
    }

    if !entries.is_empty() {
        writer.push_archive_entries(entries, SeqReader::new(readers))?;
    }
    Ok(())
}

/// Распаковывает .7z архив в целевую директорию.
pub fn decompress_7z(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    if !archive_path.exists() {
        return Err(anyhow!("Архив не найден: {}", archive_path.display()));
    }
    fs::create_dir_all(dest_dir)?;
    sevenz_rust2::decompress_file(archive_path, dest_dir)
        .with_context(|| format!("Ошибка распаковки 7z архива: {}", archive_path.display()))?;
    Ok(())
}

/// Проверяет, содержит ли `.7z` архив более одного файла или вложенные папки.
/// Используется для портативных программ: многофайловые/папочные пакеты распаковываются
/// в отдельную подпапку с названием программы, а одиночный файл — напрямую в выбранную папку.
pub fn archive_has_multiple_items(archive_path: &Path) -> bool {
    let Ok(reader) =
        sevenz_rust2::SevenZReader::open(archive_path, sevenz_rust2::Password::empty())
    else {
        return false;
    };
    let files = &reader.archive().files;
    if files.len() > 1 {
        return true;
    }
    files
        .first()
        .map(|f| f.is_directory() || f.name().contains('/') || f.name().contains('\\'))
        .unwrap_or(false)
}

/// Экспортирует всю конфигурацию (manifest.json, catalog.json, settings.json, icons/, packages/)
/// в единый файл `.plcfg` (формат 7z/LZMA2).
pub fn export_configuration(
    store: &DataStore,
    catalog: &Catalog,
    dest_plcfg: &Path,
    level: u32,
) -> Result<PackStats> {
    if let Some(parent) = dest_plcfg.parent() {
        fs::create_dir_all(parent)?;
    }

    // Создаём временную staging-директорию, чтобы положить туда свежий manifest.json
    let staging = std::env::temp_dir().join(format!("sv_export_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&staging)?;

    let res = (|| -> Result<PackStats> {
        let manifest = ConfigManifest {
            format_version: 1,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            created_at: Utc::now(),
            machine_name: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows-PC".into()),
            program_count: catalog.programs.len(),
        };
        fs::write(
            staging.join("manifest.json"),
            serde_json::to_string_pretty(&manifest)?,
        )?;
        fs::write(
            staging.join("catalog.json"),
            serde_json::to_string_pretty(catalog)?,
        )?;

        if store.settings_path().exists() {
            fs::copy(store.settings_path(), staging.join("settings.json"))?;
        }
        if store.ignored_path().exists() {
            fs::copy(store.ignored_path(), staging.join("ignored.json"))?;
        }

        let staging_icons = staging.join("icons");
        fs::create_dir_all(&staging_icons)?;
        for prog in &catalog.programs {
            if let Some(ref icon_file) = prog.icon_file {
                let src = store.icon_path(icon_file);
                if src.exists() {
                    let _ = fs::copy(&src, staging_icons.join(icon_file));
                }
            }
        }

        let staging_pkgs = staging.join("packages");
        fs::create_dir_all(&staging_pkgs)?;
        for prog in &catalog.programs {
            if prog.kind.has_package_archive() {
                let src = store.package_file_path(&prog.id, prog.package_compressed);
                if src.exists() {
                    let _ = fs::copy(&src, staging_pkgs.join(prog.package_filename()));
                }
            }
        }

        compress_dir_lzma2(&staging, dest_plcfg, level)
    })();

    let _ = fs::remove_dir_all(&staging);
    res
}

/// Импортирует конфигурацию `.plcfg` в `DataStore`.
/// `replace_existing = true` полностью заменяет каталог; `false` объединяет (добавляет недостающие программы).
pub fn import_configuration(
    plcfg_path: &Path,
    store: &DataStore,
    replace_existing: bool,
) -> Result<(Catalog, usize)> {
    let staging = std::env::temp_dir().join(format!("sv_import_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&staging)?;

    let res = (|| -> Result<(Catalog, usize)> {
        decompress_7z(plcfg_path, &staging)?;

        let imported_catalog_path = staging.join("catalog.json");
        if !imported_catalog_path.exists() {
            return Err(anyhow!(
                "Некорректный файл конфигурации: отсутствует catalog.json"
            ));
        }

        let imported_catalog: Catalog =
            serde_json::from_str(&fs::read_to_string(&imported_catalog_path)?)
                .context("Ошибка чтения catalog.json из конфигурации")?;

        store.ensure_dirs()?;

        // Копируем иконки
        let src_icons = staging.join("icons");
        if src_icons.is_dir() {
            for entry in fs::read_dir(&src_icons)?.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Some(name) = p.file_name() {
                        let _ = fs::copy(&p, store.icons_dir().join(name));
                    }
                }
            }
        }

        // Копируем пакеты
        let src_pkgs = staging.join("packages");
        if src_pkgs.is_dir() {
            for entry in fs::read_dir(&src_pkgs)?.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Some(name) = p.file_name() {
                        let _ = fs::copy(&p, store.packages_dir().join(name));
                    }
                }
            }
        }

        // Копируем settings.json и ignored.json при замене или если их ещё нет
        let src_settings = staging.join("settings.json");
        if src_settings.exists() && (replace_existing || !store.settings_path().exists()) {
            let _ = fs::copy(&src_settings, store.settings_path());
        }
        let src_ignored = staging.join("ignored.json");
        if src_ignored.exists() && (replace_existing || !store.ignored_path().exists()) {
            let _ = fs::copy(&src_ignored, store.ignored_path());
        }

        let final_catalog = if replace_existing {
            imported_catalog.clone()
        } else {
            let mut current = store.load_catalog().unwrap_or_default();
            for prog in &imported_catalog.programs {
                if !current.programs.iter().any(|p| p.id == prog.id) {
                    current.programs.push(prog.clone());
                }
            }
            current
        };

        store.save_catalog(&final_catalog)?;
        Ok((final_catalog, imported_catalog.programs.len()))
    })();

    let _ = fs::remove_dir_all(&staging);
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PackageKind, ProgramEntry};

    #[test]
    fn lzma2_file_and_config_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("sv_7z_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let src_file = tmp.join("hello.txt");
        let content = "SoftVault LZMA2 Compression Test ".repeat(500);
        fs::write(&src_file, &content).unwrap();

        let archive = tmp.join("hello.7z");
        let stats = compress_file_lzma2(&src_file, &archive, 9).unwrap();
        assert!(stats.compressed_bytes < stats.uncompressed_bytes);

        let out_dir = tmp.join("extracted");
        decompress_7z(&archive, &out_dir).unwrap();
        assert_eq!(fs::read_to_string(out_dir.join("hello.txt")).unwrap(), content);

        // Тест экспорта и импорта .plcfg
        let store1 = DataStore::new(tmp.join("store1")).unwrap();
        let mut catalog = Catalog::default();
        catalog
            .programs
            .push(ProgramEntry::new("TestApp".into(), PackageKind::ListOnly));
        store1.save_catalog(&catalog).unwrap();

        let svcfg = tmp.join("backup.svcfg");
        export_configuration(&store1, &catalog, &svcfg, 7).unwrap();

        let store2 = DataStore::new(tmp.join("store2")).unwrap();
        let (loaded, count) = import_configuration(&svcfg, &store2, true).unwrap();
        assert_eq!(count, 1);
        assert_eq!(loaded.programs[0].name, "TestApp");

        // Тест упаковки нескольких файлов в один solid .7z архив
        let f1 = tmp.join("tool.exe");
        let f2 = tmp.join("helper.dll");
        fs::write(&f1, b"EXE_PAYLOAD_123").unwrap();
        fs::write(&f2, b"DLL_PAYLOAD_456").unwrap();
        let multi_7z = tmp.join("multi.7z");
        compress_files_lzma2(&[f1, f2], &multi_7z, 7).unwrap();
        assert!(!archive_has_multiple_items(&archive));
        assert!(archive_has_multiple_items(&multi_7z));
        let multi_out = tmp.join("multi_out");
        decompress_7z(&multi_7z, &multi_out).unwrap();
        assert_eq!(fs::read(multi_out.join("tool.exe")).unwrap(), b"EXE_PAYLOAD_123");
        assert_eq!(fs::read(multi_out.join("helper.dll")).unwrap(), b"DLL_PAYLOAD_456");

        // Тест переключения raw <-> 7z для одиночного файла
        let raw_id = "toggle-test-id";
        fs::write(store1.package_raw_path(raw_id), "RAW_EXE_CONTENT".repeat(200)).unwrap();
        let (comp, c_sz, u_sz) =
            toggle_single_file_compression(&store1, raw_id, "setup.exe", false, 7).unwrap();
        assert!(comp);
        assert!(c_sz < u_sz);
        assert!(store1.package_path(raw_id).is_file());
        assert!(!store1.package_raw_path(raw_id).exists());

        let (comp2, r_sz, _) =
            toggle_single_file_compression(&store1, raw_id, "setup.exe", true, 7).unwrap();
        assert!(!comp2);
        assert_eq!(r_sz, u_sz);
        assert!(store1.package_raw_path(raw_id).is_file());
        assert!(!store1.package_path(raw_id).exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
