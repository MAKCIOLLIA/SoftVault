use crate::model::{
    Catalog, DetectedProgram, IgnoredList, InstallStatus, PackageKind, ProgramEntry, StandaloneMode,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

const UNINSTALL_PATHS: &[(&str, winreg::HKEY, &str)] = &[
    (
        "HKLM64",
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        "HKLM32",
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        "HKCU",
        HKEY_CURRENT_USER,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
];

/// Сканирует реестр Windows и возвращает список установленных программ.
pub fn scan_installed_programs(include_system_components: bool) -> Vec<DetectedProgram> {
    let mut results: Vec<DetectedProgram> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();

    for &(scope, hkey, subkey_path) in UNINSTALL_PATHS {
        let root = RegKey::predef(hkey);
        let Ok(uninstall_key) = root.open_subkey_with_flags(subkey_path, KEY_READ) else {
            continue;
        };

        for subkey_name in uninstall_key.enum_keys().flatten() {
            let Ok(app_key) = uninstall_key.open_subkey_with_flags(&subkey_name, KEY_READ) else {
                continue;
            };

            let display_name: String = match app_key.get_value("DisplayName") {
                Ok(v) => v,
                Err(_) => continue,
            };
            let display_name = display_name.trim().to_string();
            if display_name.is_empty() {
                continue;
            }

            let system_component: u32 = app_key.get_value("SystemComponent").unwrap_or(0);
            let parent_key: Option<String> = app_key.get_value("ParentKeyName").ok();
            let release_type: Option<String> = app_key.get_value("ReleaseType").ok();

            let is_system = system_component == 1
                || parent_key.is_some()
                || release_type
                    .as_deref()
                    .map(|s| s.eq_ignore_ascii_case("Security Update") || s.eq_ignore_ascii_case("Update"))
                    .unwrap_or(false);

            if is_system && !include_system_components {
                continue;
            }

            let norm_name = normalize_name(&display_name);
            if !seen_names.insert(norm_name) {
                continue;
            }

            let display_version = read_non_empty(&app_key, "DisplayVersion");
            let publisher = read_non_empty(&app_key, "Publisher");
            let mut install_location = read_non_empty(&app_key, "InstallLocation")
                .map(|s| s.trim_matches('"').trim().to_string())
                .filter(|s| !s.is_empty());
            let display_icon = read_non_empty(&app_key, "DisplayIcon");
            let uninstall_string = read_non_empty(&app_key, "UninstallString");
            let url_info_about = read_non_empty(&app_key, "URLInfoAbout")
                .or_else(|| read_non_empty(&app_key, "HelpLink"));
            let estimated_size_kb: Option<u64> = app_key
                .get_value::<u32, _>("EstimatedSize")
                .ok()
                .map(|v| v as u64);

            // Если InstallLocation пуст, пытаемся вывести его из DisplayIcon или UninstallString
            if install_location.is_none() {
                install_location = infer_install_dir(
                    display_icon.as_deref(),
                    uninstall_string.as_deref(),
                );
            }

            results.push(DetectedProgram {
                key: format!("{}:{}", scope, subkey_name),
                display_name,
                display_version,
                publisher,
                install_location,
                display_icon,
                uninstall_string,
                url_info_about,
                estimated_size_kb,
                is_system_component: is_system,
            });
        }
    }

    results.sort_by(|a, b| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()));
    results
}

fn read_non_empty(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Извлекает путь к файлу из DisplayIcon (например, `"C:\App\app.exe",0` -> `C:\App\app.exe`).
pub fn parse_icon_path(raw: &str) -> (PathBuf, i32) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = rest.find('"') {
            let path_part = &rest[..end_quote];
            let after = rest[end_quote + 1..].trim();
            let index = after
                .strip_prefix(',')
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(0);
            return (PathBuf::from(path_part), index);
        }
    }

    if let Some(comma_pos) = trimmed.rfind(',') {
        let maybe_index = trimmed[comma_pos + 1..].trim();
        if let Ok(index) = maybe_index.parse::<i32>() {
            return (PathBuf::from(trimmed[..comma_pos].trim()), index);
        }
    }

    (PathBuf::from(trimmed.trim_matches('"')), 0)
}

fn infer_install_dir(display_icon: Option<&str>, uninstall_string: Option<&str>) -> Option<String> {
    if let Some(icon) = display_icon {
        let (path, _) = parse_icon_path(icon);
        if path.exists() {
            if let Some(parent) = path.parent() {
                if !is_generic_system_dir(parent) {
                    return Some(parent.to_string_lossy().to_string());
                }
            }
        }
    }

    if let Some(uninst) = uninstall_string {
        let candidate = extract_exe_from_command(uninst);
        if let Some(exe_path) = candidate {
            if exe_path.exists() {
                if let Some(parent) = exe_path.parent() {
                    if !is_generic_system_dir(parent) {
                        return Some(parent.to_string_lossy().to_string());
                    }
                }
            }
        }
    }

    None
}

fn is_generic_system_dir(dir: &Path) -> bool {
    let s = dir.to_string_lossy().to_lowercase();
    s.ends_with("\\system32")
        || s.ends_with("\\syswow64")
        || s.ends_with("\\windows")
        || s.ends_with("\\installer")
}

fn extract_exe_from_command(cmd: &str) -> Option<PathBuf> {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return Some(PathBuf::from(&rest[..end]));
        }
    }
    let lower = trimmed.to_lowercase();
    if let Some(pos) = lower.find(".exe") {
        return Some(PathBuf::from(&trimmed[..pos + 4]));
    }
    None
}

/// Находит главное .exe в папке установки (эвристика: совпадение с именем программы или самый крупный не-uninstaller .exe).
pub fn find_main_executable(install_dir: &Path, program_name: &str) -> Option<PathBuf> {
    if !install_dir.exists() || !install_dir.is_dir() {
        return None;
    }

    let norm_prog = normalize_name(program_name);
    let mut best: Option<(i32, u64, PathBuf)> = None;

    let Ok(entries) = std::fs::read_dir(install_dir) else {
        return None;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if ext != "exe" {
            continue;
        }

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        if stem.contains("unins") || stem.contains("uninstall") || stem.contains("setup") || stem.contains("update") || stem.contains("crash") {
            continue;
        }

        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let mut score = 10;
        if norm_prog.contains(&stem) || stem.contains(&norm_prog) {
            score += 50;
        }

        let replace = match &best {
            None => true,
            Some((best_score, best_size, _)) => {
                score > *best_score || (score == *best_score && size > *best_size)
            }
        };
        if replace {
            best = Some((score, size, path));
        }
    }

    best.map(|(_, _, p)| p)
}

/// Ищет файл установщика внутри папки (приоритет: setup/install .exe/.msi, затем .msi/.msix/.exe/.bat/.ps1).
pub fn find_installer_in_dir(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(i32, PathBuf)> = None;

    for e in entries.flatten() {
        let path = e.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        let base_score = match ext.as_str() {
            "msi" => 80,
            "exe" => 70,
            "msix" | "appx" | "msixbundle" | "appxbundle" => 65,
            "msp" => 60,
            "bat" | "cmd" | "ps1" => 40,
            _ => continue,
        };

        let mut score = base_score;
        if stem.contains("setup") || stem.contains("install") {
            score += 30;
        }
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, path));
        }
    }

    best.map(|(_, p)| p)
}

/// Вычисляет актуальный статус установки для всех программ из каталога.
pub fn compute_install_statuses(
    catalog: &Catalog,
    detected: &[DetectedProgram],
) -> HashMap<String, InstallStatus> {
    let mut map = HashMap::new();

    for entry in &catalog.programs {
        let status = evaluate_program_status(entry, detected);
        map.insert(entry.id.clone(), status);
    }

    map
}

fn evaluate_program_status(entry: &ProgramEntry, detected: &[DetectedProgram]) -> InstallStatus {
    // 1. Сначала пробуем сопоставить с обнаруженными в реестре Windows
    if let Some(found) = match_detected(entry, detected) {
        return InstallStatus {
            installed: true,
            detected_version: found.display_version.clone(),
            launch_path: None,
            install_dir: found.install_location.clone(),
        };
    }

    // 2. Проверяем наличие файлов на диске для PackedInstalled и StandaloneOrScript
    match &entry.kind {
        PackageKind::PackedInstalled {
            original_install_dir,
            main_executable,
            ..
        } => {
            let dir = PathBuf::from(expand_env_vars(original_install_dir));
            if let Some(exe) = main_executable {
                let exe_path = if Path::new(exe).is_absolute() {
                    PathBuf::from(exe)
                } else {
                    dir.join(exe)
                };
                if exe_path.exists() {
                    return InstallStatus {
                        installed: true,
                        detected_version: entry.version.clone(),
                        launch_path: None,
                        install_dir: Some(dir.to_string_lossy().to_string()),
                    };
                }
            } else if dir.exists() {
                return InstallStatus {
                    installed: true,
                    detected_version: entry.version.clone(),
                    launch_path: None,
                    install_dir: Some(dir.to_string_lossy().to_string()),
                };
            }
        }
        PackageKind::StandaloneOrScript {
            original_filename,
            mode,
        } => {
            let target_dir = match mode {
                StandaloneMode::PortableApp { target_dir, .. } => target_dir,
                StandaloneMode::ConsoleScript { target_dir, .. } => target_dir,
            };
            if !target_dir.trim().is_empty() {
                let dir = PathBuf::from(expand_env_vars(target_dir));
                // Для портативной программы проверяем точный размещённый файл или явную отметку,
                // чтобы не считать установленной любую непустую системную папку вроде Рабочего стола!
                let exact_file_exists = !original_filename.trim().is_empty()
                    && dir.join(original_filename.trim()).exists();
                if exact_file_exists || (entry.manual_installed && dir.is_dir()) {
                    return InstallStatus {
                        installed: true,
                        detected_version: entry.version.clone(),
                        launch_path: None,
                        install_dir: Some(dir.to_string_lossy().to_string()),
                    };
                }
            }
        }
        _ => {}
    }

    // 3. Ручная галочка (для ListOnly и др.)
    if entry.manual_installed {
        return InstallStatus {
            installed: true,
            detected_version: entry.version.clone(),
            launch_path: None,
            install_dir: entry
                .registry_match
                .as_ref()
                .and_then(|rm| rm.install_location.clone()),
        };
    }

    InstallStatus::default()
}

fn match_detected<'a>(
    entry: &ProgramEntry,
    detected: &'a [DetectedProgram],
) -> Option<&'a DetectedProgram> {
    if let Some(rm) = &entry.registry_match {
        if let Some(ref key) = rm.registry_key_name {
            if let Some(d) = detected.iter().find(|d| d.key.eq_ignore_ascii_case(key)) {
                return Some(d);
            }
        }
        if let Some(ref dn) = rm.display_name {
            let norm = normalize_name(dn);
            if let Some(d) = detected.iter().find(|d| normalize_name(&d.display_name) == norm) {
                return Some(d);
            }
        }
    }

    let entry_norm = normalize_name(&entry.name);
    detected
        .iter()
        .find(|d| normalize_name(&d.display_name) == entry_norm)
}

/// Возвращает список новых программ, которых нет ни в каталоге, ни в списке скрытых.
pub fn find_new_programs(
    detected: &[DetectedProgram],
    catalog: &Catalog,
    ignored: &IgnoredList,
) -> Vec<DetectedProgram> {
    detected
        .iter()
        .filter(|d| {
            if ignored.contains(&d.key) || ignored.contains(&d.display_name) {
                return false;
            }
            let norm = normalize_name(&d.display_name);
            let in_catalog = catalog.programs.iter().any(|p| {
                if normalize_name(&p.name) == norm {
                    return true;
                }
                if let Some(rm) = &p.registry_match {
                    if rm
                        .registry_key_name
                        .as_deref()
                        .map(|k| k.eq_ignore_ascii_case(&d.key))
                        .unwrap_or(false)
                    {
                        return true;
                    }
                    if rm
                        .display_name
                        .as_deref()
                        .map(|n| normalize_name(n) == norm)
                        .unwrap_or(false)
                    {
                        return true;
                    }
                }
                false
            });
            !in_catalog
        })
        .cloned()
        .collect()
}

/// Раскрывает популярные переменные окружения Windows (%USERPROFILE%, %LOCALAPPDATA%, %APPDATA%, %PROGRAMFILES%).
pub fn expand_env_vars(input: &str) -> String {
    let mut result = input.to_string();
    for var in [
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMDATA",
        "PUBLIC",
    ] {
        let token = format!("%{}%", var);
        if result.to_uppercase().contains(&token) {
            if let Ok(val) = std::env::var(var) {
                // Case-insensitive replace
                let lower_res = result.to_lowercase();
                let lower_tok = token.to_lowercase();
                if let Some(pos) = lower_res.find(&lower_tok) {
                    result.replace_range(pos..pos + token.len(), &val);
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_icon_path_handles_quotes_and_index() {
        let (p, idx) = parse_icon_path(r#""C:\Program Files\App\app.exe",-101"#);
        assert_eq!(p, PathBuf::from(r"C:\Program Files\App\app.exe"));
        assert_eq!(idx, -101);

        let (p2, idx2) = parse_icon_path(r"C:\Tools\tool.exe,0");
        assert_eq!(p2, PathBuf::from(r"C:\Tools\tool.exe"));
        assert_eq!(idx2, 0);
    }

    #[test]
    fn registry_scan_smoke_test() {
        let found = scan_installed_programs(false);
        assert!(!found.is_empty(), "Ожидалось найти хотя бы одну установленную программу в Windows");
    }
}
