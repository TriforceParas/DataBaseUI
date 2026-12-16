#!/usr/bin/env python3
"""D-05/D-10: writes the updater manifest (`latest.json`) for a release, in the format
tauri-plugin-updater reads, so installed Tauri builds and GPUI builds both update from it.

    latest_json.py <version> <release-download-url> <dir-with-artifacts-and-.sig-files> [notes-file]

Each signed artifact in the directory (`<file>.sig` beside `<file>`) becomes the platform entries
the Tauri updater and `dbplus_core::features::updater::artifact` look up: the installer-specific
key (`windows-x86_64-nsis`) and, for the installer each OS updates with by default, the bare one
(`windows-x86_64`). The manifest is written to `<dir>/latest.json`.
"""

import datetime
import json
import os
import sys

# (file suffix, platform keys). The bare key goes to the in-app update path: the NSIS installer on
# Windows (as `updaterJsonPreferNsis`), the AppImage on Linux, the app archive on macOS.
KINDS = [
    ("-setup.exe", ["windows-x86_64-nsis", "windows-x86_64"]),
    (".AppImage", ["linux-x86_64-appimage", "linux-x86_64"]),
    (".deb", ["linux-x86_64-deb"]),
    (".rpm", ["linux-x86_64-rpm"]),
    (
        ".app.tar.gz",
        [
            "darwin-aarch64-app",
            "darwin-aarch64",
            "darwin-x86_64-app",
            "darwin-x86_64",
            "darwin-universal-app",
            "darwin-universal",
        ],
    ),
]


def manifest(version, base_url, directory, notes=""):
    platforms = {}
    for name in sorted(os.listdir(directory)):
        signature_path = os.path.join(directory, name + ".sig")
        if not os.path.isfile(signature_path):
            continue
        for suffix, keys in KINDS:
            if name.endswith(suffix):
                with open(signature_path, encoding="utf-8") as handle:
                    signature = handle.read().strip()
                url = f"{base_url.rstrip('/')}/{name}"
                for key in keys:
                    if key in platforms:
                        raise SystemExit(f"two artifacts for {key}: {name}")
                    platforms[key] = {"signature": signature, "url": url}
                break
    if not platforms:
        raise SystemExit(f"no signed artifacts in {directory}")
    return {
        "version": version,
        "notes": notes,
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
    }


def main():
    if len(sys.argv) not in (4, 5):
        raise SystemExit(__doc__)
    version, base_url, directory = sys.argv[1:4]
    notes = ""
    if len(sys.argv) == 5:
        with open(sys.argv[4], encoding="utf-8") as handle:
            notes = handle.read()
    data = manifest(version, base_url, directory, notes)
    with open(os.path.join(directory, "latest.json"), "w", encoding="utf-8") as handle:
        json.dump(data, handle, indent=2)
        handle.write("\n")
    for key, entry in sorted(data["platforms"].items()):
        print(f"{key:24} {entry['url']}")


if __name__ == "__main__":
    main()
