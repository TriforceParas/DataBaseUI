#!/usr/bin/env bash
# Builds the installers for this OS from a release build of dbplus-app (D-01/D-03).
#
#   crates/dbplus-app/packaging/package.sh <release-dir> <out-dir> [formats]
#
# <release-dir> holds the `dbplus-app` binary (e.g. $CARGO_TARGET_DIR/release, or
# .../universal-apple-darwin/release); formats is a cargo-packager list such as "deb,appimage",
# "nsis" or "app,dmg" (default: this OS's). Needs `cargo-packager` on PATH.
#
# The binary is staged under the name the Tauri bundles used, so an upgrade replaces it in place:
# "DB+ SQL Manager(.exe)" on Windows and macOS, "db-sql-manager" on Linux.
set -euo pipefail
# Installed files must be readable (and AppRun executable) by every user.
umask 022

here="$(cd "$(dirname "$0")" && pwd)"
crate="$(dirname "$here")"
bin_dir="$(cd "$1" && pwd)"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
formats="${3:-}"

# The app's version is the workspace's ([workspace.package] in the root Cargo.toml).
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$crate/../../Cargo.toml" | head -n1)"
case "$(uname -s)" in
    Linux) name="db-sql-manager"; exe="" ;;
    Darwin) name="DB+ SQL Manager"; exe="" ;;
    MINGW* | MSYS* | CYGWIN*) name="DB+ SQL Manager"; exe=".exe" ;;
    *) echo "unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac

stage="$out/stage"
rm -rf "$stage"
mkdir -p "$stage"
cp "$bin_dir/dbplus-app$exe" "$stage/$name$exe"
# Release builds keep their symbols (useful for local profiling); installers ship without them.
case "$(uname -s)" in
    Linux) strip --strip-unneeded "$stage/$name" ;;
    Darwin) strip -x "$stage/$name" ;;
esac

native() { # cargo-packager on Windows wants Windows paths.
    if command -v cygpath > /dev/null; then cygpath -m "$1"; else printf '%s' "$1"; fi
}

config="$out/packager.toml"
sed -e "s|@VERSION@|$version|" \
    -e "s|@OUT@|$(native "$out")|" \
    -e "s|@STAGE@|$(native "$stage")|" \
    -e "s|@BINARY@|$name|" \
    -e "s|@ICONS@|$(native "$here/icons")|g" \
    "$here/packager.toml.in" > "$config"

if [ "$(uname -s)" = Linux ] && { [ -z "$formats" ] || [[ "$formats" == *appimage* ]]; }; then
    # cargo-packager downloads AppRun with mode 0764 and copies it into the AppDir, which current
    # appimagetool rejects ("users other than the one who packaged them" cannot run it). Fetch it
    # first, readable by everyone; cargo-packager reuses a file that is already there.
    tools="${XDG_CACHE_HOME:-$HOME/.cache}/.cargo-packager/AppImage"
    mkdir -p "$tools"
    arch="$(uname -m)"
    if [ ! -f "$tools/AppRun-$arch" ]; then
        curl -fsSL -o "$tools/AppRun-$arch" \
            "https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-$arch"
    fi
    chmod 755 "$tools/AppRun-$arch"
fi

# RPM is separate: cargo-packager has no RPM format.
rpm=false
packager_formats="$formats"
if [[ ",$formats," == *,rpm,* ]]; then
    rpm=true
    packager_formats="$(printf '%s' "$formats" | tr ',' '\n' | { grep -vx rpm || true; } | paste -sd, -)"
fi

if [ -n "$packager_formats" ] || ! $rpm; then
    args=(-c "$(native "$config")" --release)
    if [ -n "$packager_formats" ]; then args+=(-f "$packager_formats"); fi
    cargo-packager "${args[@]}"
fi

if $rpm; then
    # RPM versions cannot hold "-": 1.0.0-Snapshot-1 becomes 1.0.0~Snapshot.1, which (like the
    # semver pre-release) sorts before 1.0.0.
    base="${version%%-*}"
    if [ "$base" = "$version" ]; then rpm_version="$version"; else
        rpm_version="$base~$(printf '%s' "${version#*-}" | tr '-' '.')"
    fi
    cat > "$stage/db-sql-manager.desktop" <<DESKTOP
[Desktop Entry]
Categories=Development;
Comment=A desktop SQL client for MySQL, PostgreSQL, SQLite, SQL Server and Oracle.
Exec=db-sql-manager
Icon=db-sql-manager
Name=DB+ SQL Manager
Terminal=false
Type=Application
DESKTOP
    sed -e "s|@RPM_VERSION@|$rpm_version|" -e "s|@STAGE@|$stage|g" -e "s|@ICONS@|$here/icons|g" \
        "$here/rpm.toml.in" > "$out/rpm.toml"
    (cd "$crate" && cargo-generate-rpm --metadata-overwrite "$out/rpm.toml" -o "$out")
fi
