#!/usr/bin/env python3
"""Static verification of a VRustCraft APK for Meta Quest 3.

Checks the manifest, signature, dex and native libraries without needing a headset:

    python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
"""

import hashlib
import os
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILD_TOOLS = "35.0.0"
ABI = "arm64-v8a"


def sdk_dir() -> Path:
    env = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    return Path(env) if env else Path.home() / "Android" / "Sdk"


def run(cmd, check=True):
    result = subprocess.run([str(c) for c in cmd], text=True, capture_output=True)
    if check and result.returncode != 0:
        raise SystemExit(f"command failed: {' '.join(map(str, cmd))}\n{result.stdout}\n{result.stderr}")
    return result


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: verify_apk.py APK")
    apk = Path(sys.argv[1]).resolve()
    if not apk.is_file():
        raise SystemExit(f"missing APK: {apk}")
    sdk = sdk_dir()
    bt = sdk / "build-tools" / BUILD_TOOLS
    aapt2 = bt / "aapt2"
    apksigner = bt / "apksigner"
    readelf = None
    for ndk in sorted((sdk / "ndk").glob("*"), reverse=True):
        candidate = ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "bin" / "llvm-readelf"
        if candidate.is_file():
            readelf = candidate
            break

    failures = []

    def check(name, cond, detail=""):
        print(f"[{'ok' if cond else 'FAIL'}] {name}{(': ' + detail) if detail else ''}")
        if not cond:
            failures.append(name)

    check("file exists", apk.is_file(), str(apk))
    sha = hashlib.sha256(apk.read_bytes()).hexdigest()
    print(f"sha256: {sha} ({apk.stat().st_size} bytes)")

    badging = run([aapt2, "dump", "badging", apk]).stdout
    check("package id present", "package: name='" in badging)
    check("minSdk 32", "minSdkVersion:'32'" in badging)
    check("targetSdk 34", "targetSdkVersion:'34'" in badging)
    check(
        "launchable NativeActivity",
        "launchable-activity: name='android.app.NativeActivity'" in badging,
    )

    xmltree = run([aapt2, "dump", "xmltree", apk, "--file", "AndroidManifest.xml"]).stdout
    check("Oculus VR category", "com.oculus.intent.category.VR" in xmltree)
    check(
        "OpenXR immersive HMD category",
        "org.khronos.openxr.intent.category.IMMERSIVE_HMD" in xmltree,
    )
    check("OpenXR permission", "org.khronos.openxr.permission.OPENXR" in xmltree)
    check("OpenXR system permission", "org.khronos.openxr.permission.OPENXR_SYSTEM" in xmltree)
    check("head tracking required", "android.hardware.vr.headtracking" in xmltree)
    check("Vulkan feature", "android.hardware.vulkan.version" in xmltree)
    check("NativeActivity declared", "android.app.NativeActivity" in xmltree)
    check(
        "NativeActivity library name",
        "android.app.lib_name" in xmltree and "vr_probe" in xmltree,
    )

    verify = run([apksigner, "verify", "--verbose", "--print-certs", apk], check=False)
    check(
        "apksigner verify",
        verify.returncode == 0,
        verify.stderr.splitlines()[-1].strip()[:120] if verify.stderr.strip() else "",
    )
    has_scheme = any(
        f"Verified using v{version} scheme (APK Signature Scheme v{version}): true" in verify.stdout
        for version in (2, 3)
    )
    check("APK Signature Scheme v2 or v3", has_scheme)

    zipalign = run([bt / "zipalign", "-c", "-P", "16", "4", apk], check=False)
    check("zipalign 16 KiB page alignment", zipalign.returncode == 0)

    with zipfile.ZipFile(apk) as zf:
        names = set(zf.namelist())
        check("pure native APK (no classes.dex)", "classes.dex" not in names)
        probe = f"lib/{ABI}/libvr_probe.so"
        loader = f"lib/{ABI}/libopenxr_loader.so"
        check("libvr_probe.so packaged", probe in names)
        check("Khronos OpenXR loader packaged", loader in names)
        # The probe APK must carry no Mojang assets or jars.
        forbidden = [n for n in names if n.endswith((".jar", ".mcworld", ".hmod"))]
        check("no Mojang jars/assets", not forbidden, ", ".join(forbidden[:5]))
        tmp = Path("/tmp/vrustcraft-verify")
        tmp.mkdir(exist_ok=True)
        for name in (probe, loader):
            if name in names:
                out = tmp / Path(name).name
                out.write_bytes(zf.read(name))
                check(f"{Path(name).name} is ELF aarch64", out.read_bytes()[:4] == b"\x7fELF")
                if readelf:
                    hdr = run([readelf, "-h", out]).stdout
                    check(f"{Path(name).name} machine AArch64", "AArch64" in hdr)
                    loads = [l.split()[0:2] for l in run([readelf, "-l", out]).stdout.splitlines() if " LOAD " in l]
                    check(f"{Path(name).name} has LOAD segments", bool(loads))
                    dyn = run([readelf, "-d", out]).stdout
                    needed = [l.split("[", 1)[1].split("]", 1)[0] for l in dyn.splitlines() if "(NEEDED)" in l]
                    print(f"  NEEDED {Path(name).name}: {', '.join(needed)}")
                    # Every NEEDED library is either a system library or packaged in the APK.
                    allowed_system = {
                        "libdl.so", "liblog.so", "libandroid.so", "libm.so", "libc.so",
                        "libvulkan.so", "libEGL.so", "libGLESv2.so", "libGLESv3.so",
                        "libjnigraphics.so", "libOpenSLES.so", "libaaudio.so",
                        "libcamera2ndk.so", "libmediandk.so", "libnativewindow.so",
                        "libsync.so", "libz.so", "libunwindstack.so",
                    }
                    missing = [
                        n for n in needed
                        if n not in allowed_system and f"lib/{ABI}/{n}" not in names
                    ]
                    check(f"{Path(name).name} dependencies resolved", not missing, ", ".join(missing))
        if readelf and probe in names:
            loads = run([readelf, "-l", tmp / "libvr_probe.so"]).stdout
            load_aligns = [
                line.split()[-1] for line in loads.splitlines() if line.strip().startswith("LOAD")
            ]
            check(
                "libvr_probe.so 16 KiB LOAD alignment",
                bool(load_aligns) and all(int(a, 16) >= 0x4000 for a in load_aligns),
                f"LOAD alignments {', '.join(load_aligns)}",
            )

    if failures:
        print(f"FAILED {len(failures)} check(s): {', '.join(failures)}")
        return 1
    print("All static APK checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
