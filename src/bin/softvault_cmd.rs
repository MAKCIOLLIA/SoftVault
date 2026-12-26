use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use softvault::archive::{
    compress_dir_lzma2, compress_file_lzma2, compress_files_lzma2, export_configuration,
    import_configuration, toggle_single_file_compression,
};
use softvault::icons::extract_and_save_icon;
use softvault::installer::{install_program, InstallOptions, PackageSource};
use softvault::model::{
    format_bytes, AppSettings, Catalog, DetectedProgram, InstallStatus, Language, PackageKind,
    ProgramEntry, RegistryMatch, StandaloneMode,
};
use softvault::scanner::{
    compute_install_statuses, find_installer_in_dir, find_main_executable, find_new_programs,
    scan_installed_programs,
};
use softvault::sfx::build_sfx_v2_bundle;
use softvault::storage::DataStore;
use std::path::{Path, PathBuf};

/// SoftVaultCMD — Full-featured command-line interface for SoftVault.
#[derive(Parser, Debug)]
#[command(
    name = "SoftVaultCMD",
    version,
    about = "SoftVault CLI — manage your personal Windows software vault, packages, registry scans, .svcfg backups, and portable SFX .exe builds.",
    propagate_version = true
)]
struct Cli {
    /// Custom path to the SoftVault data directory (defaults to <exe_dir>/data).
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<PathBuf>,

    /// Output results as machine-readable JSON.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Show vault summary, paths, statistics, and current settings.
    Info,

    /// List programs in the vault with optional filters.
    List {
        /// Show only installed programs.
        #[arg(long, conflicts_with = "not_installed")]
        installed: bool,

        /// Show only not-installed programs.
        #[arg(long, conflicts_with = "installed")]
        not_installed: bool,

        /// Filter by package kind.
        #[arg(long, value_enum)]
        kind: Option<KindFilter>,

        /// Filter by category (case-insensitive substring).
        #[arg(long)]
        category: Option<String>,

        /// Search by name, description, publisher, or category.
        #[arg(long, short = 's')]
        search: Option<String>,
    },

    /// Show full details of a program by ID, ID prefix, or name.
    Show {
        /// Program UUID, UUID prefix, or exact name.
        target: String,
    },

    /// Add a new program to the vault.
    Add {
        #[command(subcommand)]
        mode: AddCommand,
    },

    /// Edit metadata, source, or options of an existing program.
    Edit {
        /// Program UUID, UUID prefix, or exact name.
        target: String,

        /// New display name.
        #[arg(long)]
        name: Option<String>,

        /// New version string.
        #[arg(long)]
        version: Option<String>,

        /// New publisher / author.
        #[arg(long)]
        publisher: Option<String>,

        /// New category.
        #[arg(long)]
        category: Option<String>,

        /// New short description.
        #[arg(long)]
        description: Option<String>,

        /// New homepage / download URL (pass "" to clear).
        #[arg(long)]
        url: Option<String>,

        /// New notes.
        #[arg(long)]
        notes: Option<String>,

        /// Extract and replace icon from an image/exe/dll path.
        #[arg(long)]
        icon: Option<PathBuf>,

        /// Update silent/launch arguments (for installer mode).
        #[arg(long)]
        args: Option<String>,

        /// Update main executable relative path (for packed or folder installer).
        #[arg(long)]
        main_exe: Option<String>,

        /// Replace package source file or folder.
        #[arg(long)]
        source: Option<PathBuf>,

        /// Enable or disable .7z compression for single-file packages.
        #[arg(long)]
        compress: Option<bool>,

        /// Set manual installed flag.
        #[arg(long)]
        installed: Option<bool>,
    },

    /// Remove a program from the vault and delete its stored package & icon.
    Remove {
        /// Program UUID, UUID prefix, or exact name.
        target: String,
    },

    /// Install, unpack, or place a program from the vault.
    Install {
        /// Program UUID, UUID prefix, or exact name.
        target: String,

        /// Destination folder (required for portable apps; overrides original dir for packed apps).
        #[arg(long, short = 'd')]
        dest: Option<PathBuf>,

        /// Create Desktop shortcut (packed apps only).
        #[arg(long)]
        desktop_shortcut: Option<bool>,

        /// Create Start Menu shortcut (packed apps only).
        #[arg(long)]
        start_menu_shortcut: Option<bool>,
    },

    /// Batch-install all not-installed programs in the vault.
    InstallAll {
        /// Destination folder for portable apps (and fallback for packed apps).
        #[arg(long, short = 'd')]
        dest: Option<PathBuf>,

        /// Only install programs of a specific kind.
        #[arg(long, value_enum)]
        kind: Option<KindFilter>,

        /// Skip list-only entries (default: true).
        #[arg(long, default_value_t = true)]
        skip_list_only: bool,

        /// Create Desktop shortcut for packed apps.
        #[arg(long)]
        desktop_shortcut: Option<bool>,

        /// Create Start Menu shortcut for packed apps.
        #[arg(long)]
        start_menu_shortcut: Option<bool>,
    },

    /// Mark or unmark a program as manually installed.
    Mark {
        /// Program UUID, UUID prefix, or exact name.
        target: String,

        /// Set installed status (true or false).
        #[arg(long, default_value_t = true)]
        installed: bool,
    },

    /// Compress a single-file uncompressed (.raw) package into .7z (LZMA2).
    Compress {
        /// Program UUID, UUID prefix, or exact name.
        target: String,
    },

    /// Decompress a single-file .7z package back to uncompressed (.raw) for instant launch.
    Decompress {
        /// Program UUID, UUID prefix, or exact name.
        target: String,
    },

    /// Repack a PackedInstalled program from its folder on disk into .7z (LZMA2).
    Repack {
        /// Program UUID, UUID prefix, or exact name.
        target: String,
    },

    /// Extract and assign a new icon to a program (.svg, .png, .ico, .jpg, .webp, .exe, .dll, etc.).
    SetIcon {
        /// Program UUID, UUID prefix, or exact name.
        target: String,

        /// Path to icon image or executable.
        icon_path: PathBuf,
    },

    /// Scan Windows registry for installed programs.
    Scan {
        /// Show only newly detected programs not yet in the vault or hidden list.
        #[arg(long)]
        new: bool,

        /// Include Windows system components and updates.
        #[arg(long)]
        include_system: bool,

        /// Filter results by name or publisher substring.
        #[arg(long, short = 's')]
        search: Option<String>,
    },

    /// Manage the hidden/ignored programs list used by the registry scanner.
    Ignore {
        #[command(subcommand)]
        action: IgnoreCommand,
    },

    /// View or modify SoftVault settings (language, startup scan, compression level, etc.).
    Settings {
        #[command(subcommand)]
        action: SettingsCommand,
    },

    /// Export the entire vault (catalog, settings, icons, packages) to a .svcfg archive.
    Export {
        /// Output .svcfg file path.
        output: PathBuf,
    },

    /// Import a .svcfg (or legacy .plcfg / .7z) configuration into the vault.
    Import {
        /// Input configuration file path.
        input: PathBuf,

        /// Replace the existing catalog instead of merging.
        #[arg(long)]
        replace: bool,
    },

    /// Build a standalone portable SFX .exe installer containing SoftVault and all packages.
    BuildSfx {
        /// Output .exe file path.
        output: PathBuf,

        /// Path to the clean SoftVault.exe GUI stub (auto-detected next to SoftVaultCMD.exe if omitted).
        #[arg(long)]
        stub: Option<PathBuf>,
    },
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum KindFilter {
    ListOnly,
    Packed,
    Installer,
    Portable,
}

impl KindFilter {
    fn matches(self, kind: &PackageKind) -> bool {
        matches!(
            (self, kind),
            (KindFilter::ListOnly, PackageKind::ListOnly)
                | (KindFilter::Packed, PackageKind::PackedInstalled { .. })
                | (KindFilter::Installer, PackageKind::ExternalInstaller { .. })
                | (KindFilter::Portable, PackageKind::StandaloneOrScript { .. })
        )
    }
}

#[derive(Args, Debug, Clone)]
struct CommonMetaArgs {
    /// Display name of the program.
    #[arg(long, short = 'n')]
    name: String,

    /// Program version.
    #[arg(long, short = 'v')]
    version: Option<String>,

    /// Publisher / author name.
    #[arg(long, short = 'p', default_value = "")]
    publisher: String,

    /// Category (default: Utilities).
    #[arg(long, short = 'c', default_value = "Utilities")]
    category: String,

    /// Short description shown on the card.
    #[arg(long, short = 'd', default_value = "")]
    description: String,

    /// Website or download URL.
    #[arg(long)]
    url: Option<String>,

    /// Arbitrary user notes.
    #[arg(long, default_value = "")]
    notes: String,

    /// Path to an icon file (.svg, .png, .ico, .jpg, .webp, .exe, .dll, etc.).
    #[arg(long)]
    icon: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
enum AddCommand {
    /// Add a list-only entry (no files stored).
    ListOnly {
        #[command(flatten)]
        meta: CommonMetaArgs,

        /// Mark as installed immediately.
        #[arg(long)]
        installed: bool,
    },

    /// Pack an installed program folder into .7z (LZMA2).
    Packed {
        #[command(flatten)]
        meta: CommonMetaArgs,

        /// Path to the installed program directory.
        #[arg(long)]
        dir: PathBuf,

        /// Relative path to main .exe inside the directory (auto-detected if omitted).
        #[arg(long)]
        main_exe: Option<String>,
    },

    /// Attach an installer file (any format) or multi-file installer folder.
    Installer {
        #[command(flatten)]
        meta: CommonMetaArgs,

        /// Path to installer file (.exe, .msi, .msp, .msix, .bat, .ps1, etc.) or installer folder.
        #[arg(long)]
        source: PathBuf,

        /// Entry executable inside a multi-file installer folder (auto-detected if omitted).
        #[arg(long)]
        entry_file: Option<String>,

        /// Optional silent/launch arguments (e.g. /S, /VERYSILENT, /qn).
        #[arg(long)]
        args: Option<String>,

        /// Compress single-file installer to .7z (LZMA2). Folders are always compressed.
        #[arg(long)]
        compress: bool,
    },

    /// Attach a portable program or script (1 file, multiple files, or a whole folder).
    Portable {
        #[command(flatten)]
        meta: CommonMetaArgs,

        /// One or more files, or a single directory.
        #[arg(long, required = true, num_args = 1..)]
        source: Vec<PathBuf>,

        /// Compress single file to .7z (LZMA2). Multiple files and folders are always compressed.
        #[arg(long)]
        compress: bool,
    },

    /// Add a program directly from Windows registry scan results.
    FromScan {
        /// Registry key (e.g. HKLM64:7-Zip) or display name from `scan`.
        query: String,

        /// Storage mode for the added program.
        #[arg(long, value_enum, default_value_t = ScanAddMode::ListOnly)]
        mode: ScanAddMode,

        /// Installer file/folder path (required when --mode installer).
        #[arg(long)]
        source: Option<PathBuf>,

        /// Optional launch arguments (when --mode installer).
        #[arg(long)]
        args: Option<String>,

        /// Compress single-file installer to .7z (when --mode installer).
        #[arg(long)]
        compress: bool,

        /// Include system components when searching registry.
        #[arg(long)]
        include_system: bool,
    },
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum ScanAddMode {
    ListOnly,
    Packed,
    Installer,
}

#[derive(Subcommand, Debug)]
enum IgnoreCommand {
    /// List all hidden/ignored program keys.
    List,
    /// Hide a program by registry key or display name.
    Add {
        /// Registry key or display name.
        key: String,
        /// Optional human-readable display name.
        #[arg(long)]
        name: Option<String>,
    },
    /// Remove a program from the hidden list.
    Remove {
        /// Registry key or name to restore.
        key: String,
    },
    /// Hide all currently detected new programs.
    AllNew,
    /// Clear the entire hidden list.
    Clear,
}

#[derive(Subcommand, Debug)]
enum SettingsCommand {
    /// Display current settings.
    Show,
    /// Update one or more settings.
    Set {
        /// Interface language: en or ru.
        #[arg(long)]
        language: Option<String>,

        /// Scan for new programs on GUI startup (true/false).
        #[arg(long)]
        scan_on_startup: Option<bool>,

        /// Show Windows system components in registry scan (true/false).
        #[arg(long)]
        show_system: Option<bool>,

        /// LZMA2 compression level (1..=9).
        #[arg(long)]
        lzma2_level: Option<u32>,

        /// Default directory for portable tools.
        #[arg(long)]
        default_portable_dir: Option<String>,
    },
}

#[derive(Serialize)]
struct ProgramView {
    id: String,
    name: String,
    kind: String,
    installed: bool,
    version: Option<String>,
    detected_version: Option<String>,
    publisher: String,
    category: String,
    description: String,
    homepage_url: Option<String>,
    package_compressed: bool,
    package_size_bytes: Option<u64>,
    uncompressed_size_bytes: Option<u64>,
    install_dir: Option<String>,
}

impl ProgramView {
    fn from_entry(entry: &ProgramEntry, status: &InstallStatus) -> Self {
        Self {
            id: entry.id.clone(),
            name: entry.name.clone(),
            kind: entry.kind.kind_slug().to_string(),
            installed: status.installed,
            version: entry.version.clone(),
            detected_version: status.detected_version.clone(),
            publisher: entry.publisher.clone(),
            category: entry.category.clone(),
            description: entry.description.clone(),
            homepage_url: entry.homepage_url.clone(),
            package_compressed: entry.package_compressed,
            package_size_bytes: entry.package_size_bytes,
            uncompressed_size_bytes: entry.uncompressed_size_bytes,
            install_dir: status.install_dir.clone(),
        }
    }
}

fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli) {
        eprintln!("Error: {:#}", err);
        std::process::exit(1);
    }
}

fn resolve_store(data_dir: Option<PathBuf>) -> Result<DataStore> {
    match data_dir {
        Some(dir) => DataStore::new(dir),
        None => DataStore::resolve_default(),
    }
}

fn find_program_index(catalog: &Catalog, target: &str) -> Result<usize> {
    let q = target.trim();
    if q.is_empty() {
        bail!("Program identifier or name cannot be empty.");
    }
    // 1. Exact ID match
    if let Some(pos) = catalog.programs.iter().position(|p| p.id.eq_ignore_ascii_case(q)) {
        return Ok(pos);
    }
    // 2. Exact name match (case-insensitive)
    if let Some(pos) = catalog.programs.iter().position(|p| p.name.eq_ignore_ascii_case(q)) {
        return Ok(pos);
    }
    // 3. Unique ID prefix match
    let prefix_matches: Vec<usize> = catalog
        .programs
        .iter()
        .enumerate()
        .filter(|(_, p)| p.id.to_lowercase().starts_with(&q.to_lowercase()))
        .map(|(i, _)| i)
        .collect();
    if prefix_matches.len() == 1 {
        return Ok(prefix_matches[0]);
    }
    if prefix_matches.len() > 1 {
        bail!(
            "Ambiguous ID prefix '{}': matches {} programs. Provide a longer prefix or exact name.",
            q,
            prefix_matches.len()
        );
    }
    bail!("Program '{}' not found in the vault.", q);
}

fn apply_common_meta(entry: &mut ProgramEntry, meta: &CommonMetaArgs, store: &DataStore) {
    entry.name = meta.name.trim().to_string();
    entry.version = meta.version.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    entry.publisher = meta.publisher.trim().to_string();
    entry.category = if meta.category.trim().is_empty() {
        "Utilities".to_string()
    } else {
        meta.category.trim().to_string()
    };
    entry.description = meta.description.trim().to_string();
    entry.homepage_url = meta.url.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    entry.notes = meta.notes.trim().to_string();

    if let Some(ref icon_path) = meta.icon {
        let icon_name = entry.default_icon_filename();
        let dest = store.icon_path(&icon_name);
        if extract_and_save_icon(&icon_path.to_string_lossy(), &dest).is_ok() {
            entry.icon_file = Some(icon_name);
        }
    }
}

fn try_auto_icon_from_exe(entry: &mut ProgramEntry, candidate: &Path, store: &DataStore) {
    if entry.icon_file.is_some() {
        return;
    }
    let is_exe = candidate
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if is_exe && candidate.is_file() {
        let icon_name = entry.default_icon_filename();
        let dest = store.icon_path(&icon_name);
        if extract_and_save_icon(&candidate.to_string_lossy(), &dest).is_ok() {
            entry.icon_file = Some(icon_name);
        }
    }
}

fn print_json<T: Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn run(cli: Cli) -> Result<()> {
    let store = resolve_store(cli.data_dir)?;
    let mut settings = store.load_settings()?;
    let mut catalog = store.load_catalog()?;
    let mut ignored = store.load_ignored()?;

    match cli.command {
        Commands::Info => {
            let detected = scan_installed_programs(settings.show_system_components);
            let statuses = compute_install_statuses(&catalog, &detected);
            let installed_count = catalog
                .programs
                .iter()
                .filter(|p| statuses.get(&p.id).map(|s| s.installed).unwrap_or(false))
                .count();
            let total_pkg_bytes: u64 = catalog
                .programs
                .iter()
                .filter_map(|p| p.package_size_bytes)
                .sum();
            let new_count = find_new_programs(&detected, &catalog, &ignored).len();

            if cli.json {
                #[derive(Serialize)]
                struct InfoOut {
                    app: &'static str,
                    version: &'static str,
                    data_dir: String,
                    total_programs: usize,
                    installed_programs: usize,
                    not_installed_programs: usize,
                    hidden_programs: usize,
                    new_on_pc: usize,
                    total_packages_bytes: u64,
                    settings: AppSettings,
                }
                print_json(&InfoOut {
                    app: "SoftVault",
                    version: env!("CARGO_PKG_VERSION"),
                    data_dir: store.root().display().to_string(),
                    total_programs: catalog.programs.len(),
                    installed_programs: installed_count,
                    not_installed_programs: catalog.programs.len().saturating_sub(installed_count),
                    hidden_programs: ignored.keys.len(),
                    new_on_pc: new_count,
                    total_packages_bytes: total_pkg_bytes,
                    settings,
                })?;
            } else {
                println!("SoftVault v{}", env!("CARGO_PKG_VERSION"));
                println!("Data directory : {}", store.root().display());
                println!(
                    "Programs       : {} total ({} installed, {} not installed)",
                    catalog.programs.len(),
                    installed_count,
                    catalog.programs.len().saturating_sub(installed_count)
                );
                println!("Packages size  : {}", format_bytes(total_pkg_bytes));
                println!("Hidden (scan)  : {}", ignored.keys.len());
                println!("New on this PC : {}", new_count);
                println!("Language       : {} ({})", settings.language.display_name(), settings.language.code());
                println!("LZMA2 level    : {}", settings.lzma2_level);
            }
        }

        Commands::List {
            installed,
            not_installed,
            kind,
            category,
            search,
        } => {
            let detected = scan_installed_programs(settings.show_system_components);
            let statuses = compute_install_statuses(&catalog, &detected);
            let q = search.as_deref().unwrap_or("").trim().to_lowercase();
            let cat_q = category.as_deref().unwrap_or("").trim().to_lowercase();

            let mut views: Vec<ProgramView> = Vec::new();
            for p in &catalog.programs {
                let st = statuses.get(&p.id).cloned().unwrap_or_default();
                if installed && !st.installed {
                    continue;
                }
                if not_installed && st.installed {
                    continue;
                }
                if let Some(k) = kind {
                    if !k.matches(&p.kind) {
                        continue;
                    }
                }
                if !cat_q.is_empty() && !p.category.to_lowercase().contains(&cat_q) {
                    continue;
                }
                if !q.is_empty()
                    && !p.name.to_lowercase().contains(&q)
                    && !p.description.to_lowercase().contains(&q)
                    && !p.publisher.to_lowercase().contains(&q)
                    && !p.category.to_lowercase().contains(&q)
                {
                    continue;
                }
                views.push(ProgramView::from_entry(p, &st));
            }

            if cli.json {
                print_json(&views)?;
            } else if views.is_empty() {
                println!("No programs found.");
            } else {
                println!(
                    "{:<8} {:<26} {:<10} {:<10} {:<10} {:<12}",
                    "ID", "NAME", "KIND", "STATUS", "SIZE", "VERSION"
                );
                println!("{}", "-".repeat(82));
                for v in &views {
                    let short_id = &v.id[..8.min(v.id.len())];
                    let status_str = if v.installed { "installed" } else { "missing" };
                    let size_str = v
                        .package_size_bytes
                        .map(format_bytes)
                        .unwrap_or_else(|| "-".to_string());
                    let ver_str = v
                        .detected_version
                        .as_deref()
                        .or(v.version.as_deref())
                        .unwrap_or("-");
                    println!(
                        "{:<8} {:<26} {:<10} {:<10} {:<10} {:<12}",
                        short_id,
                        truncate(&v.name, 25),
                        v.kind,
                        status_str,
                        size_str,
                        truncate(ver_str, 12)
                    );
                }
                println!("\nTotal: {} program(s)", views.len());
            }
        }

        Commands::Show { target } => {
            let idx = find_program_index(&catalog, &target)?;
            let entry = &catalog.programs[idx];
            let detected = scan_installed_programs(settings.show_system_components);
            let statuses = compute_install_statuses(&catalog, &detected);
            let st = statuses.get(&entry.id).cloned().unwrap_or_default();

            if cli.json {
                #[derive(Serialize)]
                struct ShowOut<'a> {
                    entry: &'a ProgramEntry,
                    status: InstallStatus,
                }
                print_json(&ShowOut { entry, status: st })?;
            } else {
                println!("ID           : {}", entry.id);
                println!("Name         : {}", entry.name);
                println!("Kind         : {}", entry.kind.kind_slug());
                println!("Installed    : {}", if st.installed { "yes" } else { "no" });
                println!(
                    "Version      : {}",
                    st.detected_version
                        .as_deref()
                        .or(entry.version.as_deref())
                        .unwrap_or("-")
                );
                println!("Publisher    : {}", non_empty_or(&entry.publisher, "-"));
                println!("Category     : {}", entry.category);
                println!("Description  : {}", non_empty_or(&entry.description, "-"));
                println!(
                    "URL          : {}",
                    entry.homepage_url.as_deref().unwrap_or("-")
                );
                println!("Notes        : {}", non_empty_or(&entry.notes, "-"));
                println!(
                    "Icon         : {}",
                    entry.icon_file.as_deref().unwrap_or("-")
                );
                if entry.kind.has_package_archive() {
                    println!(
                        "Package      : {} ({}, compressed: {})",
                        entry.package_filename(),
                        entry
                            .package_size_bytes
                            .map(format_bytes)
                            .unwrap_or_else(|| "-".into()),
                        if entry.package_compressed { "yes (.7z)" } else { "no (.raw)" }
                    );
                }
                if let Some(ref dir) = st.install_dir {
                    println!("Install dir  : {}", dir);
                }
                match &entry.kind {
                    PackageKind::ExternalInstaller {
                        original_filename,
                        silent_args,
                    } => {
                        println!("Entry file   : {}", original_filename);
                        println!("Args         : {}", silent_args.as_deref().unwrap_or("-"));
                    }
                    PackageKind::PackedInstalled {
                        original_install_dir,
                        main_executable,
                        ..
                    } => {
                        println!("Original dir : {}", original_install_dir);
                        println!(
                            "Main exe     : {}",
                            main_executable.as_deref().unwrap_or("-")
                        );
                    }
                    PackageKind::StandaloneOrScript {
                        original_filename, ..
                    } => {
                        println!("Entry file   : {}", original_filename);
                    }
                    PackageKind::ListOnly => {}
                }
            }
        }

        Commands::Add { mode } => {
            let entry = handle_add(mode, &store, &settings)?;
            catalog.programs.push(entry.clone());
            store.save_catalog(&catalog)?;

            if cli.json {
                print_json(&entry)?;
            } else {
                println!(
                    "Added '{}' [{}] (id: {})",
                    entry.name,
                    entry.kind.kind_slug(),
                    entry.id
                );
                if let Some(sz) = entry.package_size_bytes {
                    println!(
                        "Package: {} ({})",
                        entry.package_filename(),
                        format_bytes(sz)
                    );
                }
            }
        }

        Commands::Edit {
            target,
            name,
            version,
            publisher,
            category,
            description,
            url,
            notes,
            icon,
            args,
            main_exe,
            source,
            compress,
            installed,
        } => {
            let idx = find_program_index(&catalog, &target)?;
            let entry = &mut catalog.programs[idx];

            if let Some(v) = name {
                if v.trim().is_empty() {
                    bail!("Program name cannot be empty.");
                }
                entry.name = v.trim().to_string();
            }
            if let Some(v) = version {
                entry.version = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
            }
            if let Some(v) = publisher {
                entry.publisher = v.trim().to_string();
            }
            if let Some(v) = category {
                entry.category = if v.trim().is_empty() {
                    "Utilities".to_string()
                } else {
                    v.trim().to_string()
                };
            }
            if let Some(v) = description {
                entry.description = v.trim().to_string();
            }
            if let Some(v) = url {
                entry.homepage_url = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
            }
            if let Some(v) = notes {
                entry.notes = v.trim().to_string();
            }
            if let Some(v) = installed {
                entry.manual_installed = v;
            }
            if let Some(ref icon_path) = icon {
                let icon_name = entry.default_icon_filename();
                let dest = store.icon_path(&icon_name);
                extract_and_save_icon(&icon_path.to_string_lossy(), &dest)?;
                entry.icon_file = Some(icon_name);
            }
            if let Some(ref new_args) = args {
                if let PackageKind::ExternalInstaller { silent_args, .. } = &mut entry.kind {
                    *silent_args = if new_args.trim().is_empty() {
                        None
                    } else {
                        Some(new_args.trim().to_string())
                    };
                }
            }
            if let Some(ref new_exe) = main_exe {
                match &mut entry.kind {
                    PackageKind::PackedInstalled { main_executable, .. } => {
                        *main_executable = if new_exe.trim().is_empty() {
                            None
                        } else {
                            Some(new_exe.trim().to_string())
                        };
                    }
                    PackageKind::ExternalInstaller {
                        original_filename, ..
                    } => {
                        if !new_exe.trim().is_empty() {
                            *original_filename = new_exe.trim().to_string();
                        }
                    }
                    _ => {}
                }
            }

            if let Some(ref src_path) = source {
                let dest_7z = store.package_path(&entry.id);
                let dest_raw = store.package_raw_path(&entry.id);
                let want_compress = compress.unwrap_or(entry.package_compressed);
                match &mut entry.kind {
                    PackageKind::PackedInstalled {
                        original_install_dir,
                        ..
                    } => {
                        let st = compress_dir_lzma2(src_path, &dest_7z, settings.lzma2_level)?;
                        let _ = std::fs::remove_file(&dest_raw);
                        *original_install_dir = src_path.to_string_lossy().to_string();
                        entry.package_compressed = true;
                        entry.package_size_bytes = Some(st.compressed_bytes);
                        entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                    }
                    PackageKind::ExternalInstaller {
                        original_filename, ..
                    } => {
                        if src_path.is_dir() {
                            let st = compress_dir_lzma2(src_path, &dest_7z, settings.lzma2_level)?;
                            let _ = std::fs::remove_file(&dest_raw);
                            entry.package_compressed = true;
                            entry.package_size_bytes = Some(st.compressed_bytes);
                            entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                            if let Some(found) = find_installer_in_dir(src_path) {
                                *original_filename = found
                                    .strip_prefix(src_path)
                                    .unwrap_or(&found)
                                    .to_string_lossy()
                                    .to_string();
                            }
                        } else if src_path.is_file() {
                            if want_compress {
                                let st = compress_file_lzma2(src_path, &dest_7z, settings.lzma2_level)?;
                                let _ = std::fs::remove_file(&dest_raw);
                                entry.package_compressed = true;
                                entry.package_size_bytes = Some(st.compressed_bytes);
                                entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                            } else {
                                std::fs::copy(src_path, &dest_raw)?;
                                let _ = std::fs::remove_file(&dest_7z);
                                let sz = std::fs::metadata(&dest_raw)?.len();
                                entry.package_compressed = false;
                                entry.package_size_bytes = Some(sz);
                                entry.uncompressed_size_bytes = Some(sz);
                            }
                            *original_filename = src_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("installer.exe")
                                .to_string();
                        } else {
                            bail!("Source path does not exist: {}", src_path.display());
                        }
                    }
                    PackageKind::StandaloneOrScript {
                        original_filename, ..
                    } => {
                        if src_path.is_dir() {
                            let st = compress_dir_lzma2(src_path, &dest_7z, settings.lzma2_level)?;
                            let _ = std::fs::remove_file(&dest_raw);
                            entry.package_compressed = true;
                            entry.package_size_bytes = Some(st.compressed_bytes);
                            entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                        } else if src_path.is_file() {
                            if want_compress {
                                let st = compress_file_lzma2(src_path, &dest_7z, settings.lzma2_level)?;
                                let _ = std::fs::remove_file(&dest_raw);
                                entry.package_compressed = true;
                                entry.package_size_bytes = Some(st.compressed_bytes);
                                entry.uncompressed_size_bytes = Some(st.uncompressed_bytes);
                            } else {
                                std::fs::copy(src_path, &dest_raw)?;
                                let _ = std::fs::remove_file(&dest_7z);
                                let sz = std::fs::metadata(&dest_raw)?.len();
                                entry.package_compressed = false;
                                entry.package_size_bytes = Some(sz);
                                entry.uncompressed_size_bytes = Some(sz);
                            }
                            *original_filename = src_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("tool.exe")
                                .to_string();
                        } else {
                            bail!("Source path does not exist: {}", src_path.display());
                        }
                    }
                    PackageKind::ListOnly => {
                        bail!("Cannot set --source on a list-only entry.");
                    }
                }
            } else if let Some(want_comp) = compress {
                if want_comp != entry.package_compressed {
                    let orig_name = match &entry.kind {
                        PackageKind::ExternalInstaller { original_filename, .. }
                        | PackageKind::StandaloneOrScript { original_filename, .. } => {
                            original_filename.clone()
                        }
                        _ => bail!("Compression toggle is only supported for installer and portable entries."),
                    };
                    let (now_comp, new_sz, uncomp_sz) = toggle_single_file_compression(
                        &store,
                        &entry.id,
                        &orig_name,
                        entry.package_compressed,
                        settings.lzma2_level,
                    )?;
                    entry.package_compressed = now_comp;
                    entry.package_size_bytes = Some(new_sz);
                    entry.uncompressed_size_bytes = Some(uncomp_sz);
                }
            }

            entry.updated_at = Utc::now();
            let updated = entry.clone();
            store.save_catalog(&catalog)?;

            if cli.json {
                print_json(&updated)?;
            } else {
                println!("Updated '{}' (id: {})", updated.name, updated.id);
            }
        }

        Commands::Remove { target } => {
            let idx = find_program_index(&catalog, &target)?;
            let removed = catalog.programs.remove(idx);
            store.delete_program_assets(&removed.id, removed.icon_file.as_deref());
            store.save_catalog(&catalog)?;

            if cli.json {
                #[derive(Serialize)]
                struct RemovedOut {
                    removed: bool,
                    id: String,
                    name: String,
                }
                print_json(&RemovedOut {
                    removed: true,
                    id: removed.id,
                    name: removed.name,
                })?;
            } else {
                println!("Removed '{}' (id: {})", removed.name, removed.id);
            }
        }

        Commands::Install {
            target,
            dest,
            desktop_shortcut,
            start_menu_shortcut,
        } => {
            let idx = find_program_index(&catalog, &target)?;
            let entry = catalog.programs[idx].clone();
            let source = if entry.kind.has_package_archive() {
                PackageSource::File(store.package_file_path(&entry.id, entry.package_compressed))
            } else {
                PackageSource::None
            };
            let options = InstallOptions {
                target_dir: dest.map(|p| p.to_string_lossy().to_string()),
                create_desktop_shortcut: desktop_shortcut,
                create_start_menu_shortcut: start_menu_shortcut,
            };
            let outcome = install_program(&entry, &source, &options)?;

            // Update catalog metadata just like GUI does
            if let Some(prog) = catalog.programs.get_mut(idx) {
                if let Some(ref dir) = outcome.final_dir {
                    match &mut prog.kind {
                        PackageKind::PackedInstalled {
                            original_install_dir,
                            ..
                        } => *original_install_dir = dir.clone(),
                        PackageKind::StandaloneOrScript { mode, .. } => match mode {
                            StandaloneMode::PortableApp { target_dir, .. }
                            | StandaloneMode::ConsoleScript { target_dir, .. } => {
                                *target_dir = dir.clone()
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
            store.save_catalog(&catalog)?;

            if cli.json {
                #[derive(Serialize)]
                struct InstallOut {
                    id: String,
                    name: String,
                    message: String,
                    final_dir: Option<String>,
                }
                print_json(&InstallOut {
                    id: entry.id,
                    name: entry.name,
                    message: outcome.message,
                    final_dir: outcome.final_dir,
                })?;
            } else {
                println!("{}", outcome.message);
            }
        }

        Commands::InstallAll {
            dest,
            kind,
            skip_list_only,
            desktop_shortcut,
            start_menu_shortcut,
        } => {
            let detected = scan_installed_programs(settings.show_system_components);
            let statuses = compute_install_statuses(&catalog, &detected);
            let mut results: Vec<(String, Result<String, String>)> = Vec::new();

            for i in 0..catalog.programs.len() {
                let entry = catalog.programs[i].clone();
                if statuses.get(&entry.id).map(|s| s.installed).unwrap_or(false) {
                    continue;
                }
                if skip_list_only && matches!(entry.kind, PackageKind::ListOnly) {
                    continue;
                }
                if let Some(k) = kind {
                    if !k.matches(&entry.kind) {
                        continue;
                    }
                }
                let source = if entry.kind.has_package_archive() {
                    PackageSource::File(store.package_file_path(&entry.id, entry.package_compressed))
                } else {
                    PackageSource::None
                };
                let options = InstallOptions {
                    target_dir: dest.as_ref().map(|p| p.to_string_lossy().to_string()),
                    create_desktop_shortcut: desktop_shortcut,
                    create_start_menu_shortcut: start_menu_shortcut,
                };
                match install_program(&entry, &source, &options) {
                    Ok(outcome) => {
                        if let Some(prog) = catalog.programs.get_mut(i) {
                            if let Some(ref dir) = outcome.final_dir {
                                match &mut prog.kind {
                                    PackageKind::PackedInstalled {
                                        original_install_dir,
                                        ..
                                    } => *original_install_dir = dir.clone(),
                                    PackageKind::StandaloneOrScript { mode, .. } => match mode {
                                        StandaloneMode::PortableApp { target_dir, .. }
                                        | StandaloneMode::ConsoleScript { target_dir, .. } => {
                                            *target_dir = dir.clone()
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
                        results.push((entry.name, Ok(outcome.message)));
                    }
                    Err(e) => {
                        results.push((entry.name, Err(e.to_string())));
                    }
                }
            }
            store.save_catalog(&catalog)?;

            if cli.json {
                #[derive(Serialize)]
                struct BatchItem {
                    name: String,
                    ok: bool,
                    message: String,
                }
                let out: Vec<BatchItem> = results
                    .into_iter()
                    .map(|(name, r)| match r {
                        Ok(m) => BatchItem { name, ok: true, message: m },
                        Err(e) => BatchItem { name, ok: false, message: e },
                    })
                    .collect();
                print_json(&out)?;
            } else if results.is_empty() {
                println!("Nothing to install — all matching programs are already installed.");
            } else {
                for (name, r) in &results {
                    match r {
                        Ok(m) => println!("[OK]   {} — {}", name, m),
                        Err(e) => println!("[FAIL] {} — {}", name, e),
                    }
                }
            }
        }

        Commands::Mark { target, installed } => {
            let idx = find_program_index(&catalog, &target)?;
            catalog.programs[idx].manual_installed = installed;
            catalog.programs[idx].updated_at = Utc::now();
            let prog = catalog.programs[idx].clone();
            store.save_catalog(&catalog)?;

            if cli.json {
                print_json(&prog)?;
            } else {
                println!(
                    "Marked '{}' as {}",
                    prog.name,
                    if installed { "installed" } else { "not installed" }
                );
            }
        }

        Commands::Compress { target } => {
            let idx = find_program_index(&catalog, &target)?;
            let entry = &mut catalog.programs[idx];
            if entry.package_compressed {
                println!("'{}' is already compressed in .7z.", entry.name);
                return Ok(());
            }
            let orig_name = match &entry.kind {
                PackageKind::ExternalInstaller { original_filename, .. }
                | PackageKind::StandaloneOrScript { original_filename, .. } => {
                    original_filename.clone()
                }
                _ => bail!("Compress is only supported for single-file installer or portable entries."),
            };
            let (now_comp, new_sz, uncomp_sz) = toggle_single_file_compression(
                &store,
                &entry.id,
                &orig_name,
                false,
                settings.lzma2_level,
            )?;
            entry.package_compressed = now_comp;
            entry.package_size_bytes = Some(new_sz);
            entry.uncompressed_size_bytes = Some(uncomp_sz);
            entry.updated_at = Utc::now();
            let updated = entry.clone();
            store.save_catalog(&catalog)?;

            if cli.json {
                print_json(&updated)?;
            } else {
                println!(
                    "Compressed '{}' to .7z: {} -> {}",
                    updated.name,
                    format_bytes(uncomp_sz),
                    format_bytes(new_sz)
                );
            }
        }

        Commands::Decompress { target } => {
            let idx = find_program_index(&catalog, &target)?;
            let entry = &mut catalog.programs[idx];
            if !entry.package_compressed {
                println!("'{}' is already stored uncompressed (.raw).", entry.name);
                return Ok(());
            }
            let orig_name = match &entry.kind {
                PackageKind::ExternalInstaller { original_filename, .. }
                | PackageKind::StandaloneOrScript { original_filename, .. } => {
                    original_filename.clone()
                }
                _ => bail!("Decompress is only supported for single-file installer or portable entries."),
            };
            let (now_comp, new_sz, uncomp_sz) = toggle_single_file_compression(
                &store,
                &entry.id,
                &orig_name,
                true,
                settings.lzma2_level,
            )?;
            entry.package_compressed = now_comp;
            entry.package_size_bytes = Some(new_sz);
            entry.uncompressed_size_bytes = Some(uncomp_sz);
            entry.updated_at = Utc::now();
            let updated = entry.clone();
            store.save_catalog(&catalog)?;

            if cli.json {
                print_json(&updated)?;
            } else {
                println!(
                    "Decompressed '{}' to .raw ({})",
                    updated.name,
                    format_bytes(new_sz)
                );
            }
        }

        Commands::Repack { target } => {
            let idx = find_program_index(&catalog, &target)?;
            let entry = &mut catalog.programs[idx];
            let dir = match &entry.kind {
                PackageKind::PackedInstalled {
                    original_install_dir,
                    ..
                } => PathBuf::from(original_install_dir),
                _ => bail!("Repack is only supported for packed installed programs."),
            };
            let dest_7z = store.package_path(&entry.id);
            let stats = compress_dir_lzma2(&dir, &dest_7z, settings.lzma2_level)?;
            entry.package_compressed = true;
            entry.package_size_bytes = Some(stats.compressed_bytes);
            entry.uncompressed_size_bytes = Some(stats.uncompressed_bytes);
            entry.updated_at = Utc::now();
            let updated = entry.clone();
            store.save_catalog(&catalog)?;

            if cli.json {
                print_json(&updated)?;
            } else {
                println!(
                    "Repacked '{}': {} -> {} (LZMA2)",
                    updated.name,
                    format_bytes(stats.uncompressed_bytes),
                    format_bytes(stats.compressed_bytes)
                );
            }
        }

        Commands::SetIcon { target, icon_path } => {
            let idx = find_program_index(&catalog, &target)?;
            let entry = &mut catalog.programs[idx];
            let icon_name = entry.default_icon_filename();
            let dest = store.icon_path(&icon_name);
            extract_and_save_icon(&icon_path.to_string_lossy(), &dest)?;
            entry.icon_file = Some(icon_name.clone());
            entry.updated_at = Utc::now();
            let name = entry.name.clone();
            store.save_catalog(&catalog)?;

            if cli.json {
                #[derive(Serialize)]
                struct IconOut {
                    name: String,
                    icon_file: String,
                }
                print_json(&IconOut {
                    name,
                    icon_file: icon_name,
                })?;
            } else {
                println!("Updated icon for '{}' -> {}", name, icon_name);
            }
        }

        Commands::Scan {
            new,
            include_system,
            search,
        } => {
            let detected = scan_installed_programs(include_system || settings.show_system_components);
            let list: Vec<DetectedProgram> = if new {
                find_new_programs(&detected, &catalog, &ignored)
            } else {
                detected
            };
            let q = search.as_deref().unwrap_or("").trim().to_lowercase();
            let filtered: Vec<DetectedProgram> = list
                .into_iter()
                .filter(|d| {
                    q.is_empty()
                        || d.display_name.to_lowercase().contains(&q)
                        || d.publisher
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains(&q)
                        || d.key.to_lowercase().contains(&q)
                })
                .collect();

            if cli.json {
                print_json(&filtered)?;
            } else if filtered.is_empty() {
                println!("No programs found.");
            } else {
                println!(
                    "{:<34} {:<16} {:<24} {}",
                    "NAME", "VERSION", "PUBLISHER", "KEY"
                );
                println!("{}", "-".repeat(100));
                for d in &filtered {
                    println!(
                        "{:<34} {:<16} {:<24} {}",
                        truncate(&d.display_name, 33),
                        truncate(d.display_version.as_deref().unwrap_or("-"), 15),
                        truncate(d.publisher.as_deref().unwrap_or("-"), 23),
                        d.key
                    );
                }
                println!("\nTotal: {} program(s)", filtered.len());
            }
        }

        Commands::Ignore { action } => match action {
            IgnoreCommand::List => {
                if cli.json {
                    print_json(&ignored)?;
                } else if ignored.keys.is_empty() {
                    println!("Hidden list is empty.");
                } else {
                    for key in &ignored.keys {
                        let name = ignored
                            .names
                            .get(key)
                            .map(|n| format!(" ({})", n))
                            .unwrap_or_default();
                        println!("{}{}", key, name);
                    }
                    println!("\nTotal: {} hidden key(s)", ignored.keys.len());
                }
            }
            IgnoreCommand::Add { key, name } => {
                ignored.add_with_name(key.clone(), name);
                store.save_ignored(&ignored)?;
                if cli.json {
                    print_json(&ignored)?;
                } else {
                    println!("Added '{}' to hidden list.", key);
                }
            }
            IgnoreCommand::Remove { key } => {
                ignored.remove(&key);
                store.save_ignored(&ignored)?;
                if cli.json {
                    print_json(&ignored)?;
                } else {
                    println!("Removed '{}' from hidden list.", key);
                }
            }
            IgnoreCommand::AllNew => {
                let detected = scan_installed_programs(settings.show_system_components);
                let new_progs = find_new_programs(&detected, &catalog, &ignored);
                let count = new_progs.len();
                for p in new_progs {
                    ignored.add_with_name(p.key, Some(p.display_name));
                }
                store.save_ignored(&ignored)?;
                if cli.json {
                    print_json(&ignored)?;
                } else {
                    println!("Hidden {} new program(s).", count);
                }
            }
            IgnoreCommand::Clear => {
                ignored.clear();
                store.save_ignored(&ignored)?;
                if cli.json {
                    print_json(&ignored)?;
                } else {
                    println!("Cleared hidden list.");
                }
            }
        },

        Commands::Settings { action } => match action {
            SettingsCommand::Show => {
                if cli.json {
                    print_json(&settings)?;
                } else {
                    println!(
                        "language             : {} ({})",
                        settings.language.code(),
                        settings.language.display_name()
                    );
                    println!("scan_on_startup      : {}", settings.scan_on_startup);
                    println!("show_system          : {}", settings.show_system_components);
                    println!("lzma2_level          : {}", settings.lzma2_level);
                    println!("default_portable_dir : {}", settings.default_portable_dir);
                }
            }
            SettingsCommand::Set {
                language,
                scan_on_startup,
                show_system,
                lzma2_level,
                default_portable_dir,
            } => {
                if let Some(ref lang_str) = language {
                    let parsed = Language::from_code(lang_str).ok_or_else(|| {
                        anyhow!(
                            "Unsupported language '{}'. Supported values: en, ru.",
                            lang_str
                        )
                    })?;
                    settings.language = parsed;
                }
                if let Some(v) = scan_on_startup {
                    settings.scan_on_startup = v;
                }
                if let Some(v) = show_system {
                    settings.show_system_components = v;
                }
                if let Some(lvl) = lzma2_level {
                    if !(1..=9).contains(&lvl) {
                        bail!("lzma2_level must be between 1 and 9.");
                    }
                    settings.lzma2_level = lvl;
                }
                if let Some(dir) = default_portable_dir {
                    settings.default_portable_dir = dir;
                }
                store.save_settings(&settings)?;
                if cli.json {
                    print_json(&settings)?;
                } else {
                    println!("Settings saved.");
                }
            }
        },

        Commands::Export { output } => {
            let stats = export_configuration(&store, &catalog, &output, settings.lzma2_level)?;
            if cli.json {
                #[derive(Serialize)]
                struct ExportOut {
                    output: String,
                    programs: usize,
                    compressed_bytes: u64,
                    uncompressed_bytes: u64,
                }
                print_json(&ExportOut {
                    output: output.display().to_string(),
                    programs: catalog.programs.len(),
                    compressed_bytes: stats.compressed_bytes,
                    uncompressed_bytes: stats.uncompressed_bytes,
                })?;
            } else {
                println!(
                    "Exported {} program(s) to {} ({})",
                    catalog.programs.len(),
                    output.display(),
                    format_bytes(stats.compressed_bytes)
                );
            }
        }

        Commands::Import { input, replace } => {
            let (imported_catalog, count) = import_configuration(&input, &store, replace)?;
            if cli.json {
                #[derive(Serialize)]
                struct ImportOut {
                    imported_count: usize,
                    total_count: usize,
                    replaced: bool,
                }
                print_json(&ImportOut {
                    imported_count: count,
                    total_count: imported_catalog.programs.len(),
                    replaced: replace,
                })?;
            } else {
                println!(
                    "Imported {} program(s) (vault now has {} total).",
                    count,
                    imported_catalog.programs.len()
                );
            }
        }

        Commands::BuildSfx { output, stub } => {
            let stub_path = match stub {
                Some(p) => p,
                None => {
                    let exe_dir = std::env::current_exe()?
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| PathBuf::from("."));
                    let candidate = exe_dir.join("SoftVault.exe");
                    if candidate.is_file() {
                        candidate
                    } else {
                        bail!(
                            "Could not find SoftVault.exe next to SoftVaultCMD.exe ({}). Specify --stub <path-to-SoftVault.exe>.",
                            candidate.display()
                        );
                    }
                }
            };
            let total_size = build_sfx_v2_bundle(
                &stub_path,
                &store,
                &catalog,
                &output,
                settings.lzma2_level,
            )?;
            if cli.json {
                #[derive(Serialize)]
                struct SfxOut {
                    output: String,
                    stub: String,
                    programs: usize,
                    total_bytes: u64,
                }
                print_json(&SfxOut {
                    output: output.display().to_string(),
                    stub: stub_path.display().to_string(),
                    programs: catalog.programs.len(),
                    total_bytes: total_size,
                })?;
            } else {
                println!(
                    "Built portable SFX installer: {} ({}, {} program(s))",
                    output.display(),
                    format_bytes(total_size),
                    catalog.programs.len()
                );
            }
        }
    }

    Ok(())
}

fn handle_add(mode: AddCommand, store: &DataStore, settings: &AppSettings) -> Result<ProgramEntry> {
    let level = settings.lzma2_level;
    match mode {
        AddCommand::ListOnly { meta, installed } => {
            let mut entry = ProgramEntry::new(meta.name.trim().to_string(), PackageKind::ListOnly);
            apply_common_meta(&mut entry, &meta, store);
            entry.manual_installed = installed;
            entry.package_compressed = false;
            Ok(entry)
        }

        AddCommand::Packed {
            meta,
            dir,
            main_exe,
        } => {
            if !dir.is_dir() {
                bail!("Directory not found: {}", dir.display());
            }
            let mut entry = ProgramEntry::new(meta.name.trim().to_string(), PackageKind::ListOnly);
            apply_common_meta(&mut entry, &meta, store);

            let dest_7z = store.package_path(&entry.id);
            let stats = compress_dir_lzma2(&dir, &dest_7z, level)?;
            entry.package_compressed = true;
            entry.package_size_bytes = Some(stats.compressed_bytes);
            entry.uncompressed_size_bytes = Some(stats.uncompressed_bytes);

            let resolved_exe = main_exe.or_else(|| {
                find_main_executable(&dir, &entry.name)
                    .and_then(|p| p.strip_prefix(&dir).ok().map(|r| r.to_string_lossy().to_string()))
            });
            if let Some(ref rel) = resolved_exe {
                try_auto_icon_from_exe(&mut entry, &dir.join(rel), store);
            }

            entry.kind = PackageKind::PackedInstalled {
                original_install_dir: dir.to_string_lossy().to_string(),
                main_executable: resolved_exe,
                create_desktop_shortcut: true,
                create_start_menu_shortcut: true,
            };
            Ok(entry)
        }

        AddCommand::Installer {
            meta,
            source,
            entry_file,
            args,
            compress,
        } => {
            let mut entry = ProgramEntry::new(meta.name.trim().to_string(), PackageKind::ListOnly);
            apply_common_meta(&mut entry, &meta, store);

            let dest_7z = store.package_path(&entry.id);
            let dest_raw = store.package_raw_path(&entry.id);

            let filename = if source.is_dir() {
                let stats = compress_dir_lzma2(&source, &dest_7z, level)?;
                entry.package_compressed = true;
                entry.package_size_bytes = Some(stats.compressed_bytes);
                entry.uncompressed_size_bytes = Some(stats.uncompressed_bytes);

                let resolved = if let Some(explicit) = entry_file {
                    explicit
                } else if let Some(found) = find_installer_in_dir(&source) {
                    try_auto_icon_from_exe(&mut entry, &found, store);
                    found
                        .strip_prefix(&source)
                        .unwrap_or(&found)
                        .to_string_lossy()
                        .to_string()
                } else {
                    bail!("No installer executable found inside folder. Specify --entry-file.");
                };
                resolved
            } else if source.is_file() {
                try_auto_icon_from_exe(&mut entry, &source, store);
                if compress {
                    let stats = compress_file_lzma2(&source, &dest_7z, level)?;
                    entry.package_compressed = true;
                    entry.package_size_bytes = Some(stats.compressed_bytes);
                    entry.uncompressed_size_bytes = Some(stats.uncompressed_bytes);
                } else {
                    std::fs::copy(&source, &dest_raw)
                        .with_context(|| format!("Failed to copy {}", source.display()))?;
                    let sz = std::fs::metadata(&dest_raw)?.len();
                    entry.package_compressed = false;
                    entry.package_size_bytes = Some(sz);
                    entry.uncompressed_size_bytes = Some(sz);
                }
                source
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("installer.exe")
                    .to_string()
            } else {
                bail!("Source path not found: {}", source.display());
            };

            entry.kind = PackageKind::ExternalInstaller {
                original_filename: filename,
                silent_args: args.filter(|s| !s.trim().is_empty()),
            };
            Ok(entry)
        }

        AddCommand::Portable {
            meta,
            source,
            compress,
        } => {
            let mut entry = ProgramEntry::new(meta.name.trim().to_string(), PackageKind::ListOnly);
            apply_common_meta(&mut entry, &meta, store);

            let dest_7z = store.package_path(&entry.id);
            let dest_raw = store.package_raw_path(&entry.id);

            let filename = if source.len() > 1 {
                for p in &source {
                    if !p.is_file() {
                        bail!("File not found: {}", p.display());
                    }
                }
                let stats = compress_files_lzma2(&source, &dest_7z, level)?;
                entry.package_compressed = true;
                entry.package_size_bytes = Some(stats.compressed_bytes);
                entry.uncompressed_size_bytes = Some(stats.uncompressed_bytes);
                if let Some(exe) = source.iter().find(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("exe"))
                        .unwrap_or(false)
                }) {
                    try_auto_icon_from_exe(&mut entry, exe, store);
                }
                source[0]
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                let single = &source[0];
                if single.is_dir() {
                    let stats = compress_dir_lzma2(single, &dest_7z, level)?;
                    entry.package_compressed = true;
                    entry.package_size_bytes = Some(stats.compressed_bytes);
                    entry.uncompressed_size_bytes = Some(stats.uncompressed_bytes);
                    let main_exe = find_main_executable(single, &entry.name);
                    if let Some(ref exe) = main_exe {
                        try_auto_icon_from_exe(&mut entry, exe, store);
                    }
                    main_exe
                        .and_then(|p| p.strip_prefix(single).ok().map(|r| r.to_string_lossy().to_string()))
                        .unwrap_or_default()
                } else if single.is_file() {
                    try_auto_icon_from_exe(&mut entry, single, store);
                    if compress {
                        let stats = compress_file_lzma2(single, &dest_7z, level)?;
                        entry.package_compressed = true;
                        entry.package_size_bytes = Some(stats.compressed_bytes);
                        entry.uncompressed_size_bytes = Some(stats.uncompressed_bytes);
                    } else {
                        std::fs::copy(single, &dest_raw)?;
                        let sz = std::fs::metadata(&dest_raw)?.len();
                        entry.package_compressed = false;
                        entry.package_size_bytes = Some(sz);
                        entry.uncompressed_size_bytes = Some(sz);
                    }
                    single
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("tool.exe")
                        .to_string()
                } else {
                    bail!("Source path not found: {}", single.display());
                }
            };

            entry.kind = PackageKind::StandaloneOrScript {
                original_filename: filename,
                mode: StandaloneMode::PortableApp {
                    target_dir: String::new(),
                    create_shortcut: false,
                },
            };
            Ok(entry)
        }

        AddCommand::FromScan {
            query,
            mode,
            source,
            args,
            compress,
            include_system,
        } => {
            let detected = scan_installed_programs(include_system || settings.show_system_components);
            let q = query.trim();
            let det = detected
                .iter()
                .find(|d| d.key.eq_ignore_ascii_case(q) || d.display_name.eq_ignore_ascii_case(q))
                .or_else(|| {
                    let ql = q.to_lowercase();
                    detected
                        .iter()
                        .find(|d| d.display_name.to_lowercase().contains(&ql))
                })
                .ok_or_else(|| anyhow!("No installed program matching '{}' found in Windows registry.", q))?;

            let meta = CommonMetaArgs {
                name: det.display_name.clone(),
                version: det.display_version.clone(),
                publisher: det.publisher.clone().unwrap_or_default(),
                category: "Utilities".to_string(),
                description: String::new(),
                url: det.url_info_about.clone(),
                notes: String::new(),
                icon: det.display_icon.as_ref().map(PathBuf::from),
            };

            let mut entry = match mode {
                ScanAddMode::ListOnly => handle_add(
                    AddCommand::ListOnly {
                        meta,
                        installed: false,
                    },
                    store,
                    settings,
                )?,
                ScanAddMode::Packed => {
                    let loc = det.install_location.as_ref().ok_or_else(|| {
                        anyhow!(
                            "InstallLocation is unknown for '{}'. Use `add packed --dir <path>` instead.",
                            det.display_name
                        )
                    })?;
                    handle_add(
                        AddCommand::Packed {
                            meta,
                            dir: PathBuf::from(loc),
                            main_exe: None,
                        },
                        store,
                        settings,
                    )?
                }
                ScanAddMode::Installer => {
                    let src = source.ok_or_else(|| {
                        anyhow!("--source <path> is required when using --mode installer.")
                    })?;
                    handle_add(
                        AddCommand::Installer {
                            meta,
                            source: src,
                            entry_file: None,
                            args,
                            compress,
                        },
                        store,
                        settings,
                    )?
                }
            };

            entry.registry_match = Some(RegistryMatch {
                registry_key_name: Some(det.key.clone()),
                display_name: Some(det.display_name.clone()),
                install_location: det.install_location.clone(),
                executable_path: None,
            });
            Ok(entry)
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else if max > 3 {
        format!("{}...", chars[..max - 3].iter().collect::<String>())
    } else {
        chars[..max].iter().collect()
    }
}

fn non_empty_or<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    if s.trim().is_empty() {
        fallback
    } else {
        s
    }
}
