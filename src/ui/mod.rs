pub mod card;
pub mod input;
pub mod modals;
pub mod theme;
pub mod tooltip;

use crate::ui::input::smart_input;
use crate::ui::tooltip::tip;

use crate::archive::{
    archive_has_multiple_items, compress_dir_lzma2, compress_file_lzma2, compress_files_lzma2,
    export_configuration, import_configuration, toggle_single_file_compression, PackStats,
};
use crate::i18n::I18n;
use crate::icons::{extract_and_save_icon, load_icon_pair, load_icon_pair_from_bytes};
use crate::installer::{
    install_program, open_in_shell, InstallOptions, InstallOutcome, PackageSource,
};
use crate::model::{
    format_bytes, AppSettings, Catalog, DetectedProgram, IgnoredList, InstallStatus, Language,
    PackageKind, ProgramEntry, RegistryMatch, StandaloneMode,
};
use crate::scanner::{
    compute_install_statuses, expand_env_vars, find_installer_in_dir, find_main_executable,
    find_new_programs, scan_installed_programs,
};
use crate::sfx::{build_sfx_v2_bundle, convert_portable_to_workspace, EmbeddedSfxState};
use crate::storage::DataStore;
use chrono::Utc;
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, stack, text,
};
use iced::{Alignment, Element, Event, Font, Length, Point, Size, Subscription, Task, Theme};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Installed,
    NotInstalled,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Workspace,
    Portable,
}

pub enum BootMode {
    Workspace(DataStore),
    PortableV2(EmbeddedSfxState),
    PortableLegacy(DataStore),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddModeChoice {
    ListOnly,
    PackedInstalled,
    ExternalInstaller,
    StandaloneOrScript,
}

#[derive(Debug, Clone)]
pub struct InstallTargetState {
    pub program_id: String,
    pub program_name: String,
    pub target_dir: String,
    pub is_packed_app: bool,
    pub create_desktop_shortcut: bool,
    pub create_start_menu_shortcut: bool,
}

#[derive(Debug, Clone)]
pub enum ActiveModal {
    None,
    ProgramForm(FormState),
    InstallTarget(InstallTargetState),
    ConfirmConvert,
    NewPrograms { search: String },
    Settings,
}

#[derive(Debug, Clone)]
pub struct FormState {
    pub editing_id: Option<String>,
    pub mode: AddModeChoice,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub category: String,
    pub description: String,
    pub homepage_url: String,
    pub icon_source_path: String,
    pub source_path: String,
    pub selected_files: Vec<PathBuf>,
    pub main_executable: String,
    pub silent_args: String,
    pub compress_to_7z: bool,
    pub existing_is_multi_item: bool,
    pub registry_match: Option<RegistryMatch>,
}

impl FormState {
    pub fn empty() -> Self {
        Self {
            editing_id: None,
            mode: AddModeChoice::ListOnly,
            name: String::new(),
            version: String::new(),
            publisher: String::new(),
            category: "Utilities".to_string(),
            description: String::new(),
            homepage_url: String::new(),
            icon_source_path: String::new(),
            source_path: String::new(),
            selected_files: Vec::new(),
            main_executable: String::new(),
            silent_args: String::new(),
            compress_to_7z: false,
            existing_is_multi_item: false,
            registry_match: None,
        }
    }

    pub fn from_entry(entry: &ProgramEntry, existing_is_multi_item: bool) -> Self {
        let mut s = Self::empty();
        s.editing_id = Some(entry.id.clone());
        s.name = entry.name.clone();
        s.version = entry.version.clone().unwrap_or_default();
        s.publisher = entry.publisher.clone();
        s.category = entry.category.clone();
        s.description = entry.description.clone();
        s.homepage_url = entry.homepage_url.clone().unwrap_or_default();
        s.compress_to_7z = entry.package_compressed;
        s.existing_is_multi_item = existing_is_multi_item;
        s.registry_match = entry.registry_match.clone();

        match &entry.kind {
            PackageKind::ListOnly => {
                s.mode = AddModeChoice::ListOnly;
            }
            PackageKind::PackedInstalled {
                original_install_dir,
                main_executable,
                ..
            } => {
                s.mode = AddModeChoice::PackedInstalled;
                s.source_path = original_install_dir.clone();
                s.main_executable = main_executable.clone().unwrap_or_default();
            }
            PackageKind::ExternalInstaller {
                original_filename,
                silent_args,
            } => {
                s.mode = AddModeChoice::ExternalInstaller;
                s.source_path = original_filename.clone();
                s.silent_args = silent_args.clone().unwrap_or_default();
            }
            PackageKind::StandaloneOrScript {
                original_filename, ..
            } => {
                s.mode = AddModeChoice::StandaloneOrScript;
                s.source_path = original_filename.clone();
            }
        }
        s
    }

    pub fn from_detected(det: &DetectedProgram, mode: AddModeChoice) -> Self {
        let mut s = Self::empty();
        s.mode = mode;
        s.name = det.display_name.clone();
        s.version = det.display_version.clone().unwrap_or_default();
        s.publisher = det.publisher.clone().unwrap_or_default();
        s.homepage_url = det.url_info_about.clone().unwrap_or_default();
        s.icon_source_path = det.display_icon.clone().unwrap_or_default();
        if mode == AddModeChoice::PackedInstalled {
            if let Some(ref loc) = det.install_location {
                s.source_path = loc.clone();
                if let Some(exe) = find_main_executable(Path::new(loc), &det.display_name) {
                    if let Ok(rel) = exe.strip_prefix(loc) {
                        s.main_executable = rel.to_string_lossy().to_string();
                    }
                }
            }
        }
        s.registry_match = Some(RegistryMatch {
            registry_key_name: Some(det.key.clone()),
            display_name: Some(det.display_name.clone()),
            install_location: det.install_location.clone(),
            executable_path: None,
        });
        s
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    // События окна и курсора (для позиционирования контекстного меню)
    CursorMoved(Point),
    WindowResized(Size),

    // Сканирование
    StartScan,
    ScanCompleted(Vec<DetectedProgram>),

    // Фильтры и поиск
    SearchChanged(String),
    FilterChanged(FilterTab),

    // Карточки и действия с программами
    ToggleCardMenu(String),
    CloseContextMenu,
    OpenPath(String),
    ToggleManualInstalled(String),
    InstallProgram(String),
    InstallModalPathChanged(String),
    InstallModalBrowseFolder,
    InstallModalShortcutToggled(bool),
    InstallModalStartShortcutToggled(bool),
    ConfirmInstallTarget,
    InstallFinished(String, Result<InstallOutcome, String>),
    DeleteProgram(String),
    PickProgramIcon(String),
    RepackProgram(String),
    RepackFinished(String, Result<PackStats, String>),
    TogglePackageCompression(String),
    ToggleCompressionFinished(String, Result<(bool, u64, u64), String>),

    // Модальные окна
    OpenAddModal,
    OpenEditModal(String),
    OpenNewProgramsModal,
    OpenSettingsModal,
    CloseModal,

    // Поля формы добавления/редактирования
    FormModeChanged(AddModeChoice),
    FormNameChanged(String),
    FormVersionChanged(String),
    FormPublisherChanged(String),
    FormCategoryChanged(String),
    FormDescriptionChanged(String),
    FormUrlChanged(String),
    FormIconPathChanged(String),
    FormSourcePathChanged(String),
    FormMainExeChanged(String),
    FormSilentArgsChanged(String),
    FormCompressToggled(bool),
    FormBrowseIcon,
    FormBrowseFile,
    FormBrowseFiles,
    FormBrowseFolder,
    SubmitProgramForm,
    FormPackCompleted(Result<(ProgramEntry, Option<PackStats>), String>),

    // Окно новых программ
    NewModalSearchChanged(String),
    QuickAddDetectedListOnly(String),
    QuickAddDetectedPack(String),
    QuickAddDetectedWithInstaller(String),
    IgnoreDetectedProgram(String),
    IgnoreAllDetected,

    // Экспорт, Импорт, Сборка SFX
    ExportConfiguration,
    ExportCompleted(Result<(PathBuf, PackStats), String>),
    ImportConfiguration,
    ImportCompleted(Result<(Catalog, usize), String>),
    BuildSfxBundle,
    BuildSfxCompleted(Result<(PathBuf, u64), String>),

    // Настройки и перевод Портативный -> Рабочий
    SettingLanguageChanged(Language),
    SettingScanOnStartupToggled(bool),
    SettingShowSystemToggled(bool),
    RestoreIgnoredProgram(String),
    ClearIgnoredList,
    OpenConvertModal,
    ConfirmConvertToWorkspace,
    ConvertCompleted(Result<PathBuf, String>),
    DismissToast,
}

pub struct StartupFlags {
    pub boot_mode: BootMode,
    pub startup_notice: Option<String>,
}

pub struct App {
    mode: AppMode,
    store: Option<DataStore>,
    embedded_sfx: Option<EmbeddedSfxState>,
    catalog: Catalog,
    settings: AppSettings,
    ignored: IgnoredList,
    detected: Vec<DetectedProgram>,
    new_programs: Vec<DetectedProgram>,
    statuses: HashMap<String, InstallStatus>,
    icon_cache: HashMap<String, (image::Handle, image::Handle)>,

    search_query: String,
    filter_tab: FilterTab,
    cursor_pos: Point,
    window_size: Size,
    context_menu: Option<(String, Point, bool)>,
    active_modal: ActiveModal,
    busy_message: Option<String>,
    toast: Option<(String, bool)>,
}

impl App {
    pub fn boot(flags: StartupFlags) -> (Self, Task<Message>) {
        let (mode, store, embedded_sfx, catalog, settings, ignored) = match flags.boot_mode {
            BootMode::Workspace(s) => {
                let c = s.load_catalog().unwrap_or_default();
                let st = s.load_settings().unwrap_or_default();
                let ig = s.load_ignored().unwrap_or_default();
                (AppMode::Workspace, Some(s), None, c, st, ig)
            }
            BootMode::PortableV2(emb) => {
                let c = emb.catalog.clone();
                (
                    AppMode::Portable,
                    None,
                    Some(emb),
                    c,
                    AppSettings::default(),
                    IgnoredList::default(),
                )
            }
            BootMode::PortableLegacy(s) => {
                let c = s.load_catalog().unwrap_or_default();
                (
                    AppMode::Portable,
                    Some(s),
                    None,
                    c,
                    AppSettings::default(),
                    IgnoredList::default(),
                )
            }
        };

        let mut app = Self {
            mode,
            store,
            embedded_sfx,
            catalog,
            settings,
            ignored,
            detected: Vec::new(),
            new_programs: Vec::new(),
            statuses: HashMap::new(),
            icon_cache: HashMap::new(),
            search_query: String::new(),
            filter_tab: FilterTab::All,
            cursor_pos: Point::new(560.0, 200.0),
            window_size: Size::new(1120.0, 760.0),
            context_menu: None,
            active_modal: ActiveModal::None,
            busy_message: None,
            toast: flags.startup_notice.map(|m| (m, false)),
        };

        app.reload_icon_cache();
        app.recompute_statuses();

        // В Рабочем режиме сканируем программы (если включено в настройках).
        // В Портативном режиме тихо проверяем реестр ТОЛЬКО для отображения статуса уже установленных программ из списка (новых не предлагаем!).
        let should_scan = app.mode == AppMode::Portable || app.settings.scan_on_startup;
        let init_task = if should_scan {
            let show_sys = app.settings.show_system_components;
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || scan_installed_programs(show_sys))
                        .await
                        .unwrap_or_default()
                },
                Message::ScanCompleted,
            )
        } else {
            Task::none()
        };

        (app, init_task)
    }

    pub fn title(&self) -> String {
        I18n::new(self.settings.language).window_title(self.mode == AppMode::Portable)
    }

    pub fn theme(&self) -> Theme {
        Theme::Light
    }

    pub fn subscription(&self) -> Subscription<Message> {
        iced::event::listen_with(|event, _status, _id| match event {
            Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                Some(Message::CursorMoved(position))
            }
            Event::Window(iced::window::Event::Resized(size)) => {
                Some(Message::WindowResized(size))
            }
            _ => None,
        })
    }

    fn reload_icon_cache(&mut self) {
        self.icon_cache.clear();
        for prog in &self.catalog.programs {
            if let Some(ref icon_file) = prog.icon_file {
                let pair = if let Some(ref emb) = self.embedded_sfx {
                    emb.icons_png
                        .get(icon_file)
                        .and_then(|bytes| load_icon_pair_from_bytes(bytes))
                } else if let Some(ref store) = self.store {
                    load_icon_pair(&store.icon_path(icon_file))
                } else {
                    None
                };
                if let Some(p) = pair {
                    self.icon_cache.insert(prog.id.clone(), p);
                }
            }
        }
    }

    fn reload_single_icon(&mut self, prog_id: &str, icon_file: Option<&str>) {
        if let Some(file) = icon_file {
            if let Some(ref store) = self.store {
                let path = store.icon_path(file);
                if let Some(pair) = load_icon_pair(&path) {
                    self.icon_cache.insert(prog_id.to_string(), pair);
                    return;
                }
            }
        }
        self.icon_cache.remove(prog_id);
    }

    fn recompute_statuses(&mut self) {
        self.statuses = compute_install_statuses(&self.catalog, &self.detected);
        if self.mode == AppMode::Workspace {
            self.new_programs = find_new_programs(&self.detected, &self.catalog, &self.ignored);
        } else {
            self.new_programs.clear();
        }
    }

    fn save_catalog(&mut self) {
        if self.mode == AppMode::Workspace {
            if let Some(ref store) = self.store {
                if let Err(e) = store.save_catalog(&self.catalog) {
                    let i18n = I18n::new(self.settings.language);
                    self.toast = Some((
                        i18n.err_prefix(
                            "Failed to save catalog",
                            "Ошибка сохранения каталога",
                            &e.to_string(),
                        ),
                        true,
                    ));
                }
            }
        }
    }

    fn package_source_for(&self, id: &str) -> PackageSource {
        if let Some(ref emb) = self.embedded_sfx {
            if let Some(slice) = emb.toc.packages.get(id) {
                return PackageSource::Embedded {
                    exe_path: emb.exe_path.clone(),
                    slice: slice.clone(),
                };
            }
            return PackageSource::None;
        }
        if let Some(ref store) = self.store {
            let compressed = self
                .catalog
                .programs
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.package_compressed)
                .unwrap_or(true);
            return PackageSource::File(store.package_file_path(id, compressed));
        }
        PackageSource::None
    }

    fn run_install_task(
        &mut self,
        entry: ProgramEntry,
        options: InstallOptions,
    ) -> Task<Message> {
        let id = entry.id.clone();
        let source = self.package_source_for(&id);
        let i18n = I18n::new(self.settings.language);
        self.busy_message = Some(i18n.busy_install(&entry.name, entry.package_compressed));
        Task::perform(
            async move {
                let res = tokio::task::spawn_blocking(move || {
                    install_program(&entry, &source, &options)
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
                (id, res)
            },
            |(id, res)| Message::InstallFinished(id, res),
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::CursorMoved(pt) => {
                self.cursor_pos = pt;
            }
            Message::WindowResized(sz) => {
                self.window_size = sz;
            }

            Message::StartScan => {
                let show_sys = self.settings.show_system_components;
                let i18n = I18n::new(self.settings.language);
                self.busy_message = Some(
                    i18n.t(
                        "Scanning installed programs in Windows registry...",
                        "Сканирование установленных программ в реестре Windows...",
                    )
                    .to_string(),
                );
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || scan_installed_programs(show_sys))
                            .await
                            .unwrap_or_default()
                    },
                    Message::ScanCompleted,
                );
            }

            Message::ScanCompleted(detected) => {
                self.busy_message = None;
                self.detected = detected;
                self.recompute_statuses();
            }

            Message::SearchChanged(q) => self.search_query = q,
            Message::FilterChanged(tab) => {
                self.context_menu = None;
                self.filter_tab = tab;
            }

            Message::ToggleCardMenu(id) => {
                if self.context_menu.as_ref().map(|(cid, _, _)| cid == &id).unwrap_or(false) {
                    self.context_menu = None;
                } else {
                    let can_toggle_7z = self
                        .catalog
                        .programs
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| {
                            if !matches!(
                                p.kind,
                                PackageKind::ExternalInstaller { .. }
                                    | PackageKind::StandaloneOrScript { .. }
                            ) {
                                return false;
                            }
                            if !p.package_compressed {
                                return true;
                            }
                            self.store
                                .as_ref()
                                .map(|s| !archive_has_multiple_items(&s.package_path(&p.id)))
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    self.context_menu = Some((id, self.cursor_pos, can_toggle_7z));
                }
            }

            Message::CloseContextMenu => {
                self.context_menu = None;
            }

            Message::OpenPath(target) => {
                self.context_menu = None;
                if let Err(e) = open_in_shell(&target) {
                    let i18n = I18n::new(self.settings.language);
                    self.toast = Some((
                        i18n.err_prefix("Failed to open", "Не удалось открыть", &e.to_string()),
                        true,
                    ));
                }
            }

            Message::ToggleManualInstalled(id) => {
                if let Some(prog) = self.catalog.programs.iter_mut().find(|p| p.id == id) {
                    prog.manual_installed = !prog.manual_installed;
                    prog.updated_at = Utc::now();
                    self.save_catalog();
                    self.recompute_statuses();
                }
            }

            Message::InstallProgram(id) => {
                self.context_menu = None;
                if let Some(entry) = self.catalog.programs.iter().find(|p| p.id == id).cloned() {
                    match &entry.kind {
                        PackageKind::StandaloneOrScript { .. } => {
                            self.active_modal = ActiveModal::InstallTarget(InstallTargetState {
                                program_id: entry.id.clone(),
                                program_name: entry.name.clone(),
                                target_dir: String::new(),
                                is_packed_app: false,
                                create_desktop_shortcut: false,
                                create_start_menu_shortcut: false,
                            });
                            return Task::none();
                        }
                        PackageKind::PackedInstalled {
                            original_install_dir,
                            ..
                        } => {
                            self.active_modal = ActiveModal::InstallTarget(InstallTargetState {
                                program_id: entry.id.clone(),
                                program_name: entry.name.clone(),
                                target_dir: expand_env_vars(original_install_dir),
                                is_packed_app: true,
                                create_desktop_shortcut: true,
                                create_start_menu_shortcut: true,
                            });
                            return Task::none();
                        }
                        _ => {
                            return self.run_install_task(entry, InstallOptions::default());
                        }
                    }
                }
            }

            Message::InstallModalPathChanged(p) => {
                if let ActiveModal::InstallTarget(st) = &mut self.active_modal {
                    st.target_dir = p;
                }
            }

            Message::InstallModalBrowseFolder => {
                let i18n = I18n::new(self.settings.language);
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title(i18n.t("Select destination folder", "Выберите папку назначения"))
                    .pick_folder()
                {
                    if let ActiveModal::InstallTarget(st) = &mut self.active_modal {
                        st.target_dir = folder.to_string_lossy().to_string();
                    }
                }
            }

            Message::InstallModalShortcutToggled(v) => {
                if let ActiveModal::InstallTarget(st) = &mut self.active_modal {
                    st.create_desktop_shortcut = v;
                }
            }

            Message::InstallModalStartShortcutToggled(v) => {
                if let ActiveModal::InstallTarget(st) = &mut self.active_modal {
                    st.create_start_menu_shortcut = v;
                }
            }

            Message::ConfirmInstallTarget => {
                let st = match &self.active_modal {
                    ActiveModal::InstallTarget(s) => s.clone(),
                    _ => return Task::none(),
                };
                let chosen = st.target_dir.trim().trim_matches('"').to_string();
                if chosen.is_empty() {
                    let i18n = I18n::new(self.settings.language);
                    self.toast = Some((
                        i18n.t("Please specify a destination folder.", "Укажите папку назначения.")
                            .to_string(),
                        true,
                    ));
                    return Task::none();
                }
                self.active_modal = ActiveModal::None;
                if let Some(entry) = self
                    .catalog
                    .programs
                    .iter()
                    .find(|p| p.id == st.program_id)
                    .cloned()
                {
                    let opts = InstallOptions {
                        target_dir: Some(chosen),
                        create_desktop_shortcut: if st.is_packed_app {
                            Some(st.create_desktop_shortcut)
                        } else {
                            None
                        },
                        create_start_menu_shortcut: if st.is_packed_app {
                            Some(st.create_start_menu_shortcut)
                        } else {
                            None
                        },
                    };
                    return self.run_install_task(entry, opts);
                }
            }

            Message::InstallFinished(id, res) => {
                self.busy_message = None;
                match res {
                    Ok(outcome) => {
                        if let Some(prog) = self.catalog.programs.iter_mut().find(|p| p.id == id) {
                            if let Some(ref dir) = outcome.final_dir {
                                match &mut prog.kind {
                                    PackageKind::PackedInstalled {
                                        original_install_dir,
                                        ..
                                    } => {
                                        *original_install_dir = dir.clone();
                                    }
                                    PackageKind::StandaloneOrScript { mode, .. } => match mode {
                                        StandaloneMode::PortableApp { target_dir, .. } => {
                                            *target_dir = dir.clone();
                                        }
                                        StandaloneMode::ConsoleScript { target_dir, .. } => {
                                            *target_dir = dir.clone();
                                        }
                                    },
                                    _ => {}
                                }
                            }
                            if matches!(
                                prog.kind,
                                PackageKind::ListOnly | PackageKind::StandaloneOrScript { .. }
                            ) {
                                prog.manual_installed = true;
                            }
                            prog.updated_at = Utc::now();
                        }
                        self.save_catalog();
                        self.toast = Some((outcome.message, false));
                        let show_sys = self.settings.show_system_components;
                        return Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    scan_installed_programs(show_sys)
                                })
                                .await
                                .unwrap_or_default()
                            },
                            Message::ScanCompleted,
                        );
                    }
                    Err(err) => {
                        let i18n = I18n::new(self.settings.language);
                        self.toast = Some((
                            i18n.err_prefix("Installation error", "Ошибка установки", &err),
                            true,
                        ));
                    }
                }
            }

            Message::DeleteProgram(id) => {
                self.context_menu = None;
                if let Some(pos) = self.catalog.programs.iter().position(|p| p.id == id) {
                    let removed = self.catalog.programs.remove(pos);
                    if let Some(ref store) = self.store {
                        store.delete_program_assets(&removed.id, removed.icon_file.as_deref());
                    }
                    self.icon_cache.remove(&removed.id);
                    self.save_catalog();
                    self.recompute_statuses();
                    let i18n = I18n::new(self.settings.language);
                    self.toast = Some((i18n.toast_deleted(&removed.name), false));
                }
            }

            Message::PickProgramIcon(id) => {
                self.context_menu = None;
                let Some(ref store) = self.store else {
                    return Task::none();
                };
                let i18n = I18n::new(self.settings.language);
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter(
                        i18n.t("Icons and executables", "Иконки и программы"),
                        &[
                            "svg", "png", "ico", "jpg", "jpeg", "webp", "bmp", "gif", "tif",
                            "tiff", "exe", "dll",
                        ],
                    )
                    .pick_file()
                {
                    if let Some(prog) = self.catalog.programs.iter_mut().find(|p| p.id == id) {
                        let icon_name = prog.default_icon_filename();
                        let dest = store.icon_path(&icon_name);
                        match extract_and_save_icon(&file.to_string_lossy(), &dest) {
                            Ok(()) => {
                                prog.icon_file = Some(icon_name.clone());
                                prog.updated_at = Utc::now();
                                self.save_catalog();
                                self.reload_single_icon(&id, Some(&icon_name));
                                self.toast = Some((
                                    i18n.t("Icon updated.", "Иконка обновлена.").to_string(),
                                    false,
                                ));
                            }
                            Err(e) => {
                                self.toast = Some((
                                    i18n.err_prefix(
                                        "Failed to extract icon",
                                        "Не удалось извлечь иконку",
                                        &e.to_string(),
                                    ),
                                    true,
                                ));
                            }
                        }
                    }
                }
            }

            Message::RepackProgram(id) => {
                self.context_menu = None;
                let Some(ref store) = self.store else {
                    return Task::none();
                };
                if let Some(entry) = self.catalog.programs.iter().find(|p| p.id == id).cloned() {
                    if let PackageKind::PackedInstalled {
                        original_install_dir,
                        ..
                    } = entry.kind
                    {
                        let dest_7z = store.package_path(&id);
                        let level = self.settings.lzma2_level;
                        let i18n = I18n::new(self.settings.language);
                        self.busy_message = Some(i18n.busy_repack(&entry.name, level));
                        return Task::perform(
                            async move {
                                let res = tokio::task::spawn_blocking(move || {
                                    compress_dir_lzma2(Path::new(&original_install_dir), &dest_7z, level)
                                })
                                .await
                                .map_err(|e| e.to_string())
                                .and_then(|r| r.map_err(|e| e.to_string()));
                                (id, res)
                            },
                            |(id, res)| Message::RepackFinished(id, res),
                        );
                    }
                }
            }

            Message::RepackFinished(id, res) => {
                self.busy_message = None;
                let i18n = I18n::new(self.settings.language);
                match res {
                    Ok(stats) => {
                        if let Some(prog) = self.catalog.programs.iter_mut().find(|p| p.id == id) {
                            prog.package_size_bytes = Some(stats.compressed_bytes);
                            prog.uncompressed_size_bytes = Some(stats.uncompressed_bytes);
                            prog.package_compressed = true;
                            prog.updated_at = Utc::now();
                            let msg = i18n.toast_repacked(
                                &prog.name,
                                &format_bytes(stats.uncompressed_bytes),
                                &format_bytes(stats.compressed_bytes),
                            );
                            self.save_catalog();
                            self.toast = Some((msg, false));
                        }
                    }
                    Err(e) => {
                        self.toast =
                            Some((i18n.err_prefix("Repack error", "Ошибка перепаковки", &e), true))
                    }
                }
            }

            Message::TogglePackageCompression(id) => {
                self.context_menu = None;
                let Some(store) = self.store.clone() else {
                    return Task::none();
                };
                if let Some(entry) = self.catalog.programs.iter().find(|p| p.id == id).cloned() {
                    let orig_name = match &entry.kind {
                        PackageKind::ExternalInstaller {
                            original_filename, ..
                        } => original_filename.clone(),
                        PackageKind::StandaloneOrScript {
                            original_filename, ..
                        } => original_filename.clone(),
                        _ => return Task::none(),
                    };
                    let currently_compressed = entry.package_compressed;
                    let level = self.settings.lzma2_level;
                    let i18n = I18n::new(self.settings.language);
                    self.busy_message =
                        Some(i18n.busy_toggle_compression(&entry.name, currently_compressed, level));
                    return Task::perform(
                        async move {
                            let res = tokio::task::spawn_blocking(move || {
                                toggle_single_file_compression(
                                    &store,
                                    &id,
                                    &orig_name,
                                    currently_compressed,
                                    level,
                                )
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()));
                            (entry.id, res)
                        },
                        |(id, res)| Message::ToggleCompressionFinished(id, res),
                    );
                }
            }

            Message::ToggleCompressionFinished(id, res) => {
                self.busy_message = None;
                let i18n = I18n::new(self.settings.language);
                match res {
                    Ok((now_compressed, new_size, uncomp_size)) => {
                        if let Some(prog) = self.catalog.programs.iter_mut().find(|p| p.id == id) {
                            prog.package_compressed = now_compressed;
                            prog.package_size_bytes = Some(new_size);
                            prog.uncompressed_size_bytes = Some(uncomp_size);
                            prog.updated_at = Utc::now();
                            let msg = if now_compressed {
                                i18n.toast_compressed(
                                    &prog.name,
                                    &format_bytes(uncomp_size),
                                    &format_bytes(new_size),
                                )
                            } else {
                                i18n.toast_decompressed(&prog.name, &format_bytes(new_size))
                            };
                            self.save_catalog();
                            self.toast = Some((msg, false));
                        }
                    }
                    Err(e) => {
                        self.toast = Some((
                            i18n.err_prefix(
                                "Failed to toggle compression",
                                "Не удалось изменить сжатие",
                                &e,
                            ),
                            true,
                        ));
                    }
                }
            }

            // Модальные окна
            Message::OpenAddModal => {
                self.context_menu = None;
                self.active_modal = ActiveModal::ProgramForm(FormState::empty());
            }
            Message::OpenEditModal(id) => {
                self.context_menu = None;
                if let Some(entry) = self.catalog.programs.iter().find(|p| p.id == id) {
                    let is_multi = entry.package_compressed
                        && self
                            .store
                            .as_ref()
                            .map(|s| archive_has_multiple_items(&s.package_path(&entry.id)))
                            .unwrap_or(false);
                    self.active_modal =
                        ActiveModal::ProgramForm(FormState::from_entry(entry, is_multi));
                }
            }
            Message::OpenNewProgramsModal => {
                self.context_menu = None;
                self.active_modal = ActiveModal::NewPrograms {
                    search: String::new(),
                };
            }
            Message::OpenSettingsModal => {
                self.context_menu = None;
                self.active_modal = ActiveModal::Settings;
            }
            Message::CloseModal => {
                self.active_modal = ActiveModal::None;
            }

            // Поля формы
            Message::FormModeChanged(m) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.mode = m;
                }
            }
            Message::FormNameChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.name = v;
                }
            }
            Message::FormVersionChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.version = v;
                }
            }
            Message::FormPublisherChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.publisher = v;
                }
            }
            Message::FormCategoryChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.category = v;
                }
            }
            Message::FormDescriptionChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.description = v;
                }
            }
            Message::FormUrlChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.homepage_url = v;
                }
            }
            Message::FormIconPathChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.icon_source_path = v;
                }
            }
            Message::FormSourcePathChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.source_path = v;
                    f.selected_files.clear();
                    f.existing_is_multi_item = false;
                }
            }
            Message::FormMainExeChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.main_executable = v;
                }
            }
            Message::FormSilentArgsChanged(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.silent_args = v;
                }
            }
            Message::FormCompressToggled(v) => {
                if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                    f.compress_to_7z = v;
                }
            }

            Message::FormBrowseIcon => {
                let i18n = I18n::new(self.settings.language);
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter(
                        i18n.t("Icons and executables", "Иконки и программы"),
                        &[
                            "svg", "png", "ico", "jpg", "jpeg", "webp", "bmp", "gif", "tif",
                            "tiff", "exe", "dll",
                        ],
                    )
                    .pick_file()
                {
                    if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                        f.icon_source_path = file.to_string_lossy().to_string();
                    }
                }
            }
            Message::FormBrowseFile => {
                if let Some(file) = rfd::FileDialog::new().pick_file() {
                    if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                        let p_str = file.to_string_lossy().to_string();
                        if f.name.trim().is_empty() {
                            if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
                                f.name = stem.to_string();
                            }
                        }
                        if f.icon_source_path.trim().is_empty()
                            && p_str.to_lowercase().ends_with(".exe")
                        {
                            f.icon_source_path = p_str.clone();
                        }
                        f.selected_files.clear();
                        f.source_path = p_str;
                    }
                }
            }
            Message::FormBrowseFiles => {
                let i18n = I18n::new(self.settings.language);
                if let Some(files) = rfd::FileDialog::new()
                    .set_title(i18n.t(
                        "Select one or more files",
                        "Выберите один или несколько файлов",
                    ))
                    .pick_files()
                {
                    if !files.is_empty() {
                        if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                            if files.len() == 1 {
                                let file = &files[0];
                                let p_str = file.to_string_lossy().to_string();
                                if f.name.trim().is_empty() {
                                    if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
                                        f.name = stem.to_string();
                                    }
                                }
                                if f.icon_source_path.trim().is_empty()
                                    && p_str.to_lowercase().ends_with(".exe")
                                {
                                    f.icon_source_path = p_str.clone();
                                }
                                f.selected_files = files;
                                f.source_path = p_str;
                            } else {
                                let main_file = files
                                    .iter()
                                    .find(|p| {
                                        p.extension()
                                            .and_then(|e| e.to_str())
                                            .map(|e| e.eq_ignore_ascii_case("exe"))
                                            .unwrap_or(false)
                                    })
                                    .or_else(|| files.first());

                                if let Some(mf) = main_file {
                                    if f.name.trim().is_empty() {
                                        if let Some(stem) = mf.file_stem().and_then(|s| s.to_str()) {
                                            f.name = stem.to_string();
                                        }
                                    }
                                    let mf_str = mf.to_string_lossy().to_string();
                                    if f.icon_source_path.trim().is_empty()
                                        && mf_str.to_lowercase().ends_with(".exe")
                                    {
                                        f.icon_source_path = mf_str;
                                    }
                                }
                                f.source_path = i18n.files_selected(files.len());
                                f.selected_files = files;
                            }
                        }
                    }
                }
            }
            Message::FormBrowseFolder => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    if let ActiveModal::ProgramForm(f) = &mut self.active_modal {
                        let p_str = folder.to_string_lossy().to_string();
                        if f.name.trim().is_empty() {
                            if let Some(name) = folder.file_name().and_then(|s| s.to_str()) {
                                f.name = name.to_string();
                            }
                        }
                        if f.mode == AddModeChoice::ExternalInstaller {
                            if let Some(inst) = find_installer_in_dir(&folder) {
                                if let Ok(rel) = inst.strip_prefix(&folder) {
                                    f.main_executable = rel.to_string_lossy().to_string();
                                }
                                if f.icon_source_path.trim().is_empty()
                                    && inst
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .map(|e| e.eq_ignore_ascii_case("exe"))
                                        .unwrap_or(false)
                                {
                                    f.icon_source_path = inst.to_string_lossy().to_string();
                                }
                            }
                        } else if let Some(exe) = find_main_executable(&folder, &f.name) {
                            if f.main_executable.trim().is_empty() {
                                if let Ok(rel) = exe.strip_prefix(&folder) {
                                    f.main_executable = rel.to_string_lossy().to_string();
                                }
                            }
                            if f.icon_source_path.trim().is_empty() {
                                f.icon_source_path = exe.to_string_lossy().to_string();
                            }
                        }
                        f.selected_files.clear();
                        f.source_path = p_str;
                    }
                }
            }

            Message::SubmitProgramForm => {
                let form = match &self.active_modal {
                    ActiveModal::ProgramForm(f) => f.clone(),
                    _ => return Task::none(),
                };

                let i18n = I18n::new(self.settings.language);
                if form.name.trim().is_empty() {
                    self.toast = Some((
                        i18n.t("Please enter a program name.", "Введите название программы.")
                            .to_string(),
                        true,
                    ));
                    return Task::none();
                }

                let existing = form
                    .editing_id
                    .as_ref()
                    .and_then(|id| self.catalog.programs.iter().find(|p| &p.id == id).cloned());

                let store = match self.store.clone() {
                    Some(s) => s,
                    None => return Task::none(),
                };
                let level = self.settings.lzma2_level;
                let will_compress = form.mode == AddModeChoice::PackedInstalled
                    || form.compress_to_7z
                    || form.selected_files.len() > 1
                    || Path::new(form.source_path.trim().trim_matches('"')).is_dir();
                self.active_modal = ActiveModal::None;
                self.busy_message = Some(i18n.busy_saving(form.name.trim(), will_compress));

                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            process_program_form(form, existing, &store, level)
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.map_err(|e| e.to_string()))
                    },
                    Message::FormPackCompleted,
                );
            }

            Message::FormPackCompleted(res) => {
                self.busy_message = None;
                let i18n = I18n::new(self.settings.language);
                match res {
                    Ok((entry, stats)) => {
                        let id = entry.id.clone();
                        let icon_file = entry.icon_file.clone();
                        let name = entry.name.clone();

                        if let Some(existing) = self.catalog.programs.iter_mut().find(|p| p.id == id)
                        {
                            *existing = entry;
                        } else {
                            self.catalog.programs.push(entry);
                        }
                        self.save_catalog();
                        self.reload_single_icon(&id, icon_file.as_deref());
                        self.recompute_statuses();

                        let msg = if let Some(st) = stats {
                            i18n.toast_saved_compressed(
                                &name,
                                &format_bytes(st.uncompressed_bytes),
                                &format_bytes(st.compressed_bytes),
                            )
                        } else {
                            i18n.toast_saved(&name)
                        };
                        self.toast = Some((msg, false));
                    }
                    Err(err) => {
                        self.toast = Some((
                            i18n.err_prefix("Save error", "Ошибка сохранения", &err),
                            true,
                        ));
                    }
                }
            }

            // Новые программы
            Message::NewModalSearchChanged(s) => {
                if let ActiveModal::NewPrograms { search } = &mut self.active_modal {
                    *search = s;
                }
            }

            Message::QuickAddDetectedListOnly(key) => {
                if let Some(det) = self.new_programs.iter().find(|d| d.key == key).cloned() {
                    let mut entry = ProgramEntry::new(det.display_name.clone(), PackageKind::ListOnly);
                    entry.version = det.display_version.clone();
                    entry.publisher = det.publisher.clone().unwrap_or_default();
                    entry.homepage_url = det.url_info_about.clone();
                    entry.registry_match = Some(RegistryMatch {
                        registry_key_name: Some(det.key.clone()),
                        display_name: Some(det.display_name.clone()),
                        install_location: det.install_location.clone(),
                        executable_path: None,
                    });

                    // Пытаемся автоматически вытащить иконку
                    let icon_src = det.display_icon.clone().or_else(|| {
                        det.install_location
                            .as_deref()
                            .and_then(|d| find_main_executable(Path::new(d), &det.display_name))
                            .map(|p| p.to_string_lossy().to_string())
                    });
                    if let (Some(src), Some(ref store)) = (icon_src, &self.store) {
                        let icon_name = entry.default_icon_filename();
                        let dest = store.icon_path(&icon_name);
                        if extract_and_save_icon(&src, &dest).is_ok() {
                            entry.icon_file = Some(icon_name);
                        }
                    }

                    let id = entry.id.clone();
                    let icon_f = entry.icon_file.clone();
                    let name = entry.name.clone();
                    self.catalog.programs.push(entry);
                    self.save_catalog();
                    self.reload_single_icon(&id, icon_f.as_deref());
                    self.recompute_statuses();
                    let i18n = I18n::new(self.settings.language);
                    self.toast = Some((i18n.toast_added_list(&name), false));
                }
            }

            Message::QuickAddDetectedPack(key) => {
                if let Some(det) = self.new_programs.iter().find(|d| d.key == key).cloned() {
                    self.active_modal = ActiveModal::ProgramForm(FormState::from_detected(
                        &det,
                        AddModeChoice::PackedInstalled,
                    ));
                }
            }

            Message::QuickAddDetectedWithInstaller(key) => {
                if let Some(det) = self.new_programs.iter().find(|d| d.key == key).cloned() {
                    self.active_modal = ActiveModal::ProgramForm(FormState::from_detected(
                        &det,
                        AddModeChoice::ExternalInstaller,
                    ));
                }
            }

            Message::IgnoreDetectedProgram(key) => {
                let display = self
                    .new_programs
                    .iter()
                    .find(|d| d.key == key)
                    .map(|d| d.display_name.clone());
                self.ignored.add_with_name(key, display);
                if let Some(ref store) = self.store {
                    let _ = store.save_ignored(&self.ignored);
                }
                self.recompute_statuses();
            }

            Message::IgnoreAllDetected => {
                for prog in &self.new_programs {
                    self.ignored
                        .add_with_name(prog.key.clone(), Some(prog.display_name.clone()));
                }
                if let Some(ref store) = self.store {
                    let _ = store.save_ignored(&self.ignored);
                }
                self.recompute_statuses();
                self.active_modal = ActiveModal::None;
                let i18n = I18n::new(self.settings.language);
                self.toast = Some((
                    i18n.t(
                        "All remaining programs hidden from notifications.",
                        "Все оставшиеся программы скрыты из уведомлений.",
                    )
                    .to_string(),
                    false,
                ));
            }

            Message::RestoreIgnoredProgram(key) => {
                self.ignored.remove(&key);
                if let Some(ref store) = self.store {
                    let _ = store.save_ignored(&self.ignored);
                }
                self.recompute_statuses();
                let i18n = I18n::new(self.settings.language);
                self.toast = Some((
                    i18n.t("Program restored from hidden list.", "Программа возвращена из скрытых.")
                        .to_string(),
                    false,
                ));
            }

            // Export configuration
            Message::ExportConfiguration => {
                let Some(store) = self.store.clone() else {
                    return Task::none();
                };
                let i18n = I18n::new(self.settings.language);
                let default_name = format!(
                    "SoftVault_Config_{}.svcfg",
                    Utc::now().format("%Y-%m-%d")
                );
                if let Some(dest) = rfd::FileDialog::new()
                    .set_file_name(&default_name)
                    .add_filter(
                        i18n.t(
                            "SoftVault Configuration (*.svcfg)",
                            "Конфигурация SoftVault (*.svcfg)",
                        ),
                        &["svcfg"],
                    )
                    .save_file()
                {
                    let catalog = self.catalog.clone();
                    let level = self.settings.lzma2_level;
                    self.busy_message = Some(i18n.busy_export(catalog.programs.len()));
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                let stats = export_configuration(&store, &catalog, &dest, level)?;
                                Ok::<_, anyhow::Error>((dest, stats))
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                        },
                        Message::ExportCompleted,
                    );
                }
            }

            Message::ExportCompleted(res) => {
                self.busy_message = None;
                let i18n = I18n::new(self.settings.language);
                match res {
                    Ok((path, stats)) => {
                        self.toast = Some((
                            i18n.toast_exported(
                                &path.display().to_string(),
                                &format_bytes(stats.compressed_bytes),
                            ),
                            false,
                        ));
                    }
                    Err(e) => {
                        self.toast =
                            Some((i18n.err_prefix("Export error", "Ошибка экспорта", &e), true))
                    }
                }
            }

            // Import configuration
            Message::ImportConfiguration => {
                let Some(store) = self.store.clone() else {
                    return Task::none();
                };
                let i18n = I18n::new(self.settings.language);
                if let Some(src) = rfd::FileDialog::new()
                    .add_filter(
                        i18n.t(
                            "SoftVault Configuration (*.svcfg, *.plcfg, *.7z)",
                            "Конфигурация SoftVault (*.svcfg, *.plcfg, *.7z)",
                        ),
                        &["svcfg", "plcfg", "7z"],
                    )
                    .pick_file()
                {
                    self.busy_message = Some(
                        i18n.t(
                            "Extracting and importing configuration (LZMA2)...",
                            "Распаковка и импорт конфигурации (LZMA2)...",
                        )
                        .to_string(),
                    );
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                import_configuration(&src, &store, false)
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                        },
                        Message::ImportCompleted,
                    );
                }
            }

            Message::ImportCompleted(res) => {
                self.busy_message = None;
                let i18n = I18n::new(self.settings.language);
                match res {
                    Ok((catalog, count)) => {
                        self.catalog = catalog;
                        self.reload_icon_cache();
                        self.recompute_statuses();
                        self.toast = Some((i18n.toast_imported(count), false));
                    }
                    Err(e) => {
                        self.toast =
                            Some((i18n.err_prefix("Import error", "Ошибка импорта", &e), true))
                    }
                }
            }

            // Build portable SFX .exe
            Message::BuildSfxBundle => {
                let Some(store) = self.store.clone() else {
                    return Task::none();
                };
                let i18n = I18n::new(self.settings.language);
                let default_name = format!(
                    "SoftVault_Setup_{}.exe",
                    Utc::now().format("%Y-%m-%d")
                );
                if let Some(dest_exe) = rfd::FileDialog::new()
                    .set_file_name(&default_name)
                    .add_filter(
                        i18n.t(
                            "Windows Executable (*.exe)",
                            "Исполняемый файл Windows (*.exe)",
                        ),
                        &["exe"],
                    )
                    .save_file()
                {
                    let catalog = self.catalog.clone();
                    let level = self.settings.lzma2_level;
                    self.busy_message = Some(i18n.busy_build_sfx(catalog.programs.len()));
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                let current_exe = std::env::current_exe()?;
                                let total = build_sfx_v2_bundle(
                                    &current_exe,
                                    &store,
                                    &catalog,
                                    &dest_exe,
                                    level,
                                )?;
                                Ok::<_, anyhow::Error>((dest_exe, total))
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                        },
                        Message::BuildSfxCompleted,
                    );
                }
            }

            Message::BuildSfxCompleted(res) => {
                self.busy_message = None;
                let i18n = I18n::new(self.settings.language);
                match res {
                    Ok((path, total_size)) => {
                        self.toast = Some((
                            i18n.toast_sfx_built(
                                &path.display().to_string(),
                                &format_bytes(total_size),
                            ),
                            false,
                        ));
                    }
                    Err(e) => {
                        self.toast =
                            Some((i18n.err_prefix("SFX build error", "Ошибка сборки .exe", &e), true))
                    }
                }
            }

            // Settings
            Message::SettingLanguageChanged(lang) => {
                self.settings.language = lang;
                if let Some(ref store) = self.store {
                    let _ = store.save_settings(&self.settings);
                }
            }
            Message::SettingScanOnStartupToggled(v) => {
                self.settings.scan_on_startup = v;
                if let Some(ref store) = self.store {
                    let _ = store.save_settings(&self.settings);
                }
            }
            Message::SettingShowSystemToggled(v) => {
                self.settings.show_system_components = v;
                if let Some(ref store) = self.store {
                    let _ = store.save_settings(&self.settings);
                }
            }
            Message::ClearIgnoredList => {
                self.ignored.clear();
                if let Some(ref store) = self.store {
                    let _ = store.save_ignored(&self.ignored);
                }
                self.recompute_statuses();
                let i18n = I18n::new(self.settings.language);
                self.toast = Some((
                    i18n.t(
                        "All hidden programs restored.",
                        "Все скрытые программы возвращены.",
                    )
                    .to_string(),
                    false,
                ));
            }
            Message::OpenConvertModal => {
                if self.mode == AppMode::Portable {
                    self.active_modal = ActiveModal::ConfirmConvert;
                }
            }
            Message::ConfirmConvertToWorkspace => {
                self.active_modal = ActiveModal::None;
                let i18n = I18n::new(self.settings.language);
                let Some(emb) = self.embedded_sfx.clone() else {
                    self.toast = Some((
                        i18n.t(
                            "Conversion is only supported for v2 portable builds (rebuild the .exe).",
                            "Перевод поддерживается для портативных сборок нового формата (пересоберите .exe).",
                        )
                        .to_string(),
                        true,
                    ));
                    return Task::none();
                };
                self.busy_message = Some(
                    i18n.t(
                        "Extracting data to data\\ and stripping .exe for Workspace mode...",
                        "Извлечение данных в папку data\\ и очистка .exe для перевода в Рабочий режим...",
                    )
                    .to_string(),
                );
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || convert_portable_to_workspace(&emb))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                    },
                    Message::ConvertCompleted,
                );
            }
            Message::ConvertCompleted(res) => {
                self.busy_message = None;
                let i18n = I18n::new(self.settings.language);
                match res {
                    Ok(_) => {
                        std::process::exit(0);
                    }
                    Err(e) => {
                        self.toast = Some((
                            i18n.err_prefix(
                                "Failed to switch to Workspace mode",
                                "Ошибка перевода в рабочий режим",
                                &e,
                            ),
                            true,
                        ));
                    }
                }
            }
            Message::DismissToast => self.toast = None,
        }

        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        let lang = self.settings.language;
        let i18n = I18n::new(lang);
        let is_portable = self.mode == AppMode::Portable;
        let total_count = self.catalog.programs.len();
        let installed_count = self
            .catalog
            .programs
            .iter()
            .filter(|p| {
                self.statuses
                    .get(&p.id)
                    .map(|s| s.installed)
                    .unwrap_or(false)
            })
            .count();
        let not_installed_count = total_count.saturating_sub(installed_count);
        let hidden_count = self.ignored.keys.len();

        let right_actions: Element<'_, Message> = if is_portable {
            let next_lang = if lang == Language::En {
                Language::Ru
            } else {
                Language::En
            };
            row![
                tip(
                    button(text(lang.code().to_uppercase()).size(12))
                        .padding([8, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::SettingLanguageChanged(next_lang)),
                    i18n.t(
                        "Switch interface language (English / Russian)",
                        "Переключить язык интерфейса (English / Русский)",
                    ),
                ),
                tip(
                    button(
                        text(i18n.t("Switch to Workspace mode", "Перевести в рабочий режим"))
                            .size(13),
                    )
                    .padding([8, 14])
                    .style(theme::dark_button)
                    .on_press(Message::OpenConvertModal),
                    i18n.t(
                        "Extract all embedded programs into a data\\ folder next to this .exe and unlock full editing & building tools.",
                        "Извлечь встроенные программы в папку data\\ рядом с .exe и открыть полный рабочий режим (добавление, редактирование, сборка).",
                    ),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            row![
                tip(
                    button(text(i18n.t("+ Add", "+ Добавить")).size(13))
                        .padding([8, 14])
                        .style(theme::primary_button)
                        .on_press(Message::OpenAddModal),
                    i18n.t(
                        "Manually add an installer, portable app, script, packed folder, or list-only checklist item.",
                        "Вручную добавить установщик, портативную программу, скрипт, упакованную папку или запись в список.",
                    ),
                ),
                tip(
                    button(text(i18n.t("Scan", "Сканировать")).size(13))
                        .padding([8, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::StartScan),
                    i18n.t(
                        "Rescan the Windows registry to refresh installed statuses, versions, and find newly installed apps.",
                        "Заново просканировать реестр Windows, чтобы обновить статусы, версии и найти новые установленные программы.",
                    ),
                ),
                tip(
                    button(text(i18n.t("Export config", "Сохранить конфигурацию")).size(13))
                        .padding([8, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::ExportConfiguration),
                    i18n.t(
                        "Save your entire catalog, icons, packages, and settings into a single .svcfg backup archive.",
                        "Сохранить весь каталог, иконки, пакеты и настройки в один переносимый файл резервной копии (.svcfg).",
                    ),
                ),
                tip(
                    button(
                        text(i18n.t("Build portable (.exe)", "Собрать конфигурацию (.exe)"))
                            .size(13),
                    )
                    .padding([8, 14])
                    .style(theme::dark_button)
                    .on_press(Message::BuildSfxBundle),
                    i18n.t(
                        "Compile a single standalone .exe containing SoftVault and all your programs to carry on a USB drive or set up a fresh Windows PC.",
                        "Собрать один автономный .exe файл с самой программой и всеми пакетами — удобно для флешки и быстрой установки софта на чистую Windows.",
                    ),
                ),
                tip(
                    button(text(i18n.t("Import", "Импорт")).size(13))
                        .padding([8, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::ImportConfiguration),
                    i18n.t(
                        "Import programs, icons, and packages from a previously saved .svcfg (or legacy .plcfg) archive.",
                        "Загрузить программы, иконки и пакеты из ранее сохранённого файла конфигурации .svcfg (или .plcfg).",
                    ),
                ),
                tip(
                    button(text(i18n.t("Settings", "Настройки")).size(13))
                        .padding([8, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::OpenSettingsModal),
                    i18n.t(
                        "Change interface language, open the data folder, and configure startup scanning.",
                        "Сменить язык интерфейса, открыть папку данных и настроить автоматическое сканирование.",
                    ),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        };

        let mut filter_tabs = row![
            tip(
                button(text(i18n.tab_all(total_count)).size(13))
                    .padding([6, 12])
                    .style(theme::tab_button(self.filter_tab == FilterTab::All))
                    .on_press(Message::FilterChanged(FilterTab::All)),
                i18n.t("Show all programs in your vault.", "Показать все программы в каталоге."),
            ),
            tip(
                button(text(i18n.tab_installed(installed_count)).size(13))
                    .padding([6, 12])
                    .style(theme::tab_button(self.filter_tab == FilterTab::Installed))
                    .on_press(Message::FilterChanged(FilterTab::Installed)),
                i18n.t(
                    "Show only programs currently installed on this PC.",
                    "Показать только программы, уже установленные на этом ПК.",
                ),
            ),
            tip(
                button(text(i18n.tab_not_installed(not_installed_count)).size(13))
                    .padding([6, 12])
                    .style(theme::tab_button(self.filter_tab == FilterTab::NotInstalled))
                    .on_press(Message::FilterChanged(FilterTab::NotInstalled)),
                i18n.t(
                    "Show programs from your vault that are not yet installed on this PC.",
                    "Показать программы из каталога, которые ещё не установлены на этом ПК.",
                ),
            ),
        ]
        .spacing(6);

        if !is_portable {
            filter_tabs = filter_tabs.push(tip(
                button(text(i18n.tab_hidden(hidden_count)).size(13))
                    .padding([6, 12])
                    .style(theme::tab_button(self.filter_tab == FilterTab::Hidden))
                    .on_press(Message::FilterChanged(FilterTab::Hidden)),
                i18n.t(
                    "Programs hidden from \"New on PC\" notifications. You can restore any of them here.",
                    "Программы, скрытые из уведомлений «Новые на ПК». Здесь можно вернуть любую обратно.",
                ),
            ));
            filter_tabs = filter_tabs.push(tip(
                button(text(i18n.tab_new_on_pc(self.new_programs.len())).size(13))
                    .padding([6, 12])
                    .style(theme::tab_button(!self.new_programs.is_empty()))
                    .on_press(Message::OpenNewProgramsModal),
                i18n.t(
                    "Open the list of installed Windows programs detected on this PC that are not yet in your vault.",
                    "Открыть список найденных на этом ПК программ, которых ещё нет в вашем каталоге.",
                ),
            ));
        }

        let subtitle_header = i18n.header_subtitle(is_portable, installed_count, total_count);

        // Header
        let top_bar = container(
            column![
                row![
                    column![
                        text("SoftVault")
                            .size(20)
                            .font(Font {
                                weight: iced::font::Weight::Bold,
                                ..Font::DEFAULT
                            })
                            .color(theme::TEXT_PRIMARY),
                        text(subtitle_header)
                            .size(12)
                            .color(theme::TEXT_SECONDARY),
                    ]
                    .spacing(2),
                    horizontal_space(),
                    right_actions,
                ]
                .align_y(Alignment::Center),
                row![
                    filter_tabs,
                    horizontal_space(),
                    smart_input(
                        i18n.t("Search programs...", "Поиск программ..."),
                        &self.search_query,
                    )
                    .on_input(Message::SearchChanged)
                    .padding(7)
                    .width(Length::Fixed(300.0))
                    .style(theme::clean_input),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(12)
            .padding([14, 24]),
        )
        .width(Length::Fill)
        .style(theme::header_bar);

        // Content area
        let mut content_col = column![].spacing(14).padding([18, 24]);

        if !is_portable && !self.new_programs.is_empty() {
            let banner = container(
                row![
                    text(i18n.new_programs_banner(self.new_programs.len()))
                        .size(13)
                        .color(theme::TEXT_PRIMARY),
                    horizontal_space(),
                    button(text(i18n.t("View new", "Посмотреть новые")).size(12))
                        .padding([6, 14])
                        .style(theme::primary_button)
                        .on_press(Message::OpenNewProgramsModal),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([10, 14])
            .width(Length::Fill)
            .style(theme::banner_warning);
            content_col = content_col.push(banner);
        }

        if let Some((ref msg, is_err)) = self.toast {
            let toast = container(
                row![
                    text(msg)
                        .size(13)
                        .color(if is_err {
                            theme::DANGER
                        } else {
                            theme::SUCCESS
                        }),
                    horizontal_space(),
                    button(text("×").size(14))
                        .padding([2, 8])
                        .style(theme::secondary_button)
                        .on_press(Message::DismissToast),
                ]
                .align_y(Alignment::Center),
            )
            .padding([10, 14])
            .width(Length::Fill)
            .style(theme::toast_style(is_err));
            content_col = content_col.push(toast);
        }

        let q = self.search_query.trim().to_lowercase();

        // Hidden tab (Workspace mode only)
        if !is_portable && self.filter_tab == FilterTab::Hidden {
            let mut hidden_col = column![].spacing(10);

            if !self.ignored.keys.is_empty() {
                hidden_col = hidden_col.push(
                    row![
                        text(i18n.t(
                            "Hidden programs are excluded from \"New on PC\" notifications. Click \"Restore\" to bring any program back.",
                            "Скрытые программы не предлагаются в уведомлении «Новые на ПК». Нажмите «Вернуть», если скрыли программу случайно.",
                        ))
                        .size(12)
                        .color(theme::TEXT_SECONDARY),
                        horizontal_space(),
                        button(text(i18n.t("Restore all", "Вернуть все")).size(12))
                            .padding([6, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::ClearIgnoredList),
                    ]
                    .align_y(Alignment::Center),
                );
            }

            let mut shown = 0usize;
            for key in &self.ignored.keys {
                let det = self
                    .detected
                    .iter()
                    .find(|d| d.key.eq_ignore_ascii_case(key));
                let title_str = det
                    .map(|d| d.display_name.clone())
                    .or_else(|| self.ignored.names.get(key).cloned())
                    .unwrap_or_else(|| key.clone());
                let meta_str = if let Some(d) = det {
                    i18n.publisher_version(
                        d.publisher
                            .as_deref()
                            .unwrap_or(i18n.t("Unknown publisher", "Неизвестный издатель")),
                        d.display_version.as_deref().unwrap_or("-"),
                    )
                } else {
                    i18n.registry_key_label(key)
                };

                if !q.is_empty()
                    && !title_str.to_lowercase().contains(&q)
                    && !key.to_lowercase().contains(&q)
                {
                    continue;
                }
                shown += 1;

                let row_card = container(
                    row![
                        column![
                            text(title_str)
                                .size(14)
                                .font(Font {
                                    weight: iced::font::Weight::Semibold,
                                    ..Font::DEFAULT
                                })
                                .color(theme::TEXT_PRIMARY),
                            text(meta_str).size(12).color(theme::TEXT_SECONDARY),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        button(text(i18n.t("Restore", "Вернуть")).size(12))
                            .padding([6, 14])
                            .style(theme::primary_button)
                            .on_press(Message::RestoreIgnoredProgram(key.clone())),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(14)
                .width(Length::Fill)
                .style(theme::card_style);

                hidden_col = hidden_col.push(row_card);
            }

            if shown == 0 {
                hidden_col = hidden_col.push(
                    container(
                        text(if self.ignored.keys.is_empty() {
                            i18n.t(
                                "The hidden programs list is empty.",
                                "Список скрытых программ пуст.",
                            )
                        } else {
                            i18n.t(
                                "No hidden programs match your search query.",
                                "Среди скрытых программ ничего не найдено по вашему запросу.",
                            )
                        })
                        .size(14)
                        .color(theme::TEXT_SECONDARY),
                    )
                    .padding(36)
                    .width(Length::Fill)
                    .align_x(Alignment::Center)
                    .style(theme::card_style),
                );
            }

            content_col = content_col.push(hidden_col);
        } else {
            static DEFAULT_STATUS: InstallStatus = InstallStatus {
                installed: false,
                detected_version: None,
                launch_path: None,
                install_dir: None,
            };
            let visible: Vec<&ProgramEntry> = self
                .catalog
                .programs
                .iter()
                .filter(|p| {
                    let st = self.statuses.get(&p.id).unwrap_or(&DEFAULT_STATUS);
                    let tab_ok = match self.filter_tab {
                        FilterTab::All | FilterTab::Hidden => true,
                        FilterTab::Installed => st.installed,
                        FilterTab::NotInstalled => !st.installed,
                    };
                    if !tab_ok {
                        return false;
                    }
                    if q.is_empty() {
                        return true;
                    }
                    p.name.to_lowercase().contains(&q)
                        || p.description.to_lowercase().contains(&q)
                        || p.publisher.to_lowercase().contains(&q)
                        || p.category.to_lowercase().contains(&q)
                })
                .collect();

            if visible.is_empty() {
                let mut empty_col = column![
                    text(if total_count == 0 {
                        i18n.t(
                            "Your software vault is empty",
                            "Ваш каталог программ пока пуст",
                        )
                    } else {
                        i18n.t(
                            "No programs match the current filter",
                            "Ничего не найдено по текущему фильтру",
                        )
                    })
                    .size(18)
                    .font(Font {
                        weight: iced::font::Weight::Bold,
                        ..Font::DEFAULT
                    })
                    .color(theme::TEXT_PRIMARY),
                    text(if total_count == 0 {
                        i18n.t(
                            "Add programs manually, import a .svcfg configuration, or pick from apps detected on this PC.",
                            "Добавьте программы вручную, импортируйте конфигурацию .svcfg или выберите из найденных на компьютере.",
                        )
                    } else {
                        i18n.t(
                            "Try changing your search query or switching tabs.",
                            "Попробуйте изменить поисковый запрос или переключить вкладку.",
                        )
                    })
                    .size(13)
                    .color(theme::TEXT_SECONDARY),
                ]
                .spacing(12)
                .align_x(Alignment::Center);

                if !is_portable {
                    empty_col = empty_col.push(
                        row![
                            button(text(i18n.t("+ Add program", "+ Добавить программу")).size(13))
                                .padding([10, 18])
                                .style(theme::primary_button)
                                .on_press(Message::OpenAddModal),
                            button(text(i18n.tab_new_on_pc(self.new_programs.len())).size(13))
                                .padding([10, 18])
                                .style(theme::secondary_button)
                                .on_press(Message::OpenNewProgramsModal),
                        ]
                        .spacing(10),
                    );
                }

                let empty_state = container(empty_col)
                    .padding(48)
                    .width(Length::Fill)
                    .align_x(Alignment::Center)
                    .style(theme::card_style);
                content_col = content_col.push(empty_state);
            } else {
                let mut grid = column![].spacing(16);
                for chunk in visible.chunks(2) {
                    let left_entry = chunk[0];
                    let left_status = self.statuses.get(&left_entry.id).unwrap_or(&DEFAULT_STATUS);
                    let left_card = card::program_card(
                        left_entry,
                        left_status,
                        self.icon_cache.get(&left_entry.id),
                        is_portable,
                        lang,
                    );

                    let right_slot: Element<'_, Message> = if chunk.len() > 1 {
                        let right_entry = chunk[1];
                        let right_status =
                            self.statuses.get(&right_entry.id).unwrap_or(&DEFAULT_STATUS);
                        card::program_card(
                            right_entry,
                            right_status,
                            self.icon_cache.get(&right_entry.id),
                            is_portable,
                            lang,
                        )
                    } else {
                        container(text("")).width(Length::Fill).into()
                    };

                    grid = grid.push(
                        row![
                            container(left_card).width(Length::FillPortion(1)),
                            container(right_slot).width(Length::FillPortion(1)),
                        ]
                        .spacing(16)
                        .align_y(Alignment::Start),
                    );
                }
                content_col = content_col.push(grid);
            }
        }

        let main_layout = container(
            column![
                top_bar,
                scrollable(content_col).height(Length::Fill),
            ]
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::app_bg);

        let mut layers: Vec<Element<'_, Message>> = vec![main_layout.into()];

        if !is_portable {
            if let Some((ref menu_id, anchor, can_toggle_7z)) = self.context_menu {
                if let Some(entry) = self.catalog.programs.iter().find(|p| &p.id == menu_id) {
                    static MENU_DEFAULT_STATUS: InstallStatus = InstallStatus {
                        installed: false,
                        detected_version: None,
                        launch_path: None,
                        install_dir: None,
                    };
                    let st = self.statuses.get(&entry.id).unwrap_or(&MENU_DEFAULT_STATUS);
                    layers.push(modals::card_context_menu(
                        entry,
                        st,
                        anchor,
                        self.window_size,
                        can_toggle_7z,
                        lang,
                    ));
                }
            }
        }

        match &self.active_modal {
            ActiveModal::None => {}
            ActiveModal::ProgramForm(form) => {
                layers.push(modals::program_form_modal(form, lang));
            }
            ActiveModal::InstallTarget(st) => {
                layers.push(modals::install_target_modal(st, lang));
            }
            ActiveModal::ConfirmConvert => {
                layers.push(modals::confirm_convert_modal(total_count, lang));
            }
            ActiveModal::NewPrograms { search } => {
                layers.push(modals::new_programs_modal(&self.new_programs, search, lang));
            }
            ActiveModal::Settings => {
                if let Some(ref store) = self.store {
                    layers.push(modals::settings_modal(
                        &self.settings,
                        store.root().to_string_lossy().into_owned(),
                        self.ignored.keys.len(),
                    ));
                }
            }
        }

        if let Some(ref busy) = self.busy_message {
            layers.push(modals::busy_overlay(busy, lang));
        }

        stack(layers).into()
    }
}

/// Обрабатывает форму добавления/редактирования в фоновом потоке (извлечение иконки + сжатие LZMA2).
fn process_program_form(
    form: FormState,
    existing: Option<ProgramEntry>,
    store: &DataStore,
    lzma2_level: u32,
) -> anyhow::Result<(ProgramEntry, Option<PackStats>)> {
    let mut entry = existing.unwrap_or_else(|| {
        ProgramEntry::new(form.name.trim().to_string(), PackageKind::ListOnly)
    });

    entry.name = form.name.trim().to_string();
    entry.version = non_empty(&form.version);
    entry.publisher = form.publisher.trim().to_string();
    entry.category = if form.category.trim().is_empty() {
        "Utilities".to_string()
    } else {
        form.category.trim().to_string()
    };
    entry.description = form.description.trim().to_string();
    entry.homepage_url = non_empty(&form.homepage_url);
    if form.registry_match.is_some() {
        entry.registry_match = form.registry_match.clone();
    }
    entry.updated_at = Utc::now();

    let mut stats: Option<PackStats> = None;
    let dest_7z = store.package_path(&entry.id);
    let dest_raw = store.package_raw_path(&entry.id);

    match form.mode {
        AddModeChoice::ListOnly => {
            entry.kind = PackageKind::ListOnly;
            entry.package_size_bytes = None;
            entry.uncompressed_size_bytes = None;
            entry.package_compressed = false;
        }

        AddModeChoice::PackedInstalled => {
            let clean_source = form.source_path.trim().trim_matches('"');
            let src_dir = PathBuf::from(clean_source);
            let need_pack = src_dir.is_dir() && (!dest_7z.exists() || form.editing_id.is_none());
            if need_pack {
                let st = compress_dir_lzma2(&src_dir, &dest_7z, lzma2_level)?;
                let _ = std::fs::remove_file(&dest_raw);
                entry.package_size_bytes = Some(st.compressed_bytes);
                entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                entry.package_compressed = true;
                stats = Some(st);
            } else if !dest_7z.exists() {
                anyhow::bail!("Укажите существующую папку установленной программы.");
            }
            entry.kind = PackageKind::PackedInstalled {
                original_install_dir: clean_source.to_string(),
                main_executable: non_empty(&form.main_executable),
                create_desktop_shortcut: true,
                create_start_menu_shortcut: true,
            };
        }

        AddModeChoice::ExternalInstaller => {
            let clean_source = form.source_path.trim().trim_matches('"');
            let src_path = PathBuf::from(clean_source);
            let filename = if src_path.is_dir() {
                let st = compress_dir_lzma2(&src_path, &dest_7z, lzma2_level)?;
                let _ = std::fs::remove_file(&dest_raw);
                entry.package_size_bytes = Some(st.compressed_bytes);
                entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                entry.package_compressed = true;
                stats = Some(st);

                if let Some(explicit) = non_empty(&form.main_executable) {
                    explicit
                } else if let Some(found) = find_installer_in_dir(&src_path) {
                    found
                        .strip_prefix(&src_path)
                        .unwrap_or(&found)
                        .to_string_lossy()
                        .to_string()
                } else {
                    anyhow::bail!("В выбранной папке не найден файл установщика. Укажите его в поле «Запускаемый файл».");
                }
            } else if src_path.is_file() {
                if form.compress_to_7z {
                    let st = compress_file_lzma2(&src_path, &dest_7z, lzma2_level)?;
                    let _ = std::fs::remove_file(&dest_raw);
                    entry.package_size_bytes = Some(st.compressed_bytes);
                    entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                    entry.package_compressed = true;
                    stats = Some(st);
                } else {
                    std::fs::copy(&src_path, &dest_raw)?;
                    let _ = std::fs::remove_file(&dest_7z);
                    let sz = std::fs::metadata(&dest_raw)?.len();
                    entry.package_size_bytes = Some(sz);
                    entry.uncompressed_size_bytes = Some(sz);
                    entry.package_compressed = false;
                }
                src_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("installer.exe")
                    .to_string()
            } else if dest_7z.exists() || dest_raw.exists() {
                let existing_name = non_empty(&form.main_executable)
                    .unwrap_or_else(|| clean_source.to_string());
                if form.compress_to_7z != entry.package_compressed {
                    let (now_comp, new_sz, uncomp_sz) = toggle_single_file_compression(
                        store,
                        &entry.id,
                        &existing_name,
                        entry.package_compressed,
                        lzma2_level,
                    )?;
                    entry.package_compressed = now_comp;
                    entry.package_size_bytes = Some(new_sz);
                    entry.uncompressed_size_bytes = Some(uncomp_sz);
                }
                existing_name
            } else {
                anyhow::bail!("Укажите существующий файл или папку установщика (.exe, .msi и др.).");
            };

            entry.kind = PackageKind::ExternalInstaller {
                original_filename: filename,
                silent_args: non_empty(&form.silent_args),
            };
        }

        AddModeChoice::StandaloneOrScript => {
            let clean_source = form.source_path.trim().trim_matches('"');
            let src_path = PathBuf::from(clean_source);
            let filename = if form.selected_files.len() > 1 {
                let st = compress_files_lzma2(&form.selected_files, &dest_7z, lzma2_level)?;
                let _ = std::fs::remove_file(&dest_raw);
                entry.package_size_bytes = Some(st.compressed_bytes);
                entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                entry.package_compressed = true;
                stats = Some(st);

                non_empty(&form.main_executable).unwrap_or_else(|| {
                    form.selected_files[0]
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string()
                })
            } else if src_path.is_dir() {
                let st = compress_dir_lzma2(&src_path, &dest_7z, lzma2_level)?;
                let _ = std::fs::remove_file(&dest_raw);
                entry.package_size_bytes = Some(st.compressed_bytes);
                entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                entry.package_compressed = true;
                stats = Some(st);

                non_empty(&form.main_executable).unwrap_or_else(|| {
                    find_main_executable(&src_path, &entry.name)
                        .and_then(|p| p.strip_prefix(&src_path).ok().map(|r| r.to_path_buf()))
                        .map(|r| r.to_string_lossy().to_string())
                        .unwrap_or_default()
                })
            } else if src_path.is_file() {
                if form.compress_to_7z {
                    let st = compress_file_lzma2(&src_path, &dest_7z, lzma2_level)?;
                    let _ = std::fs::remove_file(&dest_raw);
                    entry.package_size_bytes = Some(st.compressed_bytes);
                    entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                    entry.package_compressed = true;
                    stats = Some(st);
                } else {
                    std::fs::copy(&src_path, &dest_raw)?;
                    let _ = std::fs::remove_file(&dest_7z);
                    let sz = std::fs::metadata(&dest_raw)?.len();
                    entry.package_size_bytes = Some(sz);
                    entry.uncompressed_size_bytes = Some(sz);
                    entry.package_compressed = false;
                }
                src_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("tool.exe")
                    .to_string()
            } else if dest_7z.exists() || dest_raw.exists() {
                let existing_name = non_empty(&form.main_executable)
                    .unwrap_or_else(|| clean_source.to_string());
                if form.compress_to_7z != entry.package_compressed {
                    let (now_comp, new_sz, uncomp_sz) = toggle_single_file_compression(
                        store,
                        &entry.id,
                        &existing_name,
                        entry.package_compressed,
                        lzma2_level,
                    )?;
                    entry.package_compressed = now_comp;
                    entry.package_size_bytes = Some(new_sz);
                    entry.uncompressed_size_bytes = Some(uncomp_sz);
                }
                existing_name
            } else {
                anyhow::bail!("Укажите файл(ы) или папку портативной программы / скрипта.");
            };

            let mode = StandaloneMode::PortableApp {
                target_dir: String::new(),
                create_shortcut: false,
            };

            entry.kind = PackageKind::StandaloneOrScript {
                original_filename: filename,
                mode,
            };
        }
    }

    // Извлекаем/сохраняем иконку, если указана
    let clean_icon = form.icon_source_path.trim().trim_matches('"');
    if !clean_icon.is_empty() {
        let icon_name = entry.default_icon_filename();
        let dest_icon = store.icon_path(&icon_name);
        if extract_and_save_icon(clean_icon, &dest_icon).is_ok() {
            entry.icon_file = Some(icon_name);
        }
    }

    Ok((entry, stats))
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}
