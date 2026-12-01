# Nutshell — Nautilus (GNOME Files) integration.
#
# 1. Keeps track of the files selected in the *focused* Files window and
#    publishes them to $XDG_RUNTIME_DIR/nutshell/nautilus-selection.json, so
#    the Nutshell keyboard shortcut can convert "what's selected right now".
#    Nautilus calls MenuProvider.get_file_items() on every selection change,
#    which is the supported extension hook for observing the selection.
# 2. Adds a "Convert with Nutshell…" item to the context menu.
#
# The state file lives in the user's private runtime directory (mode 0700,
# tmpfs, cleared at logout) and contains only file paths.

import json
import os
import shutil
import subprocess
import tempfile
import time

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gio, GLib, GObject, Gtk, Nautilus  # noqa: E402

STATE_DIR = os.path.join(GLib.get_user_runtime_dir(), "nutshell")
STATE_FILE = os.path.join(STATE_DIR, "nautilus-selection.json")
LAUNCHER_HINT = os.path.join(GLib.get_user_config_dir(), "nutshell", "launcher")
MAX_FILES = 500
VERSION = 1


def _local_path(info):
    """Local filesystem path for a Nautilus.FileInfo, or None."""
    try:
        loc = info.get_location()
        path = loc.get_path() if loc else None
        if not path:
            # recent:// and search results expose the real file via activation URI
            uri = info.get_activation_uri()
            if uri and uri.startswith("file://"):
                path = Gio.File.new_for_uri(uri).get_path()
        return path
    except Exception:
        return None


def _launcher():
    """Path to the nutshell executable."""
    env = os.environ.get("NUTSHELL_BIN")
    if env and os.access(env, os.X_OK):
        return env
    try:
        with open(LAUNCHER_HINT, encoding="utf-8") as f:
            hint = f.read().strip()
        if hint and os.access(hint, os.X_OK):
            return hint
    except OSError:
        pass
    return shutil.which("nutshell")


class NutshellExtension(GObject.GObject, Nautilus.MenuProvider):
    def __init__(self):
        super().__init__()
        self._selections = {}  # window key -> {"files": [...], "folder": str or None}
        self._hooked = set()
        self._active_key = None
        self._write(active=False, files=[], folder=None)

    # -- window focus tracking ---------------------------------------------

    @staticmethod
    def _key(w):
        # PyGObject hashes by the underlying GObject pointer; id() would be
        # the address of a throwaway Python wrapper.
        return hash(w)

    def _toplevels(self):
        model = Gtk.Window.get_toplevels()
        for i in range(model.get_n_items()):
            w = model.get_item(i)
            if isinstance(w, Gtk.Window):
                yield w

    def _hook_windows(self):
        for w in self._toplevels():
            key = self._key(w)
            if key not in self._hooked:
                self._hooked.add(key)
                w.connect("notify::is-active", self._on_active_changed)
                w.connect("destroy", self._on_destroy)

    def _active_window(self):
        for w in self._toplevels():
            if w.is_active():
                return w
        return None

    def _on_destroy(self, w):
        key = self._key(w)
        self._hooked.discard(key)
        self._selections.pop(key, None)

    def _on_active_changed(self, w, _pspec):
        GLib.idle_add(self._publish_active)

    def _publish_active(self):
        w = self._active_window()
        if w is None:
            # No Files window focused: keep the last selection but mark it
            # inactive, so Nutshell only offers it as a suggestion.
            last = self._selections.get(self._active_key, {"files": [], "folder": None})
            self._write(active=False, **last)
        else:
            self._active_key = self._key(w)
            sel = self._selections.get(self._active_key, {"files": [], "folder": None})
            self._write(active=True, **sel)
        return False

    # -- state file ----------------------------------------------------------

    def _write(self, active, files, folder):
        data = {
            "version": VERSION,
            "pid": os.getpid(),
            "active": bool(active),
            "updated": time.time(),
            "folder": folder,
            "files": files[:MAX_FILES],
        }
        try:
            os.makedirs(STATE_DIR, mode=0o700, exist_ok=True)
            fd, tmp = tempfile.mkstemp(dir=STATE_DIR, prefix=".sel-")
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                json.dump(data, f)
            os.replace(tmp, STATE_FILE)
        except OSError:
            pass

    def _record(self, files=None, folder=None):
        self._hook_windows()
        w = self._active_window()
        # Selection changes come from the window the user is interacting
        # with; if focus can't be determined, record it as unfocused so
        # Nutshell offers it as a suggestion rather than using it outright.
        key = self._key(w) if w is not None else self._active_key
        sel = self._selections.setdefault(key, {"files": [], "folder": None})
        if files is not None:
            sel["files"] = files
        if folder is not None:
            sel["folder"] = folder
        self._active_key = key
        self._write(active=w is not None, **sel)

    # -- MenuProvider ----------------------------------------------------------

    def get_file_items(self, *args):
        # Nautilus 4.x passes (files); 3.x passed (window, files).
        files = args[-1] if args else []
        paths = []
        regular = True
        for f in files:
            p = _local_path(f)
            if p is None or f.is_directory():
                regular = False
                continue
            paths.append(p)
        self._record(files=paths)

        if not files or not regular or not paths:
            return []
        label = "Convert with Nutshell…" if len(paths) == 1 else f"Convert {len(paths)} files with Nutshell…"
        item = Nautilus.MenuItem(name="Nutshell::convert", label=label, tip="Convert to another format")
        item.connect("activate", self._on_convert, paths)
        return [item]

    def get_background_items(self, *args):
        folder = args[-1] if args else None
        path = _local_path(folder) if folder is not None else None
        if path:
            self._record(folder=path)
        return []

    def _on_convert(self, _item, paths):
        exe = _launcher()
        if not exe:
            return
        subprocess.Popen(
            [exe, "--files", *paths],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
