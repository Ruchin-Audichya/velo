#!/usr/bin/env bash
# Package the macOS binaries as Velo.app, a .dmg to drag it from, and a zip.
#
#   packaging/macos/build-app.sh <version> <dir with velo, velod, velo-cli> <out dir>
#
# Native Apple Silicon (aarch64-apple-darwin): no Rosetta. The bundle is
# signed ad hoc, which Apple Silicon requires to run at all; it is not signed
# with a Developer ID or notarised, so Gatekeeper asks before the first open
# (right-click → Open). See packaging/macos/README.md.
set -euo pipefail

version=${1:?version}
bin_dir=${2:?directory holding velo, velod and velo-cli}
out_dir=${3:?output directory}

case "$version" in
    *[!A-Za-z0-9._-]* | "" | -* | .*)
        echo "refusing a version that is not a plain name: $version" >&2
        exit 1
        ;;
esac
version=${version#v}

here=$(cd -- "$(dirname -- "$0")" && pwd)
repo=$(cd -- "$here/../.." && pwd)
mkdir -p "$out_dir"
out_dir=$(cd -- "$out_dir" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app="$work/Velo.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for binary in velo velod velo-cli; do
    [ -x "$bin_dir/$binary" ] || { echo "missing executable: $bin_dir/$binary" >&2; exit 1; }
    # Side by side: the window starts the daemon from beside itself.
    cp "$bin_dir/$binary" "$app/Contents/MacOS/$binary"
done

# The icon, from the logo, at every size macOS asks for.
iconset="$work/Velo.iconset"
mkdir -p "$iconset"
logo="$repo/assets/velo-logo-256.png"
for size in 16 32 64 128 256 512; do
    sips -z "$size" "$size" "$logo" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$logo" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Velo.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	<string>io.github.RuchinAudichya.Velo</string>
	<key>CFBundleName</key>
	<string>Velo</string>
	<key>CFBundleDisplayName</key>
	<string>Velo</string>
	<key>CFBundleExecutable</key>
	<string>velo</string>
	<key>CFBundleIconFile</key>
	<string>Velo</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$version</string>
	<key>CFBundleVersion</key>
	<string>$version</string>
	<key>LSMinimumSystemVersion</key>
	<string>12.0</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.social-networking</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>CFBundleURLTypes</key>
	<array>
		<dict>
			<key>CFBundleTypeRole</key>
			<string>Viewer</string>
			<key>CFBundleURLName</key>
			<string>io.github.RuchinAudichya.Velo.whatsapp</string>
			<key>CFBundleURLSchemes</key>
			<array>
				<string>whatsapp</string>
			</array>
		</dict>
	</array>
	<key>NSMicrophoneUsageDescription</key>
	<string>Velo uses the microphone so you can be heard on calls and record voice messages.</string>
	<key>NSCameraUsageDescription</key>
	<string>Velo uses the camera for video calls and for taking photos to send.</string>
	<key>NSHumanReadableCopyright</key>
	<string>MIT License. Not affiliated with WhatsApp or Meta.</string>
</dict>
</plist>
EOF

# Ad hoc: what Apple Silicon needs to run the binaries. Not a Developer ID.
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

dmg_stage="$work/dmg"
mkdir -p "$dmg_stage"
cp -R "$app" "$dmg_stage/"
ln -s /Applications "$dmg_stage/Applications"
dmg="$out_dir/Velo-$version-macos-arm64.dmg"
hdiutil create -volname "Velo $version" -srcfolder "$dmg_stage" -ov -format UDZO "$dmg" >/dev/null
echo "built $dmg"

zip="$out_dir/Velo-$version-macos-arm64.zip"
ditto -c -k --keepParent "$app" "$zip"
echo "built $zip"
