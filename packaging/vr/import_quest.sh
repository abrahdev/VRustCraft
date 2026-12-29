#!/usr/bin/env bash
# Queue shader packs, resource packs, worlds or mods for the VRustCraft VR app on a
# USB-connected Meta Quest. Files are copied into the app's external import inbox
# (/sdcard/Android/data/dev.vrustcraft/files/import); the running app (or the next
# launch) installs them into its game folder.
#
# Usage: packaging/vr/import_quest.sh [--probe] FILE...
#   pack.zip / shaders.zip / name.hshader / mod.hmod / world.zip ...
set -euo pipefail

PKG="dev.vrustcraft"
FILES=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --probe) PKG="dev.vrustcraft.probe" ;;
    -h|--help)
      echo "Usage: $0 [--probe] FILE..."
      exit 0
      ;;
    --*)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
    *) FILES+=("$1") ;;
  esac
  shift
done

if [[ ${#FILES[@]} -eq 0 ]]; then
  echo "Usage: $0 [--probe] FILE..." >&2
  exit 2
fi
if ! command -v adb >/dev/null 2>&1; then
  echo "adb not found in PATH (install Android SDK platform-tools)." >&2
  exit 1
fi
if ! adb get-state >/dev/null 2>&1; then
  echo "No Quest/adb device found. Connect USB and accept the debugging prompt." >&2
  exit 1
fi

DEST="/sdcard/Android/data/$PKG/files/import"
adb shell mkdir -p "$DEST"
for file in "${FILES[@]}"; do
  if [[ ! -f "$file" ]]; then
    echo "Not a file: $file" >&2
    exit 1
  fi
  name="$(basename "$file")"
  quoted="$(printf '%s' "$name" | sed "s/'/'\\\\''/g")"
  # Copy as .part and rename, so the app never reads a half-written archive.
  adb push "$file" "$DEST/$name.part" >/dev/null
  adb shell "mv '$DEST/$quoted.part' '$DEST/$quoted'"
  echo "Queued $name -> $DEST"
done
echo "VRustCraft installs queued files automatically while running, or on next launch."
