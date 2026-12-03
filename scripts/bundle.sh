#!/bin/sh
# Builds target/release/20-20-20.app.
# With --install, also copies it to /Applications and (re)starts it.
set -eu
cd "$(dirname "$0")/.."

APP_NAME="20-20-20"
BIN="twenty-twenty-twenty"
APP="target/release/$APP_NAME.app"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

cargo build --release

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/release/$BIN" "$APP/Contents/MacOS/$BIN"
cp packaging/Info.plist "$APP/Contents/Info.plist"
cp packaging/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" \
                        -c "Set :CFBundleVersion $VERSION" "$APP/Contents/Info.plist"

# Ad-hoc signature: enough to run locally. macOS ties camera permission to the
# signature, so it may ask again after a rebuild.
codesign --force --sign - --identifier local.twenty-twenty-twenty "$APP"
echo "Built $APP"

if [ "${1:-}" = "--install" ]; then
    pkill -x "$BIN" 2>/dev/null && sleep 1 || true
    rm -rf "/Applications/$APP_NAME.app"
    cp -R "$APP" /Applications/
    open "/Applications/$APP_NAME.app"
    echo "Installed and started /Applications/$APP_NAME.app"
fi
