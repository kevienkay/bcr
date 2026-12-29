#!/usr/bin/env bash
# Verify the disk image and launch the bundled application through Launch Services.
set -euo pipefail

DMG="${1:?Usage: bash tests/macos_bundle_smoke.sh <DuetDiff.dmg>}"
VOLUME="$(mktemp -d "${TMPDIR:-/tmp}/duetdiff-volume.XXXXXX")"
VOLUME="$(cd "$VOLUME" && pwd -P)"
APP="$VOLUME/DuetDiff.app"
BIN="$APP/Contents/MacOS/duetdiff"
PID=""
MOUNTED=0

cleanup() {
  if [ -n "$PID" ]; then
    kill "$PID" 2>/dev/null || true
    for _ in {1..30}; do
      kill -0 "$PID" 2>/dev/null || break
      sleep 0.2
    done
  fi
  if [ "$MOUNTED" -eq 1 ]; then
    for _ in {1..6}; do
      if hdiutil detach "$VOLUME" >/dev/null 2>&1; then
        MOUNTED=0
        break
      fi
      sleep 0.5
    done
    if [ "$MOUNTED" -eq 1 ]; then
      hdiutil detach "$VOLUME" >/dev/null || return
    fi
  fi
  rmdir "$VOLUME"
}
trap cleanup EXIT

hdiutil attach "$DMG" -nobrowse -readonly -mountpoint "$VOLUME" >/dev/null
MOUNTED=1
PLIST="$APP/Contents/Info.plist"
test "$(plutil -extract CFBundleIdentifier raw "$PLIST")" = com.duetdiff.app
test "$(plutil -extract CFBundleExecutable raw "$PLIST")" = duetdiff
test "$(plutil -extract CFBundlePackageType raw "$PLIST")" = APPL
test "$(ls -A "$APP/Contents/MacOS")" = duetdiff
cmp "$APP/Contents/Resources/DuetDiff.icns" assets/duetdiff/duetdiff.icns
codesign --verify --deep --strict "$APP"
[[ "$("$BIN" --version)" == "DuetDiff "* ]]

# Finder uses the same .app launch path. Match the exact executable in this
# private mount so the smoke test never closes the user's installed instance.
open -n -g "$APP"
for _ in {1..50}; do
  PID="$(ps -ax -o pid=,comm= | awk -v bin="$BIN" '
    { pid = $1; sub(/^[[:space:]]*[0-9]+[[:space:]]+/, ""); if ($0 == bin) print pid }
  ')"
  [ -z "$PID" ] || break
  sleep 0.2
done
if [ -z "$PID" ]; then
  echo "DuetDiff.app did not start from the disk image" >&2
  exit 1
fi
sleep 3
kill -0 "$PID"
test "$(ps -p "$PID" -o tty= | tr -d '[:space:]')" = '??'
echo "DuetDiff.app launched from the disk image without a terminal"
