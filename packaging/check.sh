#!/usr/bin/env bash
# Tries the package that packaging/build.sh made: takes the programs out of it
# as a user would, and starts them.
set -euo pipefail
cd "$(dirname "$0")/.."

packages=${CARGO_TARGET_DIR:-target}/packages
place=$(mktemp -d)

# The one file in the folder of the packages with this ending.
package() {
    local found=("$packages"/nova-*"$1")
    if [ ${#found[@]} -ne 1 ] || [ ! -f "${found[0]}" ]; then
        echo "there is not one $1 in $packages: ${found[*]}" >&2
        exit 1
    fi
    echo "${found[0]}"
}

# Starts the programs in a folder: the one for the terminal, and the window,
# which has to stay open for a while.
try() {
    local folder=$1 ending=${2:-} window
    "$folder/nova$ending" --version
    # Its settings are not those of the user.
    HOME=$place APPDATA=$place XDG_CONFIG_HOME=$place "$folder/nova-app$ending" &
    window=$!
    sleep 10
    if ! kill -0 "$window" 2> /dev/null; then
        echo "the window was closed again" >&2
        wait "$window"
        exit 1
    fi
    kill "$window"
    wait "$window" 2> /dev/null || true
    echo "the window opens"
}

on_macos() {
    local file
    file=$(package .dmg)
    hdiutil attach -quiet -nobrowse -readonly -mountpoint "$place/disk" "$file"
    trap 'hdiutil detach -quiet -force "$place/disk"' EXIT
    [ -L "$place/disk/Applications" ]
    # Taken out like by dragging it.
    cp -R "$place/disk/Nova.app" "$place"
    codesign --verify --deep --strict "$place/Nova.app"
    lipo -archs "$place/Nova.app/Contents/MacOS/nova-app"
    try "$place/Nova.app/Contents/MacOS"
}

on_linux() {
    local file
    file=$(package .tar.gz)
    tar -C "$place" --strip-components 1 -xzf "$file"
    [ -f "$place/share/applications/nova-eda.desktop" ]
    [ -f "$place/share/icons/hicolor/256x256/apps/nova-eda.png" ]
    try "$place/bin"
}

on_windows() {
    local file program
    file=$(package .exe)
    MSYS_NO_PATHCONV=1 "$file" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART \
        "/DIR=$(cygpath -aw "$place/Nova")"
    for program in nova nova-app; do
        # It is not on every Windows.
        if grep -aqi vcruntime "$place/Nova/$program.exe"; then
            echo "$program needs the runtime library of Visual C++" >&2
            exit 1
        fi
    done
    try "$place/Nova" .exe
    MSYS_NO_PATHCONV=1 "$place/Nova/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
}

case $(uname -s) in
    Darwin) on_macos ;;
    Linux) on_linux ;;
    *) on_windows ;;
esac
