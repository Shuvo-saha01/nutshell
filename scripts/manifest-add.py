#!/usr/bin/env python3
"""Add signed installers to an existing update manifest.

    scripts/manifest-add.py latest.json BASE_URL KEY=FILE [KEY=FILE ...]

Each FILE must have its minisign signature next to it (FILE.minisig). Used by
.github/workflows/installers.yml after the release is published: the Linux
.deb entry written by scripts/release.sh is kept, the Windows and macOS
entries are added (or replaced). Re-sign latest.json afterwards.
"""
import hashlib
import json
import os
import sys


def main() -> None:
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    manifest_path, base, *entries = sys.argv[1:]
    with open(manifest_path, encoding="utf-8") as f:
        manifest = json.load(f)
    for entry in entries:
        key, path = entry.split("=", 1)
        with open(path, "rb") as f:
            data = f.read()
        with open(path + ".minisig", encoding="utf-8") as f:
            signature = f.read()
        manifest["platforms"][key] = {
            "url": f"{base.rstrip('/')}/{os.path.basename(path)}",
            "sha256": hashlib.sha256(data).hexdigest(),
            "signature": signature,
            "size": len(data),
        }
    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print("platforms:", ", ".join(sorted(manifest["platforms"])))


if __name__ == "__main__":
    main()
