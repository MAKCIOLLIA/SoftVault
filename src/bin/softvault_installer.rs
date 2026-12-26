#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{anyhow, Context, Result};
use crc32fast::Hasher;
use iced::widget::{button, checkbox, column, container, horizontal_space, row, text, text_input};
use iced::{Alignment, Border, Color, Element, Font, Length, Shadow, Size, Task, Theme, Vector};
use softvault::archive::compress_dir_lzma2;
use softvault::model::Language;
use softvault::sfx::FileSlice;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const INST_MAGIC: &[u8; 8] = b"SVINST01";
const INST_FOOTER_SIZE: u64 = 28; // 8 magic + 8 offset + 8 size + 4 crc32

#[derive(Debug, Clone, Copy)]
struct InstFooter {
    payload_offset: u64,
    payload_size: u64,
    payload_crc32: u32,
}

impl InstFooter {
    fn to_bytes(&self) -> [u8; 28] {
        let mut buf = [0u8; 28];
        buf[0..8].copy_from_slice(INST_MAGIC);
        buf[8..16].copy_from_slice(&self.payload_offset.to_le_bytes());
        buf[16..24].copy_from_slice(&self.payload_size.to_le_bytes());
        buf[24..28].copy_from_slice(&self.payload_crc32.to_le_bytes());
        buf
    }

    fn from_bytes(buf: &[u8; 28]) -> Option<Self> {
        if &buf[0..8] != INST_MAGIC {
            return None;
        }
        Some(Self {
            payload_offset: u64::from_le_bytes(buf[8..16].try_into().ok()?),
            payload_size: u64::from_le_bytes(buf[16..24].try_into().ok()?),
            payload_crc32: u32::from_le_bytes(buf[24..28].try_into().ok()?),
        })
    }
}

fn inspect_installer(exe_path: &Path) -> Result<Option<InstFooter>> {
    let mut f = File::open(exe_path)?;
    let total = f.metadata()?.len();
    if total < INST_FOOTER_SIZE {
        return Ok(None);
    }
    f.seek(SeekFrom::End(-(INST_FOOTER_SIZE as i64)))?;
    let mut bytes = [0u8; 28];
    f.read_exact(&mut bytes)?;
    let Some(footer) = InstFooter::from_bytes(&bytes) else {
        return Ok(None);
    };
    if footer.payload_offset + footer.payload_size + INST_FOOTER_SIZE != total {
        return Ok(None);
    }
    Ok(Some(footer))
}

fn build_installer_exe(staging_dir: &Path, output_exe: &Path) -> Result<()> {
    let stub = std::env::current_exe()?;
    let clean_len = match inspect_installer(&stub)? {
        Some(f) => f.payload_offset,
        None => fs::metadata(&stub)?.len(),
    };

    let tmp_7z = std::env::temp_dir().join(format!("sv_inst_payload_{}.7z", uuid::Uuid::new_v4()));
    compress_dir_lzma2(staging_dir, &tmp_7z, 9)?;

    let res = (|| -> Result<()> {
        if let Some(parent) = output_exe.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut src_stub = File::open(&stub)?;
        let mut out = File::create(output_exe)?;
        let mut buf = vec![0u8; 256 * 1024];

        let mut remaining = clean_len;
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            let n = src_stub.read(&mut buf[..to_read])?;
            if n == 0 {
                return Err(anyhow!("Unexpected EOF reading stub"));
            }
            out.write_all(&buf[..n])?;
            remaining -= n as u64;
        }

        let mut payload = File::open(&tmp_7z)?;
        let mut hasher = Hasher::new();
        let mut payload_size = 0u64;
        loop {
            let n = payload.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            payload_size += n as u64;
        }

        let footer = InstFooter {
            payload_offset: clean_len,
            payload_size,
            payload_crc32: hasher.finalize(),
        };
        out.write_all(&footer.to_bytes())?;
        out.flush()?;
        Ok(())
    })();

    let _ = fs::remove_file(&tmp_7z);
    res
}

fn main() -> iced::Result {
    // Builder mode: SoftVaultInstaller.exe --pack <staging_dir> <output_setup.exe>
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 4 && args[1] == "--pack" {
        if let Err(e) = build_installer_exe(Path::new(&args[2]), Path::new(&args[3])) {
            eprintln!("Failed to build installer: {:#}", e);
            std::process::exit(1);
        }
        return Ok(());
    }

    iced::application(InstallerApp::title, InstallerApp::update, InstallerApp::view)
        .theme(|_| Theme::Light)
        .window_size(Size::new(560.0, 440.0))
        .resizable(false)
        .run()
}

#[derive(Debug, Clone)]
enum Message {
    SetLang(Language),
    PathChanged(String),
    BrowseFolder,
    ToggleDesktop(bool),
    ToggleStartMenu(bool),
    TogglePathEnv(bool),
    StartInstall,
    InstallDone(Result<PathBuf, String>),
    LaunchAndExit,
    Exit,
}

struct InstallerApp {
    lang: Language,
    install_dir: String,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    add_to_path: bool,
    installing: bool,
    installed_exe: Option<PathBuf>,
    error: Option<String>,
}

impl Default for InstallerApp {
    fn default() -> Self {
        let default_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
            .join("SoftVault")
            .to_string_lossy()
            .to_string();
        Self {
            lang: Language::En,
            install_dir: default_dir,
            desktop_shortcut: true,
            start_menu_shortcut: true,
            add_to_path: true,
            installing: false,
            installed_exe: None,
            error: None,
        }
    }
}

impl InstallerApp {
    fn t<'a>(&self, en: &'a str, ru: &'a str) -> &'a str {
        match self.lang {
            Language::En => en,
            Language::Ru => ru,
        }
    }

    fn title(&self) -> String {
        format!(
            "SoftVault {} — {}",
            env!("CARGO_PKG_VERSION"),
            self.t("Setup", "Установка")
        )
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::SetLang(l) => self.lang = l,
            Message::PathChanged(p) => self.install_dir = p,
            Message::BrowseFolder => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title(self.t("Select installation folder", "Выберите папку установки"))
                    .pick_folder()
                {
                    let mut p = folder;
                    if !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.eq_ignore_ascii_case("SoftVault"))
                        .unwrap_or(false)
                    {
                        p = p.join("SoftVault");
                    }
                    self.install_dir = p.to_string_lossy().to_string();
                }
            }
            Message::ToggleDesktop(v) => self.desktop_shortcut = v,
            Message::ToggleStartMenu(v) => self.start_menu_shortcut = v,
            Message::TogglePathEnv(v) => self.add_to_path = v,
            Message::StartInstall => {
                let dir = self.install_dir.trim().trim_matches('"').to_string();
                if dir.is_empty() {
                    self.error = Some(
                        self.t("Please specify an installation folder.", "Укажите папку установки.")
                            .to_string(),
                    );
                    return Task::none();
                }
                self.installing = true;
                self.error = None;
                let desktop = self.desktop_shortcut;
                let start_menu = self.start_menu_shortcut;
                let add_path = self.add_to_path;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            perform_install(Path::new(&dir), desktop, start_menu, add_path)
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.map_err(|e| e.to_string()))
                    },
                    Message::InstallDone,
                );
            }
            Message::InstallDone(res) => {
                self.installing = false;
                match res {
                    Ok(exe) => self.installed_exe = Some(exe),
                    Err(e) => self.error = Some(e),
                }
            }
            Message::LaunchAndExit => {
                if let Some(ref exe) = self.installed_exe {
                    let _ = Command::new(exe).spawn();
                }
                std::process::exit(0);
            }
            Message::Exit => std::process::exit(0),
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let header = row![
            column![
                text(format!("SoftVault {}", env!("CARGO_PKG_VERSION")))
                    .size(22)
                    .font(Font {
                        weight: iced::font::Weight::Bold,
                        ..Font::DEFAULT
                    })
                    .color(Color::from_rgb(0.07, 0.09, 0.15)),
                text(self.t(
                    "Installs SoftVault (GUI) + SoftVaultCMD (CLI)",
                    "Устанавливает SoftVault (GUI) и SoftVaultCMD (CLI)",
                ))
                .size(12)
                .color(Color::from_rgb(0.42, 0.45, 0.50)),
            ]
            .spacing(2),
            horizontal_space(),
            button(text("EN").size(11))
                .padding([5, 10])
                .on_press(Message::SetLang(Language::En)),
            button(text("RU").size(11))
                .padding([5, 10])
                .on_press(Message::SetLang(Language::Ru)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let body: Element<'_, Message> = if let Some(ref exe) = self.installed_exe {
            column![
                text(self.t("Installation complete!", "Установка завершена!"))
                    .size(18)
                    .font(Font {
                        weight: iced::font::Weight::Bold,
                        ..Font::DEFAULT
                    })
                    .color(Color::from_rgb(0.06, 0.55, 0.30)),
                text(format!(
                    "{}\n{}",
                    self.t("Installed to:", "Установлено в:"),
                    exe.parent().unwrap_or(exe).display()
                ))
                .size(13)
                .color(Color::from_rgb(0.22, 0.25, 0.32)),
                text(self.t(
                    "Includes SoftVault.exe (GUI), SoftVaultCMD.exe (CLI), and documentation.",
                    "Включает SoftVault.exe (GUI), SoftVaultCMD.exe (CLI) и документацию.",
                ))
                .size(12)
                .color(Color::from_rgb(0.42, 0.45, 0.50)),
                row![
                    horizontal_space(),
                    button(text(self.t("Close", "Закрыть")).size(13))
                        .padding([9, 18])
                        .on_press(Message::Exit),
                    button(text(self.t("Launch SoftVault", "Запустить SoftVault")).size(13))
                        .padding([9, 18])
                        .on_press(Message::LaunchAndExit),
                ]
                .spacing(10),
            ]
            .spacing(16)
            .into()
        } else {
            let mut col = column![
                column![
                    text(self.t("Installation folder:", "Папка установки:"))
                        .size(12)
                        .color(Color::from_rgb(0.42, 0.45, 0.50)),
                    row![
                        text_input("C:\\Users\\...\\SoftVault", &self.install_dir)
                            .on_input(Message::PathChanged)
                            .padding(8),
                        button(text(self.t("Browse...", "Обзор...")).size(12))
                            .padding([8, 14])
                            .on_press(Message::BrowseFolder),
                    ]
                    .spacing(8),
                ]
                .spacing(4),
                checkbox(
                    self.t("Create Desktop shortcut", "Создать ярлык на Рабочем столе"),
                    self.desktop_shortcut,
                )
                .on_toggle(Message::ToggleDesktop)
                .size(16),
                checkbox(
                    self.t("Create Start Menu shortcut", "Создать ярлык в меню «Пуск»"),
                    self.start_menu_shortcut,
                )
                .on_toggle(Message::ToggleStartMenu)
                .size(16),
                checkbox(
                    self.t(
                        "Add SoftVaultCMD.exe to user PATH (use from any terminal)",
                        "Добавить SoftVaultCMD.exe в PATH (запуск из любой консоли)",
                    ),
                    self.add_to_path,
                )
                .on_toggle(Message::TogglePathEnv)
                .size(16),
            ]
            .spacing(12);

            if let Some(ref err) = self.error {
                col = col.push(
                    text(err)
                        .size(12)
                        .color(Color::from_rgb(0.82, 0.16, 0.16)),
                );
            }

            let install_btn = if self.installing {
                button(text(self.t("Installing...", "Установка...")).size(13)).padding([10, 22])
            } else {
                button(text(self.t("Install", "Установить")).size(13))
                    .padding([10, 22])
                    .on_press(Message::StartInstall)
            };

            col = col.push(
                row![
                    horizontal_space(),
                    button(text(self.t("Cancel", "Отмена")).size(13))
                        .padding([10, 18])
                        .on_press(Message::Exit),
                    install_btn,
                ]
                .spacing(10),
            );
            col.into()
        };

        let card = container(column![header, body].spacing(20).padding(24))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme: &Theme| container::Style {
                background: Some(Color::WHITE.into()),
                border: Border {
                    color: Color::from_rgb(0.90, 0.91, 0.93),
                    width: 1.0,
                    radius: 10.0.into(),
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.06),
                    offset: Vector::new(0.0, 2.0),
                    blur_radius: 8.0,
                },
                ..Default::default()
            });

        container(card)
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Color::from_rgb(0.96, 0.97, 0.98).into()),
                ..Default::default()
            })
            .into()
    }
}

fn perform_install(
    dest_dir: &Path,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    add_to_path: bool,
) -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let footer = inspect_installer(&exe)?
        .ok_or_else(|| anyhow!("Installer payload not found inside this executable."))?;

    // Verify CRC32
    let mut slice = FileSlice::open(&exe, footer.payload_offset, footer.payload_size)?;
    let mut hasher = Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = slice.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    if hasher.finalize() != footer.payload_crc32 {
        return Err(anyhow!("Installer payload CRC32 mismatch — file may be corrupted."));
    }

    fs::create_dir_all(dest_dir)
        .with_context(|| format!("Cannot create directory {}", dest_dir.display()))?;

    let extract_slice = FileSlice::open(&exe, footer.payload_offset, footer.payload_size)?;
    sevenz_rust2::decompress(extract_slice, dest_dir)
        .context("Failed to extract SoftVault files")?;

    let gui_exe = dest_dir.join("SoftVault.exe");
    if desktop_shortcut {
        if let Some(desktop) = dirs::desktop_dir() {
            let _ = create_shortcut(&desktop.join("SoftVault.lnk"), &gui_exe);
        }
    }
    if start_menu_shortcut {
        if let Some(roaming) = dirs::data_dir() {
            let programs_dir = roaming
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs");
            let _ = fs::create_dir_all(&programs_dir);
            let _ = create_shortcut(&programs_dir.join("SoftVault.lnk"), &gui_exe);
        }
    }

    if add_to_path {
        let _ = add_dir_to_user_path(dest_dir);
    }

    let _ = register_uninstall_entry(dest_dir, &gui_exe);
    Ok(gui_exe)
}

fn create_shortcut(lnk_path: &Path, target: &Path) -> Result<()> {
    let lnk = lnk_path.to_string_lossy().replace('\'', "''");
    let tgt = target.to_string_lossy().replace('\'', "''");
    let wd = target
        .parent()
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let ps = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.Save()",
        lnk, tgt, wd
    );
    Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
        .status()?;
    Ok(())
}

fn add_dir_to_user_path(dir: &Path) -> Result<()> {
    let dir_str = dir.to_string_lossy().to_string();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let env = hkcu.open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)?;
    let current: String = env.get_value("Path").unwrap_or_default();
    let exists = current
        .split(';')
        .any(|p| p.trim().eq_ignore_ascii_case(dir_str.trim()));
    if !exists {
        let updated = if current.trim().is_empty() {
            dir_str
        } else if current.ends_with(';') {
            format!("{}{}", current, dir_str)
        } else {
            format!("{};{}", current, dir_str)
        };
        env.set_value("Path", &updated)?;
    }
    Ok(())
}

fn register_uninstall_entry(dest_dir: &Path, gui_exe: &Path) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SoftVault")?;
    key.set_value("DisplayName", &"SoftVault")?;
    key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    key.set_value("Publisher", &"SoftVault")?;
    key.set_value("InstallLocation", &dest_dir.to_string_lossy().to_string())?;
    key.set_value("DisplayIcon", &gui_exe.to_string_lossy().to_string())?;
    let remove_cmd = format!(
        "powershell.exe -NoProfile -Command \"Remove-Item -LiteralPath '{}' -Recurse -Force -ErrorAction SilentlyContinue; Remove-Item -Path 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\SoftVault' -Force -ErrorAction SilentlyContinue\"",
        dest_dir.to_string_lossy().replace('\'', "''")
    );
    key.set_value("UninstallString", &remove_cmd)?;
    Ok(())
}
