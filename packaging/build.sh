#!/usr/bin/env bash
# Builds Nova for the system this runs on, as one file to give to others:
#
#   macOS    nova-VERSION-macos.dmg
#   Windows  nova-VERSION-windows-x86_64.exe, which installs it
#   Linux    nova-VERSION-linux-ARCH.tar.gz
#
# Usage: packaging/build.sh [TARGET]...
#
# TARGET is a target of Rust. More than one is only for macOS, where the
# program then runs on both kinds of Macs. The file is put into
# target/packages.
set -euo pipefail
cd "$(dirname "$0")/.."

export CARGO_PROFILE_RELEASE_STRIP=symbols
built=${CARGO_TARGET_DIR:-target}
packages=$built/packages
icons=crates/nova-app/icons
version=$(cargo pkgid --locked --package nova-app | sed 's/.*[#@]//')

if [ $# -eq 0 ]; then
    set -- "$(rustc -vV | sed -n 's/^host: //p')"
fi

# A new folder for what goes into the file.
stage=$built/packages/stage
rm -rf "$stage"
mkdir -p "$stage"

build() {
    cargo build --locked --release --target "$1" --package nova-cli --package nova-app
}

for_macos() {
    # The oldest macOS that both kinds of Macs have.
    export MACOSX_DEPLOYMENT_TARGET=11.0
    local app=$stage/Nova.app/Contents program target parts
    mkdir -p "$app/MacOS" "$app/Resources"
    for target in "$@"; do build "$target"; done
    for program in nova nova-app; do
        parts=()
        for target in "$@"; do parts+=("$built/$target/release/$program"); done
        lipo -create -output "$app/MacOS/$program" "${parts[@]}"
    done
    sed "s/@VERSION@/$version/" packaging/Info.plist > "$app/Info.plist"
    cp "$icons/nova.icns" LICENSE "$app/Resources"
    # Not with the name of a developer, but a Mac runs nothing without any.
    codesign --force --sign - "$app/MacOS/nova"
    codesign --force --sign - "$stage/Nova.app"
    ln -s /Applications "$stage/Applications"
    hdiutil create -quiet -ov -format UDZO -volname Nova -srcfolder "$stage" \
        "$packages/nova-$version-macos.dmg"
}

for_linux() {
    build "$1"
    local name=nova-$version-linux-${1%%-*}
    # Laid out like ~/.local and /usr/local, to be unpacked there.
    local root=$stage/$name
    install -D -m 755 -t "$root/bin" "$built/$1/release/nova" "$built/$1/release/nova-app"
    install -D -m 644 -t "$root/share/applications" packaging/nova-eda.desktop
    install -D -m 644 "$icons/nova.png" "$root/share/icons/hicolor/256x256/apps/nova-eda.png"
    install -D -m 644 -t "$root/share/doc/nova-eda" LICENSE
    tar -C "$stage" --owner=0 --group=0 -czf "$packages/$name.tar.gz" "$name"
}

for_windows() {
    local kits='/c/Program Files (x86)/Windows Kits/10/bin'
    local inno='/c/Program Files (x86)/Inno Setup 6/ISCC.exe'
    local rc
    rc=$(ls -d "$kits"/10.*/x64/rc.exe | sort -V | tail -n 1)
    stage=$(cygpath -am "$stage")
    # So that options like /fo are not taken for paths.
    export MSYS_NO_PATHCONV=1

    # Its icon and its version, as the Explorer shows them.
    cp "$icons/nova.ico" "$stage"
    sed -e "s/@VERSION@/$version/" -e "s/@NUMBERS@/${version//./,},0/" \
        packaging/nova.rc > "$stage/nova.rc"
    "$rc" /nologo /fo "$stage/nova.res" "$stage/nova.rc"
    # Not every Windows has the runtime library of Visual C++.
    export RUSTFLAGS="-C target-feature=+crt-static"
    cargo build --locked --release --target "$1" --package nova-cli
    cargo rustc --locked --release --target "$1" --package nova-app --bin nova-app \
        -- -C "link-arg=$stage/nova.res"
    cp "$built/$1/release/nova.exe" "$built/$1/release/nova-app.exe" LICENSE "$stage"
    "$inno" /Q "/DVersion=$version" "/DStage=$stage" \
        "/O$(cygpath -aw "$packages")" "/Fnova-$version-windows-${1%%-*}" packaging/nova.iss
}

case $(uname -s) in
    Darwin) for_macos "$@" ;;
    Linux) for_linux "$1" ;;
    MINGW* | MSYS*) for_windows "$1" ;;
    *)
        echo "there is no package for this system" >&2
        exit 1
        ;;
esac
rm -rf "$stage"
ls -l "$packages"
