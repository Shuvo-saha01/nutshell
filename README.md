# Nutshell

**Convert files with a keyboard shortcut.** Select files in your file manager,
press <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>, pick a format — done.
Nutshell converts documents, images, spreadsheets, presentations, audio and
video **locally**: your files never leave your computer.

Nutshell is a native Rust application with a [Slint](https://slint.dev) UI.
It runs on Linux (GNOME first, other desktops supported) and Windows.

- [Screenshots](#screenshots)
- [Features](#features)
- [Supported conversions](#supported-conversions)
- [Install](#install) · [Uninstall](#uninstall)
- [Using Nutshell](#using-nutshell) · [Shortcuts](#configuring-the-shortcut)
- [Dependencies](#dependencies) · [GNOME Files integration](#gnome-files-nautilus-integration)
- [Wayland, X11 and desktop support](#wayland-x11-and-desktop-support)
- [Windows](#windows) · [Troubleshooting](#troubleshooting) · [Privacy and security](#privacy-and-security)
- [Development](#development) · [Project structure](#project-structure) · [Contributing](#contributing) · [License](#license)

## Screenshots

<!-- TODO: add screenshots before the 1.0.0 announcement:
     docs/screenshots/convert.png  – the format picker after pressing the shortcut
     docs/screenshots/settings.png – Settings → Shortcut
     docs/screenshots/deps.png     – Settings → Dependencies -->

_Screenshots coming soon._

## Features

- **One shortcut for everything** — converts the files selected in GNOME Files
  (Nautilus); elsewhere it opens a file picker. Also available as
  _Convert with Nutshell…_ in the Files context menu and as an _Open With_
  application for every supported type.
- **A small menu around the file** — up to three formats appear as cards
  around the selected file (the last one you chose for that type first); every
  other format is under _More formats_, which you can also search by typing.
  Arrow keys, <kbd>1</kbd>–<kbd>3</kbd>, <kbd>Enter</kbd> and <kbd>Esc</kbd>
  work throughout.
- **216 conversion routes** between 35 formats (table below).
- **Batch conversion** of many files at once; several images can be combined
  into one PDF.
- **Options where they matter** — page range and resolution when rendering
  PDF/slides to images, JPG/WebP quality, page size and layout for
  image → PDF, worksheet choice for spreadsheet → CSV.
- **Honest about quality** — known limitations (e.g. "PDF → DOCX may not keep
  complex layouts") are shown under the focused card, and in the options,
  before you convert.
- **Content-based detection** — a mislabelled file is converted as what it
  really is; damaged files fail with a clear message instead of garbage output.
- **Never overwrites** — output goes next to the original (or a folder you
  choose) with a non-colliding name unless you say otherwise.
- **History** of recent conversions (local SQLite, can be disabled or cleared).
- **Dependencies page** showing which external tools are installed and the
  exact command to install the missing ones.
- **Start on login** (optional) so the shortcut responds instantly; tray icon.
- **Signed updates** — see [Privacy and security](#privacy-and-security).

## Supported conversions

Generated from the conversion registry with
`cargo run -q -p nutshell-core --example support_matrix`. "built-in" means
Nutshell does it itself with no external program.

| From | To | Done by |
|---|---|---|
| **PDF** (document) | DOCX, ODT · TXT, HTML, PNG, JPG, WebP, TIFF | LibreOffice (DOCX, ODT); Poppler utilities (TXT, HTML, PNG, JPG, WebP, TIFF) |
| **DOCX** (document) | PDF, DOC, ODT, RTF, TXT, HTML, EPUB | LibreOffice |
| **DOC** (document) | PDF, DOCX, ODT, RTF, TXT, HTML, EPUB | LibreOffice |
| **ODT** (document) | PDF, DOCX, DOC, RTF, TXT, HTML, EPUB | LibreOffice |
| **RTF** (document) | PDF, DOCX, DOC, ODT, TXT, HTML, EPUB | LibreOffice |
| **TXT** (document) | PDF, DOCX, DOC, ODT, RTF, HTML, EPUB | LibreOffice |
| **HTML** (document) | PDF, DOCX, DOC, ODT, RTF, TXT, EPUB | LibreOffice |
| **Markdown** (document) | HTML · PDF, DOCX, ODT | built-in (HTML); LibreOffice (PDF, DOCX, ODT) |
| **PNG** (image) | JPG, WebP, BMP, TIFF, GIF, ICO, PDF | built-in |
| **JPG** (image) | PNG, WebP, BMP, TIFF, GIF, ICO, PDF | built-in |
| **WebP** (image) | PNG, JPG, BMP, TIFF, GIF, ICO, PDF | built-in |
| **BMP** (image) | PNG, JPG, WebP, TIFF, GIF, ICO, PDF | built-in |
| **TIFF** (image) | PNG, JPG, WebP, BMP, GIF, ICO, PDF | built-in |
| **GIF** (image) | PNG, JPG, WebP, BMP, TIFF, ICO, PDF · MP4, WebM | built-in (PNG, JPG, WebP, BMP, TIFF, ICO, PDF); FFmpeg (MP4, WebM) |
| **ICO** (image) | PNG, JPG, WebP, BMP, TIFF, GIF, PDF | built-in |
| **SVG** (image) | PNG, JPG, WebP, BMP, TIFF · PDF | built-in (PNG, JPG, WebP, BMP, TIFF); LibreOffice (PDF) |
| **XLSX** (spreadsheet) | XLS, ODS, PDF, HTML · CSV | LibreOffice (XLS, ODS, PDF, HTML); built-in (CSV) |
| **XLS** (spreadsheet) | XLSX, ODS, PDF, HTML · CSV | LibreOffice (XLSX, ODS, PDF, HTML); built-in (CSV) |
| **ODS** (spreadsheet) | XLSX, XLS, PDF, HTML · CSV | LibreOffice (XLSX, XLS, PDF, HTML); built-in (CSV) |
| **CSV** (spreadsheet) | XLSX · XLS, ODS, PDF, HTML | built-in (XLSX); LibreOffice (XLS, ODS, PDF, HTML) |
| **PPTX** (presentation) | PDF, PPT, ODP · PNG, JPG | LibreOffice (PDF, PPT, ODP); LibreOffice + Poppler utilities (PNG, JPG) |
| **PPT** (presentation) | PDF, PPTX, ODP · PNG, JPG | LibreOffice (PDF, PPTX, ODP); LibreOffice + Poppler utilities (PNG, JPG) |
| **ODP** (presentation) | PDF, PPTX, PPT · PNG, JPG | LibreOffice (PDF, PPTX, PPT); LibreOffice + Poppler utilities (PNG, JPG) |
| **MP4** (video) | WebM, MKV, MOV, AVI, GIF, MP3, WAV, M4A | FFmpeg |
| **WebM** (video) | MP4, MKV, MOV, AVI, GIF, MP3, WAV, M4A | FFmpeg |
| **MKV** (video) | MP4, WebM, MOV, AVI, GIF, MP3, WAV, M4A | FFmpeg |
| **MOV** (video) | MP4, WebM, MKV, AVI, GIF, MP3, WAV, M4A | FFmpeg |
| **AVI** (video) | MP4, WebM, MKV, MOV, GIF, MP3, WAV, M4A | FFmpeg |
| **MP3** (audio) | WAV, FLAC, OGG, Opus, M4A | FFmpeg |
| **WAV** (audio) | MP3, FLAC, OGG, Opus, M4A | FFmpeg |
| **FLAC** (audio) | MP3, WAV, OGG, Opus, M4A | FFmpeg |
| **OGG** (audio) | MP3, WAV, FLAC, Opus, M4A | FFmpeg |
| **Opus** (audio) | MP3, WAV, FLAC, OGG, M4A | FFmpeg |
| **M4A** (audio) | MP3, WAV, FLAC, OGG, Opus | FFmpeg |

Output only: EPUB.

216 conversion routes in total.

Every route is exercised by the integration tests in
`crates/nutshell-core/tests/conversions.rs`, which validate the output with
independent tools.

## Install

Nutshell needs a 64-bit (x86_64) system. The Linux package is built on
Ubuntu 22.04, so it runs on **Ubuntu 22.04+, Debian 12+, Linux Mint 21+,
Pop!_OS 22.04+, Zorin OS 17+** and other derivatives.

### Ubuntu / Debian: .deb package

Download `nutshell_<version>_amd64.deb` from the
[latest release](https://github.com/raunaksahahere/nutshell/releases/latest), then:

```sh
sudo apt install ./nutshell_*_amd64.deb
```

`apt` pulls in the required libraries and `poppler-utils`, and by default
also the _recommended_ packages: LibreOffice (Writer, Calc, Impress, Draw),
FFmpeg and `python3-nautilus` (GNOME Files integration). Add
`--no-install-recommends` for a minimal install; Nutshell then offers only the
conversions it can do and tells you what to install for the rest.

Optionally check the download first (`SHA256SUMS` and the `.minisig`
signatures are attached to every release):

```sh
sha256sum -c --ignore-missing SHA256SUMS
minisign -Vm nutshell_*_amd64.deb -P "$(cat keys/nutshell-release.pub)"   # key is in this repository
```

A .deb installed this way checks for new versions and, when you accept,
downloads the new package, verifies its checksum and signature, and hands it
to GNOME Software (or `pkexec apt-get`) to install.

### Ubuntu / Debian: APT repository (automatic updates)

Installing from the repository lets **Software Updater / `apt upgrade`**
deliver new versions like any other package:

```sh
sudo install -d -m 0755 /usr/share/keyrings
curl -fsSL https://raunaksahahere.github.io/nutshell/nutshell-archive-keyring.gpg \
  | sudo tee /usr/share/keyrings/nutshell-archive-keyring.gpg >/dev/null
sudo curl -fsSL -o /etc/apt/sources.list.d/nutshell.sources \
  https://raunaksahahere.github.io/nutshell/nutshell.sources
sudo apt update
sudo apt install nutshell
```

`nutshell.sources` contains:

```
Types: deb
URIs: https://raunaksahahere.github.io/nutshell
Suites: stable
Components: main
Signed-By: /usr/share/keyrings/nutshell-archive-keyring.gpg
```

The repository key only signs the Nutshell repository (it is referenced with
`Signed-By`, not added to the global trusted keys). With the repository set
up, Nutshell's own update check only _notifies_ you; installation is left to
the system package manager.

### From source

```sh
# Build dependencies (Ubuntu/Debian)
sudo apt install build-essential pkg-config cmake libfontconfig1-dev libfreetype-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev \
  libxcursor-dev libxrandr-dev libxi-dev libegl-dev libgl-dev libglib2.0-dev
# Rust (stable, 1.80 or newer): https://rustup.rs
cargo build --release -p nutshell
./target/release/nutshell
```

When it is not installed from the package, Nutshell installs its GNOME Files
extension per user (from its settings) instead of system-wide. To build the
.deb yourself, see [Building packages](#building-packages).

## Uninstall

Nutshell keeps per-user data in your home directory, which the package
manager never touches. To remove everything:

```sh
nutshell --reset            # as each user who used Nutshell
sudo apt remove nutshell    # or: sudo apt purge nutshell
```

`nutshell --reset` deletes:

| What | Where |
|---|---|
| Settings | `~/.config/nutshell/` |
| Conversion history | `~/.local/share/nutshell/` |
| Caches (work files, downloaded updates, LibreOffice profile) | `~/.cache/nutshell/` |
| Start-on-login entry | `~/.config/autostart/nutshell.desktop` |
| GNOME keyboard shortcut | the `custom-keybindings/nutshell/` entry in `org.gnome.settings-daemon.plugins.media-keys` |
| Per-user Files extension (source installs) | `~/.local/share/nautilus-python/extensions/nutshell.py` |

Your converted files are never touched. If you already uninstalled the
package, remove the paths above by hand; the GNOME shortcut can be removed in
Settings → Keyboard → View and Customise Shortcuts → Custom Shortcuts. To
remove the APT repository too:
`sudo rm /etc/apt/sources.list.d/nutshell.sources /usr/share/keyrings/nutshell-archive-keyring.gpg`.

## Using Nutshell

1. Open **Nutshell** once from the applications menu. The first launch shows
   the settings window, where you can check the shortcut and enable start on
   login.
2. In GNOME Files, select one or more files and press
   <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>.
3. Pick a format (popular ones come first), adjust options if offered, and
   convert. A notification lets you open the result or show it
   in its folder.

Other ways in: right-click → **Convert with Nutshell…** in GNOME Files;
**Open With → Nutshell** in any file manager; or from a terminal:

```text
nutshell                     Open Nutshell (settings window on first launch)
nutshell --invoke            Convert the files selected in the file manager
                             (this is what the global shortcut runs)
nutshell [--files] FILE...   Convert the given files
nutshell --settings [--tab=general|shortcut|conversion|dependencies|history|about]
nutshell --background        Start in the background (used at login)
nutshell --reset             Remove settings, history, caches, login item and shortcut
nutshell --version | --help
```

Only one Nutshell runs per session; further invocations are forwarded to it.

### Configuring the shortcut

Open **Settings → Shortcut**, click the shortcut field and press the new
combination. Nutshell warns about combinations already used by the desktop
(which would never reach Nutshell) and about ones that override common
application shortcuts such as <kbd>Ctrl</kbd>+<kbd>C</kbd>. How the shortcut
is registered depends on the desktop — see the next sections.

## Dependencies

Images, SVG, CSV/XLSX and Markdown → HTML work with no extra software. Other
conversions use well-known open-source tools, found on `PATH`:

| Tool | Debian/Ubuntu packages | Used for |
|---|---|---|
| Poppler | `poppler-utils` (required by the package) | PDF → images, text, HTML; slides → images |
| LibreOffice | `libreoffice-writer libreoffice-calc libreoffice-impress libreoffice-draw` | Word/ODF/RTF documents, XLS/ODS, presentations, PDF → DOCX/ODT, SVG → PDF |
| FFmpeg | `ffmpeg` | all audio and video, GIF ↔ video |
| python3-nautilus | `python3-nautilus` | GNOME Files integration |

Settings → Dependencies shows what is installed and the install command for
your distribution (apt, dnf or pacman). Nutshell runs LibreOffice with its own
private profile, so an open LibreOffice window doesn't interfere.

## GNOME Files (Nautilus) integration

There is no desktop-wide API for "the files currently selected", so Nutshell
ships a small [nautilus-python](https://gitlab.gnome.org/GNOME/nautilus-python)
extension (`/usr/share/nautilus-python/extensions/nutshell.py`, needs
`python3-nautilus`):

- Nautilus calls the extension whenever the selection changes. The extension
  writes the selected paths, the folder being viewed and whether a Files window
  has focus to `$XDG_RUNTIME_DIR/nutshell/nautilus-selection.json` — a private
  (0700), in-memory directory cleared at logout. It contains only file paths.
- When the shortcut runs `nutshell --invoke`, Nutshell reads that file. If a
  Files window was focused, it converts that selection; if not, it offers the
  last selection as a suggestion rather than acting on it; stale state from a
  Files process that has exited is ignored.
- It also adds **Convert with Nutshell…** to the context menu of files.

After installing, restart Files once: `nautilus -q`. Nutshell's settings show
whether the integration is installed and active.

## Wayland, X11 and desktop support

| Desktop / session | Global shortcut | Uses the Files selection |
|---|---|---|
| **GNOME** (Ubuntu, Fedora, Zorin, Pop!_OS 22.04…) — Wayland and X11 | Registered automatically as a GNOME custom keybinding | Yes (Nautilus) |
| **Other desktops on X11** (KDE Plasma X11, Xfce, Cinnamon, MATE…) | Grabbed by the running Nutshell process | No — opens a file picker |
| **Other Wayland compositors** (KDE Plasma Wayland, Sway, Hyprland…) | Bind `nutshell --invoke` yourself (below) | No — opens a file picker |

**GNOME (Wayland and X11).** Wayland does not let applications grab keys,
and GNOME does not implement the `GlobalShortcuts` portal. Nutshell
therefore registers a _custom keybinding_ with gnome-settings-daemon (it
appears in Settings → Keyboard → Custom Shortcuts as "Nutshell — convert
selected files"). The desktop listens for the key on both Wayland and X11 and
runs `nutshell --invoke`, which hands the request to the running Nutshell
(or starts it). Nutshell need not be running for the shortcut to work.

**Where the menu appears.** On X11 and Windows the menu opens around the
mouse pointer — or, for a single file selected on the Windows desktop, around
that file's icon — and is kept inside the usable area of that monitor. Wayland
doesn't let applications position their windows, so there the compositor
places it (GNOME centres it on the current monitor when _Center new windows_
is enabled in GNOME Tweaks or your distribution's settings). GNOME Files doesn't expose where an
icon is drawn, so the menu shows the file's icon and name in its middle.

**Other Wayland compositors.** There is no standard way for an app to
register a global shortcut, so Settings → Shortcut shows the command to bind
manually: `nutshell --invoke`.

- **KDE Plasma:** System Settings → Keyboard → Shortcuts → _Add New_ →
  _Command or Script…_ → command `nutshell --invoke` → assign
  <kbd>Meta</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>.
- **Sway** (`~/.config/sway/config`; note that Sway's default config uses
  <kbd>Mod</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> for _reload_, so pick another key):
  ```
  bindsym $mod+Shift+n exec nutshell --invoke
  ```
- **Hyprland** (`~/.config/hypr/hyprland.conf`):
  ```
  bind = SUPER SHIFT, C, exec, nutshell --invoke
  ```

**Other desktops on X11.** Nutshell grabs the key itself, so it has to be
running: enable _Start on login_ in Settings. If another program
already grabbed the combination, Nutshell reports it and you can choose
another one.

**Selection detection** currently works with GNOME Files only. With other
file managers (Dolphin, Nemo, Thunar, Caja…) the shortcut opens Nutshell with
a file picker; use _Open With → Nutshell_ from the file manager for a
one-step conversion. Bridges for other file managers are welcome — see
`crates/nutshell-platform/src/selection.rs`.

**Window focus and activation tokens.** Desktops prevent applications from
stealing focus. When the shortcut or a launcher starts `nutshell`, the
launching process normally passes an activation token
(`XDG_ACTIVATION_TOKEN` on Wayland, `DESKTOP_STARTUP_ID` on X11). Nutshell
forwards that token to the already-running instance so its window may take
focus. If the launcher provides no token (some custom keybinding tools and
compositors don't), the compositor may refuse to raise the window — GNOME then
shows a "Nutshell is ready" notification and KDE highlights the task-bar entry;
click it to continue.

## Windows

Nutshell also runs on Windows 10 (1809+) and 11 (x64): a per-user installer
(`Nutshell-<version>-x64-setup.exe`, no administrator rights needed), a global
shortcut, selection detection in File Explorer and a _Convert with Nutshell_
context-menu entry. The Windows build is cross-compiled on Linux and has been
tested under Wine. See [docs/windows.md](docs/windows.md)
for installation, dependencies and Windows-specific notes.

## Troubleshooting

Run Nutshell from a terminal to see its log: `RUST_LOG=debug nutshell`.

**The shortcut does nothing (GNOME).**
- Check it is registered:
  `dconf dump /org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/nutshell/`
  and that `gsettings get org.gnome.settings-daemon.plugins.media-keys custom-keybindings`
  lists `.../custom-keybindings/nutshell/`. Re-save the shortcut in Settings → Shortcut if not.
- Another shortcut may use the same keys (Settings → Shortcut shows conflicts).
- Run `nutshell --invoke` in a terminal to see whether Nutshell itself responds.

**The shortcut ignores my selection in Files.** Install `python3-nautilus`,
restart Files with `nautilus -q`, then select the files again. Check that
`$XDG_RUNTIME_DIR/nutshell/nautilus-selection.json` updates when the
selection changes. Make sure a Files window has focus when you press the shortcut.

**"LibreOffice/FFmpeg is not installed".** Install the packages listed in
Settings → Dependencies, then reopen the dialog.

**A document conversion fails or hangs.** You can cancel a running
conversion; external tools are stopped (with every helper process they
started) after a timeout. Very large or damaged documents may not
convert; try opening and re-saving the file in LibreOffice.

**The window is blank, flickers or doesn't open** (old GPUs, VMs, remote
sessions): force the software renderer with
`SLINT_BACKEND=winit-software nutshell`.

**The window opens behind other windows / doesn't get focus.** See
[activation tokens](#wayland-x11-and-desktop-support) above.

**Reset everything:** `nutshell --reset`.

Still stuck? [Open an issue](https://github.com/raunaksahahere/nutshell/issues)
with your distribution, desktop, session type (`echo $XDG_SESSION_TYPE`) and
the log.

## Privacy and security

- **Files never leave your computer.** All conversions run locally, with
  Nutshell's own code or the local tools listed above. Nothing is uploaded.
- **The only network access is the update check** (can be turned off in
  Settings): Nutshell downloads
  `https://github.com/raunaksahahere/nutshell/releases/latest/download/latest.json`
  and, if you accept an update, the new package. No identifiers, telemetry or
  file information are sent; the request carries only a `Nutshell/<version>`
  user agent.
- **Updates are verified** before anything is installed: the package's
  SHA-256 must match the manifest _and_ its minisign (Ed25519) signature must
  verify against the release public key compiled into Nutshell
  (`keys/nutshell-release.pub`). Only HTTPS URLs are accepted. The verified
  package is handed to the system installer, which asks for your password.
- **APT repository** metadata is signed with a separate GPG key that is
  scoped to the Nutshell repository via `Signed-By`.
- The package changes no system configuration; per-user settings are created
  only when you use Nutshell (see [Uninstall](#uninstall)).

Report security issues privately via
[GitHub security advisories](https://github.com/raunaksahahere/nutshell/security/advisories/new).

## Development

```sh
cargo build -p nutshell                     # debug build
cargo run -p nutshell -- --settings         # run it
cargo test --workspace                      # unit + integration tests
```

Tests:

- `crates/nutshell-core/tests/conversions.rs` converts a fixture of **every
  supported input format** along **every registered route** and validates the
  output with independent tools. Routes whose external tool is missing are
  skipped with a note; set `NUTSHELL_REQUIRE_ALL_TOOLS=1` (CI) to fail instead.
  Install `libreoffice poppler-utils ffmpeg` to run everything.
- `crates/nutshell-core/tests/updater.rs` runs the update check, download and
  signature verification against a local HTTP server with throwaway keys.
- Fixtures live in `tests/fixtures/`; regenerate them with
  `scripts/make-fixtures.sh` (needs LibreOffice, FFmpeg and ImageMagick).
- `cargo run -q -p nutshell-core --example support_matrix` prints the
  conversion table above.

### Building packages

Release packages are built in an Ubuntu 22.04 container so the binary works on
every supported distribution:

```sh
docker build -t nutshell-build -f docker/build.Dockerfile docker
#   add --build-arg UBUNTU_MIRROR=http://mirrors.edge.kernel.org/ubuntu if the default mirror is slow
packaging/linux/build-deb.sh          # -> release/nutshell_<version>_amd64.deb (+ lintian report)
packaging/linux/test-deb.sh           # clean install/remove/purge test in ubuntu:24.04 and 22.04
packaging/linux/test-apt-repo.sh      # signed APT repo + apt install, with a throwaway key
```

`scripts/docker-run.sh <command>` runs any command in that container.
Releasing (signing, `latest.json`, APT repository) is described in
[docs/releasing.md](docs/releasing.md).

## Project structure

```text
crates/
  nutshell-core/        conversion engine, format registry and detection,
                        history (SQLite), settings, updater — no GUI/OS code
  nutshell-platform/    desktop integration: shortcuts (GNOME keybinding,
                        in-process grab), file-manager selection (Nautilus,
                        Explorer), autostart, notifications, single instance
  nutshell/             the Slint application (binary: nutshell)
integrations/
  linux/                desktop entry, AppStream metainfo, Nautilus extension,
                        Debian maintainer scripts
  windows/              Windows integration resources
packaging/linux/        build-deb.sh, test-deb.sh, test-apt-repo.sh, man page
scripts/                release.sh, apt-repo.sh, docker-run.sh, make-fixtures.sh
tools/release-sign/     minisign signing tool for release artifacts
keys/                   release public key (the secret key is never in the repo)
docker/                 reproducible build container
tests/fixtures/         sample files for the conversion tests
assets/                 icons
docs/                   releasing, Windows notes
```

## Contributing

Bug reports, conversion edge cases and pull requests are welcome.

- Run `cargo fmt`, `cargo clippy --workspace` and `cargo test --workspace`
  before opening a PR.
- A new conversion route must come with a fixture and be covered by
  `tests/conversions.rs`; add it to `registry.rs` only once it is
  implemented, and note known limitations in the route's `note`.
- Keep OS-specific code in `nutshell-platform`; `nutshell-core` stays
  platform-independent.
- Update `CHANGELOG.md` under an "Unreleased" heading.

## License

[MIT](LICENSE) © 2026 Nutshell contributors. Nutshell uses third-party Rust
crates under their own licenses (listed in
`/usr/share/doc/nutshell/third-party-crates.txt` in the package) and runs
LibreOffice, Poppler and FFmpeg as separate programs.
