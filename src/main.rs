#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use softvault::{archive, i18n, icons, installer, model, scanner, sfx, storage};

mod ui;

use crate::archive::import_configuration;
use crate::sfx::{
    extract_sfx_v1_payload, inspect_current_exe, load_embedded_sfx_v2, SfxVersion,
};
use crate::storage::DataStore;
use crate::ui::{App, BootMode, StartupFlags};
use iced::Size;

fn main() -> iced::Result {
    let mut startup_notice = None;

    // Detect mode:
    // - Portable (SFX v2): load catalog and icons directly from .exe into RAM (0 bytes written to disk)
    // - Portable (legacy SFX v1): extract to %TEMP%
    // - Workspace: regular data/ folder next to .exe
    let boot_mode = match inspect_current_exe() {
        Ok(Some(footer)) if footer.version == SfxVersion::V2 => {
            if let Ok(exe_path) = std::env::current_exe() {
                match load_embedded_sfx_v2(&exe_path) {
                    Ok(embedded) => BootMode::PortableV2(embedded),
                    Err(e) => {
                        startup_notice = Some(format!(
                            "Failed to open embedded configuration: {}",
                            e
                        ));
                        BootMode::Workspace(
                            DataStore::resolve_default()
                                .expect("Failed to initialize data directory"),
                        )
                    }
                }
            } else {
                BootMode::Workspace(
                    DataStore::resolve_default().expect("Failed to initialize data directory"),
                )
            }
        }
        Ok(Some(footer)) if footer.version == SfxVersion::V1 => {
            let sfx_work_dir = std::env::temp_dir()
                .join(format!("SoftVault_SFX_{:08x}", footer.third_field));
            let store = DataStore::new(sfx_work_dir)
                .expect("Failed to initialize temporary SFX directory");

            if let Ok(exe_path) = std::env::current_exe() {
                let tmp_cfg = std::env::temp_dir()
                    .join(format!("sv_boot_{}.svcfg", uuid::Uuid::new_v4()));
                if let Err(e) = extract_sfx_v1_payload(&exe_path, &tmp_cfg)
                    .and_then(|_| import_configuration(&tmp_cfg, &store, true))
                {
                    startup_notice = Some(format!(
                        "Failed to extract embedded configuration: {}",
                        e
                    ));
                }
                let _ = std::fs::remove_file(&tmp_cfg);
            }
            BootMode::PortableLegacy(store)
        }
        _ => BootMode::Workspace(
            DataStore::resolve_default().expect("Failed to initialize data directory"),
        ),
    };

    let flags = StartupFlags {
        boot_mode,
        startup_notice,
    };

    iced::application(App::title, App::update, App::view)
        .subscription(App::subscription)
        .theme(App::theme)
        .window_size(Size::new(1120.0, 760.0))
        .run_with(move || App::boot(flags))
}
