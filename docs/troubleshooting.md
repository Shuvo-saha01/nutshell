# Troubleshooting

Back to the [README](../README.md).


Run Nutshell from a terminal to see its log: `RUST_LOG=debug nutshell`.

**The shortcut does nothing (GNOME).**
- Check it is registered:
  `dconf dump /org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/nutshell/`
  and that `gsettings get org.gnome.settings-daemon.plugins.media-keys custom-keybindings`
  lists `.../custom-keybindings/nutshell/`. Re-save the shortcut in Nutshell → Keyboard Shortcuts if not.
- Another shortcut may use the same keys (Nutshell → Keyboard Shortcuts shows conflicts).
- Run `nutshell --invoke` in a terminal to see whether Nutshell itself responds.

**The shortcut ignores my selection in Files.** Install `python3-nautilus`,
restart Files with `nautilus -q`, then select the files again. Check that
`$XDG_RUNTIME_DIR/nutshell/nautilus-selection.json` updates when the
selection changes. Make sure a Files window has focus when you press the shortcut.

**"LibreOffice/FFmpeg is not installed".** Install the packages listed in
Nutshell → Integrations, then reopen the dialog.

**A document conversion fails or hangs.** You can cancel a running
conversion; external tools are stopped (with every helper process they
started) after a timeout. Very large or damaged documents may not
convert; try opening and re-saving the file in LibreOffice.

**The window is blank, flickers or doesn't open** (old GPUs, VMs, remote
sessions): force the software renderer with
`SLINT_BACKEND=winit-software nutshell`.

**The window opens behind other windows / doesn't get focus.** See
[activation tokens](desktop-support.md#window-focus-and-activation-tokens) above.

**Reset everything:** `nutshell --reset`.

Still stuck? [Open an issue](https://github.com/raunaksahahere/nutshell/issues)
with your distribution, desktop, session type (`echo $XDG_SESSION_TYPE`) and
the log.

