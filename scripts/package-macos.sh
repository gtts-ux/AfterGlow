#!/bin/sh
# Build and locally sign a native macOS application for the host architecture.
# Usage: scripts/package-macos.sh [destination.app]
set -eu

if [ "$(uname -s)" != Darwin ] || [ "$#" -gt 1 ]; then
    echo "Run on macOS with an optional .app destination." >&2
    exit 2
fi
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
dest=${1:-"$root/dist/Afterglow.app"}
case $dest in
    /*) ;;
    *) dest="$PWD/$dest" ;;
esac
case $dest in
    *.app) ;;
    *) echo "Choose a destination ending in .app" >&2; exit 2 ;;
esac
if [ -e "$dest" ] || [ -L "$dest" ]; then
    echo "Destination already exists. Choose a new path or move the old bundle first." >&2
    exit 1
fi

cd "$root"
target=${CARGO_TARGET_DIR:-"$root/target"}
cargo build --locked --release -p afterglow --bin afterglow --example app_icon --target-dir "$target"
version=$(cargo pkgid --locked -p afterglow)
version=${version##*@}
mkdir -p "$(dirname "$dest")"
stage=$(mktemp -d "$(dirname "$dest")/.afterglow.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
app="$stage/Afterglow.app"
contents="$app/Contents"
resources="$contents/Resources"
exe="$contents/MacOS/afterglow"
mkdir -p "$resources" "$contents/MacOS"
install -m 755 "$target/release/afterglow" "$exe"
strip -S -x "$exe"
"$target/release/examples/app_icon" "$stage/Afterglow.iconset"
iconutil -c icns -o "$resources/Afterglow.icns" "$stage/Afterglow.iconset"

cp LICENSE THIRD_PARTY.txt desktop/assets/*-OFL.txt "$resources/"
doc="$(rustc --print sysroot)/share/doc/rust"
if [ -r "$doc/COPYRIGHT-library.html" ]; then
    cp "$doc/COPYRIGHT-library.html" "$resources/Rust-library.html"
fi
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>Afterglow</string>
    <key>CFBundleExecutable</key><string>afterglow</string>
    <key>CFBundleIconFile</key><string>Afterglow.icns</string>
    <key>CFBundleIdentifier</key><string>io.afterglow.dmg</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>Afterglow</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST

plutil -lint "$contents/Info.plist"
otool -L "$exe" | awk 'NR > 1 && $1 !~ /^\/(System\/Library|usr\/lib)\// {
    print "External dependency", $1 > "/dev/stderr"
    exit 1
}'
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict --verbose "$app"
mv "$app" "$dest"
echo "Built $dest"
