#!/bin/zsh
# Builds dist/TM-80.app for Apple silicon and Intel Macs.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=14.0

for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release -p tm80 --target $target
done

app=dist/TM-80.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/TM-80" target/{aarch64,x86_64}-apple-darwin/release/tm80
cp crates/tm80-core/data/SCOWL-LICENSE.txt assets/TM-80.icns "$app/Contents/Resources/"
# The newer icon format, which recent macOS versions shape themselves. Older
# versions use the .icns file.
if xcrun --find actool >/dev/null 2>&1; then
  xcrun actool assets/TM-80.icon --compile "$app/Contents/Resources" --platform macosx \
    --minimum-deployment-target 14.0 --app-icon TM-80 \
    --output-partial-info-plist "$(mktemp)" >/dev/null
  cp assets/TM-80.icns "$app/Contents/Resources/"
else
  echo "warning: Xcode not found; recent macOS versions will show the icon on a dark tile" >&2
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>TM-80</string>
  <key>CFBundleIconFile</key><string>TM-80</string>
  <key>CFBundleIconName</key><string>TM-80</string>
  <key>CFBundleIdentifier</key><string>local.tm80.TM80</string>
  <key>CFBundleName</key><string>TM-80</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# macOS ties the Input Monitoring permission to the signature, so a stable
# identity keeps it from being asked for again after each build. A self-signed
# certificate called "TM-80 local signing" is enough, and need not be trusted.
identity=$(security find-identity -p codesigning | awk '/"TM-80 local signing"/ {print $2; exit}')
if [[ -z "$identity" ]]; then
  identity=$(security find-identity -v -p codesigning | awk '/[0-9]+\)/ {print $2; exit}')
fi
if [[ -z "$identity" ]]; then
  echo "warning: no signing identity found; macOS will ask for permission after every build" >&2
  identity=-
fi
codesign --force --options runtime --sign "$identity" "$app"
codesign --verify --strict "$app"
du -sh "$app"
