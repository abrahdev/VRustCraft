#!/usr/bin/env bash
# Install and start the VRustCraft OpenXR probe on a USB-connected Meta Quest.
# Usage: packaging/vr/install_quest.sh [APK] [--logs]
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
APK="${1:-$ROOT/target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk}"
PKG="dev.vrustcraft.probe"
ACTIVITY="$PKG/android.app.NativeActivity"

if [[ "${2:-}" == "--logs" || "${1:-}" == "--logs" ]]; then
  exec adb logcat -s VRustCraftProbe:V VRustCraftProbe:E AndroidRuntime:E OpenXR:V
fi

if ! adb get-state >/dev/null 2>&1; then
  echo "No Quest/adb device found. Connect USB, enable Developer Mode and accept the debugging prompt." >&2
  exit 1
fi
adb install -r "$APK"
adb logcat -c || true
adb shell am force-stop "$PKG" || true
adb shell am start -n "$ACTIVITY"
echo "Started $ACTIVITY. Follow logs with: $0 --logs"
