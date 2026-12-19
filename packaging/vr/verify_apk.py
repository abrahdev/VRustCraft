#!/usr/bin/env python3
"""Static verification of a VRustCraft APK for Meta Quest 3.

Checks the manifest, signature, native libraries and packaging without needing a headset:

    python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
    python3 packaging/vr/verify_apk.py --variant starling target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
"""

import argparse
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

BUILD_TOOLS = "35.0.0"
ABI = "arm64-v8a"
LOADER_SHA256 = "49a3cb45735a23e596711ba3127e407cd34a0ce2ed09dbd4f1d1839006b96d0f"
# SHA-256 of the `CN=VRustCraft Debug` signer certificate used by build_vr_apk.py
# (override with the explicit `--signer-sha256 HEX` flag for APKs signed with another debug key).
SIGNER_CERT_SHA256 = "683163fb51386d1fdbae68c94c4e475e204ddeba13583b5eb7b4d81dc60b464d"
VARIANTS = {
    "probe": {
        "package": "dev.vrustcraft.probe",
        "version_code": "1",
        "version_name": "0.1.0-probe",
        "lib_name": "vr_probe",
        "require_internet": False,
        "required_devices": ("quest3",),
        "optional_native_libs": (),
        "required_native_libs": (),
        "required_assets": (),
        "java_launchers": False,
        "required_exports": (),
    },
    "starling": {
        "package": "dev.vrustcraft",
        "version_code": "2",
        "version_name": "0.2.0-vr-dev",
        "lib_name": "horizon_android",
        "require_internet": True,
        "required_devices": ("quest3", "quest3s", "quest2", "questpro"),
        "optional_native_libs": (),
        "required_native_libs": (
            "libstarling_java.so",
            "libstarling_javac.so",
            "libc++_shared.so",
        ),
        "required_assets": ("assets/prepare-kit.zip",),
        "java_launchers": True,
        "required_exports": ("ANativeActivity_onCreate", "android_main"),
    },
}
ALLOWED_META_INF = {
    "META-INF/MANIFEST.MF",
    "META-INF/VRUSTCRA.SF",
    "META-INF/VRUSTCRA.RSA",
}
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


def has_defined_dynamic_symbol(readelf: Path, library: Path, symbol: str) -> bool:
    out = run([readelf, "--dyn-syms", "--wide", library]).stdout
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 8 and parts[-1] == symbol and parts[6] != "UND":
            return True
    return False


def safe_relative_name(name: str) -> bool:
    return (
        isinstance(name, str)
        and bool(name)
        and not name.startswith("/")
        and "\\" not in name
        and all(part not in ("", ".", "..") for part in name.split("/"))
    )


def prepare_kit_exporter_key(entries: dict) -> str:
    """horizon-prepare's exporter bundle key over the kit's own files."""
    digest = hashlib.sha256()
    digest.update(b"exporters-v1 --release -proc:none -encoding UTF-8")
    compiler = (
        entries["crates/horizon-prepare/src/exporters.rs"]
        .decode("utf-8")
        .replace("\r", "")
    )
    digest.update(compiler.encode("utf-8"))
    sources = sorted(
        name
        for name in entries
        if name.startswith("mods/horizon/src/test/java/") and name.endswith(".java")
    )
    for name in [*sources, "research-lock.json"]:
        data = entries[name].replace(b"\r", b"")
        digest.update(f"{name}\0{len(data)}\0".encode("utf-8"))
        digest.update(data)
    return digest.hexdigest()


def verify_prepare_kit(data: bytes, check) -> None:
    """assets/prepare-kit.zip carries only Horizon/Starling sources, pins and exporter classes."""
    try:
        kit = zipfile.ZipFile(io.BytesIO(data))
    except zipfile.BadZipFile as error:
        check("prepare-kit.zip is a valid ZIP", False, str(error))
        return
    with kit:
        infos = kit.infolist()
        names = [info.filename for info in infos]
        duplicates = sorted({name for name in names if names.count(name) > 1})
        check("prepare-kit.zip no duplicate entries", not duplicates, ", ".join(duplicates[:8]))
        check("prepare-kit.zip CRC integrity", kit.testzip() is None)
        check("prepare-kit.zip entries sorted", names == sorted(names))
        check(
            "prepare-kit.zip fixed timestamps",
            all(info.date_time == (2026, 1, 1, 0, 0, 0) for info in infos),
            ", ".join(sorted({str(info.date_time) for info in infos})[:4]),
        )
        exact = {
            "research-lock.json",
            "crates/horizon-prepare/src/exporters.rs",
            "exporters/manifest.json",
        }
        java_prefix = "mods/horizon/src/test/java/dev/horizonlab/parity/"
        foreign = []
        for name in names:
            if not safe_relative_name(name):
                foreign.append(name)
                continue
            if name in exact:
                continue
            if name.startswith(java_prefix) and name.endswith(".java"):
                continue
            if (
                (
                    name.startswith("exporters/server/dev/horizonlab/parity/")
                    or name.startswith("exporters/client/dev/horizonlab/parity/")
                )
                and name.endswith(".class")
            ):
                continue
            foreign.append(name)
        check(
            "prepare-kit.zip entries are Horizon/Starling only",
            not foreign,
            ", ".join(foreign[:5]),
        )
        missing = sorted(exact - set(names))
        check("prepare-kit.zip required entries present", not missing, ", ".join(missing))
        if missing or foreign:
            return
        java_sources = [
            name for name in names if name.startswith(java_prefix) and name.endswith(".java")
        ]
        check(
            "prepare-kit.zip carries exporter Java sources",
            bool(java_sources),
            f"{len(java_sources)} files",
        )
        entries = {name: kit.read(name) for name in names}
        try:
            lock = json.loads(entries["research-lock.json"].decode("utf-8"))
            minecraft = lock.get("minecraft", {})
            lock_ok = (
                isinstance(minecraft, dict)
                and isinstance(minecraft.get("version"), str)
                and bool(minecraft["version"])
                and isinstance(minecraft.get("java_major"), int)
                and minecraft["java_major"] > 0
                and isinstance(minecraft.get("client_sha1"), str)
                and isinstance(minecraft.get("server_sha1"), str)
            )
        except (AttributeError, UnicodeDecodeError, ValueError):
            lock_ok = False
        check("prepare-kit research-lock.json shape", lock_ok)
        try:
            manifest = json.loads(entries["exporters/manifest.json"].decode("utf-8"))
            classes = manifest.get("classes", {})
            key = manifest.get("key", "")
            shape_ok = (
                isinstance(classes, dict)
                and bool(classes)
                and isinstance(key, str)
                and bool(re.fullmatch(r"[0-9a-f]{64}", key))
                and all(
                    isinstance(name, str)
                    and isinstance(digest, str)
                    and safe_relative_name(name)
                    and (
                        name.startswith("server/dev/horizonlab/parity/")
                        or name.startswith("client/dev/horizonlab/parity/")
                    )
                    and name.endswith(".class")
                    for name, digest in classes.items()
                )
            )
        except (AttributeError, UnicodeDecodeError, ValueError):
            manifest, classes, key, shape_ok = {}, {}, "", False
        check("prepare-kit exporters manifest shape", shape_ok)
        actual_classes = {
            name[len("exporters/"):]: hashlib.sha256(entries[name]).hexdigest()
            for name in names
            if name.startswith("exporters/") and name.endswith(".class")
        }
        check(
            "prepare-kit exporter classes exact and intact",
            bool(classes)
            and set(classes) == set(actual_classes)
            and all(classes.get(name) == digest for name, digest in actual_classes.items()),
            f"{len(actual_classes)} classes",
        )
        try:
            computed = prepare_kit_exporter_key(entries)
            key_ok = computed == key
        except (KeyError, UnicodeDecodeError):
            computed, key_ok = "", False
        check(
            "prepare-kit exporter key matches sources",
            key_ok,
            f"manifest {key} source {computed}" if not key_ok else "",
        )


def main():
    parser = argparse.ArgumentParser(description="Static verification of a VRustCraft APK.")
    parser.add_argument("apk", help="path to the APK")
    parser.add_argument(
        "--variant",
        choices=sorted(VARIANTS),
        default="probe",
        help="APK variant to verify: the F1 probe (default) or Starling VR-first",
    )
    parser.add_argument(
        "--signer-sha256",
        default=SIGNER_CERT_SHA256,
        help="expected signer certificate SHA-256 (64 hex digits); defaults to the debug signer",
    )
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-fA-F]{64}", args.signer_sha256):
        raise SystemExit("--signer-sha256 must be exactly 64 hexadecimal digits")
    variant = VARIANTS[args.variant]
    expected_package = variant["package"]
    expected_version_code = variant["version_code"]
    expected_version_name = variant["version_name"]
    lib_filename = f"lib{variant['lib_name']}.so"
    game_lib = f"lib/{ABI}/{lib_filename}"
    loader = f"lib/{ABI}/libopenxr_loader.so"
    required_native_entries = [
        f"lib/{ABI}/{name}" for name in variant["required_native_libs"]
    ]
    required_entries = {
        "AndroidManifest.xml",
        "resources.arsc",
        game_lib,
        loader,
        *required_native_entries,
        *variant["required_assets"],
    }
    optional_entries = {f"lib/{ABI}/{name}" for name in variant["optional_native_libs"]}
    allowed_entries = required_entries | optional_entries
    expected_signer = args.signer_sha256.lower()
    apk = Path(args.apk).resolve()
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
        f"package: name='{expected_package}' versionCode='{expected_version_code}' "
        f"versionName='{expected_version_name}'" in badging,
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

    intent_filters = list(activity.descendants("intent-filter")) if activity else []
    vr_filters = [
        intent_filter
        for intent_filter in intent_filters
        if {
            "com.oculus.intent.category.VR",
            "org.khronos.openxr.intent.category.IMMERSIVE_HMD",
        }
        <= {c.attr("name") for c in intent_filter.descendants("category")}
        and any(
            attr_is(action, "name", "android.intent.action.MAIN")
            for action in intent_filter.descendants("action")
        )
    ]
    categories = {
        category.attr("name")
        for intent_filter in intent_filters
        for category in intent_filter.descendants("category")
    }
    check("Oculus VR category", "com.oculus.intent.category.VR" in categories)
    check(
        "OpenXR immersive HMD category",
        "org.khronos.openxr.intent.category.IMMERSIVE_HMD" in categories,
    )
    check(
        "VR categories on MAIN intent-filter",
        bool(vr_filters),
    )
    permissions = set()
    if manifest is not None:
        permissions = {
            p.attr("name")
            for p in manifest.descendants("uses-permission")
            if p.attr("name")
        }
    check("OpenXR permission", "org.khronos.openxr.permission.OPENXR" in permissions)
    check(
        "OpenXR system permission",
        "org.khronos.openxr.permission.OPENXR_SYSTEM" in permissions,
    )
    if variant["require_internet"]:
        check("Internet permission", "android.permission.INTERNET" in permissions)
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
    missing_devices = [d for d in variant["required_devices"] if d not in supported_tokens]
    check(
        "Quest devices declared",
        not missing_devices,
        f"supportedDevices={supported_devices!r}",
    )
    check("NativeActivity declared", activity is not None)
    check(
        "NativeActivity library name",
        bool(activity)
        and any(
            attr_is(m, "name", "android.app.lib_name") and attr_is(m, "value", variant["lib_name"])
            for m in activity.descendants("meta-data")
        ),
    )
    check(
        "no app code (hasCode=false)",
        attr_is(application, "hasCode", "false", "0101000c"),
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
    signer_line = f"signer #1 certificate sha-256 digest: {expected_signer}"
    check(
        "expected debug signer certificate",
        any(line.strip() == signer_line for line in verify.stdout.lower().splitlines()),
        f"expected {expected_signer}",
    )
    check("single signer", "Number of signers: 1" in verify.stdout)

    zipalign_result = run([zipalign, "-c", "-P", "16", "4", apk], check=False)
    check("zipalign 16 KiB page alignment", zipalign_result.returncode == 0)

    with zipfile.ZipFile(apk) as zf, tempfile.TemporaryDirectory(prefix="vrustcraft-verify-") as td:
        tmp = Path(td)
        entries = zf.infolist()
        entry_names = [info.filename for info in entries]
        duplicates = sorted(
            {name for name in entry_names if entry_names.count(name) > 1}
        )
        check("no duplicate ZIP entries", not duplicates, ", ".join(duplicates[:8]))
        check("ZIP CRC integrity", zf.testzip() is None)
        infos = {info.filename: info for info in entries}
        names = set(infos)
        check("pure native APK (no classes.dex)", "classes.dex" not in names)
        check(f"{lib_filename} packaged", game_lib in names)
        check("Khronos OpenXR loader packaged", loader in names)
        missing_required = sorted(required_entries - names)
        check("required ZIP entries present", not missing_required, ", ".join(missing_required))
        unexpected = sorted(
            n
            for n in names
            if n not in allowed_entries and n not in ALLOWED_META_INF
        )
        check("ZIP entry allowlist", not unexpected, ", ".join(unexpected[:8]))
        meta_inf = {n for n in names if n.startswith("META-INF/")}
        check(
            "signer META-INF entries exact",
            meta_inf == ALLOWED_META_INF,
            ", ".join(sorted(meta_inf)),
        )
        stray_abis = [
            n
            for n in names
            if n.startswith("lib/") and not n.startswith(f"lib/{ABI}/")
        ]
        check("only arm64-v8a native libraries", not stray_abis, ", ".join(stray_abis[:4]))
        native_entries = (
            [game_lib, loader]
            + required_native_entries
            + [entry for entry in sorted(optional_entries) if entry in names]
        )
        stored = all(
            name in infos and infos[name].compress_type == zipfile.ZIP_STORED
            for name in native_entries
        )
        check("native libraries stored uncompressed (16 KiB page aligned)", stored)
        allowed_assets = set(variant["required_assets"])
        forbidden = [
            n
            for n in names
            if (n.startswith("assets/") and n not in allowed_assets)
            or n.endswith((".class", ".jar", ".mcworld", ".hmod"))
        ]
        check("no Mojang jars/assets", not forbidden, ", ".join(forbidden[:5]))
        for asset in sorted(allowed_assets):
            if asset in names and asset == "assets/prepare-kit.zip":
                verify_prepare_kit(zf.read(asset), check)
        needed_by_lib = {}
        for name in native_entries:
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
            if name == game_lib:
                for symbol in variant["required_exports"]:
                    check(
                        f"{lib_filename} exports {symbol}",
                        has_defined_dynamic_symbol(readelf, out, symbol),
                    )
            hdr = run([readelf, "-h", out]).stdout
            check(f"{Path(name).name} machine AArch64", "AArch64" in hdr)
            if name in {
                f"lib/{ABI}/libstarling_java.so",
                f"lib/{ABI}/libstarling_javac.so",
            }:
                entry_point = re.search(
                    r"Entry point address:\s+(0x[0-9a-fA-F]+)", hdr
                )
                check(
                    f"{Path(name).name} is a PIE executable",
                    re.search(r"Type:\s+DYN\b", hdr) is not None
                    and entry_point is not None
                    and int(entry_point.group(1), 16) != 0,
                )
                javac_marker = b"jdk.compiler/com.sun.tools.javac.Main"
                markers_ok = (
                    b"starling java:" in data
                    and b"JLI_Launch" in data
                    and b"STARLING_JAVA_HOME" in data
                    and b"libc++_shared.so" in data
                )
                if name.endswith("libstarling_javac.so"):
                    markers_ok = markers_ok and javac_marker in data
                else:
                    markers_ok = markers_ok and javac_marker not in data
                check(
                    f"{Path(name).name} carries the Starling Java launcher markers",
                    markers_ok,
                )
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
            needed_by_lib[name] = needed
            print(f"  NEEDED {Path(name).name}: {', '.join(needed)}")
            missing = [
                n
                for n in needed
                if n not in ALLOWED_SYSTEM_LIBS and f"lib/{ABI}/{n}" not in names
            ]
            check(f"{Path(name).name} dependencies resolved", not missing, ", ".join(missing))
        for entry in sorted(optional_entries):
            if entry not in names:
                continue
            basename = Path(entry).name
            required_by = sorted(
                Path(lib).name
                for lib, needed in needed_by_lib.items()
                if basename in needed
            )
            check(
                f"{basename} only packaged when NEEDED",
                bool(required_by),
                ", ".join(required_by) if required_by else "no packaged library needs it",
            )
        if variant["java_launchers"]:
            launchers = [
                f"lib/{ABI}/libstarling_java.so",
                f"lib/{ABI}/libstarling_javac.so",
            ]
            libcxx = f"lib/{ABI}/libc++_shared.so"
            launcher_bytes = {name: zf.read(name) for name in launchers if name in names}
            check(
                "Starling Java launchers packaged",
                len(launcher_bytes) == len(launchers),
                ", ".join(sorted(names & set(launchers))),
            )
            check(
                "Starling Java launchers distinct",
                len(launcher_bytes) == len(launchers)
                and len({hashlib.sha256(data).hexdigest() for data in launcher_bytes.values()})
                == len(launchers),
            )
            check(
                "Starling Java launchers dlopen libc++_shared.so",
                len(launcher_bytes) == len(launchers)
                and all(b"libc++_shared.so" in data for data in launcher_bytes.values()),
            )
            check("libc++_shared.so packaged with Starling Java launchers", libcxx in names)

    if failures:
        print(f"FAILED {len(failures)} check(s): {', '.join(failures)}")
        return 1
    print("All static APK checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
