#!/bin/bash
set -euo pipefail

fail() {
    echo "Bundle verification failed: $*" >&2
    exit 1
}

app=${1:?Usage: verify_macos_bundle.sh path/to/KeystoneCC.app}
plist="$app/Contents/Info.plist"
resources="$app/Contents/Resources"

codesign --verify --deep --strict --verbose=2 "$app"
python3 - "$app" <<'PY'
from pathlib import Path
import sys

app = Path(sys.argv[1]).resolve(strict=True)
for path in app.rglob("*"):
    if path.is_symlink() and app not in path.resolve(strict=True).parents:
        sys.exit(f"Symlink escapes the bundle: {path}")
PY

plutil -lint "$plist"
check_value() {
    local value
    value=$(plutil -extract "$1" raw -o - "$plist")
    [ "$value" = "$2" ] || fail "$1 is $value, expected $2"
}
check_value CFBundleExecutable keystone-cc
check_value CFBundleVersion 1.0.0
check_value CFBundleShortVersionString 1.0.0
check_value LSMinimumSystemVersion 11.0
check_value CFBundleIconFile AppIcon
binary="$app/Contents/MacOS/keystone-cc"
if [ ! -f "$binary" ] || [ ! -x "$binary" ]; then
    fail "Missing or non-executable $binary"
fi
[ -s "$resources/AppIcon.icns" ] || fail "Missing AppIcon.icns"

diff -r assets "$resources/assets"
for dir in fonts images stages locales; do
    files=$(find "$resources/assets/$dir" -type f -print)
    [ -n "$files" ] || fail "No files in assets/$dir"
done

lipo "$binary" -verify_arch arm64 x86_64
for arch in arm64 x86_64; do
    commands=$(otool -arch "$arch" -l "$binary")
    minimum=$(awk '
        $1 == "cmd" { cmd = $2 }
        cmd == "LC_BUILD_VERSION" && $1 == "minos" { print $2 }
        cmd == "LC_VERSION_MIN_MACOSX" && $1 == "version" { print $2 }
    ' <<< "$commands")
    [ "$minimum" = "11.0" ] || fail "$arch minimum OS is '$minimum', expected 11.0"

    libraries=$(otool -arch "$arch" -L "$binary")
    while read -r dependency; do
        case "$dependency" in
            /usr/lib/*|/System/Library/*|@loader_path/*|@executable_path/*|@rpath/*) ;;
            *) fail "Unexpected $arch dependency: $dependency" ;;
        esac
    done < <(tail -n +2 <<< "$libraries")
done

echo "Verified $app"
