# Nutshell on Windows

Windows 10 (1809+) and 11, x64. Built on Linux by cross-compiling with
mingw-w64 and packaged with NSIS; tested under Wine. This page lists what
the Windows port does, where it keeps things, how to build it, and which
parts have only been checked under Wine or still need a real Windows PC.

## Where things live

| What | Where |
|---|---|
| Program | `%LOCALAPPDATA%\Programs\Nutshell\nutshell.exe` (per-user install, no admin) |
| Settings | `%APPDATA%\Nutshell\settings.json` |
| History | `%LOCALAPPDATA%\Nutshell\history.db` |
| Scratch space for conversions | `%LOCALAPPDATA%\Nutshell\jobs` |
| Downloaded updates | `%LOCALAPPDATA%\Nutshell\updates` |
| LibreOffice profile used for conversions | `%LOCALAPPDATA%\Nutshell\libreoffice-profile` |

The folder name is `nutshell_core::branding::DATA_DIR_NAME` ("Nutshell" on
Windows, "nutshell" elsewhere); the paths come from the `dirs` crate
(`config_dir` = Roaming AppData, `data_local_dir`/`cache_dir` = Local AppData).

## Registry

Everything is per-user under `HKEY_CURRENT_USER`; nothing writes to HKLM
(it is only *read*, to notice a machine-wide context-menu entry or install).
The installer and the app write byte-identical values
(`crates/nutshell-platform/src/windows/registry.rs` and
`packaging/windows/nutshell.nsi`), so either can turn a feature on or off and
the other sees it.

| Key | Values | Written by |
|---|---|---|
| `Software\Classes\*\shell\Nutshell` | `(Default)` = `Convert with Nutshell…`, `Icon` = exe path, `MultiSelectModel` = `Player` | installer option, `selection::install_integration()` |
| `…\shell\Nutshell\command` | `(Default)` = `"<exe>" --files "%1"` | same |
| `Software\Microsoft\Windows\CurrentVersion\Run` | `Nutshell` = `"<exe>" --background` | installer option, `autostart::set_enabled()` |
| `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` | `Nutshell` (Task Manager's "disabled" mark) | read by `autostart::is_enabled()`; removed by `set_enabled()` and the uninstaller |
| `Software\Classes\AppUserModelId\io.github.raunaksahahere.Nutshell` | `DisplayName`, `IconUri` | installer (gives toasts our name and icon) |
| `Software\Microsoft\Windows\CurrentVersion\Uninstall\Nutshell` | `DisplayName`, `DisplayVersion`, `Publisher`, `DisplayIcon`, `InstallLocation`, `UninstallString`, `QuietUninstallString`, `URLInfoAbout`, `NoModify`, `NoRepair`, `EstimatedSize` | installer |

`MultiSelectModel=Player` keeps the menu entry visible for more than 15
selected files. Explorer still starts one `nutshell.exe --files "<file>"`
process per file; each forwards its file to the running instance over the
single-instance named pipe (`\\.\pipe\nutshell-<user>`) and the app gathers
them into one request. On Windows 11 the entry is under "Show more options"
(classic menu); a top-level Windows 11 entry needs a packaged
`IExplorerCommand` handler, which Nutshell doesn't have.

## Platform layer (crates/nutshell-platform/src/windows)

* **Selection** (`explorer.rs`): `IShellWindows` → the window whose HWND is
  the foreground window (on Windows 11 only its visible tab — the first
  `ShellTabWindowClass` child) → `IShellBrowser` → `IFolderView` → selected
  items (`SIGDN_FILESYSPATH`; folders and virtual items are skipped) and the
  current folder. If the desktop (`Progman`/`WorkerW`) is in front, the
  desktop's own shell view is read. If no Explorer window is in front, the
  frontmost one (by z-order) is returned with `focused: false`. Explorer
  doesn't say when the selection changed, so `age_secs` is always 0. The COM
  work runs on its own STA thread with a 3-second limit, so it is safe from
  any thread and can't hang the UI.
* **Shortcut conflicts** (`shortcuts.rs`): the Windows-reserved combinations
  (Win+L, Win+E, Win+D, Win+Shift+S, Win+V, Win+., Win+1…9, Ctrl+Alt+Del,
  Ctrl+Shift+Esc, Alt+Tab, Alt+F4, …) are reported with kind `"system"`.
  The hotkey itself is registered in the app (global-hotkey → `RegisterHotKey`).
* **Shell** (`shell.rs`): `open`/`open_url` use `ShellExecuteW`, `reveal` uses
  `SHOpenFolderAndSelectItems` (falls back to opening the folder),
  `open_installer` runs the verified setup `.exe` with `ShellExecuteW`.
* **Notifications**: toasts through notify-rust, with "Open" and "Show in
  folder" buttons. Once the installer has registered the AppUserModelID,
  toasts are sent under it (name "Nutshell", our icon); before that
  (development builds) notify-rust's default ID is used.

## Conversion engine (nutshell-core)

* **External tools** are run with `CREATE_NO_WINDOW` (no console flashes) inside
  a Job Object with `KILL_ON_JOB_CLOSE`. The process is created suspended,
  put in the job, then resumed, so even its first child can't escape;
  cancelling, timing out or finishing kills the whole tree (LibreOffice's
  `soffice.bin`, etc.). Arguments are still passed as a vector — never through
  `cmd.exe`.
* **Tool discovery** (`tools::locate`): `PATH` first, then the usual install
  locations, because the LibreOffice installer never adds itself to `PATH`
  and winget's `PATH` change only reaches processes started afterwards:
  `%ProgramFiles%\LibreOffice\program` (also `(x86)` and per-user
  `%LOCALAPPDATA%\Programs\LibreOffice`), `%LOCALAPPDATA%\Microsoft\WinGet\Links`,
  winget's portable package folders (`…\WinGet\Packages\oschwartz10612.Poppler_*\poppler-*\Library\bin`),
  `%ProgramFiles%\ffmpeg\bin`, `%ProgramFiles%\poppler\{Library\,}bin`,
  Chocolatey (`%ProgramData%\chocolatey\bin`) and Scoop (`%USERPROFILE%\scoop\shims`).
  LibreOffice is run as `soffice.com` (its console launcher, which waits for
  the conversion) when present.
* **Install suggestions** use winget: `winget install --id TheDocumentFoundation.LibreOffice -e`,
  `winget install --id oschwartz10612.Poppler -e`, `winget install --id Gyan.FFmpeg -e`
  (all three ids exist in the winget-pkgs repository).
* The LibreOffice profile URL is `file:///C:/Users/…` (percent-encoded;
  verbatim `\\?\` and UNC paths handled); `SAL_USE_VCLPLUGIN` is only set on Unix.
* The Windows Poppler builds (winget/conda) lack `pdftohtml -dataurls`; PDF → HTML
  then lets pdftohtml write image files and embeds them as data: URLs itself, so
  the output is still one self-contained `.html`.
* Moving results across drives falls back to copy + rename
  (`ERROR_NOT_SAME_DEVICE`), like `EXDEV` on Linux.

## Updates

`updater::platform_key()` is `windows-x86_64-nsis` (what `scripts/release.sh`
puts in `latest.json`). `install_method()` is `Installer` when an uninstall
entry (HKCU, or HKLM for a machine-wide install) has an `InstallLocation`
equal to the folder the running exe is in; otherwise `Dev`. Downloads are
verified exactly as on Linux (HTTPS only, SHA-256, minisign signature against
the compiled-in key) and saved as `Nutshell-<version>-x64-setup.exe`;
`desktop::open_installer()` then launches it. **The app must quit right after
that**: a running `nutshell.exe` can't be replaced. The installer waits up to
10 s for it to exit, then asks the user to quit it (a silent install gives up
with exit code 2 instead).

## Installer

```sh
scripts/build-windows.sh                  # cross-build nutshell.exe, then makensis
scripts/build-windows.sh --exe path.exe   # package an existing build
# -> release/Nutshell-<version>-x64-setup.exe   (NUTSHELL_OUT_DIR to change)
```

Needs `rustup target add x86_64-pc-windows-gnu`, mingw-w64 and NSIS. The C
dependencies (bundled SQLite, libwebp) build with mingw-w64's gcc without
extra settings.

* Per-user, no UAC: `%LOCALAPPDATA%\Programs\Nutshell`, Start-menu shortcut,
  uninstaller registered in "Installed apps".
* Options (checkboxes, both on by default): "Add “Convert with Nutshell…” to
  the File Explorer menu" and "Start Nutshell when I sign in" (the global
  shortcut only works while Nutshell runs). Unticking one on a re-run removes it.
* Silent: `setup.exe /S`. When updating, the current choices are kept (read
  from the registry), so a silent update never re-enables something the user
  turned off. Overrides: `/CONTEXTMENU=0|1`, `/AUTOSTART=0|1`; `/RUN` starts
  Nutshell after a silent install; `/D=<dir>` picks the folder.
* Uninstall removes the program, shortcut and every key above, and keeps
  settings and history unless "Also remove my settings and conversion
  history" is ticked (silently: `uninstall.exe /S /PURGE`).

## What has been verified, and how

Verified on Linux with Wine 11 (`CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine`):

* `cargo build`/`cargo clippy --all-targets` for `x86_64-pc-windows-gnu`: no warnings.
  The GUI crate (`-p nutshell --release`) cross-compiles too, and the result
  runs (`nutshell.exe --version`) under Wine.
* All nutshell-core and nutshell-platform unit tests pass under Wine, including
  the named-pipe single-instance test, registry round-trips (context menu,
  autostart with a Task Manager "disabled" mark) in a scratch key, Explorer
  query safety (no Explorer windows under Wine: returns promptly, no panic),
  Job Object cancellation killing a grandchild process (`cmd` → `ping`),
  timeouts, CRLF output streaming, and filenames with `&`, `%`, `^` never
  reaching a shell.
* Conversion integration tests under Wine: all 52 built-in routes pass. With
  the Windows Poppler 24.08 build unpacked where winget puts it (and found
  there by `tools::locate`), all 13 Poppler routes and the multi-page/combine
  tests pass as well (65/65 routes). Routes needing LibreOffice or FFmpeg were
  skipped (not installed in the Wine prefix).
* Installer in a fresh Wine prefix: silent install creates the files, the
  shortcut and every registry value above (the "…" is stored as U+2026); the
  app's own code, run as the installed exe, reads them back as identical
  (`integration_status` = user/active, `autostart::is_enabled`, `install_method`
  = `Installer`); option flags and choice-preserving silent updates; a running
  `nutshell.exe` blocks a silent update (exit code 2, file untouched); silent
  uninstall removes everything but user data, `/PURGE` removes that too.
* `open_installer` launches an `.exe` via `ShellExecuteW` and rejects non-`.exe`
  or missing files.

Needs a real Windows 10/11 machine (Wine has no Explorer shell windows,
taskbar or toast platform):

* Explorer selection: foreground window and tab matching on Windows 11,
  desktop selection, z-order fallback, folders/virtual items being skipped.
* The context-menu entry in Explorer (classic menu on Windows 11), launching
  one process per selected file and the app's aggregation of them.
* Toasts: shown under the registered AppUserModelID with our name/icon, and
  the "Open"/"Show in folder" buttons opening the file/folder.
* The global hotkey (global-hotkey/`RegisterHotKey`) and conflicts it reports.
* `reveal` selecting the file in Explorer; `open`/`open_url` with real file
  associations and browsers.
* LibreOffice and FFmpeg conversions with the real Windows builds (including
  `soffice.com` waiting for the conversion and the job killing `soffice.bin`
  on cancel).
* Start at login actually starting `nutshell.exe --background`, and Task
  Manager's enable/disable toggle matching the setting.
* Installer UI pages, SmartScreen (the installer and exe are unsigned; signing
  with an Authenticode certificate is not set up), and an update started from
  the app while it is running in the tray.
