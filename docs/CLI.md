# SoftVaultCMD — Command-Line Interface Reference

`SoftVaultCMD.exe` is the full-featured console companion to **SoftVault** (`SoftVault.exe`). It shares the exact same core library, data format (`data/`), LZMA2/7z compression engine, Windows registry scanner, and SFX v2 builder, enabling full headless management, scripting, CI/CD packaging, and batch installations.

---

## Global Options

These flags can be placed before or after any subcommand:

| Flag | Description |
|---|---|
| `--data-dir <DIR>` | Override the data directory (default: `<exe_dir>\data`). |
| `--json` | Output structured JSON instead of human-readable tables/text (ideal for PowerShell / Python / CI scripts). |
| `-h`, `--help` | Print help for `SoftVaultCMD` or a specific subcommand. |
| `-V`, `--version` | Print version information. |

### Exit Codes
- `0` — Command succeeded.
- `1` — Error (details printed to `stderr`).

### Target Resolution (`<TARGET>`)
Commands that operate on an existing program (`show`, `edit`, `remove`, `install`, `mark`, `compress`, `decompress`, `repack`, `set-icon`) accept `<TARGET>` as any of:
1. Full UUID (e.g. `161a6482-66e8-4603-a720-2cd73dda4dcb`)
2. Unique UUID prefix (e.g. `161a6482`)
3. Exact program name, case-insensitive (e.g. `"7-Zip"`)

---

## Commands Reference

### 1. `info` — Vault Overview
Shows data directory path, program counts (total / installed / missing), total package storage size, hidden count, newly detected programs on this PC, and active settings.

```powershell
SoftVaultCMD.exe info
SoftVaultCMD.exe info --json
```

---

### 2. `list` — List Programs
Lists programs in the vault with optional filters.

```powershell
SoftVaultCMD.exe list [OPTIONS]
```

| Option | Description |
|---|---|
| `--installed` | Show only currently installed programs. |
| `--not-installed` | Show only programs not yet installed on this PC. |
| `--kind <KIND>` | Filter by kind: `list-only`, `packed`, `installer`, `portable`. |
| `--category <CAT>` | Filter by category (case-insensitive substring). |
| `-s, --search <QUERY>` | Filter by name, description, publisher, or category. |

**Examples:**
```powershell
SoftVaultCMD.exe list
SoftVaultCMD.exe list --not-installed --kind installer
SoftVaultCMD.exe list --search "git" --json
```

---

### 3. `show` — Program Details
Displays full metadata, install status, package format/size, launch arguments, and paths for a single program.

```powershell
SoftVaultCMD.exe show "7-Zip"
SoftVaultCMD.exe show 161a6482 --json
```

---

### 4. `add` — Add a Program
Supports all 4 SoftVault storage modes plus direct import from Windows registry scan results.

#### Common Metadata Flags (for `list-only`, `packed`, `installer`, `portable`)
| Flag | Description |
|---|---|
| `-n, --name <NAME>` | **Required.** Display name. |
| `-v, --version <VER>` | Program version. |
| `-p, --publisher <PUB>` | Publisher / author. |
| `-c, --category <CAT>` | Category (default: `Utilities`). |
| `-d, --description <DESC>` | Short description shown on the card. |
| `--url <URL>` | Website or download URL. |
| `--notes <NOTES>` | Arbitrary user notes. |
| `--icon <PATH>` | Icon source (`.svg`, `.png`, `.ico`, `.jpg`, `.webp`, `.gif`, `.tiff`, `.exe`, `.dll`). Auto-extracted from `.exe` if omitted. |

#### 4.1. `add list-only`
Adds a checklist entry with no stored files.
```powershell
SoftVaultCMD.exe add list-only --name "VS Code" --publisher "Microsoft" --url "https://code.visualstudio.com" --description "Code editor"
SoftVaultCMD.exe add list-only --name "Steam" --installed
```

#### 4.2. `add packed`
Packs an installed program directory into a solid LZMA2 `.7z` archive.
```powershell
SoftVaultCMD.exe add packed --name "MyApp" --dir "C:\Program Files\MyApp" --main-exe "myapp.exe"
```

#### 4.3. `add installer`
Attaches an installer file (`.exe`, `.msi`, `.msp`, `.msix`, `.appx`, `.bat`, `.ps1`, `.reg`, etc.) or a multi-file installer directory.
- Single files are stored uncompressed (`.raw`) by default for instant addition & launch; pass `--compress` to compress into `.7z` (LZMA2).
- Directories are always compressed into `.7z` (LZMA2).

```powershell
# Single-file installer (stored uncompressed as .raw)
SoftVaultCMD.exe add installer --name "7-Zip" --version "24.08" --publisher "Igor Pavlov" --source "D:\Installers\7z2408-x64.exe" --args "/S"

# Single-file installer compressed with LZMA2
SoftVaultCMD.exe add installer --name "Git" --source "D:\Installers\Git-Setup.exe" --compress --args "/VERYSILENT"

# Multi-file installer folder
SoftVaultCMD.exe add installer --name "OfficeSuite" --source "D:\Installers\SuiteFolder" --entry-file "setup.exe"
```

#### 4.4. `add portable`
Attaches a single portable file/script, multiple selected files, or a whole directory.
- Single files are stored as `.raw` by default (pass `--compress` for `.7z`).
- Multiple files or directories are always packed into solid `.7z` (LZMA2).

```powershell
# Single portable tool
SoftVaultCMD.exe add portable --name "Everything" --source "D:\Tools\Everything.exe"

# Multiple files
SoftVaultCMD.exe add portable --name "MyTool" --source "D:\Tools\tool.exe" "D:\Tools\helper.dll" "D:\Tools\config.ini"

# Whole folder
SoftVaultCMD.exe add portable --name "Sysinternals" --source "D:\Tools\SysinternalsSuite"
```

#### 4.5. `add from-scan`
Quickly imports a program detected in the Windows Uninstall registry (automatically fills name, version, publisher, URL, icon, and registry match).

```powershell
SoftVaultCMD.exe add from-scan "7-Zip" --mode list-only
SoftVaultCMD.exe add from-scan "HKLM64:Notepad++" --mode packed
SoftVaultCMD.exe add from-scan "VLC media player" --mode installer --source "D:\Installers\vlc-setup.exe" --args "/S"
```

---

### 5. `edit` — Edit an Existing Program
Updates any metadata field, icon, launch arguments, package source, compression state, or manual install status.

```powershell
SoftVaultCMD.exe edit "7-Zip" --version "24.09" --description "Fast file archiver"
SoftVaultCMD.exe edit "7-Zip" --source "D:\Installers\7z2409-x64.exe" --compress true
SoftVaultCMD.exe edit "VS Code" --url "" --notes "Use system installer"
```

---

### 6. `remove` — Delete a Program
Removes the program from `catalog.json` and deletes its stored package (`.7z` / `.raw`) and icon file.

```powershell
SoftVaultCMD.exe remove "7-Zip"
```

---

### 7. `install` & `install-all` — Install / Unpack / Place Programs
- For `ExternalInstaller`: extracts/copies to a temporary directory, executes with the appropriate Windows handler (`.exe` with automatic UAC elevation on error 740, `.msi`/`msiexec`, `.ps1`, `.bat`, etc.), and cleans up.
- For `PackedInstalled`: extracts `.7z` to `--dest` (or original install dir) and optionally creates Desktop / Start Menu shortcuts.
- For `StandaloneOrScript`: copies/extracts into `--dest` (multi-file/folder packages automatically create a `<Program Name>` subfolder).
- For `ListOnly`: marks the entry as installed.

```powershell
# Run an installer
SoftVaultCMD.exe install "7-Zip"

# Place a portable app into D:\Tools
SoftVaultCMD.exe install "Everything" --dest "D:\Tools"

# Unpack a packed app with Desktop shortcut only
SoftVaultCMD.exe install "MyApp" --dest "C:\Apps\MyApp" --desktop-shortcut true --start-menu-shortcut false

# Batch-install all missing installers
SoftVaultCMD.exe install-all --kind installer

# Batch-place all missing portable tools into D:\Tools
SoftVaultCMD.exe install-all --kind portable --dest "D:\Tools"
```

---

### 8. `mark` — Toggle Manual Installed Status
```powershell
SoftVaultCMD.exe mark "VS Code" --installed true
SoftVaultCMD.exe mark "VS Code" --installed false
```

---

### 9. `compress`, `decompress`, `repack`, `set-icon`
```powershell
# Compress a single-file .raw package into .7z (LZMA2)
SoftVaultCMD.exe compress "7-Zip"

# Decompress a single-file .7z package back to .raw (instant launch)
SoftVaultCMD.exe decompress "7-Zip"

# Repack a PackedInstalled program from its folder on disk
SoftVaultCMD.exe repack "MyApp"

# Replace a program's icon (supports .svg, .png, .ico, .jpg, .webp, .exe, .dll, etc.)
SoftVaultCMD.exe set-icon "7-Zip" "D:\Icons\7zip.svg"
```

---

### 10. `scan` — Scan Windows Registry
Scans `HKLM64`, `HKLM32`, and `HKCU` Uninstall registry hives.

```powershell
# List all installed programs on this PC
SoftVaultCMD.exe scan

# List only newly detected programs not yet in the vault or hidden list
SoftVaultCMD.exe scan --new

# Search and output JSON
SoftVaultCMD.exe scan --new --search "Python" --json
```

---

### 11. `ignore` — Manage Hidden Programs
Controls `ignored.json` so unwanted apps do not appear in "New on PC".

```powershell
SoftVaultCMD.exe ignore list
SoftVaultCMD.exe ignore add "HKLM64:Microsoft Edge WebView2" --name "Edge WebView2"
SoftVaultCMD.exe ignore remove "HKLM64:Microsoft Edge WebView2"
SoftVaultCMD.exe ignore all-new
SoftVaultCMD.exe ignore clear
```

---

### 12. `settings` — View & Update Settings
```powershell
SoftVaultCMD.exe settings show

# Switch GUI language to Russian or English (default: en)
SoftVaultCMD.exe settings set --language ru
SoftVaultCMD.exe settings set --language en

# Tune scanner & compression
SoftVaultCMD.exe settings set --scan-on-startup true --show-system false --lzma2-level 9
```

---

### 13. `export` & `import` — Configuration Backups (`.svcfg`)
Exports or imports the complete vault (`catalog.json`, `settings.json`, `ignored.json`, `icons/`, `packages/`) as a single LZMA2 `.svcfg` archive. Import also accepts legacy `.plcfg` and `.7z` files.

```powershell
SoftVaultCMD.exe export "D:\Backups\MyVault_2026.svcfg"

# Merge imported programs into current vault
SoftVaultCMD.exe import "D:\Backups\MyVault_2026.svcfg"

# Replace current vault completely
SoftVaultCMD.exe import "D:\Backups\MyVault_2026.svcfg" --replace
```

---

### 14. `build-sfx` — Build Standalone Portable `.exe`
Bundles a clean `SoftVault.exe` GUI stub together with your entire catalog, icons, and packages into a single self-contained Windows `.exe` (indexed `SFVTSFX2` format: instant startup with 0 bytes written to disk).

```powershell
# Automatically uses SoftVault.exe located next to SoftVaultCMD.exe
SoftVaultCMD.exe build-sfx "D:\USB\MySoftwareKit.exe"

# Or specify a custom stub path
SoftVaultCMD.exe build-sfx "D:\USB\MySoftwareKit.exe" --stub "C:\SoftVault\SoftVault.exe"
```

---

## Automation Example (PowerShell)

```powershell
# 1. Initialize a clean vault in D:\MyKit\data and add tools
$dir = "D:\MyKit\data"
.\SoftVaultCMD.exe --data-dir $dir add installer -n "7-Zip" -v "24.08" -p "Igor Pavlov" --source "C:\Downloads\7z2408-x64.exe" --args "/S"
.\SoftVaultCMD.exe --data-dir $dir add portable -n "Sysinternals" --source "C:\Tools\Sysinternals"
.\SoftVaultCMD.exe --data-dir $dir add list-only -n "VS Code" --url "https://code.visualstudio.com"

# 2. Build a single-file portable SFX .exe for a USB drive
.\SoftVaultCMD.exe --data-dir $dir build-sfx "E:\FreshWindowsKit.exe"

# 3. Query missing apps as JSON in a script
$missing = .\SoftVaultCMD.exe --data-dir $dir list --not-installed --json | ConvertFrom-Json
$missing | ForEach-Object { Write-Host "$($_.name) ($($_.kind))" }
```
