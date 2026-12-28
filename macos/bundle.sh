#!/bin/sh
# Builds target/Dendrolith.app.
#   macos/bundle.sh            for work: quick to build, slower to run
#   macos/bundle.sh --release  for use
# With MACOS_IDENTITY, a "Developer ID Application" certificate in the
# keychain, it is signed so that Apple's notary service takes it; without, for
# this Mac only. BUILD_NUMBER is the build's number, 1 if not given.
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
# Whole paths: a service of Xcode does this, and it may have been started in another folder.
said=$(xcrun actool "$PWD/Icon/AppIcon.icon" --compile "$(cd "$app" && pwd)/Contents/Resources" --platform macosx --minimum-deployment-target 26.0 --app-icon AppIcon --output-partial-info-plist /dev/null) || { echo "$said" >&2; exit 1; }
[ -f "$app/Contents/Resources/Assets.car" ] || { echo "error: no icon: $said" >&2; exit 1; }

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
  <key>CFBundleVersion</key><string>${BUILD_NUMBER:-1}</string>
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

if [ -n "${MACOS_IDENTITY:-}" ]; then
  codesign --force --timestamp --options runtime --sign "$MACOS_IDENTITY" --identifier "$id" "$app"
else
  # The same limits as in a signed one, so that they are met in tests.
  codesign --force --options runtime --sign - --identifier "$id" "$app" 2> /dev/null
fi
codesign --verify --strict "$app"
echo "$(cd "$app" && pwd)"
