#!/usr/bin/env bash
# Install and start a VRustCraft VR APK on a USB-connected Meta Quest.
# Usage: packaging/vr/install_quest.sh [--variant probe|starling] [APK] [--logs]
#        packaging/vr/install_quest.sh --starling [APK] [--logs]
#        packaging/vr/install_quest.sh --probe [APK] [--logs]
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"

usage() {
  cat <<'EOF'
Usage: packaging/vr/install_quest.sh [--variant probe|starling] [APK] [--logs]
       packaging/vr/install_quest.sh --probe [APK] [--logs]
       packaging/vr/install_quest.sh --starling [APK] [--logs]

  --variant probe|starling  APK variant (default: probe, or inferred from an APK path)
  --probe                    Shorthand for --variant probe
  --starling                 Shorthand for --variant starling
  --apk PATH                 APK to install (default: target/vr/<variant APK>)
  --logs                     Only follow adb logcat for the selected variant
  -h, --help                 Show this help
EOF
}

VARIANT=""
APK=""
LOGS=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --variant)
      if [[ $# -lt 2 ]]; then
        echo "--variant needs probe or starling" >&2
        usage >&2
        exit 2
      fi
      VARIANT="$2"
      shift 2
      ;;
    --probe)
      VARIANT="probe"
      shift
      ;;
    --starling)
      VARIANT="starling"
      shift
      ;;
    --apk)
      if [[ $# -lt 2 ]]; then
        echo "--apk needs a path" >&2
        usage >&2
        exit 2
      fi
      APK="$2"
      shift 2
      ;;
    --logs)
      LOGS=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --*)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      if [[ -n "$APK" ]]; then
        echo "Unexpected extra argument: $1" >&2
        usage >&2
        exit 2
      fi
      APK="$1"
      shift
      ;;
  esac
done

if [[ -z "$VARIANT" ]]; then
  if [[ -n "$APK" ]]; then
    case "$(basename "$APK")" in
      *starling*|*0.2.0-vr-dev*) VARIANT="starling" ;;
      *) VARIANT="probe" ;;
    esac
  else
    VARIANT="probe"
  fi
fi

case "$VARIANT" in
  probe)
    PKG="dev.vrustcraft.probe"
    DEFAULT_APK="$ROOT/target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk"
    LOG_TAGS="VRustCraftProbe:V VRustCraftProbe:E AndroidRuntime:E OpenXR:V"
    START_FILTER_ARGS=()
    ;;
  starling)
    PKG="dev.vrustcraft"
    DEFAULT_APK="$ROOT/target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk"
    LOG_TAGS="VRustCraftProbe:V VRustCraftProbe:E AndroidRuntime:E OpenXR:V"
    # Explicitly select the VR/OpenXR intent-filter: a bare `am start -n` without the VR
    # category can fall back to Android's non-VR/plain launch path.
    START_FILTER_ARGS=(
      -a android.intent.action.MAIN
      -c android.intent.category.LAUNCHER
      -c com.oculus.intent.category.VR
    )
    ;;
  *)
    echo "Unknown variant: $VARIANT (expected probe or starling)" >&2
    usage >&2
    exit 2
    ;;
esac
APK="${APK:-$DEFAULT_APK}"
ACTIVITY="$PKG/android.app.NativeActivity"

if ! command -v adb >/dev/null 2>&1; then
  echo "adb not found in PATH (install Android SDK platform-tools)." >&2
  exit 1
fi

if [[ "$LOGS" -eq 1 ]]; then
  # shellcheck disable=SC2086
  exec adb logcat -s $LOG_TAGS
fi

if [[ ! -f "$APK" ]]; then
  echo "APK not found: $APK" >&2
  echo "Build it first with: python3 packaging/vr/build_vr_apk.py --variant $VARIANT" >&2
  exit 1
fi

if ! adb get-state >/dev/null 2>&1; then
  echo "No Quest/adb device found. Connect USB, enable Developer Mode and accept the debugging prompt." >&2
  exit 1
fi
adb install -r "$APK"
adb logcat -c || true
adb shell am force-stop "$PKG" || true
adb shell am start "${START_FILTER_ARGS[@]}" -n "$ACTIVITY"
echo "Started $ACTIVITY ($VARIANT). Follow logs with: $0 --variant $VARIANT --logs"
