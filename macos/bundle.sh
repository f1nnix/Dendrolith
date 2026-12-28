#!/bin/sh
# Builds target/Dendrolith.app.
#   macos/bundle.sh            for work: quick to build, slower to run
#   macos/bundle.sh --release  for use
set -eu
cd "$(dirname "$0")"
profile=debug
case "${1:-}" in
  --release) profile=release ;;
  "") ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac
if [ $profile = release ]; then ./build-core.sh --release; else ./build-core.sh; fi
swift build -c $profile
bin=$(swift build -c $profile --show-bin-path)/Dendrolith

id=dev.dendrolith.Dendrolith
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' ../core/Cargo.toml | head -1)
app=../target/Dendrolith.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/Dendrolith"
[ $profile = debug ] || strip -x "$app/Contents/MacOS/Dendrolith"
xcrun actool Icon/AppIcon.icon --compile "$app/Contents/Resources" --platform macosx --minimum-deployment-target 26.0 --app-icon AppIcon --output-partial-info-plist /dev/null > /dev/null

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleName</key><string>Dendrolith</string>
  <key>CFBundleDisplayName</key><string>Dendrolith</string>
  <key>CFBundleExecutable</key><string>Dendrolith</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIconName</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>ru</string></array>
  <key>LSMinimumSystemVersion</key><string>26.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Folder</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key><array><string>public.folder</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST

codesign --force --sign "${MACOS_IDENTITY:--}" --identifier "$id" "$app" 2> /dev/null
codesign --verify --strict "$app"
echo "$(cd "$app" && pwd)"
