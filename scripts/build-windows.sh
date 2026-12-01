#!/usr/bin/env bash
# Cross-build the Windows installer on Linux:  release/Nutshell-<version>-x64-setup.exe
#
#   scripts/build-windows.sh [VERSION]             cargo build (x86_64-pc-windows-gnu) + makensis
#   scripts/build-windows.sh [VERSION] --exe PATH  package an already-built nutshell.exe
#
# VERSION defaults to the workspace version in Cargo.toml and must match it
# (release.sh passes it explicitly).
#
# Environment:
#   CARGO_FLAGS        extra flags for `cargo build` (e.g. --locked)
#   CARGO_TARGET_DIR   cargo's target directory (default: ./target)
#   NUTSHELL_OUT_DIR   output directory, relative to the repository root (default: release)
#
# Needs: rustup target x86_64-pc-windows-gnu, mingw-w64 (x86_64-w64-mingw32-gcc), nsis (makensis).
# The installer script is packaging/windows/nutshell.nsi.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET=x86_64-pc-windows-gnu
VERSION=""
EXE=""
while [ $# -gt 0 ]; do
  case "$1" in
    --exe) EXE="$2"; shift ;;
    --exe=*) EXE="${1#*=}" ;;
    -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
    -*) echo "unknown option: $1" >&2; exit 2 ;;
    *) [ -z "$VERSION" ] || { echo "unexpected argument: $1" >&2; exit 2; }; VERSION="${1#v}" ;;
  esac
  shift
done

CARGO_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml")"
VERSION="${VERSION:-$CARGO_VERSION}"
if [ "$VERSION" != "$CARGO_VERSION" ]; then
  echo "version $VERSION doesn't match Cargo.toml ($CARGO_VERSION)" >&2
  exit 1
fi
command -v makensis >/dev/null || { echo "makensis not found (install nsis)" >&2; exit 1; }

if [ -z "$EXE" ]; then
  # shellcheck disable=SC2086 # CARGO_FLAGS is a list of flags
  (cd "$ROOT" && cargo build --release -p nutshell --target "$TARGET" ${CARGO_FLAGS:-})
  EXE="${CARGO_TARGET_DIR:-$ROOT/target}/$TARGET/release/nutshell.exe"
fi
[ -f "$EXE" ] || { echo "no executable at $EXE" >&2; exit 1; }

OUT_DIR="$ROOT/${NUTSHELL_OUT_DIR:-release}"
mkdir -p "$OUT_DIR"
OUTFILE="$OUT_DIR/Nutshell-$VERSION-x64-setup.exe"
# The version resource needs four numbers: 1.2.3-beta.1 -> 1.2.3.0
VI_VERSION="${VERSION%%[-+]*}.0"

makensis -V2 -INPUTCHARSET UTF8 \
  -DVERSION="$VERSION" -DVI_VERSION="$VI_VERSION" \
  -DEXE="$(realpath "$EXE")" -DOUTFILE="$OUTFILE" \
  "$ROOT/packaging/windows/nutshell.nsi"
echo "$OUTFILE"
