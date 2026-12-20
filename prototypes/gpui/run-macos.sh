#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
if [ "${BCR_GPUI_SKIP_BUILD:-0}" != "1" ]; then
  cargo build --release --locked
fi
bundle="$PWD/target/BcrGpuiProbe.app"
mkdir -p "$bundle/Contents/MacOS"
cp target/release/bcr-gpui-probe "$bundle/Contents/MacOS/bcr-gpui-probe"
cat > "$bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>dev.bcr.gpui-probe</string>
<key>CFBundleName</key><string>BcrGpuiProbe</string>
<key>CFBundleDisplayName</key><string>BcrGpuiProbe</string>
<key>CFBundleExecutable</key><string>bcr-gpui-probe</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
open -n "$bundle" --args "$@"
