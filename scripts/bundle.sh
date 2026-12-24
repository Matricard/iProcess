#!/bin/sh
# Builds target/iProcess.app. Pass --install to copy it to /Applications.
set -eu
cd "$(dirname "$0")/.."

cargo build --release
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/iProcess.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/iprocess "$app/Contents/MacOS/iprocess"
cp assets/iProcess.icns "$app/Contents/Resources/iProcess.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>iProcess</string>
  <key>CFBundleIdentifier</key><string>io.github.iprocess</string>
  <key>CFBundleExecutable</key><string>iprocess</string>
  <key>CFBundleIconFile</key><string>iProcess</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>fr</string></array>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "Built $app"

if [ "${1:-}" = "--install" ]; then
  rm -rf /Applications/iProcess.app
  cp -R "$app" /Applications/
  echo "Installed /Applications/iProcess.app"
fi
