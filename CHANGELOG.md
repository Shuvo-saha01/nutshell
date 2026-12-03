# Changelog

All notable changes to Nutshell are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [2.3.1] - 2026-12-03

### Added
- **Compress to a target size.** Type the largest size you want in _Max size_
  (KB or MB, 1 MB = 1,000,000 bytes), or choose _Target size…_ in the ring.
  Images keep the highest quality that fits and lose pixels only if they have
  to; PDF pictures are stepped down in resolution; videos are encoded in two
  passes to a matching bit rate. If a file can't get that small, Nutshell says
  how small it got and keeps nothing.

### Fixed
- **Buttons, switches and sliders needed two clicks.** The first click only
  moved keyboard focus to the control; it now activates it. The Tab key still
  moves focus between controls.
- **The Super key couldn't be recorded on GNOME** ([#2](https://github.com/raunaksahahere/nutshell/issues/2)). Shortcuts such as
  Super+K or Super+Shift+K are now recognised. A combination the desktop
  already uses still goes to the desktop, and Super on its own keeps opening
  Activities.
- **Recording a new shortcut** now listens as soon as you click _Record New
  Shortcut_ or the shortcut box, _Cancel_ cancels instead of starting over,
  and leaving the page ends the recording.

## [2.3.0] - 2026-12-03

### Added
- **HEIC and AVIF photos.** iPhone photos (HEIC) and AVIF images convert to
  JPG, PNG, WebP, TIFF, BMP, GIF and PDF; any image can be saved as AVIF.
  Opening HEIC/AVIF needs libheif's tools (`libheif-examples`, plus the
  codec plugins on Ubuntu 24.04+/Debian 13) or ImageMagick.
- **Make files smaller.** _Compress_ for JPG, WebP and PNG (built in), PDF
  (Ghostscript: Light, Balanced or Strong) and video (FFmpeg: strength and an
  optional smaller size such as 1080p or 720p). If the result wouldn't be
  smaller, Nutshell says so and keeps nothing.
- **Resize images** by percentage or to a maximum width (1920 or 1280 px).
- **PDF tools**, built in: _Merge_ several PDFs into one (in the order of
  their names), _Split_ a PDF into one file per page, _Extract_ chosen pages
  into a new PDF and _Rotate_ all or some pages.
- **A size petal in the ring.** The right segment offers Compress or Resize
  for the file; clicking it opens a short list (Light/Balanced/Strong,
  1080p/720p/480p, 75 %/50 %/25 %…) and choosing one starts at once.
  The other tools are under _Formats & tools_.
- **Diagnostic info.** Nutshell keeps a small log file (in its cache folder,
  at most a few MB), and Settings → About → _Diagnostic Info_ copies a report
  with versions, installed tools and recent log lines for bug reports, or
  opens the log folder. "Report a Problem" opens a bug report form.
- **Right-click menus in Dolphin and Nemo** (installed by the .deb), and an
  opt-in _Convert with Nutshell…_ action for Thunar in Settings →
  Integrations.

### Changed
- **A new logo:** a nut opening around a document, with conversion arrows.
  It is the app icon everywhere (menus, taskbar, tray, installer, About)
  and the brand logo in the README.
- **Faster batches.** Built-in conversions run in parallel (one per CPU
  core, up to 4), and documents for LibreOffice are converted in a single
  LibreOffice run instead of one run per file.
- History shows tools as "PDF · Compress" instead of "PDF → PDF".
- The .deb recommends Ghostscript and libheif's tools and codec plugins.

## [2.2.0] - 2026-12-03

### Changed
- **The application window is a command center.** Opening Nutshell shows
  one search field and a list: Convert Files…, the settings pages, the
  format families and commands such as Check for Updates, Restart and
  Quit. Type to search settings (for
  example "webp" or "dark"), your conversion history, formats and commands;
  ↑/↓ move, ↵ runs the highlighted row, Esc clears the search or goes back,
  Ctrl+O chooses files to convert.
- Settings pages open in the same window with a back button; every setting
  and action is still there. "Dependencies" is now **Integrations** and
  "Shortcut" is **Keyboard Shortcuts**.
- A new look for the window: graphite and walnut surfaces with a copper
  accent, in light and dark (following the Appearance setting). It opens at
  820×580 and can shrink to 640×440. The shortcut popup is unchanged.

### Added
- **Search in History**, by file name, path or format; ↑/↓ and ↵ open a
  result, Ctrl+↵ shows it in its folder.
- When an update is available or waiting for a restart, it is the first row
  of the list.

## [2.1.0] - 2026-12-03

### Added
- **Restart after updating.** When a newer version has been installed over
  the running one (by the in-app updater, Software or `apt`), Settings →
  About says so and offers **Restart Now**. Before, About kept showing the old
  version until Nutshell was quit and opened again.
- A **Restart Nutshell** button in Settings → About.

### Fixed
- After a package upgrade, Nutshell referred to its own program as
  "/usr/bin/nutshell (deleted)" (how Linux names a replaced executable), so
  anything that launches it again — such as re-registering the GNOME
  shortcut — could point at a file that no longer exists.

## [2.0.0] - 2026-12-02

A redesigned shortcut menu, a new look and icon, and installers for Windows
and macOS built by GitHub Actions. Versions 1.1.0 and 1.2.0 were never
published; their changes are included here.

### Changed
- **The shortcut menu is a ring around the file.** Instead of a full-screen
  panel, the shortcut opens a small translucent ring: up to three formats on
  top, left and right (last used and popular ones first) and "More formats"
  below, which you can search by typing. Arrow keys, 1–3, Enter and Esc work
  throughout. Routes with options, or that would replace existing files, show
  a compact options panel; others convert straight away. Known limitations
  are shown under the focused format.
- On X11 and Windows the menu opens at the pointer — or around the icon of a
  single file selected on the Windows desktop — and stays inside the usable
  area of that monitor. On Wayland the compositor places it.
- The middle of the menu shows the file manager's icon for the file type.
- New app icon (window, tray, launcher, Windows executable and installer).
- Quieter white-and-red look throughout: white surfaces, fine warm-grey
  borders, one deep red accent for primary actions, selection and focus.
- **License: Apache-2.0** (was MIT). `NOTICE` lists third-party components;
  the Windows installer shows the license and installs `LICENSE.txt` and
  `NOTICE.txt`.
- The minimum supported Rust version is now stated correctly as 1.95 (what
  Slint 1.19 requires); 1.80 could not build the project.

### Added
- Windows installer and macOS app (`.dmg`, Apple silicon and Intel) built by
  GitHub Actions for every release. The macOS build is new and has no global
  shortcut or Finder integration yet: open files with Nutshell or use
  _Convert Files…_.
- Settings → About links to the author's portfolio and credits Slint.

### Fixed
- The update check said "Couldn't reach the update server" when the server
  answered but no release was published yet; it now says so.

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

[2.1.0]: https://github.com/raunaksahahere/nutshell/releases/tag/v2.1.0
[2.0.0]: https://github.com/raunaksahahere/nutshell/releases/tag/v2.0.0
[1.0.0]: https://github.com/raunaksahahere/nutshell/releases/tag/v1.0.0
