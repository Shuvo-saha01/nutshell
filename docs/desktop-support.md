# Desktop support

How the shortcut, the file-manager selection and the menu placement work on each desktop. Back to the [README](../README.md).

## Desktops and sessions

| Desktop / session | Global shortcut | Uses the Files selection |
|---|---|---|
| **GNOME** (Ubuntu, Fedora, Zorin, Pop!_OS 22.04…) — Wayland and X11 | Registered automatically as a GNOME custom keybinding | Yes (Nautilus) |
| **Other desktops on X11** (KDE Plasma X11, Xfce, Cinnamon, MATE…) | Grabbed by the running Nutshell process | No — opens a file picker |
| **Other Wayland compositors** (KDE Plasma Wayland, Sway, Hyprland…) | Bind `nutshell --invoke` yourself (below) | No — opens a file picker |
| **Windows 10/11** | Registered by the running Nutshell process | Yes (File Explorer and the desktop) — see [windows.md](windows.md) |
| **macOS 11+** (new in 2.0) | Not yet | No — use _Convert Files…_ in Nutshell's window |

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
register a global shortcut, so Nutshell → Keyboard Shortcuts shows the command to bind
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

## Window focus and activation tokens

Desktops prevent applications from
stealing focus. When the shortcut or a launcher starts `nutshell`, the
launching process normally passes an activation token
(`XDG_ACTIVATION_TOKEN` on Wayland, `DESKTOP_STARTUP_ID` on X11). Nutshell
forwards that token to the already-running instance so its window may take
focus. If the launcher provides no token (some custom keybinding tools and
compositors don't), the compositor may refuse to raise the window — GNOME then
shows a "Nutshell is ready" notification and KDE highlights the task-bar entry;
click it to continue.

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

## Using Nutshell from a terminal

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

## Configuring the shortcut

Open **Nutshell → Keyboard Shortcuts**, click the shortcut field and press the new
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

Nutshell → Integrations shows what is installed and the install command for
your distribution (apt, dnf or pacman). Nutshell runs LibreOffice with its own
private profile, so an open LibreOffice window doesn't interfere.

