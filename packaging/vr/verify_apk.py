#!/usr/bin/env python3
"""Static verification of a VRustCraft APK for Meta Quest 3.

Checks the manifest, signature, native libraries and packaging without needing a headset:

    python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
"""

import hashlib
import os
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

BUILD_TOOLS = "35.0.0"
ABI = "arm64-v8a"
PACKAGE = "dev.vrustcraft.probe"
VERSION_CODE = "1"
VERSION_NAME = "0.1.0-probe"
LOADER_SHA256 = "49a3cb45735a23e596711ba3127e407cd34a0ce2ed09dbd4f1d1839006b96d0f"
ALLOWED_SYSTEM_LIBS = {
    "libdl.so", "liblog.so", "libandroid.so", "libm.so", "libc.so", "libvulkan.so",
    "libEGL.so", "libGLESv2.so", "libGLESv3.so", "libjnigraphics.so", "libOpenSLES.so",
    "libaaudio.so", "libcamera2ndk.so", "libmediandk.so", "libnativewindow.so", "libsync.so",
    "libz.so", "libunwindstack.so",
}
ELEMENT_RE = re.compile(r"^(\s*)E:\s+(\S+)")
ATTRIBUTE_RE = re.compile(r"^(\s*)A:\s+([^=]+?)=(.*)$")
RESID_RE = re.compile(r"\(0x([0-9a-fA-F]+)\)$")


class ManifestNode:
    def __init__(self, tag, parent=None):
        self.tag = tag
        self.parent = parent
        self.attrs = {}
        self.children = []

    def attr(self, name):
        entry = self.attrs.get(name)
        return entry[0] if entry else None

    def attr_entry(self, name):
        return self.attrs.get(name)

    def descendants(self, tag=None):
        for child in self.children:
            if tag is None or child.tag == tag:
                yield child
            yield from child.descendants(tag)


def parse_attr_value(raw):
    raw = raw.strip()
    if raw.startswith('"'):
        chars = []
        escaped = False
        for ch in raw[1:]:
            if escaped:
                chars.append(ch)
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == '"':
                break
            else:
                chars.append(ch)
        return "".join(chars)
    return raw.split(" (Raw:", 1)[0].strip()


def parse_xmltree(text):
    """Parse `aapt2 dump xmltree` text into a small element/attribute tree."""
    root = ManifestNode("root")
    stack = [(-1, root)]
    for line in text.splitlines():
        elem = ELEMENT_RE.match(line)
        if elem:
            indent = len(elem.group(1))
            while len(stack) > 1 and stack[-1][0] >= indent:
                stack.pop()
            parent = stack[-1][1]
            node = ManifestNode(elem.group(2), parent)
            parent.children.append(node)
            stack.append((indent, node))
            continue
        attr = ATTRIBUTE_RE.match(line)
        if attr and len(stack) > 1:
            key = attr.group(2).strip()
            resid = None
            match = RESID_RE.search(key)
            if match:
                resid = match.group(1).lower()
                key = key[: match.start()]
            local = key.rsplit(":", 1)[-1]
            stack[-1][1].attrs[local] = (parse_attr_value(attr.group(3)), resid)
    return root


def attr_is(node, name, value, resid=None):
    if node is None:
        return False
    entry = node.attr_entry(name)
    if entry is None:
        return False
    actual, actual_resid = entry
    if actual != str(value):
        return False
    return resid is None or actual_resid == resid


def int_attr(node, name):
    value = node.attr(name) if node is not None else None
    if value is None:
        return None
    try:
        return int(value, 0)
    except ValueError:
        return None


def sdk_dir() -> Path:
    env = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    return Path(env) if env else Path.home() / "Android" / "Sdk"


def run(cmd, check=True):
    result = subprocess.run([str(c) for c in cmd], text=True, capture_output=True)
    if check and result.returncode != 0:
        raise SystemExit(
            f"command failed: {' '.join(map(str, cmd))}\n{result.stdout}\n{result.stderr}"
        )
    return result


def find_readelf(sdk: Path):
    for ndk in sorted((sdk / "ndk").glob("*"), reverse=True):
        candidate = (
            ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "bin" / "llvm-readelf"
        )
        if candidate.is_file():
            return candidate
    return None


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
    zipalign = bt / "zipalign"
    readelf = find_readelf(sdk)

    failures = []

    def check(name, cond, detail=""):
        print(f"[{'ok' if cond else 'FAIL'}] {name}{(': ' + detail) if detail else ''}")
        if not cond:
            failures.append(name)

    check("llvm-readelf available (NDK)", readelf is not None, str(readelf or "not found"))
    check("file exists", apk.is_file(), str(apk))
    print(f"sha256: {hashlib.sha256(apk.read_bytes()).hexdigest()} ({apk.stat().st_size} bytes)")

    badging = run([aapt2, "dump", "badging", apk]).stdout
    check(
        "package id, versionCode and versionName",
        f"package: name='{PACKAGE}' versionCode='{VERSION_CODE}' versionName='{VERSION_NAME}'"
        in badging,
    )
    check("minSdk 32", "minSdkVersion:'32'" in badging)
    check("targetSdk 34", "targetSdkVersion:'34'" in badging)
    check(
        "launchable NativeActivity",
        "launchable-activity: name='android.app.NativeActivity'" in badging,
    )

    xmltree = run([aapt2, "dump", "xmltree", apk, "--file", "AndroidManifest.xml"]).stdout
    tree = parse_xmltree(xmltree)
    manifest = next((n for n in tree.children if n.tag == "manifest"), None)
    application = next((n for n in manifest.descendants("application")), None) if manifest else None
    activities = list(manifest.descendants("activity")) if manifest else []
    activity = next(
        (a for a in activities if attr_is(a, "name", "android.app.NativeActivity")), None
    )
    metas = list(manifest.descendants("meta-data")) if manifest else []

    def metadata_value(name):
        return next((m.attr("value") for m in metas if attr_is(m, "name", name)), None)

    def feature(name):
        if manifest is None:
            return None
        return next(
            (
                f
                for f in manifest.descendants("uses-feature")
                if attr_is(f, "name", name)
            ),
            None,
        )

    check("Oculus VR category", "com.oculus.intent.category.VR" in xmltree)
    check(
        "OpenXR immersive HMD category",
        "org.khronos.openxr.intent.category.IMMERSIVE_HMD" in xmltree,
    )
    check("OpenXR permission", "org.khronos.openxr.permission.OPENXR" in xmltree)
    check("OpenXR system permission", "org.khronos.openxr.permission.OPENXR_SYSTEM" in xmltree)
    headtracking = feature("android.hardware.vr.headtracking")
    check(
        "head tracking required",
        attr_is(headtracking, "version", "1") and attr_is(headtracking, "required", "true"),
        f"version={headtracking.attr('version') if headtracking else None}, "
        f"required={headtracking.attr('required') if headtracking else None}",
    )
    vulkan = feature("android.hardware.vulkan.version")
    check(
        "Vulkan feature",
        int_attr(vulkan, "version") == 0x400003 and attr_is(vulkan, "required", "true"),
        f"version={vulkan.attr('version') if vulkan else None}, "
        f"required={vulkan.attr('required') if vulkan else None}",
    )
    supported_devices = metadata_value("com.oculus.supportedDevices")
    supported_tokens = supported_devices.split("|") if supported_devices else []
    check(
        "Quest devices declared",
        "quest3" in supported_tokens,
        f"supportedDevices={supported_devices!r}",
    )
    check("NativeActivity declared", activity is not None)
    check(
        "NativeActivity library name",
        bool(activity)
        and any(
            attr_is(m, "name", "android.app.lib_name") and attr_is(m, "value", "vr_probe")
            for m in activity.descendants("meta-data")
        ),
    )
    check(
        "no app code (hasCode=false)",
        attr_is(application, "hasCode", "false", "0101000c")
        and "android:hasCode(0x0101000c)=false" in xmltree,
    )
    queries = next((n for n in manifest.descendants("queries")), None) if manifest else None
    authorities = set()
    actions = set()
    if queries is not None:
        for provider in queries.descendants("provider"):
            value = provider.attr("authorities") or ""
            authorities.update(part.strip() for part in value.split(";") if part.strip())
        for action in queries.descendants("action"):
            value = action.attr("name")
            if value:
                actions.add(value)
    check(
        "OpenXR loader broker queries",
        {"org.khronos.openxr.runtime_broker", "org.khronos.openxr.system_runtime_broker"}
        <= authorities
        and {
            "org.khronos.openxr.OpenXRRuntimeService",
            "org.khronos.openxr.OpenXRApiLayerService",
        }
        <= actions,
    )
    check(
        "Meta RECENTS exclusion",
        any(attr_is(a, "excludeFromRecents", "true", "01010017") for a in activities),
    )

    verify = run([apksigner, "verify", "--verbose", "--print-certs", apk], check=False)
    check("apksigner verify", verify.returncode == 0)
    has_scheme = any(
        f"Verified using v{version} scheme (APK Signature Scheme v{version}): true" in verify.stdout
        for version in (2, 3)
    )
    check("APK Signature Scheme v2 or v3", has_scheme)

    zipalign_result = run([zipalign, "-c", "-P", "16", "4", apk], check=False)
    check("zipalign 16 KiB page alignment", zipalign_result.returncode == 0)

    with zipfile.ZipFile(apk) as zf, tempfile.TemporaryDirectory(prefix="vrustcraft-verify-") as td:
        tmp = Path(td)
        infos = {info.filename: info for info in zf.infolist()}
        names = set(infos)
        check("pure native APK (no classes.dex)", "classes.dex" not in names)
        probe = f"lib/{ABI}/libvr_probe.so"
        loader = f"lib/{ABI}/libopenxr_loader.so"
        check("libvr_probe.so packaged", probe in names)
        check("Khronos OpenXR loader packaged", loader in names)
        allowed_entries = {"AndroidManifest.xml", "resources.arsc", probe, loader}
        unexpected = sorted(
            n for n in names if n not in allowed_entries and not n.startswith("META-INF/")
        )
        check("ZIP entry allowlist", not unexpected, ", ".join(unexpected[:8]))
        stray_abis = [
            n
            for n in names
            if n.startswith("lib/") and not n.startswith(f"lib/{ABI}/")
        ]
        check("only arm64-v8a native libraries", not stray_abis, ", ".join(stray_abis[:4]))
        stored = all(
            infos[name].compress_type == zipfile.ZIP_STORED
            for name in (probe, loader)
            if name in names
        )
        check("native libraries stored uncompressed (16 KiB page aligned)", stored)
        forbidden = [
            n
            for n in names
            if n.startswith("assets/") or n.endswith((".class", ".jar", ".mcworld", ".hmod"))
        ]
        check("no Mojang jars/assets", not forbidden, ", ".join(forbidden[:5]))
        for name in (probe, loader):
            if name not in names:
                continue
            data = zf.read(name)
            out = tmp / Path(name).name
            out.write_bytes(data)
            check(f"{Path(name).name} is ELF", data[:4] == b"\x7fELF")
            if name == loader:
                check(
                    "OpenXR loader SHA-256 pinned",
                    hashlib.sha256(data).hexdigest() == LOADER_SHA256,
                )
            if readelf is None:
                continue
            hdr = run([readelf, "-h", out]).stdout
            check(f"{Path(name).name} machine AArch64", "AArch64" in hdr)
            program = run([readelf, "-l", out]).stdout
            load_lines = [line for line in program.splitlines() if line.strip().startswith("LOAD")]
            check(f"{Path(name).name} has LOAD segments", bool(load_lines))
            aligns = [line.split()[-1] for line in load_lines]
            check(
                f"{Path(name).name} 16 KiB LOAD alignment",
                bool(aligns) and all(int(a, 16) >= 0x4000 for a in aligns),
                ", ".join(aligns),
            )
            dyn = run([readelf, "-d", out]).stdout
            needed = [
                line.split("[", 1)[1].split("]", 1)[0]
                for line in dyn.splitlines()
                if "(NEEDED)" in line
            ]
            print(f"  NEEDED {Path(name).name}: {', '.join(needed)}")
            missing = [
                n
                for n in needed
                if n not in ALLOWED_SYSTEM_LIBS and f"lib/{ABI}/{n}" not in names
            ]
            check(f"{Path(name).name} dependencies resolved", not missing, ", ".join(missing))

    if failures:
        print(f"FAILED {len(failures)} check(s): {', '.join(failures)}")
        return 1
    print("All static APK checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
