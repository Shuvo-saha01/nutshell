# Install

Back to the [README](../README.md). Every release on the
[releases page](https://github.com/raunaksahahere/nutshell/releases/latest)
carries these files:

| your system | file | install |
|---|---|---|
| Ubuntu 22.04+, Debian 12+, Mint 21+, Pop!_OS, Zorin OS 17+ (x64) | `nutshell_<version>_amd64.deb` | `sudo apt install ./nutshell_*_amd64.deb` |
| Windows 10 (1809+) / 11 (x64) | `Nutshell-<version>-x64-setup.exe` | double-click; per-user install, no administrator rights |
| macOS 11+ (Apple silicon and Intel) | `Nutshell-<version>-macos-universal.dmg` | open it and drag **Nutshell** to **Applications** |

`SHA256SUMS` and the `.minisig` signatures are attached to every release.

## Ubuntu / Debian: .deb package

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

## From source

```sh
# Build dependencies (Ubuntu/Debian)
sudo apt install build-essential pkg-config cmake libfontconfig1-dev libfreetype-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev \
  libxcursor-dev libxrandr-dev libxi-dev libegl-dev libgl-dev libglib2.0-dev
# Rust (stable, 1.95 or newer): https://rustup.rs
cargo build --release -p nutshell
./target/release/nutshell
```

When it is not installed from the package, Nutshell installs its GNOME Files
extension per user (from its settings) instead of system-wide. To build the
.deb yourself, see [Building packages](../README.md#development).

## Windows

Run `Nutshell-<version>-x64-setup.exe`. It installs for the current user
(no administrator rights), adds a Start-menu entry and, optionally, _Convert
with Nutshell…_ to File Explorer's context menu and start on login. The
installer is not code-signed yet, so SmartScreen may show "Windows protected
your PC": choose **More info → Run anyway** after checking the download
against `SHA256SUMS`. Details, dependencies and Windows-specific notes are
in [windows.md](windows.md).

## macOS

New in 2.0 and less complete than the Linux and Windows versions: there is
no global shortcut or Finder integration yet. Open Nutshell and use
**Convert Files…**, which opens a file picker.

1. Open `Nutshell-<version>-macos-universal.dmg` and drag **Nutshell** to
   **Applications**.
2. The app is not signed with an Apple Developer ID or notarized, so the first
   launch is blocked. Right-click Nutshell in Applications → **Open** → **Open**,
   or allow it under System Settings → Privacy & Security.
3. Conversions other than images, SVG, CSV/XLSX and Markdown need the external
   tools: `brew install poppler ffmpeg` and `brew install --cask libreoffice`.

The update check tells you about new versions; install them from the
releases page.

## Uninstall (Linux)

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
Settings → Keyboard → View and Customise Shortcuts → Custom Shortcuts.

