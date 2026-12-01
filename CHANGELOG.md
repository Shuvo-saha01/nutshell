# Changelog

All notable changes to Nutshell are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [1.0.0] - 2026-12-01

First stable release, rewritten as a native Rust application (Slint UI) — no
web view, no Node.js runtime.

### Added
- Convert the files selected in GNOME Files with one global shortcut
  (default <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>), from the
  "Convert with Nutshell…" context-menu item, or by opening files with Nutshell.
- 216 conversion routes across documents, images, spreadsheets,
  presentations, audio and video. Images, SVG, CSV/XLSX and Markdown are
  converted by Nutshell itself; LibreOffice, Poppler and FFmpeg are used for
  the rest when installed.
- Conversion options where they matter: page ranges and resolution for
  PDF/slide rendering, JPG/WebP quality, page layout for image → PDF,
  worksheet choice for spreadsheet → CSV; combining several images into one PDF.
- Content-based format detection (a mislabelled file is converted by what it
  really is) and clear warnings for lossy conversions.
- Local conversion history and a Dependencies page that shows which tools are
  installed and the command to install the missing ones.
- Shortcut backends per desktop: GNOME custom keybinding (Wayland and X11),
  in-process key grab on other X11 desktops, manual binding of
  `nutshell --invoke` on other Wayland compositors; conflict detection.
- Optional start on login (`--background`) and a tray icon.
- `nutshell --reset` removes all per-user data, the autostart entry and the
  GNOME keybinding.
- Signed updates: the app checks `latest.json` and only installs packages
  whose SHA-256 and minisign signature match the release key compiled into it.
  APT-repository installs are updated by the system package manager.
- Debian/Ubuntu package (`.deb`) and signed APT repository; Windows installer.

[1.0.0]: https://github.com/raunaksahahere/nutshell/releases/tag/v1.0.0
