use crate::model::{Catalog, ConfigManifest};
use crate::storage::DataStore;
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use crc32fast::Hasher;
use serde::{Deserialize, Serialize};
use sevenz_rust2::lzma::LZMA2Options;
use sevenz_rust2::{Password, SeqReader, SevenZArchiveEntry, SevenZReader, SevenZWriter, SourceReader};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Магическая сигнатура 40-байтного трейлера SFX v1 (устаревший, оставлен для совместимости).
pub const SFX_MAGIC_V1: &[u8; 8] = b"PRGLSFX1";
/// Магическая сигнатура 40-байтного трейлера SFX v2 (старый префикс ProgramList, поддерживается для совместимости).
pub const SFX_MAGIC_V2_LEGACY: &[u8; 8] = b"PRGLSFX2";
/// Магическая сигнатура 40-байтного трейлера SFX v2 для SoftVault (индексированный, прямое чтение без полной распаковки).
pub const SFX_MAGIC_V2: &[u8; 8] = b"SFVTSFX2";
pub const SFX_FOOTER_SIZE: u64 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SfxVersion {
    V1,
    V2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SfxFooter {
    pub version: SfxVersion,
    pub flags: u32,
    /// Смещение начала полезной нагрузки (= размер чистого ProgramList.exe).
    pub payload_offset: u64,
    /// Для V1: размер .plcfg; для V2: смещение JSON-оглавления `SfxToc`.
    pub second_field: u64,
    /// Для V1: CRC32 .plcfg; для V2: размер JSON-оглавления `SfxToc` (в байтах).
    pub third_field: u32,
    /// Для V2: CRC32 JSON-оглавления `SfxToc`.
    pub fourth_field: u32,
}

impl SfxFooter {
    pub fn to_bytes_v2(&self) -> [u8; 40] {
        let mut buf = [0u8; 40];
        buf[0..8].copy_from_slice(SFX_MAGIC_V2);
        buf[8..12].copy_from_slice(&2u32.to_le_bytes());
        buf[12..16].copy_from_slice(&self.flags.to_le_bytes());
        buf[16..24].copy_from_slice(&self.payload_offset.to_le_bytes());
        buf[24..32].copy_from_slice(&self.second_field.to_le_bytes());
        buf[32..36].copy_from_slice(&self.third_field.to_le_bytes());
        buf[36..40].copy_from_slice(&self.fourth_field.to_le_bytes());
        buf
    }

    pub fn from_bytes(buf: &[u8; 40]) -> Option<Self> {
        let magic = &buf[0..8];
        let version = if magic == SFX_MAGIC_V2 || magic == SFX_MAGIC_V2_LEGACY {
            SfxVersion::V2
        } else if magic == SFX_MAGIC_V1 {
            SfxVersion::V1
        } else {
            return None;
        };
        let flags = u32::from_le_bytes(buf[12..16].try_into().ok()?);
        let payload_offset = u64::from_le_bytes(buf[16..24].try_into().ok()?);
        let second_field = u64::from_le_bytes(buf[24..32].try_into().ok()?);
        let third_field = u32::from_le_bytes(buf[32..36].try_into().ok()?);
        let fourth_field = u32::from_le_bytes(buf[36..40].try_into().ok()?);

        Some(Self {
            version,
            flags,
            payload_offset,
            second_field,
            third_field,
            fourth_field,
        })
    }
}

/// Запись одного `.7z` пакета внутри SFX v2 `.exe`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SfxPackageSlice {
    pub offset: u64,
    pub size: u64,
}

/// Оглавление (Table of Contents) внутри SFX v2 `.exe`.
/// Позволяет мгновенно читать каталог/иконки в память и распаковывать конкретные пакеты
/// напрямую из `.exe` без промежуточного копирования гигабайт на диск.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SfxToc {
    pub meta_offset: u64,
    pub meta_size: u64,
    pub packages: HashMap<String, SfxPackageSlice>,
}

/// Загруженные в память данные портативного SFX v2 (без записи на диск!).
#[derive(Debug, Clone)]
pub struct EmbeddedSfxState {
    pub exe_path: PathBuf,
    #[allow(dead_code)]
    pub footer: SfxFooter,
    pub toc: SfxToc,
    pub catalog: Catalog,
    /// Сырые байты PNG-иконок (`filename -> bytes`), загруженные прямо из `.exe` в RAM.
    pub icons_png: HashMap<String, Vec<u8>>,
}

/// Ограниченный срез файла (`Read + Seek`), позволяющий `sevenz-rust2` распаковывать
/// встроенный `.7z` пакет напрямую изнутри `.exe` без копирования архива на диск!
pub struct FileSlice {
    file: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl FileSlice {
    pub fn open(path: &Path, start: u64, len: u64) -> Result<Self> {
        let mut file = File::open(path)
            .with_context(|| format!("Не удалось открыть файл {}", path.display()))?;
        file.seek(SeekFrom::Start(start))?;
        Ok(Self {
            file,
            start,
            len,
            pos: 0,
        })
    }
}

impl Read for FileSlice {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        let max_to_read = ((self.len - self.pos) as usize).min(buf.len());
        let n = self.file.read(&mut buf[..max_to_read])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for FileSlice {
    fn seek(&mut self, style: SeekFrom) -> std::io::Result<u64> {
        let new_pos: i64 = match style {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(n) => (self.len as i64) + n,
            SeekFrom::Current(n) => (self.pos as i64) + n,
        };
        if new_pos < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Seek before start of FileSlice",
            ));
        }
        let clamped = (new_pos as u64).min(self.len);
        self.file.seek(SeekFrom::Start(self.start + clamped))?;
        self.pos = clamped;
        Ok(self.pos)
    }
}

/// Проверяет, содержит ли указанный `.exe` встроенную конфигурацию ProgramList (V1 или V2).
pub fn inspect_sfx(exe_path: &Path) -> Result<Option<SfxFooter>> {
    let mut file = File::open(exe_path)
        .with_context(|| format!("Не удалось открыть файл {}", exe_path.display()))?;
    let total_len = file.metadata()?.len();
    if total_len < SFX_FOOTER_SIZE {
        return Ok(None);
    }

    file.seek(SeekFrom::End(-(SFX_FOOTER_SIZE as i64)))?;
    let mut footer_bytes = [0u8; 40];
    file.read_exact(&mut footer_bytes)?;

    let Some(footer) = SfxFooter::from_bytes(&footer_bytes) else {
        return Ok(None);
    };

    match footer.version {
        SfxVersion::V1 => {
            if footer.payload_offset + footer.second_field + SFX_FOOTER_SIZE != total_len {
                return Ok(None);
            }
        }
        SfxVersion::V2 => {
            let toc_offset = footer.second_field;
            let toc_size = footer.third_field as u64;
            if footer.payload_offset > toc_offset
                || toc_offset + toc_size + SFX_FOOTER_SIZE != total_len
            {
                return Ok(None);
            }
        }
    }

    Ok(Some(footer))
}

/// Проверяет текущий запущенный исполняемый файл на наличие встроенного SFX-архива.
pub fn inspect_current_exe() -> Result<Option<SfxFooter>> {
    let exe = std::env::current_exe()?;
    inspect_sfx(&exe)
}

/// Собирает единый автономный SFX v2 `.exe` («Собрать конфигурацию»):
/// 1. Чистый `ProgramList.exe` (без предыдущего payload).
/// 2. Маленький LZMA2 архив метаданных: только `manifest.json`, `catalog.json` и `icons/*.png`
///    (НЕ упаковывает `ignored.json` и лишние рабочие настройки!).
/// 3. Каждый уже сжатый пакет `packages/<id>.7z` дописывается напрямую (без пересжатия, мгновенно!).
/// 4. JSON-оглавление `SfxToc` + 40-байтный футер `PRGLSFX2`.
pub fn build_sfx_v2_bundle(
    stub_exe_path: &Path,
    store: &DataStore,
    catalog: &Catalog,
    output_exe_path: &Path,
    lzma2_level: u32,
) -> Result<u64> {
    if let Some(parent) = output_exe_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let clean_exe_len = match inspect_sfx(stub_exe_path)? {
        Some(existing) => existing.payload_offset,
        None => fs::metadata(stub_exe_path)?.len(),
    };

    // 1. Готовим компактный meta_7z в памяти (только manifest.json + catalog.json + icons/*.png)
    let meta_7z_bytes = build_meta_7z_in_memory(store, catalog, lzma2_level)?;

    let mut src_exe = File::open(stub_exe_path)
        .with_context(|| format!("Не удалось открыть stub exe: {}", stub_exe_path.display()))?;
    let mut out = File::create(output_exe_path)
        .with_context(|| format!("Не удалось создать итоговый .exe: {}", output_exe_path.display()))?;

    // Копируем чистый ProgramList.exe
    copy_exact_bytes(&mut src_exe, &mut out, clean_exe_len)?;
    let mut cursor_pos = clean_exe_len;

    // 2. Пишем meta_7z
    let meta_offset = cursor_pos;
    out.write_all(&meta_7z_bytes)?;
    let meta_size = meta_7z_bytes.len() as u64;
    cursor_pos += meta_size;

    // 3. Потоково дописываем каждый пакет (.7z или .raw) и запоминаем его (offset, size)
    let mut packages_toc: HashMap<String, SfxPackageSlice> = HashMap::new();
    let mut buf = vec![0u8; 512 * 1024];
    for prog in &catalog.programs {
        if !prog.kind.has_package_archive() {
            continue;
        }
        let pkg_path = store.package_file_path(&prog.id, prog.package_compressed);
        if !pkg_path.is_file() {
            continue;
        }
        let pkg_offset = cursor_pos;
        let mut pkg_file = File::open(&pkg_path)?;
        let mut pkg_size = 0u64;
        loop {
            let n = pkg_file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            pkg_size += n as u64;
        }
        cursor_pos += pkg_size;
        packages_toc.insert(
            prog.id.clone(),
            SfxPackageSlice {
                offset: pkg_offset,
                size: pkg_size,
            },
        );
    }

    // 4. Пишем JSON-оглавление SfxToc и его CRC32
    let toc = SfxToc {
        meta_offset,
        meta_size,
        packages: packages_toc,
    };
    let toc_bytes = serde_json::to_vec(&toc)?;
    let toc_offset = cursor_pos;
    let toc_size = toc_bytes.len() as u32;
    let mut hasher = Hasher::new();
    hasher.update(&toc_bytes);
    let toc_crc32 = hasher.finalize();

    out.write_all(&toc_bytes)?;
    cursor_pos += toc_size as u64;

    // 5. Пишем 40-байтный футер PRGLSFX2
    let footer = SfxFooter {
        version: SfxVersion::V2,
        flags: 0,
        payload_offset: clean_exe_len,
        second_field: toc_offset,
        third_field: toc_size,
        fourth_field: toc_crc32,
    };
    out.write_all(&footer.to_bytes_v2())?;
    out.flush()?;

    Ok(cursor_pos + SFX_FOOTER_SIZE)
}

fn build_meta_7z_in_memory(
    store: &DataStore,
    catalog: &Catalog,
    lzma2_level: u32,
) -> Result<Vec<u8>> {
    let manifest = ConfigManifest {
        format_version: 2,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        created_at: Utc::now(),
        machine_name: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows-PC".into()),
        program_count: catalog.programs.len(),
    };

    // Очищаем manual_installed и временные пути при сборке нового портативного пакета?
    // Нет — оставляем catalog как есть, кроме ignored.json и settings.json (они вообще не включаются!).
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    let catalog_bytes = serde_json::to_vec_pretty(catalog)?;

    let mut entries: Vec<SevenZArchiveEntry> = Vec::new();
    let mut readers: Vec<SourceReader<Cursor<Vec<u8>>>> = Vec::new();

    entries.push(SevenZArchiveEntry::new_file("manifest.json"));
    readers.push(SourceReader::new(Cursor::new(manifest_bytes)));

    entries.push(SevenZArchiveEntry::new_file("catalog.json"));
    readers.push(SourceReader::new(Cursor::new(catalog_bytes)));

    for prog in &catalog.programs {
        if let Some(ref icon_file) = prog.icon_file {
            let icon_path = store.icon_path(icon_file);
            if let Ok(bytes) = fs::read(&icon_path) {
                entries.push(SevenZArchiveEntry::new_file(&format!("icons/{}", icon_file)));
                readers.push(SourceReader::new(Cursor::new(bytes)));
            }
        }
    }

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = SevenZWriter::new(&mut cursor)?;
        writer.set_content_methods(vec![LZMA2Options::with_preset(lzma2_level.clamp(1, 9)).into()]);
        writer.push_archive_entries(entries, SeqReader::new(readers))?;
        writer.finish()?;
    }

    Ok(cursor.into_inner())
}

/// Мгновенно открывает встроенный SFX v2 прямо из `.exe` в оперативную память,
/// НЕ распаковывая пакеты на диск!
pub fn load_embedded_sfx_v2(exe_path: &Path) -> Result<EmbeddedSfxState> {
    let footer = inspect_sfx(exe_path)?
        .ok_or_else(|| anyhow!("Файл не содержит встроенной конфигурации"))?;
    if footer.version != SfxVersion::V2 {
        return Err(anyhow!("Ожидался формат SFX v2"));
    }

    let toc_offset = footer.second_field;
    let toc_size = footer.third_field as usize;
    let expected_crc = footer.fourth_field;

    let mut file = File::open(exe_path)?;
    file.seek(SeekFrom::Start(toc_offset))?;
    let mut toc_bytes = vec![0u8; toc_size];
    file.read_exact(&mut toc_bytes)?;

    let mut hasher = Hasher::new();
    hasher.update(&toc_bytes);
    if hasher.finalize() != expected_crc {
        return Err(anyhow!("Повреждено оглавление встроенной конфигурации (CRC32)"));
    }

    let toc: SfxToc = serde_json::from_slice(&toc_bytes)
        .context("Ошибка разбора оглавления SfxToc")?;

    // Читаем только компактный meta_7z в RAM и извлекаем catalog.json + icons/*.png в память
    let meta_slice = FileSlice::open(exe_path, toc.meta_offset, toc.meta_size)?;
    let mut reader = SevenZReader::new(meta_slice, Password::empty())
        .context("Не удалось открыть метаданные встроенной конфигурации")?;

    let mut catalog: Option<Catalog> = None;
    let mut icons_png: HashMap<String, Vec<u8>> = HashMap::new();

    reader.for_each_entries(|entry, r| {
        if entry.is_directory() {
            return Ok(true);
        }
        let name = entry.name().replace('\\', "/");
        let mut data = Vec::new();
        r.read_to_end(&mut data)?;

        if name == "catalog.json" {
            if let Ok(parsed) = serde_json::from_slice::<Catalog>(&data) {
                catalog = Some(parsed);
            }
        } else if let Some(icon_name) = name.strip_prefix("icons/") {
            icons_png.insert(icon_name.to_string(), data);
        }
        Ok(true)
    })?;

    let catalog = catalog.ok_or_else(|| anyhow!("Во встроенной конфигурации отсутствует catalog.json"))?;

    Ok(EmbeddedSfxState {
        exe_path: exe_path.to_path_buf(),
        footer,
        toc,
        catalog,
        icons_png,
    })
}

/// Распаковывает ОДИН конкретный `.7z` пакет программы напрямую изнутри SFX v2 `.exe`
/// в целевую папку `dest_dir`, без промежуточного копирования `.7z` на диск!
pub fn decompress_embedded_package(
    exe_path: &Path,
    slice: &SfxPackageSlice,
    dest_dir: &Path,
) -> Result<()> {
    fs::create_dir_all(dest_dir)?;
    let file_slice = FileSlice::open(exe_path, slice.offset, slice.size)?;
    sevenz_rust2::decompress(file_slice, dest_dir)
        .context("Ошибка распаковки встроенного пакета из SFX")?;
    Ok(())
}

/// Копирует ОДИН несжатый (`.raw`) файл напрямую изнутри SFX v2 `.exe` в указанный путь `dest_file`.
pub fn copy_embedded_raw_file(
    exe_path: &Path,
    slice: &SfxPackageSlice,
    dest_file: &Path,
) -> Result<()> {
    if let Some(parent) = dest_file.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut src = FileSlice::open(exe_path, slice.offset, slice.size)?;
    let mut dst = File::create(dest_file)?;
    std::io::copy(&mut src, &mut dst)?;
    dst.flush()?;
    Ok(())
}

/// Проверяет прямо внутри SFX `.exe`, содержит ли встроенный `.7z` пакет более одного файла или подпапки.
pub fn embedded_package_has_multiple_items(exe_path: &Path, slice: &SfxPackageSlice) -> bool {
    let Ok(file_slice) = FileSlice::open(exe_path, slice.offset, slice.size) else {
        return false;
    };
    let Ok(reader) = SevenZReader::new(file_slice, Password::empty()) else {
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

/// Переводит портативный SFX-файл в обычный Рабочий режим (односторонне!):
/// 1. Извлекает каталог, иконки и все пакеты в папку `data/` рядом с текущим `.exe`.
/// 2. Создаёт рядом чистую копию бинарника без встроенных данных (`0..payload_offset`).
/// 3. Запускает фоновый PowerShell-скрипт, который после выхода текущего процесса заменяет
///    текущий `.exe` чистой версией и сразу перезапускает программу в Рабочем режиме.
pub fn convert_portable_to_workspace(embedded: &EmbeddedSfxState) -> Result<PathBuf> {
    let exe_dir = embedded
        .exe_path
        .parent()
        .ok_or_else(|| anyhow!("Не удалось определить папку текущего .exe"))?;
    let store = DataStore::new(exe_dir.join("data"))?;

    // 1. Сохраняем каталог
    store.save_catalog(&embedded.catalog)?;

    // 2. Сохраняем иконки в data/icons/
    for (icon_name, bytes) in &embedded.icons_png {
        fs::write(store.icon_path(icon_name), bytes)?;
    }

    // 3. Копируем каждый пакет (.7z или .raw) из .exe в data/packages/
    for (prog_id, slice) in &embedded.toc.packages {
        let compressed = embedded
            .catalog
            .programs
            .iter()
            .find(|p| &p.id == prog_id)
            .map(|p| p.package_compressed)
            .unwrap_or(true);
        let mut src = FileSlice::open(&embedded.exe_path, slice.offset, slice.size)?;
        let mut dst = File::create(store.package_file_path(prog_id, compressed))?;
        std::io::copy(&mut src, &mut dst)?;
        dst.flush()?;
    }

    // 4. Создаём чистую копию бинарника (без встроенных данных!) во временный файл рядом
    let clean_tmp = exe_dir.join(format!(
        "SoftVault_clean_{}.tmp",
        std::process::id()
    ));
    copy_clean_self_exe(&clean_tmp)?;

    // 5. Запускаем скрытый PowerShell, который дождётся выхода процесса, заменит .exe и перезапустит его
    let pid = std::process::id();
    let exe_str = embedded.exe_path.to_string_lossy().replace('\'', "''");
    let tmp_str = clean_tmp.to_string_lossy().replace('\'', "''");

    let ps_script = format!(
        "try {{ Wait-Process -Id {} -Timeout 30 -ErrorAction SilentlyContinue }} catch {{}}; \
         Start-Sleep -Milliseconds 350; \
         for ($i = 0; $i -lt 15; $i++) {{ \
           try {{ Move-Item -LiteralPath '{}' -Destination '{}' -Force -ErrorAction Stop; break }} \
           catch {{ Start-Sleep -Milliseconds 300 }} \
         }}; \
         Start-Process -FilePath '{}'",
        pid, tmp_str, exe_str, exe_str
    );

    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_script])
        .spawn()
        .context("Не удалось запустить процесс замены .exe")?;

    Ok(store.root().to_path_buf())
}

/// Извлекает встроенный `.plcfg` (7z) архив из устаревшего SFX v1 `.exe`.
pub fn extract_sfx_v1_payload(exe_path: &Path, dest_7z_path: &Path) -> Result<SfxFooter> {
    let footer = inspect_sfx(exe_path)?
        .ok_or_else(|| anyhow!("Файл не содержит встроенной конфигурации ProgramList"))?;
    if footer.version != SfxVersion::V1 {
        return Err(anyhow!("Ожидался формат SFX v1"));
    }

    if let Some(parent) = dest_7z_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut src = File::open(exe_path)?;
    src.seek(SeekFrom::Start(footer.payload_offset))?;

    let mut out = File::create(dest_7z_path)?;
    let mut hasher = Hasher::new();
    let mut remaining = footer.second_field;
    let mut buf = vec![0u8; 256 * 1024];

    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = src.read(&mut buf[..to_read])?;
        if n == 0 {
            return Err(anyhow!("Неожиданный конец файла при извлечении SFX-конфигурации"));
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    out.flush()?;

    if hasher.finalize() != footer.third_field {
        let _ = fs::remove_file(dest_7z_path);
        return Err(anyhow!("Ошибка контрольной суммы CRC32"));
    }

    Ok(footer)
}

/// Копирует чистую версию `ProgramList.exe` (без встроенного SFX payload) в целевой путь.
pub fn copy_clean_self_exe(dest_exe_path: &Path) -> Result<()> {
    let current = std::env::current_exe()?;
    let clean_len = match inspect_sfx(&current)? {
        Some(footer) => footer.payload_offset,
        None => fs::metadata(&current)?.len(),
    };

    if let Some(parent) = dest_exe_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut src = File::open(&current)?;
    let mut out = File::create(dest_exe_path)?;
    copy_exact_bytes(&mut src, &mut out, clean_len)?;
    out.flush()?;
    Ok(())
}

fn copy_exact_bytes(src: &mut File, dst: &mut File, mut remaining: u64) -> Result<()> {
    let mut buf = vec![0u8; 256 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = src.read(&mut buf[..to_read])?;
        if n == 0 {
            return Err(anyhow!("Неожиданный конец файла при копировании бинарника"));
        }
        dst.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::compress_file_lzma2;
    use crate::model::{PackageKind, ProgramEntry, StandaloneMode};

    #[test]
    fn sfx_v2_direct_read_and_extract_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("sv_sfx2_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let stub = tmp.join("stub.exe");
        let stub_bytes = b"MZ_FAKE_PE_BINARY_CONTENT_1234567890";
        fs::write(&stub, stub_bytes).unwrap();

        let store = DataStore::new(tmp.join("store")).unwrap();
        let src_tool = tmp.join("tool.txt");
        fs::write(&src_tool, "DIRECT_READ_PAYLOAD_TEST".repeat(100)).unwrap();

        let mut entry = ProgramEntry::new(
            "DirectTool".into(),
            PackageKind::StandaloneOrScript {
                original_filename: "tool.txt".into(),
                mode: StandaloneMode::PortableApp {
                    target_dir: String::new(),
                    create_shortcut: false,
                },
            },
        );
        compress_file_lzma2(&src_tool, &store.package_path(&entry.id), 7).unwrap();
        // Сохраняем тестовую иконку
        let icon_name = entry.default_icon_filename();
        fs::write(store.icon_path(&icon_name), b"FAKE_PNG_ICON").unwrap();
        entry.icon_file = Some(icon_name.clone());

        let catalog = Catalog {
            schema_version: 1,
            programs: vec![entry.clone()],
        };
        store.save_catalog(&catalog).unwrap();

        let bundle = tmp.join("bundle_v2.exe");
        build_sfx_v2_bundle(&stub, &store, &catalog, &bundle, 7).unwrap();

        let footer = inspect_sfx(&bundle).unwrap().expect("V2 footer missing");
        assert_eq!(footer.version, SfxVersion::V2);
        assert_eq!(footer.payload_offset, stub_bytes.len() as u64);

        // Загружаем напрямую в память без распаковки на диск!
        let embedded = load_embedded_sfx_v2(&bundle).unwrap();
        assert_eq!(embedded.catalog.programs.len(), 1);
        assert_eq!(embedded.catalog.programs[0].name, "DirectTool");
        assert_eq!(embedded.icons_png.get(&icon_name).unwrap(), b"FAKE_PNG_ICON");

        // Распаковываем один пакет напрямую изнутри .exe!
        let slice = embedded.toc.packages.get(&entry.id).unwrap();
        let out_dir = tmp.join("direct_out");
        decompress_embedded_package(&bundle, slice, &out_dir).unwrap();
        assert_eq!(
            fs::read_to_string(out_dir.join("tool.txt")).unwrap(),
            "DIRECT_READ_PAYLOAD_TEST".repeat(100)
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
