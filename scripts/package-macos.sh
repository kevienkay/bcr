#!/usr/bin/env bash
# P30: macOS 安装包打包 — 生成 DuetDiff.app 结构并用 hdiutil 制作 dmg。
#
# 用法:
#   scripts/package-macos.sh [release二进制路径] [输出目录]
#   默认: target/release/duetdiff  →  dist/
#
# 产物: dist/DuetDiff-<ver>-macos-arm64.dmg
set -euo pipefail

BIN="${1:-target/release/duetdiff}"
OUT_DIR="${2:-dist}"
VER="${BCR_VERSION:-$(grep '^version' Cargo.toml | head -1 | sed -E 's/.*"([^"]+)".*/\1/')}"
ARCH="$(uname -m | sed 's/arm64/arm64/; s/x86_64/x86_64/')"

if [ ! -x "$BIN" ]; then
  echo "错误: 找不到二进制 $BIN（先 cargo build --release）" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
STAGING="$(mktemp -d "$OUT_DIR/duetdiff.XXXXXX")"
trap 'rm -rf "$STAGING"' EXIT
APP="$STAGING/DuetDiff.app"
DMG="$OUT_DIR/DuetDiff-${VER}-macos-${ARCH}.dmg"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

# Info.plist（GPUI 应用无需特殊能力，最小 Bundle 即可双击启动）
cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>DuetDiff</string>
  <key>CFBundleDisplayName</key>
  <string>DuetDiff</string>
  <key>CFBundleIdentifier</key>
  <string>com.duetdiff.app</string>
  <key>CFBundleVersion</key>
  <string>${VER}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VER}</string>
  <key>CFBundleExecutable</key>
  <string>duetdiff</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleIconFile</key>
  <string>DuetDiff</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Files and folders</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.data</string>
        <string>public.folder</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
EOF

cp "$BIN" "$APP/Contents/MacOS/duetdiff"
chmod +x "$APP/Contents/MacOS/duetdiff"

ln -s duetdiff "$APP/Contents/MacOS/bcr"
cp assets/duetdiff/duetdiff.icns "$APP/Contents/Resources/DuetDiff.icns"

# 本地临时签名，不含 Developer ID 公证。
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP"
  echo "✓ ad-hoc 签名完成"
  codesign --verify --deep --strict "$APP"
else
  echo "警告: 未找到 codesign，跳过签名" >&2
fi

# 链接动态库（本机 rustls/aws-lc 通常静态链接，无需 dylib 拷贝；若依赖外部 dylib 会失败时提示）
if otool -L "$APP/Contents/MacOS/duetdiff" 2>/dev/null | grep -qE '^\s+/[^/]*(lib|\.dylib)' &&
   ! otool -L "$APP/Contents/MacOS/duetdiff" 2>/dev/null | grep -qE '/System/|/usr/lib/'; then
  echo "警告: 存在非系统动态库依赖，dmg 可能无法在其他机器运行" >&2
fi

ln -s /Applications "$STAGING/Applications"
hdiutil create -volname "DuetDiff ${VER}" -srcfolder "$STAGING" -ov -format UDZO "$DMG" >/dev/null

echo "✓ $DMG"
echo "  $(du -h "$DMG" | cut -f1)"
