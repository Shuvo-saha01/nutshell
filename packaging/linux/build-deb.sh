#!/usr/bin/env bash
# Build the Nutshell .deb:  release/nutshell_<version>_<arch>.deb
#
#   packaging/linux/build-deb.sh               build in the Ubuntu 22.04 container (default)
#   packaging/linux/build-deb.sh --host        build with the host toolchain
#                                              (binary needs the host's glibc; not for releases)
#   packaging/linux/build-deb.sh --binary PATH package an already-built binary (skips cargo)
#
# Environment:
#   CARGO_FLAGS            extra flags for `cargo build` (release.sh passes --locked)
#   NUTSHELL_MAINTAINER    Maintainer field (default below)
#   NUTSHELL_OUT_DIR       output directory, relative to the repository root (default: release)
#   NUTSHELL_SKIP_LINTIAN  set to 1 to skip lintian
#
# The package is staged by hand and built with `dpkg-deb --root-owner-group`,
# so no Tauri/cargo-deb tooling is needed. Run-time library dependencies are
# computed with dpkg-shlibdeps, plus the libraries the windowing/rendering
# stack dlopen()s at run time (which dpkg-shlibdeps cannot see).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HOST=0
BINARY=""
while [ $# -gt 0 ]; do
  case "$1" in
    --host) HOST=1 ;;
    --binary) BINARY="$2"; shift ;;
    --binary=*) BINARY="${1#*=}" ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

# Re-run inside the build container unless we're already there (or --host).
if [ "$HOST" = 0 ] && [ -z "${NUTSHELL_BUILD_CONTAINER:-}" ]; then
  args=""
  [ -n "$BINARY" ] && args="--binary $(printf '%q' "$BINARY")"
  DOCKER_FLAGS="${DOCKER_FLAGS:-} -e CARGO_FLAGS -e NUTSHELL_MAINTAINER -e NUTSHELL_OUT_DIR -e NUTSHELL_SKIP_LINTIAN -e SOURCE_DATE_EPOCH" \
    exec "$ROOT/scripts/docker-run.sh" "packaging/linux/build-deb.sh $args"
fi

cd "$ROOT"
APP_ID="io.github.raunaksahahere.Nutshell"
PKG="nutshell"
MAINTAINER="${NUTSHELL_MAINTAINER:-Nutshell contributors <raunaksahahere@users.noreply.github.com>}"
HOMEPAGE="https://github.com/raunaksahahere/nutshell"
OUT_DIR="${NUTSHELL_OUT_DIR:-release}"
case "$OUT_DIR" in /*) ;; *) OUT_DIR="$ROOT/$OUT_DIR" ;; esac
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml)"
[ -n "$VERSION" ] || { echo "could not read version from Cargo.toml" >&2; exit 1; }
ARCH="$(dpkg --print-architecture)"
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
  SOURCE_DATE_EPOCH="$(git -C "$ROOT" log -1 --format=%ct 2>/dev/null || date +%s)"
fi
export SOURCE_DATE_EPOCH

for tool in dpkg-deb dpkg-shlibdeps gzip; do
  command -v "$tool" >/dev/null || { echo "missing tool: $tool (install dpkg-dev)" >&2; exit 1; }
done

# ---- 1. Binary ---------------------------------------------------------------
if [ -z "$BINARY" ]; then
  echo "==> cargo build --release -p nutshell ${CARGO_FLAGS:-}"
  # shellcheck disable=SC2086
  cargo build --release -p nutshell ${CARGO_FLAGS:-}
  BINARY="${CARGO_TARGET_DIR:-$ROOT/target}/release/nutshell"
fi
[ -x "$BINARY" ] || { echo "binary not found: $BINARY" >&2; exit 1; }
echo "==> packaging $BINARY ($(stat -c %s "$BINARY") bytes)"

# ---- 2. Stage the file system tree ------------------------------------------
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
umask 022
# Staged under debian/<pkg> so dpkg-shlibdeps (run in $WORK) treats it as the package tree.
STAGE="$WORK/debian/$PKG"
mkdir -p "$STAGE/DEBIAN"
chmod 755 "$STAGE" "$STAGE/DEBIAN"
DOC="$STAGE/usr/share/doc/$PKG"

install -Dm755 "$BINARY" "$STAGE/usr/bin/nutshell"
# The release profile already strips symbols; drop the compiler-version note too.
strip --remove-section=.comment "$STAGE/usr/bin/nutshell" 2>/dev/null || true
install -Dm644 integrations/linux/nutshell.desktop "$STAGE/usr/share/applications/$APP_ID.desktop"
install -Dm644 "integrations/linux/$APP_ID.metainfo.xml" "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
install -Dm644 integrations/linux/nautilus/nutshell.py "$STAGE/usr/share/nautilus-python/extensions/nutshell.py"
# Right-click menus of Dolphin (KDE Frameworks 6 and 5) and Nemo
install -Dm644 integrations/linux/dolphin/nutshell-convert.desktop "$STAGE/usr/share/kio/servicemenus/nutshell-convert.desktop"
install -Dm644 integrations/linux/dolphin/nutshell-convert.desktop "$STAGE/usr/share/kservices5/ServiceMenus/nutshell-convert.desktop"
install -Dm644 integrations/linux/nemo/nutshell-convert.nemo_action "$STAGE/usr/share/nemo/actions/nutshell-convert.nemo_action"

ICONS="$STAGE/usr/share/icons/hicolor"
# Generated from assets/logo-source.png by scripts/make-icons.py. The artwork
# is raster, so there is no scalable/ entry.
install -Dm644 assets/icons/16x16.png        "$ICONS/16x16/apps/$APP_ID.png"
install -Dm644 assets/icons/24x24.png        "$ICONS/24x24/apps/$APP_ID.png"
install -Dm644 assets/icons/32x32.png        "$ICONS/32x32/apps/$APP_ID.png"
install -Dm644 assets/icons/48x48.png        "$ICONS/48x48/apps/$APP_ID.png"
install -Dm644 assets/icons/64x64.png        "$ICONS/64x64/apps/$APP_ID.png"
install -Dm644 assets/icons/128x128.png      "$ICONS/128x128/apps/$APP_ID.png"
install -Dm644 assets/icons/128x128@2x.png   "$ICONS/256x256/apps/$APP_ID.png"
install -Dm644 assets/icons/icon.png         "$ICONS/512x512/apps/$APP_ID.png"

install -d "$STAGE/usr/share/man/man1"
sed "s/@VERSION@/$VERSION/" packaging/linux/nutshell.1 | gzip -9n > "$STAGE/usr/share/man/man1/nutshell.1.gz"
chmod 644 "$STAGE/usr/share/man/man1/nutshell.1.gz"

install -d "$DOC"
install -m644 README.md "$DOC/README.md"
cat > "$DOC/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Nutshell
Upstream-Contact: $HOMEPAGE/issues
Source: $HOMEPAGE

Files: *
Copyright: 2026 raunaksahahere and Nutshell contributors
License: Apache-2.0
Comment: /usr/bin/nutshell statically links third-party Rust crates, each
 under its own license (mostly MIT and/or Apache-2.0). They are listed with
 their license expressions in /usr/share/doc/nutshell/third-party-crates.txt.
 The user interface is made with Slint (https://slint.dev), used under the
 Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0.

License: Apache-2.0
 Licensed under the Apache License, Version 2.0 (the "License"); you may not
 use this file except in compliance with the License. You may obtain a copy of
 the License at
 .
     http://www.apache.org/licenses/LICENSE-2.0
 .
 Unless required by applicable law or agreed to in writing, software
 distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
 WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
 License for the specific language governing permissions and limitations under
 the License.
 .
 On Debian systems, the complete text of the Apache License, Version 2.0 can be
 found in "/usr/share/common-licenses/Apache-2.0".
EOF
install -m644 NOTICE "$DOC/NOTICE"

# Debian changelog (native package: changelog.gz).
CHANGELOG_DATE="$(date -u -R -d "@$SOURCE_DATE_EPOCH")"
cat > "$WORK/changelog" <<EOF
$PKG ($VERSION) stable; urgency=medium

  * Nutshell $VERSION. Release notes:
    $HOMEPAGE/releases/tag/v$VERSION

 -- $MAINTAINER  $CHANGELOG_DATE
EOF
gzip -9n < "$WORK/changelog" > "$DOC/changelog.gz"

# Third-party crate list from cargo metadata (normal dependencies of the
# nutshell binary only; dev/build dependencies are not shipped).
if command -v cargo >/dev/null && command -v perl >/dev/null; then
  TRIPLE="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
  cargo metadata --format-version 1 ${TRIPLE:+--filter-platform "$TRIPLE"} 2>/dev/null | perl -MJSON::PP -e '
    local $/; my $m = decode_json(<STDIN>);
    my %pkg = map { $_->{id} => $_ } @{$m->{packages}};
    my %ws = map { $_ => 1 } @{$m->{workspace_members}};
    my %node = map { $_->{id} => $_ } @{$m->{resolve}{nodes}};
    my ($root) = grep { $pkg{$_}{name} eq "nutshell" } @{$m->{workspace_members}};
    my (%seen, @q); @q = ($root);
    while (my $id = shift @q) {
      next if $seen{$id}++;
      for my $d (@{$node{$id}{deps} || []}) {
        push @q, $d->{pkg} if grep { !defined $_->{kind} } @{$d->{dep_kinds}};
      }
    }
    print "Third-party Rust crates statically linked into /usr/bin/nutshell\n";
    print "(name version: license expression, source)\n\n";
    for my $id (sort { $pkg{$a}{name} cmp $pkg{$b}{name} } grep { !$ws{$_} } keys %seen) {
      my $p = $pkg{$id};
      printf "%s %s: %s, %s\n", $p->{name}, $p->{version}, $p->{license} // "see crate",
        $p->{repository} // "https://crates.io/crates/$p->{name}";
    }' > "$DOC/third-party-crates.txt" || rm -f "$DOC/third-party-crates.txt"
fi
[ -s "$DOC/third-party-crates.txt" ] || echo "(crate list unavailable at build time)" > "$DOC/third-party-crates.txt"
chmod 644 "$DOC"/*

# ---- 3. Dependencies ---------------------------------------------------------
mkdir -p "$WORK/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$PKG" "$PKG" > "$WORK/debian/control"
SHLIBS="$(cd "$WORK" && dpkg-shlibdeps -O -e"debian/$PKG/usr/bin/nutshell" 2>"$WORK/shlibdeps.err" | sed -n 's/^shlibs:Depends=//p')" || {
  cat "$WORK/shlibdeps.err" >&2; exit 1; }
grep -v "^$" "$WORK/shlibdeps.err" >&2 || true

# Libraries loaded with dlopen() (winit: Wayland/X11/xkbcommon; Slint
# renderers: EGL/GL; fontconfig). Only added when the binary references them.
DLOPEN_MAP="
libwayland-client.so.0:libwayland-client0
libwayland-cursor.so.0:libwayland-cursor0
libwayland-egl.so.1:libwayland-egl1
libxkbcommon.so.0:libxkbcommon0
libxkbcommon-x11.so.0:libxkbcommon-x11-0
libX11.so.6:libx11-6
libX11-xcb.so.1:libx11-xcb1
libXcursor.so.1:libxcursor1
libXrandr.so.2:libxrandr2
libXi.so.6:libxi6
libxcb.so.1:libxcb1
libEGL.so.1:libegl1
libGL.so.1:libgl1
libfontconfig.so.1:libfontconfig1
libfreetype.so.6:libfreetype6
libdbus-1.so.3:libdbus-1-3
"
EXTRA=""
for entry in $DLOPEN_MAP; do
  so="${entry%%:*}"; pkg="${entry#*:}"
  if grep -qaF "$so" "$STAGE/usr/bin/nutshell" && ! printf '%s' "$SHLIBS" | grep -qE "(^|[ ,|])$pkg( |,|$)"; then
    EXTRA="$EXTRA, $pkg"
  fi
done
DEPENDS="${SHLIBS}${EXTRA}, poppler-utils"
DEPENDS="${DEPENDS#, }"
echo "==> Depends: $DEPENDS"

# ---- 4. Control files --------------------------------------------------------
install -d -m755 "$STAGE/DEBIAN"
INSTALLED_SIZE="$(du -sk --exclude=DEBIAN "$STAGE" | cut -f1)"
cat > "$STAGE/DEBIAN/control" <<EOF
Package: $PKG
Version: $VERSION
Architecture: $ARCH
Maintainer: $MAINTAINER
Installed-Size: $INSTALLED_SIZE
Depends: $DEPENDS
Recommends: libreoffice-writer, libreoffice-calc, libreoffice-impress, libreoffice-draw, ffmpeg, python3-nautilus, ghostscript, libheif-examples, libheif-plugin-libde265, libheif-plugin-dav1d
Section: utils
Priority: optional
Homepage: $HOMEPAGE
Description: convert files between formats with a keyboard shortcut
 Nutshell is a desktop file converter. Select files in GNOME Files, press
 the shortcut (Super+Shift+C by default) and choose a format. Documents,
 images, spreadsheets, presentations, audio and video are converted
 locally; files never leave the computer.
 .
 Office formats are converted with LibreOffice, PDF pages are rendered with
 Poppler, and audio and video are transcoded with FFmpeg. Images, SVG,
 CSV/XLSX spreadsheets and Markdown are handled by Nutshell itself.
 .
 Install python3-nautilus to let the shortcut act on the files selected in
 GNOME Files and to get a "Convert with Nutshell" context-menu item.
EOF
install -m755 integrations/linux/debian/postinst "$STAGE/DEBIAN/postinst"
install -m755 integrations/linux/debian/postrm "$STAGE/DEBIAN/postrm"
(cd "$STAGE" && find . -path ./DEBIAN -prune -o -type f -printf '%P\0' | LC_ALL=C sort -z | xargs -0 md5sum) > "$STAGE/DEBIAN/md5sums"
chmod 644 "$STAGE/DEBIAN/control" "$STAGE/DEBIAN/md5sums"
find "$STAGE" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +

# ---- 5. Build and check ------------------------------------------------------
mkdir -p "$OUT_DIR"
DEB="$OUT_DIR/${PKG}_${VERSION}_${ARCH}.deb"
dpkg-deb -Zxz --root-owner-group --build "$STAGE" "$DEB" >/dev/null
echo "==> built $DEB ($(stat -c %s "$DEB") bytes)"
dpkg-deb --info "$DEB" | sed -n '/Package:/,$p'
dpkg-deb --contents "$DEB"

if command -v desktop-file-validate >/dev/null; then
  echo "==> desktop-file-validate"
  desktop-file-validate "$STAGE/usr/share/applications/$APP_ID.desktop" && echo "ok"
fi
if command -v appstreamcli >/dev/null; then
  echo "==> appstreamcli validate"
  appstreamcli validate --no-net "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml" || true
fi
if [ "${NUTSHELL_SKIP_LINTIAN:-0}" != 1 ] && command -v lintian >/dev/null; then
  echo "==> lintian"
  lintian --info --display-info --pedantic "$DEB" || true
fi
