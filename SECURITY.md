# Security policy

## Supported versions

Security fixes go into the latest release. Update through Settings → About →
Check for Updates, or download it from the
[releases page](https://github.com/raunaksahahere/nutshell/releases/latest).

| Version | Supported |
|---|---|
| 2.x | ✅ |
| < 2.0 | ❌ |

## Reporting a vulnerability

Please **don't open a public issue**. Report it privately through
[GitHub security advisories](https://github.com/raunaksahahere/nutshell/security/advisories/new)
with the version, your operating system and desktop, and the steps to
reproduce it.

You can expect an acknowledgement within a week. Once a fix is released, the
advisory is published with credit to the reporter unless you prefer
otherwise.

## Scope

Of particular interest:

- the update path: manifest parsing, download, SHA-256 and minisign
  verification, and the handover to the system installer
  (`crates/nutshell-core/src/updater/`);
- handling of untrusted input files and the external converters
  (`crates/nutshell-core/src/conversion/`);
- the GNOME Files bridge and the single-instance socket
  (`crates/nutshell-platform/`).

Vulnerabilities in LibreOffice, Poppler or FFmpeg themselves should be
reported to those projects.

## Release integrity

Every release file is signed with the minisign key in
[`keys/nutshell-release.pub`](keys/nutshell-release.pub), which is also
compiled into the app, and listed in a signed `SHA256SUMS`. The app installs
an update only if both its checksum and its signature match.
