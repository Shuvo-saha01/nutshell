<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.png">
    <img src="docs/assets/logo.png" alt="Nutshell logo" width="220">
  </picture>
</p>

<p align="center">
  <img src="docs/assets/banner.svg" alt="Nutshell: convert files with a keyboard shortcut. Select a file, press Super+Shift+C, and a small ring of formats opens around it." width="100%">
</p>

<p align="center">
  <a href="https://github.com/raunaksahahere/nutshell/actions/workflows/ci.yml"><img src="https://github.com/raunaksahahere/nutshell/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="https://github.com/raunaksahahere/nutshell/releases/latest"><img src="https://img.shields.io/github/v/release/raunaksahahere/nutshell?color=6b3a1e&label=release" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Rust-1.95%2B-b7410e?logo=rust&logoColor=white" alt="Rust 1.95 or newer">
  <img src="https://img.shields.io/badge/UI-Slint%201.19-2379f4" alt="Slint 1.19">
  <img src="https://img.shields.io/badge/installers-Linux%20%7C%20Windows%20%7C%20macOS-475569" alt="Installers for Linux, Windows and macOS">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache-2.0"></a>
  <img src="https://img.shields.io/badge/files-stay%20local-2f6e47" alt="Files stay on your computer">
</p>

<p align="center">
  <a href="#install"><b>Install</b></a> ·
  <a href="#what-it-does"><b>What it does</b></a> ·
  <a href="#supported-conversions"><b>Conversions</b></a> ·
  <a href="#how-it-works"><b>How it works</b></a> ·
  <a href="#privacy-and-security"><b>Privacy</b></a> ·
  <a href="#limitations"><b>Limitations</b></a> ·
  <a href="#documentation"><b>Documentation</b></a>
</p>

---

**Select a file, press a shortcut, pick a format. Done.**

Converting a file usually means opening an app or uploading it to a website
you don't know. **Nutshell** does it from the file manager: select one or more
files, press <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>, and a small ring
of formats opens around the file. Pick one and the result appears next to the
original. Documents, images, spreadsheets, presentations, audio and video are
converted **on your computer**, by Nutshell itself or by LibreOffice, Poppler
and FFmpeg. Nothing is uploaded.

* A native Rust application with a [Slint](https://slint.dev) UI: no web view,
  no background service, about 40 MB of memory when idle.
* Status: **v2.3.1**. Linux (GNOME first, other desktops supported) and
  Windows are complete; macOS is new and has no global shortcut yet. See
  [limitations](#limitations).

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/ring.png" width="300" alt="The ring of formats around a PDF over a blue desktop"><br><sub>The ring: three formats and <i>More formats</i></sub></td>
    <td align="center"><img src="docs/screenshots/more-formats.png" width="210" alt="The More formats list, searchable by typing"><br><sub>Type to search every other format</sub></td>
    <td align="center"><img src="docs/screenshots/ring-dark.png" width="300" alt="The ring in the dark theme"><br><sub>Translucent, light and dark</sub></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><img src="docs/screenshots/options.png" width="380" alt="Options for PDF to JPG: pages, resolution and quality"><br><sub>Options only where they matter</sub></td>
    <td align="center"><img src="docs/screenshots/done.png" width="300" alt="Conversion finished, with Open and Show in Folder"><br><sub>Open the result or show it in its folder</sub></td>
  </tr>
</table>

```mermaid
flowchart LR
  A(["Select files in<br/>your file manager"]) --> B["Super+Shift+C"] --> C["ring of formats<br/>around the file"] --> D{"options<br/>needed?"}
  D -- no --> F
  D -- yes --> E["pages, quality,<br/>layout…"] --> F["convert locally<br/>built-in · LibreOffice<br/>Poppler · FFmpeg"]:::good --> G(["result next to<br/>the original"]):::good
  classDef good fill:#fde8e6,stroke:#a9231b,color:#5c1410
```

## What it does

| | Feature | What it means |
|:-:|---|---|
| ⌨️ | **One shortcut for everything** | Converts the files selected in GNOME Files or Windows File Explorer. Also _Convert with Nutshell…_ in the context menu and _Open With → Nutshell_. |
| 🎯 | **A small menu around the file** | Up to three formats around the file, the one you chose last for that type first; every other format under _More formats_, searchable by typing. Arrow keys, <kbd>1</kbd>–<kbd>3</kbd>, <kbd>Enter</kbd> and <kbd>Esc</kbd> work throughout. |
| 🔁 | **239 conversion routes** | Between 37 formats including iPhone HEIC photos and AVIF, in batches; several images can become one PDF ([table](#supported-conversions)). |
| 🗜️ | **Smaller files and PDF tools** | Compress images, PDFs and videos, resize images, and merge, split, extract or rotate PDF pages. The ring's right segment opens a list of sizes; one click starts. Or type the largest file size you want. |
| 🎛️ | **Options where they matter** | Page range and resolution for PDF and slides → images, JPG/WebP quality, page size and layout for images → PDF, worksheet for spreadsheet → CSV. |
| 🧭 | **Honest about quality** | Known limitations ("PDF → DOCX may not keep complex layouts") are shown under the focused format before you convert. |
| 🔍 | **Content-based detection** | A mislabelled file is converted as what it really is; a damaged one fails with a clear message instead of garbage. |
| 🛟 | **Never overwrites** | Output goes next to the original (or a folder you choose) under a name that doesn't collide, unless you say otherwise. |
| 🔒 | **Local and private** | No uploads, no telemetry. The only network request is the update check, which you can turn off. |
| ✅ | **Signed updates** | Updates are installed only if their SHA-256 and Ed25519 (minisign) signature match the key compiled into the app. |
| 🪶 | **Lightweight** | Native code, no web view. Starts in the background at login so the shortcut answers instantly; idles at about 40 MB and 0 % CPU. |

## Install

| your system | file | install |
|---|---|---|
| Ubuntu 22.04+, Debian 12+, Mint 21+, Pop!_OS, Zorin OS 17+ (x64) | `nutshell_<version>_amd64.deb` | `sudo apt install ./nutshell_*_amd64.deb` |
| Windows 10 (1809+) / 11 (x64) | `Nutshell-<version>-x64-setup.exe` | double-click; per-user, no administrator rights |
| macOS 11+ (Apple silicon and Intel) | `Nutshell-<version>-macos-universal.dmg` | open it and drag **Nutshell** to **Applications** |

Download them from the [latest release](https://github.com/raunaksahahere/nutshell/releases/latest).
`apt` also installs LibreOffice, FFmpeg, Ghostscript, libheif's tools and the
GNOME Files integration as recommended packages (`--no-install-recommends` for a minimal install).
Open **Nutshell** once from the applications menu, then select files in Files
and press <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>.

The Windows installer and the macOS app aren't code-signed yet, so Windows
SmartScreen and macOS Gatekeeper ask for confirmation the first time. The
[install guide](docs/install.md) has the steps, how to verify downloads,
building from source and how to uninstall.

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
| **PNG** (image) | JPG, WebP, BMP, TIFF, GIF, ICO, PDF, AVIF | built-in |
| **JPG** (image) | PNG, WebP, BMP, TIFF, GIF, ICO, PDF, AVIF | built-in |
| **WebP** (image) | PNG, JPG, BMP, TIFF, GIF, ICO, PDF, AVIF | built-in |
| **BMP** (image) | PNG, JPG, WebP, TIFF, GIF, ICO, PDF, AVIF | built-in |
| **TIFF** (image) | PNG, JPG, WebP, BMP, GIF, ICO, PDF, AVIF | built-in |
| **GIF** (image) | PNG, JPG, WebP, BMP, TIFF, ICO, PDF, AVIF · MP4, WebM | built-in (PNG, JPG, WebP, BMP, TIFF, ICO, PDF, AVIF); FFmpeg (MP4, WebM) |
| **ICO** (image) | PNG, JPG, WebP, BMP, TIFF, GIF, PDF, AVIF | built-in |
| **SVG** (image) | PNG, JPG, WebP, BMP, TIFF, AVIF · PDF | built-in (PNG, JPG, WebP, BMP, TIFF, AVIF); LibreOffice (PDF) |
| **HEIC** (image) | JPG, PNG, WebP, AVIF, TIFF, BMP, GIF, PDF | HEIF/AVIF decoder |
| **AVIF** (image) | JPG, PNG, WebP, TIFF, BMP, GIF, PDF | HEIF/AVIF decoder |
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

| Tool | For | Done by |
|---|---|---|
| **Compress** | JPG, WebP, PNG · PDF · MP4, WebM, MKV, MOV, AVI | built-in; Ghostscript; FFmpeg |
| **Resize** | PNG, JPG, WebP, BMP, TIFF | built-in |
| **Rotate** | PDF | built-in |
| **Merge** | PDF | built-in |
| **Split** | PDF | built-in |
| **Extract** | PDF | built-in |

Output only: EPUB.

239 conversion routes and 18 tool routes in total.

Tools keep the format: Compress and Resize write `name-compressed.pdf` or
`name-resized.jpg`, Split writes one PDF per page into a folder, and Merge
needs two or more PDFs. Compress takes a strength or a _Max size_: the result
is at most that big, or nothing is written.

Every route is exercised by the integration tests in
`crates/nutshell-core/tests/conversions.rs`, which validate the output with
independent tools.

## How it works

1. **The shortcut.** On GNOME, Nutshell registers a custom keybinding, so the
   desktop runs `nutshell --invoke` even on Wayland; on Windows and other X11
   desktops Nutshell registers the key itself. The command hands the request to
   the running Nutshell (or starts it).
2. **The selection.** A small GNOME Files extension records the selected files
   in a private, in-memory file (`$XDG_RUNTIME_DIR/nutshell/`); on Windows
   Nutshell asks File Explorer. No desktop offers a standard way to read the
   selection, so other file managers get a file picker.
3. **The ring.** A small frameless window opens around the pointer (X11,
   Windows) or where the compositor puts it (Wayland), with the file type's
   icon in the middle. It is created when needed and released when dismissed.
4. **The conversion.** Images, SVG, CSV/XLSX and Markdown are converted by
   Nutshell's own Rust code, as are PDF merge, split, extract and rotate;
   everything else by LibreOffice, Poppler, FFmpeg, Ghostscript or libheif
   as separate processes, with a private LibreOffice profile, a timeout, and
   cancellation that stops every helper process.

[Desktop support](docs/desktop-support.md) covers each desktop, session type
and file manager in detail.

## Privacy and security

* **Files never leave your computer.** All conversions run locally. Nothing is
  uploaded.
* **The only network access is the update check** (Nutshell → About & Updates; it can
  be turned off). Nutshell downloads
  `https://github.com/raunaksahahere/nutshell/releases/latest/download/latest.json`
  and, if you accept an update, the new package. No identifiers, telemetry or
  file information are sent; the request carries only a `Nutshell/<version>`
  user agent.
* **Updates are verified** before anything is installed: the package's SHA-256
  must match the manifest _and_ its minisign (Ed25519) signature must verify
  against the release key compiled into Nutshell
  ([`keys/nutshell-release.pub`](keys/nutshell-release.pub)). Only HTTPS is
  accepted. The verified package is handed to the system installer, which
  asks for your password.
* **History** of recent conversions is a local SQLite file; it can be turned
  off or cleared in Settings.
* **The log file** (`~/.cache/nutshell/nutshell.log` on Linux,
  `%LOCALAPPDATA%\Nutshell\nutshell.log` on Windows) holds recent messages,
  which can include file names; it is kept to a few MB and never sent
  anywhere. _Diagnostic Info_ in Settings → About copies it, with your home
  folder shown as `~`, only when you ask.

Please report vulnerabilities privately; see [SECURITY.md](SECURITY.md).

## Limitations

* **Selection detection** works with GNOME Files and Windows File Explorer.
  In Dolphin and Nemo use _Convert with Nutshell…_ in the right-click menu
  (for Thunar, add it in Settings → Integrations); the shortcut there opens a
  file picker.
* **HEIC** needs a decoder: libheif's `heif-dec` with its HEVC plugin
  (`libheif-plugin-libde265`, in Ubuntu's universe), or ImageMagick built
  with HEIC support. AVIF output is built in, though slow for large images.
* **Menu placement on Wayland** is up to the compositor, and GNOME Files
  doesn't say where an icon is drawn, so the ring can't sit exactly on the
  file's icon there.
* **macOS** has no global shortcut or Finder integration yet; use _Convert
  Files…_ in Nutshell's window.
* **Code signing:** the Windows installer and the macOS app are not signed
  with a publisher certificate. Release files are signed with minisign and
  listed in `SHA256SUMS`.
* **Conversion quality** depends on the tool doing it: PDF → DOCX in
  particular may not keep complex layouts. Nutshell shows these limitations
  before you convert.
* The Linux package is x86_64 only and needs glibc 2.35+ (Ubuntu 22.04).

## Documentation

| | |
|---|---|
| 🚀 [Install guide](docs/install.md) | Linux, Windows and macOS, verifying downloads, building from source, uninstall |
| 🖥️ [Desktop support](docs/desktop-support.md) | GNOME, KDE, Sway, Hyprland, X11 and Wayland; shortcuts, Files integration, menu placement, dependencies |
| 🪟 [Windows](docs/windows.md) | Installer, shortcut, Explorer integration and dependencies on Windows |
| 🧯 [Troubleshooting](docs/troubleshooting.md) | The shortcut does nothing, the selection is ignored, blank windows, resetting |
| 📦 [Releasing](docs/releasing.md) | Version bump, signing, `latest.json`, GitHub release and installers |
| 🛡️ [Security policy](SECURITY.md) | Supported versions and how to report a vulnerability |
| 🧭 [Changelog](CHANGELOG.md) | Release history |

<details>
<summary><b>Development</b></summary>

```sh
cargo build -p nutshell                     # debug build
cargo run -p nutshell -- --settings         # run it
cargo test --workspace                      # unit and integration tests
cargo run -p nutshell --example snapshots -- /tmp/shots   # render every screen to PNG
```

| suite | command |
|---|---|
| lints | `cargo clippy --workspace --all-targets -- -D warnings` |
| every conversion route, validated with independent tools | `cargo test -p nutshell-core --test conversions` (install `libreoffice poppler-utils ffmpeg`; `NUTSHELL_REQUIRE_ALL_TOOLS=1` fails instead of skipping) |
| update check, download and signature verification | `cargo test -p nutshell-core --test updater` |
| the conversion table above | `cargo run -q -p nutshell-core --example support_matrix` |
| Linux package (Ubuntu 22.04 container) | `packaging/linux/build-deb.sh`, then `packaging/linux/test-deb.sh` |
| Windows installer (cross-built on Linux) | `scripts/build-windows.sh` |
| macOS app and disk image (on a Mac) | `scripts/build-macos.sh` |
| signed release | `scripts/release.sh <version>` ([releasing](docs/releasing.md)) |

CI (`.github/workflows/ci.yml`) runs clippy and the tests on every push; the
`installers` workflow builds the Windows installer and the macOS app for every
published release. Contributions are welcome: see
[CONTRIBUTING.md](CONTRIBUTING.md).

```text
crates/
  nutshell-core/        conversion engine, format registry and detection,
                        history (SQLite), settings, updater — no GUI/OS code
  nutshell-platform/    desktop integration: shortcuts, file-manager selection
                        (Nautilus, Explorer), placement, icons, autostart
  nutshell/             the Slint application (binary: nutshell)
integrations/           desktop entry, AppStream metainfo, Nautilus extension
packaging/              .deb build and tests, Windows installer (NSIS)
scripts/                release, installers, icons, fixtures
tools/release-sign/     minisign signing tool for release artifacts
keys/                   release public key (the secret key is never in the repo)
```

</details>

## Author

Made by **raunaksahahere**: [portfolio](https://raunaksahahere.github.io) ·
[GitHub](https://github.com/raunaksahahere).

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). Nutshell runs
LibreOffice, Poppler and FFmpeg as separate programs; they are not
distributed with it.

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" alt="Made with Slint" height="60"></a>
