# Releasing Nutshell

This is the maintainer checklist for cutting a release: version bump, build,
signing, the update manifest (`latest.json`), GitHub release and the APT
repository. Nothing in the scripts uploads anything; publishing is a separate,
deliberate step.

## Keys

Two independent keys are involved. **Neither secret key may ever be committed**
(`.gitignore` blocks `*.key` and `*.password`, but don't rely on it).

| Key | Purpose | Secret part | Public part |
|---|---|---|---|
| minisign (Ed25519) release key | Signs every release artifact. The app only installs updates signed by it. | `~/.config/nutshell-release/nutshell-release.key` (+ `.password`) | `keys/nutshell-release.pub`, compiled into the app |
| GPG APT key | Signs the APT repository metadata (`InRelease`, `Release.gpg`). | maintainer's GnuPG keyring | `nutshell-archive-keyring.gpg` published with the repository |

### The minisign release key

Created once with:

```sh
cargo run --release --manifest-path tools/release-sign/Cargo.toml -- \
  keygen ~/.config/nutshell-release/nutshell-release.key keys/nutshell-release.pub
```

The secret key file is password-encrypted. `keygen` stores a random password
in `nutshell-release.key.password` (mode 0600) unless `NUTSHELL_SIGN_PASSWORD`
is set; `release-sign sign` reads the password from `NUTSHELL_SIGN_PASSWORD`
or that file.

**Back it up now.** If the release key is lost, existing installations can
no longer be updated through the in-app updater (they would need a manual
reinstall of a build containing a new public key). If it leaks, an attacker
could sign packages the app accepts.

- Copy `nutshell-release.key` **and** `nutshell-release.key.password` to two
  offline places (e.g. an encrypted USB stick and a password manager's file
  attachment). Store the password separately from the key file if you can.
- Verify the backup: `release-sign verify keys/nutshell-release.pub <file>` on
  a file you signed with the restored copy.
- For CI signing, store the key file contents and the password as two
  separate secrets (`NUTSHELL_SIGN_PASSWORD` for the password).

Rotating the key: generate a new pair, ship a release signed with the **old**
key whose binary contains the **new** public key, and sign everything after
that with the new key.

### The APT repository GPG key

A dedicated signing key, not your personal key:

```sh
gpg --quick-gen-key 'Nutshell APT repository <REPLACE-WITH-CONTACT>' ed25519 sign 3y
gpg --list-secret-keys --with-colons | awk -F: '/^fpr/ {print $10}'   # the fingerprint
gpg --export-secret-keys --armor <FPR> > nutshell-apt-secret.asc       # backup: store offline, then delete
```

Extend its expiry (`gpg --quick-set-expire <FPR> 3y`) and re-publish the
repository before it expires, or `apt update` starts failing for users.

## Cutting a release

1. **Bump the version** in `Cargo.toml` (`[workspace.package] version`), add a
   `<release>` entry to
   `integrations/linux/io.github.raunaksahahere.Nutshell.metainfo.xml`, and
   move the "Unreleased" notes in `CHANGELOG.md` under `## [X.Y.Z] - date`.
   Commit.
2. **Build the container image** (first time, or after changing the Dockerfile):
   ```sh
   docker build --build-arg UBUNTU_MIRROR=http://mirrors.edge.kernel.org/ubuntu \
     -t nutshell-build -f docker/build.Dockerfile docker
   ```
3. **Build, sign and verify:**
   ```sh
   scripts/release.sh X.Y.Z
   ```
   It refuses to run with uncommitted changes or a version that doesn't match
   `Cargo.toml`, then:
   - builds `nutshell_X.Y.Z_amd64.deb` in the Ubuntu 22.04 container
     (`packaging/linux/build-deb.sh`, `cargo build --locked`), printing the
     lintian report;
   - builds the Windows installer with `scripts/build-windows.sh` if that
     script exists and `makensis` is installed (see [windows.md](windows.md));
   - signs every artifact with `tools/release-sign` (`<file>.minisig`) and
     checks each signature against `keys/nutshell-release.pub`;
   - writes `latest.json` (below), signs it, writes and signs `SHA256SUMS`;
   - verifies the whole directory **with the app's own updater code**:
     `NUTSHELL_RELEASE_DIR=release/X.Y.Z cargo test -p nutshell-core --test release_manifest -- --ignored`
     parses `latest.json` as `updater::Manifest`, checks every artifact's
     size, SHA-256 and signature with `updater::verify`, and runs
     `check_url` + `download_verified` for this platform over a loopback
     HTTP server.

   Output: `release/X.Y.Z/` and the extracted notes in `release/X.Y.Z-notes.md`.
4. **Test the package** on clean systems:
   ```sh
   packaging/linux/test-deb.sh release/X.Y.Z/nutshell_X.Y.Z_amd64.deb
   ```
   and do a manual smoke test on a GNOME desktop (shortcut, Files selection,
   a LibreOffice, a Poppler and an FFmpeg conversion, update check).
5. **Publish the GitHub release** (the manifest URL the app polls is
   `…/releases/latest/download/latest.json`, so the release must be marked
   _latest_ and contain `latest.json`):
   `scripts/release.sh` builds and signs the Windows installer too (when
   `makensis` is installed), so the release starts with the .deb, the .exe
   and a `latest.json` that lists both; CI adds the macOS app.
   ```sh
   git tag -s vX.Y.Z -m "Nutshell X.Y.Z" && git push origin vX.Y.Z
   gh release create vX.Y.Z release/X.Y.Z/* --title "Nutshell X.Y.Z" \
     --notes-file release/X.Y.Z-notes.md --latest
   ```
6. **Installers from CI.** Publishing the release starts
   `.github/workflows/installers.yml`. It builds the Windows installer
   (cross-built on Ubuntu with `scripts/build-windows.sh`) and the universal
   macOS app (`scripts/build-macos.sh` on a macOS runner) and attaches them.
   With the repository secrets `NUTSHELL_SIGN_KEY` (the contents of
   `nutshell-release.key`) and `NUTSHELL_SIGN_PASSWORD` set, it also signs
   them, adds `windows-x86_64-nsis`, `darwin-aarch64-dmg` and
   `darwin-x86_64-dmg` to `latest.json`, regenerates and re-signs
   `SHA256SUMS`, and checks the result with the updater's own test before
   uploading. Without the secrets, installers not already on the release are
   attached unsigned; ones release.sh signed are left as they are:
   ```sh
   gh secret set NUTSHELL_SIGN_KEY < ~/.config/nutshell-release/nutshell-release.key
   gh secret set NUTSHELL_SIGN_PASSWORD < ~/.config/nutshell-release/nutshell-release.key.password
   ```
   Re-run it for an existing release from Actions → installers → Run workflow.
7. **Update the APT repository** (below), once it is set up. It is not
   published yet, so the README doesn't advertise it.

## latest.json

The update manifest parsed by `crates/nutshell-core/src/updater/mod.rs`
(`Manifest` / `Artifact`):

```json
{
  "version": "1.0.0",
  "notes": "Markdown release notes (from CHANGELOG.md)",
  "pub_date": "2026-12-01T12:00:00Z",
  "platforms": {
    "linux-x86_64-deb": {
      "url": "https://github.com/raunaksahahere/nutshell/releases/download/v1.0.0/nutshell_1.0.0_amd64.deb",
      "sha256": "<hex sha256 of the file>",
      "signature": "<full contents of nutshell_1.0.0_amd64.deb.minisig>",
      "size": 1234567
    },
    "windows-x86_64-nsis": { "url": "…/Nutshell-1.0.0-x64-setup.exe", "sha256": "…", "signature": "…", "size": 0 }
  }
}
```

- Platform keys are `updater::platform_key()`: `linux-<arch>-deb` and, for the
  NSIS installer, `windows-x86_64-nsis`.
- `version` must be newer (semver) than the installed version for the app to
  offer it; pre-releases are never newer than the release they precede.
- The app accepts an artifact only if both the SHA-256 and the minisign
  signature (against the key compiled into the app) match. `latest.json` is
  itself signed (`latest.json.minisig`) for people verifying by hand, but the
  security of the updater rests on the per-artifact signatures.
- Install method matters: an installation from the APT repository is only
  notified (updates come through `apt`); a standalone `.deb` installation
  downloads, verifies and hands the package to GNOME Software / `pkexec apt-get`.

To test an update flow against a staging manifest, run the app with
`NUTSHELL_UPDATE_URL=http://127.0.0.1:8000/latest.json` (HTTPS or loopback only).

## The APT repository

`scripts/apt-repo.sh` builds a static, signed repository:

```sh
NUTSHELL_APT_GPG_KEY=<FPR> scripts/apt-repo.sh --out ../nutshell-apt release/X.Y.Z/nutshell_X.Y.Z_amd64.deb
```

```text
pool/main/n/nutshell/nutshell_X.Y.Z_amd64.deb        all versions ever added (never replaced)
dists/stable/InRelease, Release, Release.gpg         signed metadata
dists/stable/main/binary-amd64/Packages{,.gz}
nutshell-archive-keyring.gpg / .asc                  public key users install
nutshell.sources                                     deb822 source users install
.nojekyll
```

Run it on a checkout of the published repository so older versions stay in
`pool/` (users can downgrade, and partial mirrors stay consistent). The script
refuses to replace an existing `.deb` with different contents — bump the
version instead. If the key has a passphrase, set `NUTSHELL_APT_GPG_PASSPHRASE`
(or let gpg-agent prompt). `NUTSHELL_APT_URL` sets the URL written to
`nutshell.sources` (default `https://raunaksahahere.github.io/nutshell`).

`packaging/linux/test-apt-repo.sh` exercises the whole flow with a throwaway
key: it builds a repository, installs it in a fresh `ubuntu:24.04` container
as a `file:` source with `Signed-By`, runs `apt update && apt install nutshell`,
and checks that apt rejects the repository when `Signed-By` points at a
different key.

### Hosting on GitHub Pages

The repository is plain static files, so GitHub Pages works well:

1. Create a branch `gh-pages` (or a separate repository) holding only the
   output of `apt-repo.sh`. With a separate worktree:
   ```sh
   git worktree add ../nutshell-apt gh-pages      # first time: git switch --orphan gh-pages in a new worktree
   NUTSHELL_APT_GPG_KEY=<FPR> scripts/apt-repo.sh --out ../nutshell-apt release/X.Y.Z/*.deb
   cd ../nutshell-apt && git add -A && git commit -m "Nutshell X.Y.Z" && git push origin gh-pages
   ```
2. In the GitHub repository settings → Pages, serve from the `gh-pages`
   branch, root folder. The repository is then at
   `https://raunaksahahere.github.io/nutshell/` — the URL used in the README
   and in `nutshell.sources`.
3. Limits to keep in mind: GitHub Pages sites should stay under 1 GB and files
   under 100 MB; prune very old versions from `pool/` (and re-run the script)
   if the site grows too large. Alternatively host `pool/` on the GitHub
   release assets and only the metadata on Pages — not needed at current sizes.

Users then install with the commands in the README's
[APT repository](../README.md#ubuntu--debian-apt-repository-automatic-updates) section.
The app detects an APT installation by the presence of
`/etc/apt/sources.list.d/nutshell.sources` (or `nutshell.list`), so keep that
file name in the instructions.
