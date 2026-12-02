# Changelog

All notable changes to Nutshell are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [1.2.0] - 2026-12-02

### Changed
- The shortcut menu is now a ring of four translucent segments around the
  file — the formats on top, left and right, "More formats" below — so the
  desktop shows through.

## [1.1.0] - 2026-12-02

### Changed
- The shortcut now opens a small menu around the selected file instead of a
  full-screen panel: up to three format cards (last used and popular formats
  first) with the rest under "More formats", which can be searched by typing.
  Arrow keys, 1–3, Enter and Esc work throughout. Routes with options, or
  that would replace existing files, show a compact options panel; others
  convert straight away. Known limitations are shown under the focused card.
- On X11 and Windows the menu opens at the pointer — or around the icon of a
  single file selected on the Windows desktop — and stays inside the usable
  area of that monitor. On Wayland the compositor places it.
- The middle of the menu shows the file manager's icon for the file type.
- New app icon (window, tray, launcher, Windows executable and installer).
- Quieter white-and-red look throughout: white surfaces, fine warm-grey
  borders, one deep red accent for primary actions, selection and focus.

### Performance
- Opening the popup is faster (first frame ≈390 ms vs ≈630 ms on the test
  machine) and uses less memory while shown; idle memory is unchanged.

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

[1.2.0]: https://github.com/raunaksahahere/nutshell/releases/tag/v1.2.0
[1.1.0]: https://github.com/raunaksahahere/nutshell/releases/tag/v1.1.0
[1.0.0]: https://github.com/raunaksahahere/nutshell/releases/tag/v1.0.0
