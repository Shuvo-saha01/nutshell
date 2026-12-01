#!/usr/bin/env bash
# Build (or update) a signed APT repository containing Nutshell packages.
#
#   NUTSHELL_APT_GPG_KEY=<key id or fingerprint> scripts/apt-repo.sh [--out DIR] <deb>...
#
# Options / environment:
#   --out DIR                     repository directory (default: release/apt)
#   --suite NAME                  suite/codename (default: stable)
#   NUTSHELL_APT_GPG_KEY          signing key (required); GNUPGHOME is honoured
#   NUTSHELL_APT_GPG_PASSPHRASE   passphrase, if the key has one (loopback pinentry)
#
# Layout (static files; host anywhere, e.g. GitHub Pages — see docs/releasing.md):
#   pool/main/n/nutshell/nutshell_<ver>_<arch>.deb     every version ever added
#   dists/<suite>/{Release,InRelease,Release.gpg}
#   dists/<suite>/main/binary-<arch>/Packages{,.gz}
#   nutshell-archive-keyring.gpg / .asc                 public key for Signed-By
#   nutshell.sources                                    example deb822 source
#
# Existing pool files are kept, so running it again with a new .deb adds a
# version; indices and signatures are regenerated every time.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/release/apt"
SUITE="stable"
COMPONENT="main"
DEBS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT="$2"; shift ;;
    --suite) SUITE="$2"; shift ;;
    -h|--help) sed -n '2,22p' "$0"; exit 0 ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) [ -f "$1" ] || { echo "no such file: $1" >&2; exit 1; }
       DEBS+=("$(cd "$(dirname "$1")" && pwd)/$(basename "$1")") ;;
  esac
  shift
done
KEY="${NUTSHELL_APT_GPG_KEY:-}"
[ -n "$KEY" ] || { echo "set NUTSHELL_APT_GPG_KEY to the signing key id/fingerprint" >&2; exit 1; }
for t in apt-ftparchive gpg dpkg-deb gzip; do
  command -v "$t" >/dev/null || { echo "missing tool: $t (apt install apt-utils gnupg dpkg)" >&2; exit 1; }
done
REPO_URL="${NUTSHELL_APT_URL:-https://raunaksahahere.github.io/nutshell}"

GPG=(gpg --batch --yes --local-user "$KEY")
if [ -n "${NUTSHELL_APT_GPG_PASSPHRASE:-}" ]; then
  GPG+=(--pinentry-mode loopback --passphrase-fd 3)
fi
gpg_run() {
  if [ -n "${NUTSHELL_APT_GPG_PASSPHRASE:-}" ]; then
    "${GPG[@]}" "$@" 3<<<"$NUTSHELL_APT_GPG_PASSPHRASE"
  else
    "${GPG[@]}" "$@"
  fi
}
gpg --batch --list-secret-keys "$KEY" >/dev/null 2>&1 || { echo "secret key $KEY not found in ${GNUPGHOME:-~/.gnupg}" >&2; exit 1; }

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
cd "$OUT"

# ---- pool --------------------------------------------------------------------
for deb in "${DEBS[@]}"; do
  pkg="$(dpkg-deb -f "$deb" Package)"
  dest="pool/$COMPONENT/${pkg:0:1}/$pkg"
  mkdir -p "$dest"
  name="$(basename "$deb")"
  if [ -e "$dest/$name" ] && ! cmp -s "$deb" "$dest/$name"; then
    echo "refusing to replace $dest/$name with different contents (versions are immutable; bump the version)" >&2
    exit 1
  fi
  [ -e "$dest/$name" ] || cp "$deb" "$dest/$name"
  echo "added $dest/$name"
done
[ -d pool ] || { echo "repository is empty; pass at least one .deb" >&2; exit 1; }

# ---- indices -----------------------------------------------------------------
ARCHES="$(find pool -name '*.deb' -exec dpkg-deb -f {} Architecture \; | sort -u | tr '\n' ' ')"
# Architecture: all packages are listed in every binary-<arch> index.
ARCHES_LIST="$(printf '%s\n' $ARCHES | grep -vx all | tr '\n' ' ')"
[ -n "$ARCHES_LIST" ] || ARCHES_LIST="amd64"
rm -rf "dists/$SUITE"
for arch in $ARCHES_LIST; do
  d="dists/$SUITE/$COMPONENT/binary-$arch"
  mkdir -p "$d"
  apt-ftparchive --arch "$arch" packages pool > "$d/Packages"
  gzip -9nc "$d/Packages" > "$d/Packages.gz"
done

apt-ftparchive \
  -o APT::FTPArchive::Release::Origin="Nutshell" \
  -o APT::FTPArchive::Release::Label="Nutshell" \
  -o APT::FTPArchive::Release::Suite="$SUITE" \
  -o APT::FTPArchive::Release::Codename="$SUITE" \
  -o APT::FTPArchive::Release::Architectures="${ARCHES_LIST% }" \
  -o APT::FTPArchive::Release::Components="$COMPONENT" \
  -o APT::FTPArchive::Release::Description="Nutshell file converter" \
  release "dists/$SUITE" > "$OUT/Release.tmp"
mv "$OUT/Release.tmp" "dists/$SUITE/Release"

# ---- signatures --------------------------------------------------------------
gpg_run --clearsign -o "dists/$SUITE/InRelease" "dists/$SUITE/Release"
gpg_run --armor --detach-sign -o "dists/$SUITE/Release.gpg" "dists/$SUITE/Release"
gpg --batch --yes --export "$KEY" > nutshell-archive-keyring.gpg
gpg --batch --yes --armor --export "$KEY" > nutshell-archive-keyring.asc
gpg --batch --verify "dists/$SUITE/InRelease" 2>/dev/null || { echo "InRelease signature does not verify" >&2; exit 1; }

cat > nutshell.sources <<EOF
Types: deb
URIs: $REPO_URL
Suites: $SUITE
Components: $COMPONENT
Signed-By: /usr/share/keyrings/nutshell-archive-keyring.gpg
EOF
touch .nojekyll   # GitHub Pages: serve files as-is

echo "APT repository ready in $OUT"
echo "  suite $SUITE, architectures: $ARCHES_LIST"
echo "  packages:"; find pool -name '*.deb' | sort | sed 's/^/    /'
