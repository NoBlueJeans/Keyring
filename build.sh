#!/bin/zsh
# Builds "Keyring.app", ad-hoc signs it and installs it to ~/Applications.
#   ./build.sh          build + install
#   ./build.sh test     run the unit tests only
#   ./build.sh bundle   build the .app into ./build without installing
#   ./build.sh release  universal (Apple Silicon + Intel) build, zipped for a GitHub release
set -euo pipefail
cd "${0:a:h}"

APP_NAME="Keyring"
EXE_NAME="Keyring"
BUNDLE_ID="io.github.nobluejeans.runelite-accounts"
VERSION="1.5.1"
BUILD_DIR="$PWD/build"
APP="$BUILD_DIR/$APP_NAME.app"
# Install where Keyring already lives (e.g. /Applications for a downloaded copy), else ~/Applications.
if [[ -d "/Applications/Keyring.app" ]]; then
  INSTALL_DIR="/Applications"
else
  INSTALL_DIR="$HOME/Applications"
fi

# Command Line Tools keep the Swift Testing macro plugin in a subfolder SwiftPM doesn't search.
TESTING_PLUGINS="$(dirname "$(xcrun --find swift)")/../lib/swift/host/plugins/testing"

# Writes <file>.sig with the update-signing key from the login Keychain (see scripts/release-signer.swift),
# then checks it against the public key built into the app. The private key only ever travels
# through a pipe; it is never printed or written to disk.
UPDATE_KEY_SERVICE="io.github.nobluejeans.keyring.update-signing-key"
sign_release_file() {
  local platform="$1" version="$2" file="$3"
  local signer="$BUILD_DIR/release-signer"
  mkdir -p "$BUILD_DIR"
  if [[ ! -x "$signer" || scripts/release-signer.swift -nt "$signer" ]]; then
    swiftc -O -o "$signer" scripts/release-signer.swift
  fi
  security find-generic-password -s "$UPDATE_KEY_SERVICE" -a ed25519 -w | "$signer" sign "$platform" "$version" "$file" >/dev/null
  local pub
  pub=$(sed -n 's/.*publicKeyBase64 = "\(.*\)".*/\1/p' Sources/KeyringCore/UpdateInstaller.swift)
  "$signer" verify "$pub" "$file"
}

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

if [[ "${1:-}" == "release" ]]; then
  # Universal (Apple Silicon + Intel) build for publishing. Source paths are remapped and debug
  # symbols stripped so the binary doesn't contain this Mac's username or folder layout.
  echo "==> Building universal release binary"
  BIN="$BUILD_DIR/$EXE_NAME-universal"
  mkdir -p "$BUILD_DIR"
  SLICES=()
  for arch in arm64 x86_64; do
    swift build -c release --product "$EXE_NAME" --triple "$arch-apple-macosx14.0" --scratch-path ".build/rel-$arch" \
      -Xswiftc -file-prefix-map -Xswiftc "$PWD=." -Xswiftc -debug-prefix-map -Xswiftc "$PWD=." \
      -Xswiftc -file-prefix-map -Xswiftc "$HOME=~"
    SLICES+=("$(swift build -c release --triple "$arch-apple-macosx14.0" --scratch-path ".build/rel-$arch" --show-bin-path)/$EXE_NAME")
  done
  lipo -create -output "$BIN" "${SLICES[@]}"
  strip -S -x "$BIN"
else
  echo "==> Building release binary"
  swift build -c release --product "$EXE_NAME"
  BIN="$(swift build -c release --show-bin-path)/$EXE_NAME"
fi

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

# Sign with the maintainer's self-made "Keyring Code Signing" certificate when it's in the Keychain:
# every build then has the same identity, so Keychain access and in-app updates keep working.
# Without it (e.g. someone else building from source) the app is ad-hoc signed.
SIGN_IDENTITY="Keyring Code Signing"
if security find-certificate -c "$SIGN_IDENTITY" >/dev/null 2>&1; then
  echo "==> Signing with \"$SIGN_IDENTITY\" (hardened runtime)"
  codesign --force --sign "$SIGN_IDENTITY" --options runtime --timestamp=none "$APP"
else
  if [[ "${1:-}" == "release" ]]; then
    echo "!! Releases must be signed with \"$SIGN_IDENTITY\", which isn't in this Keychain." >&2
    exit 1
  fi
  echo "==> Ad-hoc signing (hardened runtime)"
  codesign --force --sign - --options runtime --timestamp=none "$APP"
fi
codesign --verify --strict "$APP"

if [[ "${1:-}" == "bundle" ]]; then
  echo "Built $APP"
  exit 0
fi

if [[ "${1:-}" == "release" ]]; then
  echo "==> Checking the bundle for local paths"
  if LC_ALL=C grep -r -a -l -i -e "$HOME" -e "$PWD" -e "/Users/$USER" "$APP" >/dev/null; then
    echo "!! The app contains a local path from this Mac; refusing to package it." >&2
    exit 1
  fi
  ZIP="$BUILD_DIR/Keyring-$VERSION-macOS.zip"
  rm -f "$ZIP"
  xattr -cr "$APP"
  ditto -c -k --norsrc --noextattr --keepParent "$APP" "$ZIP"
  ( cd "$BUILD_DIR" && shasum -a 256 "${ZIP:t}" > "${ZIP:t}.sha256" )
  echo "==> Signing the release for in-app updates"
  sign_release_file macos "$VERSION" "$ZIP"
  echo "Packaged $ZIP (+ .sha256, .sig)"
  cat "$ZIP.sha256"
  exit 0
fi

echo "==> Installing to $INSTALL_DIR"
mkdir -p "$INSTALL_DIR"
if pgrep -x "$EXE_NAME" >/dev/null; then
  echo "    quitting the running copy"
  pkill -x "$EXE_NAME" || true
  sleep 1
fi
# Before the rename the app was "RuneLite Accounts"; remove that copy so there's only one.
if pgrep -x "RuneLiteAccounts" >/dev/null; then
  pkill -x "RuneLiteAccounts" || true
  sleep 1
fi
if [[ -d "$INSTALL_DIR/RuneLite Accounts.app" ]]; then
  echo "    removing the old RuneLite Accounts.app"
  rm -rf "$INSTALL_DIR/RuneLite Accounts.app"
fi
rm -rf "$INSTALL_DIR/$APP_NAME.app"
ditto "$APP" "$INSTALL_DIR/$APP_NAME.app"
echo "Installed $INSTALL_DIR/$APP_NAME.app"
echo "Start it with:  open \"$INSTALL_DIR/$APP_NAME.app\""
