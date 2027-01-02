#!/bin/bash
set -euo pipefail

export CARGO_TERM_COLOR=always
export MACOSX_DEPLOYMENT_TARGET=11.0
VERSION=1.0.0
ENABLE_STEAM=${ENABLE_STEAM:-true}
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)

ICON_SOURCE="assets/images/app_icon.png"
if [ ! -f "$ICON_SOURCE" ]; then
    echo "Missing $ICON_SOURCE. Check out the asset submodule." >&2
    exit 1
fi

CARGO_FLAGS=(--release --locked)
if [ "$ENABLE_STEAM" != "true" ]; then
    CARGO_FLAGS+=(--no-default-features)
fi
for triple in "${TARGETS[@]}"; do
    cargo build "${CARGO_FLAGS[@]}" --target "$triple"
done

APP_NAME="KeystoneCC.app"
OUTPUT_DIR="target/release/$APP_NAME"
CONTENTS_DIR="$OUTPUT_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

echo "Creating app bundle structure..."
rm -rf "$OUTPUT_DIR"
mkdir -p "$MACOS_DIR"
mkdir -p "$RESOURCES_DIR"

# Create Info.plist
cat > "$CONTENTS_DIR/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>keystone-cc</string>
    <key>CFBundleIdentifier</key>
    <string>com.meowtaverse-games.keystone-cc</string>
    <key>CFBundleName</key>
    <string>keystone: call of cats</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>LSMinimumSystemVersion</key>
    <string>$MACOSX_DEPLOYMENT_TARGET</string>
</dict>
</plist>
EOF

lipo -create target/aarch64-apple-darwin/release/keystone-cc \
    target/x86_64-apple-darwin/release/keystone-cc -output "$MACOS_DIR/keystone-cc"
chmod +x "$MACOS_DIR/keystone-cc"

if [ "$ENABLE_STEAM" = "true" ]; then
    for triple in "${TARGETS[@]}"; do
        find "target/$triple/release/build" -name libsteam_api.dylib -exec cp {} "$MACOS_DIR/" \;
    done
fi

cp -RL assets "$RESOURCES_DIR/"
echo "Creating AppIcon.icns from $ICON_SOURCE..."
ICONSET_DIR="target/release/AppIcon.iconset"
mkdir -p "$ICONSET_DIR"

# Generate icons of various sizes
sips -z 16 16     "$ICON_SOURCE" --out "$ICONSET_DIR/icon_16x16.png" > /dev/null
sips -z 32 32     "$ICON_SOURCE" --out "$ICONSET_DIR/icon_16x16@2x.png" > /dev/null
sips -z 32 32     "$ICON_SOURCE" --out "$ICONSET_DIR/icon_32x32.png" > /dev/null
sips -z 64 64     "$ICON_SOURCE" --out "$ICONSET_DIR/icon_32x32@2x.png" > /dev/null
sips -z 128 128   "$ICON_SOURCE" --out "$ICONSET_DIR/icon_128x128.png" > /dev/null
sips -z 256 256   "$ICON_SOURCE" --out "$ICONSET_DIR/icon_128x128@2x.png" > /dev/null
sips -z 256 256   "$ICON_SOURCE" --out "$ICONSET_DIR/icon_256x256.png" > /dev/null
sips -z 512 512   "$ICON_SOURCE" --out "$ICONSET_DIR/icon_256x256@2x.png" > /dev/null
sips -z 512 512   "$ICON_SOURCE" --out "$ICONSET_DIR/icon_512x512.png" > /dev/null
sips -z 1024 1024 "$ICON_SOURCE" --out "$ICONSET_DIR/icon_512x512@2x.png" > /dev/null

# Create icns file
iconutil -c icns "$ICONSET_DIR" -o "$RESOURCES_DIR/AppIcon.icns"

# Cleanup
rm -rf "$ICONSET_DIR"

xattr -cr "$OUTPUT_DIR"
if [ -f "$MACOS_DIR/libsteam_api.dylib" ]; then
    codesign --force --sign - "$MACOS_DIR/libsteam_api.dylib"
fi
codesign --force --sign - "$OUTPUT_DIR"

echo "App Bundle location: $OUTPUT_DIR"
