#!/usr/bin/env bash
# Clean-install test for the Nutshell .deb in fresh Ubuntu containers.
#
#   packaging/linux/test-deb.sh [path/to/nutshell_X_amd64.deb]
#
# For each image (default: ubuntu:24.04 ubuntu:22.04) it:
#   1. installs the package's Depends plus the cache tools its maintainer
#      scripts use (desktop-file-utils, hicolor-icon-theme, shared-mime-info,
#      gtk-update-icon-cache) and snapshots the file system;
#   2. `apt install ./nutshell_*.deb` (no Recommends: LibreOffice is huge);
#   3. checks `nutshell --version`, `nutshell --help`, every packaged file,
#      unresolved libraries (ldd), the desktop entry, and lintian (first image);
#   4. `dpkg -r nutshell`, then `dpkg -P nutshell`, and verifies the file
#      system is exactly as it was before the install.
#
# Environment:
#   IMAGES         space-separated images to test
#   UBUNTU_MIRROR  apt mirror (default http://mirrors.edge.kernel.org/ubuntu)
#   LINTIAN_IMAGE  image in which to run lintian (default: first image; "none" to skip)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DEB="${1:-}"
if [ -z "$DEB" ]; then
  DEB="$(ls -t "$ROOT"/release/nutshell_*.deb "$ROOT"/release/*/nutshell_*.deb 2>/dev/null | head -1 || true)"
fi
[ -f "$DEB" ] || { echo "no .deb found; build one with packaging/linux/build-deb.sh" >&2; exit 1; }
DEB="$(cd "$(dirname "$DEB")" && pwd)/$(basename "$DEB")"
IMAGES="${IMAGES:-ubuntu:24.04 ubuntu:22.04}"
MIRROR="${UBUNTU_MIRROR:-http://mirrors.edge.kernel.org/ubuntu}"
LINTIAN_IMAGE="${LINTIAN_IMAGE:-${IMAGES%% *}}"
VERSION="$(dpkg-deb -f "$DEB" Version)"
DEPENDS="$(dpkg-deb -f "$DEB" Depends)"

echo "Testing $(basename "$DEB") (version $VERSION) on: $IMAGES"

read -r -d '' INNER <<'EOS' || true
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive
FAIL=0
pass() { echo "  PASS  $*"; }
fail() { echo "  FAIL  $*"; FAIL=1; }
section() { echo; echo "--- $*"; }

for f in /etc/apt/sources.list /etc/apt/sources.list.d/ubuntu.sources; do
  [ -f "$f" ] && sed -i "s#http://archive.ubuntu.com/ubuntu#$MIRROR#g; s#http://security.ubuntu.com/ubuntu#$MIRROR#g" "$f"
done
. /etc/os-release
echo "=== $PRETTY_NAME"

section "prepare: dependencies + cache tools"
cp /pkg/"$DEB_NAME" /tmp/
# Docker's minimized Ubuntu images tell dpkg to skip /usr/share/doc and
# /usr/share/man; undo that so the install matches a real system.
rm -f /etc/dpkg/dpkg.cfg.d/excludes
apt-get update -qq >/dev/null || { fail "apt-get update"; exit 1; }
deps="$(echo "$DEPENDS" | tr ',' '\n' | sed 's/([^)]*)//g; s/|.*//; s/ //g' | grep -v '^$' | tr '\n' ' ')"
extra="desktop-file-utils hicolor-icon-theme shared-mime-info"
apt-cache show gtk-update-icon-cache >/dev/null 2>&1 && extra="$extra gtk-update-icon-cache"
[ "$RUN_LINTIAN" = 1 ] && extra="$extra lintian"
apt-get install -y -qq --no-install-recommends $deps $extra >/dev/null \
  && pass "installed: $deps$extra" || { fail "could not install prerequisites"; exit 1; }
# Make the shared caches exist before the snapshot (they belong to those tools).
update-desktop-database -q /usr/share/applications 2>/dev/null || true
gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor 2>/dev/null || true
update-mime-database /usr/share/mime 2>/dev/null || true

snapshot() {
  find / -xdev \( -path /proc -o -path /sys -o -path /dev -o -path /tmp -o -path /run -o -path /pkg \
      -o -path /var/lib/dpkg -o -path /var/lib/apt -o -path /var/cache -o -path /var/log -o -path /root \) -prune \
      -o -printf '%p %y %m %s\n' | LC_ALL=C sort
}
snapshot > /tmp/before.txt

section "apt install ./$DEB_NAME"
if apt-get install -y --no-install-recommends "/tmp/$DEB_NAME" > /tmp/install.log 2>&1; then
  pass "apt install"
  grep -E "^(Setting up nutshell|Nutshell|If GNOME)" /tmp/install.log | sed 's/^/        /'
else
  fail "apt install"; cat /tmp/install.log; exit 1
fi
dpkg -s nutshell | grep -E '^(Status|Version):' | sed 's/^/        /'

section "binary"
out="$(nutshell --version 2>&1)"; rc=$?
echo "        \$ nutshell --version  (exit $rc)"; printf '%s\n' "$out" | sed 's/^/        | /'
[ $rc = 0 ] && pass "--version exits 0" || fail "--version exit code $rc"
printf '%s' "$out" | grep -qF "$PKG_VERSION" && pass "--version prints $PKG_VERSION" || fail "--version does not print $PKG_VERSION"
out="$(nutshell --help 2>&1)"; rc=$?
echo "        \$ nutshell --help  (exit $rc)"; printf '%s\n' "$out" | head -30 | sed 's/^/        | /'
[ $rc = 0 ] && pass "--help exits 0" || fail "--help exit code $rc"
printf '%s' "$out" | grep -q -- "--invoke" && pass "--help mentions --invoke" || fail "--help output lacks --invoke"
missing="$(ldd /usr/bin/nutshell 2>&1 | grep 'not found' || true)"
[ -z "$missing" ] && pass "ldd: all linked libraries resolve" || fail "ldd: $missing"

section "files"
for f in /usr/bin/nutshell \
         /usr/share/applications/io.github.raunaksahahere.Nutshell.desktop \
         /usr/share/metainfo/io.github.raunaksahahere.Nutshell.metainfo.xml \
         /usr/share/nautilus-python/extensions/nutshell.py \
         /usr/share/icons/hicolor/16x16/apps/io.github.raunaksahahere.Nutshell.png \
         /usr/share/icons/hicolor/48x48/apps/io.github.raunaksahahere.Nutshell.png \
         /usr/share/icons/hicolor/32x32/apps/io.github.raunaksahahere.Nutshell.png \
         /usr/share/icons/hicolor/64x64/apps/io.github.raunaksahahere.Nutshell.png \
         /usr/share/icons/hicolor/128x128/apps/io.github.raunaksahahere.Nutshell.png \
         /usr/share/icons/hicolor/256x256/apps/io.github.raunaksahahere.Nutshell.png \
         /usr/share/icons/hicolor/512x512/apps/io.github.raunaksahahere.Nutshell.png \
         /usr/share/man/man1/nutshell.1.gz \
         /usr/share/doc/nutshell/README.md /usr/share/doc/nutshell/copyright /usr/share/doc/nutshell/changelog.gz; do
  [ -f "$f" ] && pass "$f" || fail "missing $f"
done
desktop-file-validate /usr/share/applications/io.github.raunaksahahere.Nutshell.desktop \
  && pass "desktop-file-validate" || fail "desktop-file-validate"
grep -q 'io.github.raunaksahahere.Nutshell.desktop' /usr/share/applications/mimeinfo.cache \
  && pass "postinst refreshed mimeinfo.cache" || fail "desktop entry not in mimeinfo.cache"
grep -qa 'io.github.raunaksahahere.Nutshell' /usr/share/icons/hicolor/icon-theme.cache 2>/dev/null \
  && pass "postinst refreshed icon-theme.cache" || fail "icon not in icon-theme.cache"
python3 -c 'import ast,sys; ast.parse(open(sys.argv[1]).read())' /usr/share/nautilus-python/extensions/nutshell.py 2>/dev/null \
  && pass "nautilus extension parses" || echo "  SKIP  python3 not installed; extension not parsed"

if [ "$RUN_LINTIAN" = 1 ]; then
  section "lintian $(lintian --version | awk '{print $2}')"
  su nobody -s /bin/sh -c "lintian -I --pedantic /tmp/$DEB_NAME" > /tmp/lintian.txt 2>&1
  if [ -s /tmp/lintian.txt ]; then sed 's/^/        /' /tmp/lintian.txt; else echo "        (no tags)"; fi
  grep -q '^E:' /tmp/lintian.txt && fail "lintian errors" || pass "no lintian errors"
fi

section "dpkg -r nutshell"
dpkg -r nutshell >/dev/null 2>&1 && pass "removed" || fail "dpkg -r"
[ ! -e /usr/bin/nutshell ] && pass "/usr/bin/nutshell gone" || fail "/usr/bin/nutshell still present"
dpkg -s nutshell 2>/dev/null | grep -E '^Status' | sed 's/^/        /'
section "dpkg -P nutshell"
dpkg -P nutshell >/dev/null 2>&1 && pass "purged" || fail "dpkg -P"
dpkg -s nutshell >/dev/null 2>&1 && fail "package still known to dpkg" || pass "package unknown to dpkg"
left="$(ls /var/lib/dpkg/info/nutshell.* 2>/dev/null || true)"
[ -z "$left" ] && pass "no dpkg info files left" || fail "left: $left"
snapshot > /tmp/after.txt
if diff -u /tmp/before.txt /tmp/after.txt > /tmp/fs.diff; then
  pass "file system identical to pre-install snapshot ($(wc -l < /tmp/before.txt) entries)"
else
  fail "file system differs after purge:"; sed 's/^/        /' /tmp/fs.diff | head -40
fi
stray="$(find / -xdev \( -path /proc -o -path /tmp -o -path /pkg \) -prune -o -iname '*nutshell*' -print 2>/dev/null)"
[ -z "$stray" ] && pass "no *nutshell* paths anywhere" || fail "stray paths: $stray"

echo
[ $FAIL = 0 ] && echo "=== $PRETTY_NAME: ALL CHECKS PASSED" || echo "=== $PRETTY_NAME: SOME CHECKS FAILED"
exit $FAIL
EOS

STATUS=0
for img in $IMAGES; do
  run_lintian=0
  [ "$img" = "$LINTIAN_IMAGE" ] && run_lintian=1
  echo
  echo "################ $img"
  if ! docker run --rm -i \
      -v "$(dirname "$DEB")":/pkg:ro \
      -e MIRROR="$MIRROR" -e DEB_NAME="$(basename "$DEB")" -e PKG_VERSION="$VERSION" \
      -e DEPENDS="$DEPENDS" -e RUN_LINTIAN="$run_lintian" \
      "$img" bash -s <<< "$INNER"; then
    STATUS=1
  fi
done
echo
[ $STATUS = 0 ] && echo "test-deb: all images passed" || echo "test-deb: FAILURES (see above)"
exit $STATUS
