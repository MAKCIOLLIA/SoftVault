use crate::archive::{archive_has_multiple_items, decompress_7z};
use crate::model::{PackageKind, ProgramEntry, StandaloneMode};
use crate::scanner::{expand_env_vars, find_main_executable};
use crate::sfx::{
    copy_embedded_raw_file, decompress_embedded_package, embedded_package_has_multiple_items,
    SfxPackageSlice,
};
use anyhow::{anyhow, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Источник `.7z` пакета: либо файл в `data/packages/` (Рабочий режим),
/// либо прямой срез внутри самого `.exe` (Портативный SFX v2 режим — без копирования на диск!).
#[derive(Debug, Clone)]
pub enum PackageSource {
    File(PathBuf),
    Embedded {
        exe_path: PathBuf,
        slice: SfxPackageSlice,
    },
    None,
}

impl PackageSource {
    fn exists(&self) -> bool {
        match self {
            PackageSource::File(p) => p.exists(),
            PackageSource::Embedded { exe_path, .. } => exe_path.exists(),
            PackageSource::None => false,
        }
    }

    fn extract_to(&self, dest_dir: &Path, raw_filename: &str, compressed: bool) -> Result<()> {
        if compressed {
            match self {
                PackageSource::File(p) => decompress_7z(p, dest_dir),
                PackageSource::Embedded { exe_path, slice } => {
                    decompress_embedded_package(exe_path, slice, dest_dir)
                }
                PackageSource::None => Err(anyhow!("Пакет программы отсутствует")),
            }
        } else {
            fs::create_dir_all(dest_dir)?;
            let safe_file = Path::new(raw_filename)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("program.exe");
            let dest_file = dest_dir.join(safe_file);
            match self {
                PackageSource::File(p) => {
                    fs::copy(p, &dest_file).with_context(|| {
                        format!("Не удалось скопировать файл в {}", dest_file.display())
                    })?;
                    Ok(())
                }
                PackageSource::Embedded { exe_path, slice } => {
                    copy_embedded_raw_file(exe_path, slice, &dest_file)
                }
                PackageSource::None => Err(anyhow!("Пакет программы отсутствует")),
            }
        }
    }

    fn has_multiple_items(&self, compressed: bool) -> bool {
        if !compressed {
            return false;
        }
        match self {
            PackageSource::File(p) => archive_has_multiple_items(p),
            PackageSource::Embedded { exe_path, slice } => {
                embedded_package_has_multiple_items(exe_path, slice)
            }
            PackageSource::None => false,
        }
    }
}

/// Опции установки, выбранные пользователем в диалоге пути.
#[derive(Debug, Clone, Default)]
pub struct InstallOptions {
    /// Переопределённый путь копирования/распаковки (выбранный пользователем).
    pub target_dir: Option<String>,
    /// Создание ярлыка на рабочем столе (только для PackedInstalled, запрашивается при установке).
    pub create_desktop_shortcut: Option<bool>,
    /// Создание ярлыка в меню «Пуск» (только для PackedInstalled, запрашивается при установке).
    pub create_start_menu_shortcut: Option<bool>,
}

/// Результат установки: человекочитаемое сообщение и итоговая папка (если применимо).
#[derive(Debug, Clone)]
pub struct InstallOutcome {
    pub message: String,
    pub final_dir: Option<String>,
}

/// Выполняет установку / распаковку / копирование программы в зависимости от её `PackageKind`.
/// Работает как с файлами из `data/packages/` (Рабочий режим), так и напрямую изнутри SFX `.exe` (Портативный режим).
pub fn install_program(
    entry: &ProgramEntry,
    source: &PackageSource,
    options: &InstallOptions,
) -> Result<InstallOutcome> {
    match &entry.kind {
        PackageKind::ListOnly => Ok(InstallOutcome {
            message: format!(
                "«{}» добавлена как запись в списке — отмечена установленной.",
                entry.name
            ),
            final_dir: None,
        }),

        PackageKind::PackedInstalled {
            original_install_dir,
            main_executable,
            create_desktop_shortcut,
            create_start_menu_shortcut,
        } => {
            if !source.exists() {
                return Err(anyhow!("Пакет программы не найден"));
            }
            let raw_dir = options
                .target_dir
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(original_install_dir);
            let target_dir = PathBuf::from(expand_env_vars(raw_dir.trim().trim_matches('"')));
            source.extract_to(&target_dir, "", true)?;

            let exe_path = main_executable
                .as_ref()
                .map(|m| {
                    if Path::new(m).is_absolute() {
                        PathBuf::from(m)
                    } else {
                        target_dir.join(m)
                    }
                })
                .filter(|p| p.exists())
                .or_else(|| find_main_executable(&target_dir, &entry.name));

            let make_desktop = options
                .create_desktop_shortcut
                .unwrap_or(*create_desktop_shortcut);
            let make_start_menu = options
                .create_start_menu_shortcut
                .unwrap_or(*create_start_menu_shortcut);

            if let Some(ref exe) = exe_path {
                if make_desktop {
                    let _ = create_desktop_lnk(&entry.name, exe);
                }
                if make_start_menu {
                    let _ = create_start_menu_lnk(&entry.name, exe);
                }
            }

            Ok(InstallOutcome {
                message: format!("«{}» распакована в {}", entry.name, target_dir.display()),
                final_dir: Some(target_dir.to_string_lossy().to_string()),
            })
        }

        PackageKind::ExternalInstaller {
            original_filename,
            silent_args,
        } => {
            if !source.exists() {
                return Err(anyhow!("Файл установщика не найден"));
            }
            let temp_dir = std::env::temp_dir()
                .join(format!("sv_inst_{}_{}", entry.id, uuid::Uuid::new_v4()));
            source.extract_to(&temp_dir, original_filename, entry.package_compressed)?;

            let installer_file = resolve_entry_file(&temp_dir, original_filename)
                .ok_or_else(|| {
                    anyhow!(
                        "Внутри пакета не найден файл установщика: {}",
                        original_filename
                    )
                })?;

            let run_result = run_any_installer(&installer_file, &temp_dir, silent_args.as_deref());
            let _ = fs::remove_dir_all(&temp_dir);

            let message = match run_result? {
                Some(0) | None => format!("Установщик «{}» успешно завершил работу.", entry.name),
                Some(code) => format!("Установщик «{}» завершился с кодом {}.", entry.name, code),
            };
            Ok(InstallOutcome {
                message,
                final_dir: None,
            })
        }

        PackageKind::StandaloneOrScript {
            original_filename,
            mode,
        } => {
            if !source.exists() {
                return Err(anyhow!("Пакет не найден"));
            }
            let saved_dir = match mode {
                StandaloneMode::PortableApp { target_dir, .. } => target_dir.as_str(),
                StandaloneMode::ConsoleScript { target_dir, .. } => target_dir.as_str(),
            };
            let raw_dir = options
                .target_dir
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    if saved_dir.trim().is_empty() {
                        None
                    } else {
                        Some(saved_dir)
                    }
                })
                .ok_or_else(|| anyhow!("Не указана папка, куда поместить содержимое"))?;

            let base_dest = PathBuf::from(expand_env_vars(raw_dir.trim().trim_matches('"')));

            // Если в пакете несколько файлов или подпапки — создаём подпапку с именем программы
            // (если выбранная папка уже не называется так же, чтобы не дублировать вложенность).
            let dest = if source.has_multiple_items(entry.package_compressed) {
                let safe_name = sanitize_filename(entry.name.trim());
                let already_named = base_dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case(&safe_name))
                    .unwrap_or(false);
                if safe_name.is_empty() || already_named {
                    base_dest
                } else {
                    base_dest.join(safe_name)
                }
            } else {
                base_dest
            };

            source.extract_to(&dest, original_filename, entry.package_compressed)?;
            Ok(InstallOutcome {
                message: format!("Содержимое «{}» помещено в {}", entry.name, dest.display()),
                final_dir: Some(dest.to_string_lossy().to_string()),
            })
        }
    }
}

/// Ищет указанный файл внутри распакованной папки (поддерживает относительные пути вроде `bin/app.exe`).
fn resolve_entry_file(base_dir: &Path, rel_or_name: &str) -> Option<PathBuf> {
    let trimmed = rel_or_name.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let direct = base_dir.join(trimmed);
    if direct.is_file() {
        return Some(direct);
    }
    // Если имя не совпало напрямую, ищем по имени файла на первом уровне
    let target_lower = trimmed.to_lowercase();
    if let Ok(entries) = fs::read_dir(base_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_file() {
                if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                    if n.to_lowercase() == target_lower {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

/// Универсальный запуск установщика любого формата Windows:
/// `.exe` (с автоматическим UAC RunAs при ошибке 740), `.msi`, `.msp`, `.msix`/`.appx`,
/// `.bat`/`.cmd`, `.ps1`, `.vbs`/`.js`/`.wsf`, `.reg`, а также любые другие файлы через Shell.
fn run_any_installer(
    installer_file: &Path,
    work_dir: &Path,
    silent_args: Option<&str>,
) -> Result<Option<i32>> {
    let ext = installer_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let args_str = silent_args.unwrap_or("").trim();

    match ext.as_str() {
        "msi" => {
            let mut cmd = Command::new("msiexec");
            cmd.arg("/i").arg(installer_file).current_dir(work_dir);
            if !args_str.is_empty() {
                for a in args_str.split_whitespace() {
                    cmd.arg(a);
                }
            }
            let status = cmd.status().context("Не удалось запустить msiexec для .msi")?;
            Ok(status.code())
        }
        "msp" => {
            let mut cmd = Command::new("msiexec");
            cmd.arg("/p").arg(installer_file).current_dir(work_dir);
            if !args_str.is_empty() {
                for a in args_str.split_whitespace() {
                    cmd.arg(a);
                }
            }
            let status = cmd.status().context("Не удалось запустить msiexec для .msp")?;
            Ok(status.code())
        }
        "bat" | "cmd" => {
            let mut cmd = Command::new("cmd.exe");
            cmd.arg("/C").arg(installer_file).current_dir(work_dir);
            if !args_str.is_empty() {
                for a in args_str.split_whitespace() {
                    cmd.arg(a);
                }
            }
            let status = cmd.status().context("Не удалось запустить .bat/.cmd установщик")?;
            Ok(status.code())
        }
        "ps1" => {
            let mut cmd = Command::new("powershell.exe");
            cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(installer_file)
                .current_dir(work_dir);
            if !args_str.is_empty() {
                for a in args_str.split_whitespace() {
                    cmd.arg(a);
                }
            }
            let status = cmd.status().context("Не удалось запустить PowerShell-установщик")?;
            Ok(status.code())
        }
        "vbs" | "wsf" | "js" => {
            let mut cmd = Command::new("wscript.exe");
            cmd.arg(installer_file).current_dir(work_dir);
            let status = cmd.status().context("Не удалось запустить WScript-установщик")?;
            Ok(status.code())
        }
        "reg" => {
            let status = Command::new("regedit.exe")
                .arg(installer_file)
                .status()
                .or_else(|_| run_via_powershell_start_process(installer_file, work_dir, None, true))?;
            Ok(status.code())
        }
        "exe" => {
            let mut cmd = Command::new(installer_file);
            cmd.current_dir(work_dir);
            if !args_str.is_empty() {
                for a in args_str.split_whitespace() {
                    cmd.arg(a);
                }
            }
            match cmd.status() {
                Ok(status) => Ok(status.code()),
                Err(e) if e.raw_os_error() == Some(740) => {
                    // ERROR_ELEVATION_REQUIRED: установщик требует права администратора (UAC)
                    let status = run_via_powershell_start_process(
                        installer_file,
                        work_dir,
                        if args_str.is_empty() { None } else { Some(args_str) },
                        true,
                    )?;
                    Ok(status.code())
                }
                Err(e) => Err(e).with_context(|| {
                    format!("Не удалось запустить установщик {}", installer_file.display())
                }),
            }
        }
        // .msix, .appx, .msixbundle, .jar, .iso, архивы и любые другие форматы — через ассоциации Windows Shell
        _ => {
            let status = run_via_powershell_start_process(
                installer_file,
                work_dir,
                if args_str.is_empty() { None } else { Some(args_str) },
                false,
            )?;
            Ok(status.code())
        }
    }
}

fn run_via_powershell_start_process(
    file: &Path,
    work_dir: &Path,
    args: Option<&str>,
    elevate: bool,
) -> std::io::Result<std::process::ExitStatus> {
    let f = file.to_string_lossy().replace('\'', "''");
    let wd = work_dir.to_string_lossy().replace('\'', "''");
    let mut ps = format!("Start-Process -FilePath '{}' -WorkingDirectory '{}' -Wait", f, wd);
    if let Some(a) = args {
        let escaped = a.replace('\'', "''");
        ps.push_str(&format!(" -ArgumentList '{}'", escaped));
    }
    if elevate {
        ps.push_str(" -Verb RunAs");
    }
    Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
        .status()
}

/// Открывает папку в Проводнике Windows или URL в браузере по умолчанию.
pub fn open_in_shell(target: &str) -> Result<()> {
    Command::new("cmd")
        .args(["/C", "start", "", target])
        .spawn()
        .with_context(|| format!("Не удалось открыть {}", target))?;
    Ok(())
}

fn create_desktop_lnk(name: &str, target: &Path) -> Result<()> {
    let Some(desktop) = dirs::desktop_dir() else {
        return Ok(());
    };
    let lnk = desktop.join(format!("{}.lnk", sanitize_filename(name)));
    create_windows_shortcut(&lnk, target)
}

fn create_start_menu_lnk(name: &str, target: &Path) -> Result<()> {
    let Some(roaming) = dirs::data_dir() else {
        return Ok(());
    };
    let programs_dir = roaming
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs");
    let _ = fs::create_dir_all(&programs_dir);
    let lnk = programs_dir.join(format!("{}.lnk", sanitize_filename(name)));
    create_windows_shortcut(&lnk, target)
}

fn create_windows_shortcut(lnk_path: &Path, target: &Path) -> Result<()> {
    let lnk_str = lnk_path.to_string_lossy().replace('\'', "''");
    let target_str = target.to_string_lossy().replace('\'', "''");
    let work_dir = target
        .parent()
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();

    let ps_script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.Save()",
        lnk_str, target_str, work_dir
    );

    Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_script])
        .status()?;
    Ok(())
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect()
}
