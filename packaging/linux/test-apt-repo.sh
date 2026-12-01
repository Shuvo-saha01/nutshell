#!/usr/bin/env bash
# End-to-end test of scripts/apt-repo.sh with a throwaway GPG key:
# builds a repository in a temp dir, then in a fresh container adds it as a
# file:// source with Signed-By, runs `apt update` + `apt install nutshell`,
# and checks that a repository signed by a different key is rejected.
#
#   packaging/linux/test-apt-repo.sh [path/to/nutshell_X_amd64.deb]
#
# Environment: IMAGE (default ubuntu:24.04), UBUNTU_MIRROR.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DEB="${1:-$(ls -t "$ROOT"/release/nutshell_*.deb "$ROOT"/release/*/nutshell_*.deb 2>/dev/null | head -1 || true)}"
[ -f "$DEB" ] || { echo "no .deb found" >&2; exit 1; }
IMAGE="${IMAGE:-ubuntu:24.04}"
MIRROR="${UBUNTU_MIRROR:-http://mirrors.edge.kernel.org/ubuntu}"

TMP="$(mktemp -d)"
trap 'gpgconf --homedir "$TMP/gnupg" --kill all 2>/dev/null || true; rm -rf "$TMP"' EXIT
export GNUPGHOME="$TMP/gnupg"
mkdir -m700 "$GNUPGHOME"

echo "==> throwaway signing keys"
gpg --batch --passphrase '' --quick-gen-key 'Nutshell APT test <apt-test@example.invalid>' ed25519 sign 1d 2>/dev/null
gpg --batch --passphrase '' --quick-gen-key 'Wrong key <wrong@example.invalid>' ed25519 sign 1d 2>/dev/null
FPR="$(gpg --batch --with-colons --list-secret-keys apt-test@example.invalid | awk -F: '/^fpr/ {print $10; exit}')"
WRONG="$(gpg --batch --with-colons --list-secret-keys wrong@example.invalid | awk -F: '/^fpr/ {print $10; exit}')"
echo "test key $FPR"

echo "==> scripts/apt-repo.sh"
NUTSHELL_APT_GPG_KEY="$FPR" NUTSHELL_APT_URL="file:/repo" "$ROOT/scripts/apt-repo.sh" --out "$TMP/repo" "$DEB"
# Re-running with the same .deb must be idempotent.
NUTSHELL_APT_GPG_KEY="$FPR" NUTSHELL_APT_URL="file:/repo" "$ROOT/scripts/apt-repo.sh" --out "$TMP/repo" "$DEB" >/dev/null
gpg --batch --export "$WRONG" > "$TMP/wrong-keyring.gpg"
echo "--- repository tree"
(cd "$TMP/repo" && find . -type f | sort)
echo "--- dists/stable/Release"
cat "$TMP/repo/dists/stable/Release"

echo "==> apt in $IMAGE"
docker run --rm -i -v "$TMP/repo":/repo:ro -v "$TMP/wrong-keyring.gpg":/wrong.gpg:ro -e MIRROR="$MIRROR" "$IMAGE" bash -s <<'EOS'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
for f in /etc/apt/sources.list /etc/apt/sources.list.d/ubuntu.sources; do
  [ -f "$f" ] && sed -i "s#http://archive.ubuntu.com/ubuntu#$MIRROR#g; s#http://security.ubuntu.com/ubuntu#$MIRROR#g" "$f"
done
install -m644 /repo/nutshell-archive-keyring.gpg /usr/share/keyrings/nutshell-archive-keyring.gpg
cp /repo/nutshell.sources /etc/apt/sources.list.d/nutshell.sources
cat /etc/apt/sources.list.d/nutshell.sources
apt-get update 2>&1 | grep -E 'repo|Err|W:|E:' || true
apt-cache policy nutshell
apt-get install -y --no-install-recommends nutshell > /tmp/install.log 2>&1 || { cat /tmp/install.log; exit 1; }
grep -E '^(Get|Setting up nutshell)' /tmp/install.log | grep -i nutshell
dpkg -s nutshell | grep -E '^(Status|Version)'
echo "PASS: installed from the signed file:// repository"

echo "--- negative test: same repository, wrong Signed-By key"
apt-get purge -y -qq nutshell >/dev/null
install -m644 /wrong.gpg /usr/share/keyrings/nutshell-archive-keyring.gpg
apt-get update > /tmp/update.log 2>&1 || true
if grep -qE "NO_PUBKEY|is not signed|signatures couldn't be verified" /tmp/update.log; then
  grep -E "repo" /tmp/update.log | head -5
  echo "PASS: apt rejected the repository signed by an untrusted key"
else
  cat /tmp/update.log; echo "FAIL: apt accepted a repository signed by an untrusted key"; exit 1
fi
EOS
echo "test-apt-repo: PASSED"
