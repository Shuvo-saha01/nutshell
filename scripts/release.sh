#!/usr/bin/env bash
# Build, checksum and sign a Nutshell release, and write the update manifest.
#
#   scripts/release.sh <version> [--allow-dirty] [--skip-windows] [--skip-verify] [--notes FILE]
#
# Produces release/<version>/:
#   nutshell_<version>_amd64.deb (+ .minisig)        Ubuntu 22.04 container build
#   Nutshell-<version>-x64-setup.exe (+ .minisig)    only if scripts/build-windows.sh
#                                                    exists and makensis is installed
#   latest.json (+ .minisig)                         update manifest read by the app
#   SHA256SUMS (+ .minisig)
#
# Signing key: $NUTSHELL_SIGN_KEY (default ~/.config/nutshell-release/nutshell-release.key);
# its password comes from $NUTSHELL_SIGN_PASSWORD or <key>.password (see
# tools/release-sign). Signatures are checked against keys/nutshell-release.pub,
# the key compiled into the app, and the finished directory is verified with the
# app's own updater code (crates/nutshell-core/tests/release_manifest.rs).
#
# Nothing is uploaded. See docs/releasing.md for publishing.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

usage() { sed -n '2,20p' "$0"; exit "${1:-2}"; }
VERSION=""
ALLOW_DIRTY=0
SKIP_WINDOWS=0
SKIP_VERIFY=0
NOTES_FILE=""
while [ $# -gt 0 ]; do
  case "$1" in
    --allow-dirty) ALLOW_DIRTY=1 ;;
    --skip-windows) SKIP_WINDOWS=1 ;;
    --skip-verify) SKIP_VERIFY=1 ;;
    --notes) NOTES_FILE="$2"; shift ;;
    -h|--help) usage 0 ;;
    -*) echo "unknown option $1" >&2; usage ;;
    *) [ -z "$VERSION" ] || usage; VERSION="${1#v}" ;;
  esac
  shift
done
[ -n "$VERSION" ] || usage

REPO_URL="https://github.com/raunaksahahere/nutshell"
TAG="v$VERSION"
KEY="${NUTSHELL_SIGN_KEY:-$HOME/.config/nutshell-release/nutshell-release.key}"
PUBKEY="$ROOT/keys/nutshell-release.pub"
OUT_REL="release/$VERSION"
OUT="$ROOT/$OUT_REL"

step() { echo; echo "==> $*"; }
die() { echo "release: $*" >&2; exit 1; }

# ---- Preconditions -------------------------------------------------------------
CARGO_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml)"
[ "$CARGO_VERSION" = "$VERSION" ] || die "version $VERSION does not match Cargo.toml workspace version $CARGO_VERSION (bump it first)"
if [ "$ALLOW_DIRTY" = 0 ] && [ -n "$(git status --porcelain 2>/dev/null)" ]; then
  die "working tree has uncommitted changes (commit first, or pass --allow-dirty for a test run)"
fi
[ -f "$KEY" ] || die "signing key not found: $KEY (set NUTSHELL_SIGN_KEY)"
[ -n "${NUTSHELL_SIGN_PASSWORD:-}" ] || [ -f "$KEY.password" ] || die "set NUTSHELL_SIGN_PASSWORD or create $KEY.password"
command -v python3 >/dev/null || die "python3 is required to write latest.json"
grep -q "\"$VERSION\"" "integrations/linux/io.github.raunaksahahere.Nutshell.metainfo.xml" \
  || echo "warning: metainfo.xml has no <release version=\"$VERSION\"> entry" >&2
grep -q "^## \[$VERSION\]" CHANGELOG.md 2>/dev/null || echo "warning: CHANGELOG.md has no '## [$VERSION]' section" >&2

rm -rf "$OUT"
mkdir -p "$OUT"
STAMP="$(mktemp)"
trap 'rm -f "$STAMP"' EXIT

# ---- Build -----------------------------------------------------------------------
step "Linux .deb (Ubuntu 22.04 container)"
CARGO_FLAGS="--locked" NUTSHELL_OUT_DIR="$OUT_REL" packaging/linux/build-deb.sh
DEB="$(ls "$OUT"/nutshell_"$VERSION"_*.deb)"

WIN_EXE=""
if [ "$SKIP_WINDOWS" = 0 ] && [ -x scripts/build-windows.sh ]; then
  if command -v makensis >/dev/null; then
    step "Windows installer (scripts/build-windows.sh)"
    CARGO_FLAGS="--locked" NUTSHELL_OUT_DIR="$OUT_REL" scripts/build-windows.sh "$VERSION"
    # Pick up the installer wherever the script put it.
    WIN_EXE="$(find "$OUT" "$ROOT/release" -maxdepth 2 -name '*.exe' -newer "$STAMP" 2>/dev/null | head -1)"
    [ -n "$WIN_EXE" ] || die "build-windows.sh produced no .exe"
    if [ "$(dirname "$WIN_EXE")" != "$OUT" ]; then cp "$WIN_EXE" "$OUT/"; WIN_EXE="$OUT/$(basename "$WIN_EXE")"; fi
  else
    echo "note: makensis not installed; skipping the Windows installer"
  fi
elif [ "$SKIP_WINDOWS" = 0 ]; then
  echo "note: scripts/build-windows.sh not found; skipping the Windows installer"
fi

# ---- Sign ------------------------------------------------------------------------
step "release-sign"
cargo build --quiet --release --manifest-path tools/release-sign/Cargo.toml
SIGNER="${CARGO_TARGET_DIR:-$ROOT/tools/release-sign/target}/release/release-sign"
[ -x "$SIGNER" ] || die "release-sign binary not found at $SIGNER"
ARTIFACTS=("$DEB")
[ -n "$WIN_EXE" ] && ARTIFACTS+=("$WIN_EXE")
"$SIGNER" sign "$KEY" "${ARTIFACTS[@]}"
for f in "${ARTIFACTS[@]}"; do "$SIGNER" verify "$PUBKEY" "$f" >/dev/null || die "signature check failed for $f"; done

# ---- latest.json -----------------------------------------------------------------
step "latest.json"
deb_arch="$(dpkg-deb -f "$DEB" Architecture 2>/dev/null || echo amd64)"
case "$deb_arch" in amd64) rust_arch=x86_64 ;; arm64) rust_arch=aarch64 ;; *) rust_arch="$deb_arch" ;; esac
ENTRIES=("linux-$rust_arch-deb=$DEB")
# Must match updater::platform_key() on Windows.
[ -n "$WIN_EXE" ] && ENTRIES+=("windows-x86_64-nsis=$WIN_EXE")
if [ -n "$WIN_EXE" ] && ! grep -q -- '-nsis' crates/nutshell-core/src/updater/mod.rs; then
  echo "warning: updater::platform_key() does not produce a '-nsis' key for Windows; the app won't find windows-x86_64-nsis" >&2
fi

if [ -n "$NOTES_FILE" ]; then
  NOTES="$(cat "$NOTES_FILE")"
else
  NOTES="$(awk -v v="$VERSION" '$0 ~ "^## \\[" v "\\]" {on=1; next} on && /^## / {exit} on && /^\[[^]]*\]: / {next} on' CHANGELOG.md 2>/dev/null || true)"
fi
printf '%s\n' "$NOTES" > "$ROOT/release/$VERSION-notes.md"
PUB_DATE="$(date -u -d "@$(git log -1 --format=%ct 2>/dev/null || date +%s)" +%Y-%m-%dT%H:%M:%SZ)"

NOTES="$NOTES" python3 - "$OUT/latest.json" "$VERSION" "$PUB_DATE" "$REPO_URL/releases/download/$TAG" "${ENTRIES[@]}" <<'PY'
import hashlib, json, os, sys
out, version, pub_date, base, *entries = sys.argv[1:]
platforms = {}
for e in entries:
    key, path = e.split("=", 1)
    data = open(path, "rb").read()
    name = os.path.basename(path)
    platforms[key] = {
        "url": f"{base}/{name}",
        "sha256": hashlib.sha256(data).hexdigest(),
        "signature": open(path + ".minisig", encoding="utf-8").read(),
        "size": len(data),
    }
manifest = {"version": version, "notes": os.environ.get("NOTES", "").strip(), "pub_date": pub_date, "platforms": platforms}
with open(out, "w", encoding="utf-8") as f:
    json.dump(manifest, f, indent=2, ensure_ascii=False)
    f.write("\n")
PY
"$SIGNER" sign "$KEY" "$OUT/latest.json" >/dev/null

# ---- SHA256SUMS ------------------------------------------------------------------
step "SHA256SUMS"
(cd "$OUT" && find . -maxdepth 1 -type f ! -name SHA256SUMS ! -name 'SHA256SUMS.minisig' -printf '%P\n' | LC_ALL=C sort | xargs sha256sum > SHA256SUMS)
"$SIGNER" sign "$KEY" "$OUT/SHA256SUMS" >/dev/null
for f in "$OUT/latest.json" "$OUT/SHA256SUMS"; do "$SIGNER" verify "$PUBKEY" "$f" >/dev/null || die "signature check failed for $f"; done
(cd "$OUT" && sha256sum --quiet -c SHA256SUMS) || die "SHA256SUMS does not verify"

# ---- Verify with the app's updater code -----------------------------------------
if [ "$SKIP_VERIFY" = 0 ]; then
  step "verify with nutshell-core's updater (tests/release_manifest.rs)"
  NUTSHELL_RELEASE_DIR="$OUT" cargo test --quiet -p nutshell-core --test release_manifest -- --ignored --nocapture
fi

step "done: $OUT_REL"
ls -l "$OUT"
cat <<EOF

Next (see docs/releasing.md):
  git tag -s $TAG && git push origin $TAG
  gh release create $TAG $OUT_REL/* --title "Nutshell $VERSION" --notes-file release/$VERSION-notes.md
  scripts/apt-repo.sh $OUT_REL/*.deb      # then publish the APT repository
EOF
