# Releasing DB+ SQL Manager

Releases are built by `.github/workflows/release.yml` from a `v<version>` tag, or by hand from
the Actions tab (draft by default).

## What a release contains

| File                                       | For                                    | Updated in-app by                       |
| ------------------------------------------ | -------------------------------------- | --------------------------------------- |
| `DB-SQL-Manager_<v>_x64-setup.exe`         | Windows (per-user NSIS, no admin)      | running it passively (`/P /R`)          |
| `DB-SQL-Manager_<v>_universal.dmg`         | macOS first install (not code-signed)  | —                                       |
| `DB-SQL-Manager_<v>_universal.app.tar.gz`  | macOS updates                          | replacing the `.app` bundle             |
| `DB-SQL-Manager_<v>_amd64.AppImage`        | Linux, any distro                      | replacing the AppImage file             |
| `DB-SQL-Manager_<v>_amd64.deb`             | Debian / Ubuntu                        | `pkexec dpkg -i` (asks for a password)  |
| `DB-SQL-Manager_<v>_x86_64.rpm`            | Fedora / openSUSE                      | `pkexec rpm -U` (asks for a password)   |
| `*.sig`, `latest.json`                     | the updater                            | —                                       |

`latest.json` has the Tauri updater's format, and every `.sig` is made with the Tauri updater key
(`TAURI_SIGNING_PRIVATE_KEY`, kept from the Tauri app; its public half is
`dbplus_core::features::updater::PUBLIC_KEY`, identical to the Tauri app's `plugins.updater.pubkey`). Installed Tauri
builds and GPUI builds therefore both update from it. The product name, identifier
(`com.dbplus.sqlmanager`) and data folder are the Tauri app's, so settings, connections and
keyring entries carry over.

The updater follows `releases/latest/download/latest.json`, which GitHub serves only from the
newest **full** release. Pre-releases (versions with a `-suffix`) are published but not offered
to installed copies, as with the Tauri app.

## Steps

1. Set `version` in `crates/dbplus-app/Cargo.toml` (and `crates/dbplus-core/Cargo.toml` to keep
   them together), run `cargo update -w` so `Cargo.lock` matches, commit, and push.
2. Either push a tag `v<version>` (publishes at once; a `-suffix` version is a pre-release), or
   run **Signed desktop release** from the Actions tab with the same version and **draft** on,
   check the installers, then publish the draft by hand. Prefer the draft for a first release on
   a new pipeline.
3. The run repeats CI on all three systems, builds the installers on Ubuntu 22.04, Windows and
   macOS, signs the updater files, writes `latest.json`, and creates the release.

## Building installers locally

```bash
cargo install cargo-packager --locked --version 0.11.8          # all systems
cargo install cargo-generate-rpm --locked --version 0.21.1      # Linux, for .rpm
cargo build -p dbplus-app --release
crates/dbplus-app/packaging/package.sh "${CARGO_TARGET_DIR:-target}/release" /tmp/dbplus-out deb,rpm,appimage
```

Local Linux packages need the glibc of the machine that built them (Fedora 45: 2.44); release
builds come from Ubuntu 22.04 for that reason. On distributions with very new toolchains,
linuxdeploy's bundled `strip` cannot read the system libraries: set `NO_STRIP=1`.

## Trying an update locally

`DBPLUS_UPDATE_ENDPOINT` points the updater at another `latest.json`. The download is still
checked against the built-in key, so the test release must be signed with the real key, or use
the test below, which takes the key as a parameter.

```bash
# A throwaway key, a "new version", and a manifest for it
cargo packager signer generate --path /tmp/upd/test.key --password pw --ci
cp some.AppImage /tmp/upd/new.AppImage
cargo packager signer sign -k "$(cat /tmp/upd/test.key)" --password pw /tmp/upd/new.AppImage
# write /tmp/upd/latest.json: version above Cargo.toml's, platform linux-x86_64-appimage,
# url http://127.0.0.1:48713/new.AppImage, signature = contents of new.AppImage.sig
python3 -m http.server 48713 --bind 127.0.0.1 --directory /tmp/upd &

# Check, download with progress, verify, refuse the wrong key, swap an AppImage
DBPLUS_UPDATE_ENDPOINT=http://127.0.0.1:48713/latest.json DBPLUS_SIGNING_PUBKEY=/tmp/upd/test.key.pub \
  cargo test -p dbplus-app --release --lib updater::tests::an_update_installs -- --ignored
```

With a release signed by the real key, run an AppImage with
`DBPLUS_UPDATE_ENDPOINT=<url of its latest.json>` and use **Check for updates** on the welcome
screen to see the whole flow, including the window and the relaunch.
