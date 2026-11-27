#!/bin/zsh
# Builds "RuneLite Accounts.app", ad-hoc signs it and installs it to ~/Applications.
#   ./build.sh          build + install
#   ./build.sh test     run the unit tests only
#   ./build.sh bundle   build the .app into ./build without installing
set -euo pipefail
cd "${0:a:h}"

APP_NAME="RuneLite Accounts"
EXE_NAME="RuneLiteAccounts"
BUNDLE_ID="io.github.nobluejeans.runelite-accounts"
VERSION="1.0.0"
BUILD_DIR="$PWD/build"
APP="$BUILD_DIR/$APP_NAME.app"
INSTALL_DIR="$HOME/Applications"

# Command Line Tools keep the Swift Testing macro plugin in a subfolder SwiftPM doesn't search.
TESTING_PLUGINS="$(dirname "$(xcrun --find swift)")/../lib/swift/host/plugins/testing"

run_tests() {
  echo "==> Running tests"
  if [[ -d "$TESTING_PLUGINS" ]]; then
    swift test -Xswiftc -plugin-path -Xswiftc "$TESTING_PLUGINS"
  else
    swift test
  fi
}

if [[ "${1:-}" == "test" ]]; then
  run_tests
  exit 0
fi

run_tests

echo "==> Building release binary"
swift build -c release --product "$EXE_NAME"
BIN="$(swift build -c release --show-bin-path)/$EXE_NAME"

echo "==> Assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$EXE_NAME"

ICONSET="$BUILD_DIR/AppIcon.iconset"
rm -rf "$ICONSET"
if swift scripts/make-icon.swift "$ICONSET" && iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"; then
  ICON_KEY="<key>CFBundleIconFile</key><string>AppIcon</string>"
else
  echo "    (icon generation failed; continuing without an icon)"
  ICON_KEY=""
fi
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key><string>$EXE_NAME</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
  $ICON_KEY
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

echo "==> Ad-hoc signing (hardened runtime)"
codesign --force --sign - --options runtime --timestamp=none "$APP"
codesign --verify --strict "$APP"

if [[ "${1:-}" == "bundle" ]]; then
  echo "Built $APP"
  exit 0
fi

echo "==> Installing to $INSTALL_DIR"
mkdir -p "$INSTALL_DIR"
if pgrep -x "$EXE_NAME" >/dev/null; then
  echo "    quitting the running copy"
  pkill -x "$EXE_NAME" || true
  sleep 1
fi
rm -rf "$INSTALL_DIR/$APP_NAME.app"
ditto "$APP" "$INSTALL_DIR/$APP_NAME.app"
echo "Installed $INSTALL_DIR/$APP_NAME.app"
echo "Start it with:  open \"$INSTALL_DIR/$APP_NAME.app\""
