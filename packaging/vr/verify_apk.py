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
ROOT = Path(__file__).resolve().parents[2]
FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)
PARITY_JAVA_PREFIX = "mods/horizon/src/test/java/dev/horizonlab/parity"
KIT_JAVA_PREFIX = PARITY_JAVA_PREFIX + "/"
KIT_CLASS_PREFIXES = (
    "exporters/server/dev/horizonlab/parity/",
    "exporters/client/dev/horizonlab/parity/",
)
EXPORTER_CLASS_PREFIXES = (
    "server/dev/horizonlab/parity/",
    "client/dev/horizonlab/parity/",
)
# Anchors for the shipped prepare-kit: research-lock.json, the exporter manifest and its key
# are pinned hashes; every entry is also compared byte-for-byte with the repo checkout.
EXPECTED_RESEARCH_LOCK_SHA256 = "aa017053e406df8428676b17da8196f7d31cf75046c15b2d1377276625d68942"
EXPECTED_EXPORTERS_MANIFEST_SHA256 = "1bfbf75e8d4782cf83d206e4528980ac9ae4ca4d8094d5133701b076f337a01c"
EXPECTED_EXPORTERS_KEY = "ff776c170bc5d71ccd68068a00842b985dbd38cb0370d31bd3e12731fb08032a"
# Reproducible with NDK 28.2.13676358 and packaging/android/native/java_launcher.c
# (clang -O2 -fPIE -pie ... -DJAVAC for javac). libc++_shared.so is the NDK sysroot copy.
EXPECTED_LAUNCHER_SHA256 = {
    "libstarling_java.so": "04312b6b7f0a249a916959a2c94cee96c8c72fb7c14f19e249669aa71a79ceb1",
    "libstarling_javac.so": "e91c72973bbdc7948fd7346ade25eadc9cf30b6c7bdbd5cf433ec6f9d2b29be9",
    "libc++_shared.so": "ab4e6c71b96b851de45a8a9bd86369e7dbc2130a44b3b4520564be94847910f2",
}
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
        "require_backup_disabled": False,
        "normalize_zip": False,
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
        "require_backup_disabled": True,
        "normalize_zip": True,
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


def bool_attr(node, name):
    """Return True/False for an aapt2 bool attribute, or None when absent/unparseable."""
    value = node.attr(name) if node is not None else None
    if value is None:
        return None
    normalized = value.strip().lower()
    if normalized in ("true", "1", "0xffffffff", "-1", "(type0x12)0xffffffff"):
        return True
    if normalized in ("false", "0", "0x0"):
        return False
    return None


def has_imported_symbol(readelf: Path, library: Path, symbol: str) -> bool:
    out = run([readelf, "--dyn-syms", "--wide", library]).stdout
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 8 and parts[6] == "UND":
            name = parts[-1].split("@", 1)[0]
            if name == symbol:
                return True
    return False


def valid_hex_digest(value, length: int) -> bool:
    return (
        isinstance(value, str)
        and re.fullmatch(f"[0-9a-fA-F]{{{length}}}", value) is not None
    )


def class_internal_name(data: bytes):
    """Read a .class file's this_class name; None if the header is not valid class bytecode."""
    if len(data) < 10 or data[:4] != b"\xca\xfe\xba\xbe":
        return None
    try:
        major = int.from_bytes(data[6:8], "big")
        if major < 45 or major > 100:
            return None
        count = int.from_bytes(data[8:10], "big")
        if count < 1:
            return None
        offset = 10
        utf8 = {}
        class_refs = {}
        index = 1
        while index < count:
            if offset >= len(data):
                return None
            tag = data[offset]
            offset += 1
            if tag == 1:
                if offset + 2 > len(data):
                    return None
                length = int.from_bytes(data[offset:offset + 2], "big")
                offset += 2
                if offset + length > len(data):
                    return None
                utf8[index] = data[offset:offset + length].decode("utf-8")
                offset += length
            elif tag == 7:
                if offset + 2 > len(data):
                    return None
                class_refs[index] = int.from_bytes(data[offset:offset + 2], "big")
                offset += 2
            elif tag in (8, 16, 19, 20):
                offset += 2
            elif tag == 15:
                offset += 3
            elif tag in (3, 4, 9, 10, 11, 12, 17, 18):
                offset += 4
            elif tag in (5, 6):
                offset += 8
                index += 1
            else:
                return None
            if offset > len(data):
                return None
            index += 1
        if offset + 6 > len(data):
            return None
        this_class = int.from_bytes(data[offset + 2:offset + 4], "big")
        name_index = class_refs.get(this_class)
        if name_index is None:
            return None
        result = utf8.get(name_index)
        if not isinstance(result, str) or not result:
            return None
        return result
    except (IndexError, UnicodeDecodeError):
        return None


def expected_exporter_class_name(relative_name: str):
    if not relative_name.endswith(".class"):
        return None
    for prefix in EXPORTER_CLASS_PREFIXES:
        if relative_name.startswith(prefix):
            return "dev/horizonlab/parity/" + relative_name[len(prefix):-len(".class")]
    return None


def valid_exporter_class(relative_name: str, data: bytes) -> bool:
    expected = expected_exporter_class_name(relative_name)
    return expected is not None and class_internal_name(data) == expected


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
    preferred = sdk / "ndk" / "28.2.13676358"
    candidates = sorted((sdk / "ndk").glob("*"), reverse=True)
    if preferred.is_dir():
        candidates = [preferred] + [path for path in candidates if path != preferred]
    for ndk in candidates:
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
        if len(parts) >= 8 and parts[-1].split("@", 1)[0] == symbol and parts[6] != "UND":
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
    """horizon-prepare's exporter bundle key over the kit's own files.

    Rust hashes only mods/horizon/src/test/java/dev/horizonlab/parity *.java
    sources (recursively), research-lock.json and exporters.rs, stripping CR
    from all text. Compression/zlib and JDK versions do not affect this key.
    """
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
        if name.startswith(KIT_JAVA_PREFIX) and name.endswith(".java")
    )
    for name in [*sources, "research-lock.json"]:
        data = entries[name].replace(b"\r", b"")
        digest.update(f"{name}\0{len(data)}\0".encode("utf-8"))
        digest.update(data)
    return digest.hexdigest()


def verify_prepare_kit(data: bytes, check) -> None:
    """assets/prepare-kit.zip carries only Horizon/Starling sources, pins and exporter classes.

    The kit is validated against the repo checkout and pinned hashes instead of
    trusting its own bundled manifest: all entries must match the repo files,
    research-lock.json has the expected fields and SHA-256, exporter classes have
    CAFEBABE/the matching dev.horizonlab.parity internal name and match the repo,
    and .java/.class files outside dev/horizonlab/parity plus any .jar are rejected.
    """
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
            all(info.date_time == FIXED_ZIP_TIME for info in infos),
            ", ".join(sorted({str(info.date_time) for info in infos})[:4]),
        )
        check(
            "prepare-kit.zip normalized entry permissions",
            all(info.create_system == 3 and info.external_attr == (0o100644 << 16) for info in infos),
            ", ".join(
                sorted(
                    {f"{info.create_system}:{oct(info.external_attr >> 16)}" for info in infos}
                )[:4]
            ),
        )
        exact = {
            "research-lock.json",
            "crates/horizon-prepare/src/exporters.rs",
            "exporters/manifest.json",
        }
        java_names = [name for name in names if name.endswith(".java")]
        class_names = [name for name in names if name.endswith(".class")]
        jar_names = sorted(name for name in names if name.endswith(".jar"))
        check("prepare-kit.zip carries no jars", not jar_names, ", ".join(jar_names[:5]))
        bad_java = sorted(
            name
            for name in java_names
            if not (
                name.startswith(KIT_JAVA_PREFIX)
                and safe_relative_name(name)
                and name.endswith(".java")
            )
        )
        check(
            "prepare-kit.zip Java sources only under dev/horizonlab/parity",
            not bad_java,
            ", ".join(bad_java[:5]),
        )
        bad_classes = sorted(
            name
            for name in class_names
            if not (
                any(name.startswith(prefix) for prefix in KIT_CLASS_PREFIXES)
                and safe_relative_name(name)
            )
        )
        check(
            "prepare-kit.zip exporter classes only under dev/horizonlab/parity",
            not bad_classes,
            ", ".join(bad_classes[:5]),
        )
        foreign = []
        for name in names:
            if not safe_relative_name(name):
                foreign.append(name)
                continue
            if name in exact:
                continue
            if name.startswith(KIT_JAVA_PREFIX) and name.endswith(".java"):
                continue
            if any(name.startswith(prefix) for prefix in KIT_CLASS_PREFIXES) and name.endswith(
                ".class"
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
        check(
            "prepare-kit.zip carries exporter Java sources",
            bool(java_names),
            f"{len(java_names)} files",
        )
        if missing or foreign or jar_names or bad_java or bad_classes or not java_names:
            return
        entries = {name: kit.read(name) for name in names}
        repo_anchor = (
            (ROOT / "research-lock.json").is_file()
            and (ROOT / "crates" / "horizon-prepare" / "src" / "exporters.rs").is_file()
            and (ROOT / "exporters" / "manifest.json").is_file()
            and (ROOT / PARITY_JAVA_PREFIX).is_dir()
        )
        check("prepare-kit repo checkout available", repo_anchor, str(ROOT))
        lock_hash = hashlib.sha256(entries["research-lock.json"]).hexdigest()
        manifest_hash = hashlib.sha256(entries["exporters/manifest.json"]).hexdigest()
        check(
            "prepare-kit research-lock.json SHA-256 pinned",
            lock_hash == EXPECTED_RESEARCH_LOCK_SHA256,
            f"{lock_hash} != {EXPECTED_RESEARCH_LOCK_SHA256}"
            if lock_hash != EXPECTED_RESEARCH_LOCK_SHA256
            else "",
        )
        check(
            "prepare-kit exporters manifest SHA-256 pinned",
            manifest_hash == EXPECTED_EXPORTERS_MANIFEST_SHA256,
            f"{manifest_hash} != {EXPECTED_EXPORTERS_MANIFEST_SHA256}"
            if manifest_hash != EXPECTED_EXPORTERS_MANIFEST_SHA256
            else "",
        )
        try:
            lock = json.loads(entries["research-lock.json"].decode("utf-8"))
            minecraft = lock.get("minecraft", {})
            lock_ok = (
                isinstance(lock, dict)
                and isinstance(minecraft, dict)
                and isinstance(minecraft.get("version"), str)
                and bool(minecraft["version"])
                and isinstance(minecraft.get("java_major"), int)
                and not isinstance(minecraft.get("java_major"), bool)
                and minecraft["java_major"] > 0
                and isinstance(minecraft.get("client_sha1"), str)
                and isinstance(minecraft.get("server_sha1"), str)
                and bool(re.fullmatch(r"[0-9a-f]{40}", minecraft["client_sha1"]))
                and bool(re.fullmatch(r"[0-9a-f]{40}", minecraft["server_sha1"]))
            )
        except (AttributeError, UnicodeDecodeError, ValueError):
            lock_ok = False
        check("prepare-kit research-lock.json shape", lock_ok)
        if repo_anchor:
            try:
                repo_lock = (ROOT / "research-lock.json").read_bytes()
                repo_compiler = (
                    ROOT / "crates" / "horizon-prepare" / "src" / "exporters.rs"
                ).read_bytes()
                repo_manifest = (ROOT / "exporters" / "manifest.json").read_bytes()
                parity = ROOT / PARITY_JAVA_PREFIX
                repo_java = {
                    path.relative_to(ROOT).as_posix(): path.read_bytes()
                    for path in sorted(parity.rglob("*.java"))
                    if path.is_file()
                }
                kit_java = {name: entries[name] for name in java_names}
                repo_exporters = ROOT / "exporters"
                repo_classes = {
                    path.relative_to(repo_exporters).as_posix(): path.read_bytes()
                    for path in sorted(repo_exporters.rglob("*.class"))
                    if path.is_file()
                }
                kit_classes = {
                    name[len("exporters/"):]: entries[name] for name in class_names
                }
                checks = [
                    (
                        "prepare-kit research-lock.json matches repo",
                        entries["research-lock.json"] == repo_lock,
                    ),
                    (
                        "prepare-kit exporter compiler matches repo",
                        entries["crates/horizon-prepare/src/exporters.rs"] == repo_compiler,
                    ),
                    (
                        "prepare-kit exporters manifest matches repo",
                        entries["exporters/manifest.json"] == repo_manifest,
                    ),
                    (
                        "prepare-kit Java sources match repo",
                        set(kit_java) == set(repo_java)
                        and all(kit_java[name] == repo_java[name] for name in kit_java),
                    ),
                    (
                        "prepare-kit exporter classes match repo",
                        set(kit_classes) == set(repo_classes)
                        and all(kit_classes[name] == repo_classes[name] for name in kit_classes),
                    ),
                ]
            except OSError as error:
                checks = [("prepare-kit repo comparison", False)]
                print(f"  prepare-kit repo read error: {error}")
            for name, condition in checks:
                check(name, condition)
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
                    and bool(re.fullmatch(r"[0-9a-f]{64}", digest))
                    and safe_relative_name(name)
                    and any(name.startswith(prefix) for prefix in EXPORTER_CLASS_PREFIXES)
                    and name.endswith(".class")
                    for name, digest in classes.items()
                )
            )
        except (AttributeError, UnicodeDecodeError, ValueError):
            manifest, classes, key, shape_ok = {}, {}, "", False
        check("prepare-kit exporters manifest shape", shape_ok)
        actual_classes = {
            name[len("exporters/"):]: hashlib.sha256(entries[name]).hexdigest()
            for name in class_names
        }
        check(
            "prepare-kit exporter classes exact and intact",
            bool(classes)
            and set(classes) == set(actual_classes)
            and all(classes.get(name) == digest for name, digest in actual_classes.items()),
            f"{len(actual_classes)} classes",
        )
        invalid_classes = sorted(
            name
            for name in class_names
            if not valid_exporter_class(name[len("exporters/"):], entries[name])
        )
        check(
            "prepare-kit exporter classes are valid Horizon bytecode",
            not invalid_classes,
            ", ".join(invalid_classes[:5]),
        )
        try:
            computed = prepare_kit_exporter_key(entries)
            key_ok = computed == key == EXPECTED_EXPORTERS_KEY
        except (KeyError, UnicodeDecodeError):
            computed, key_ok = "", False
        check(
            "prepare-kit exporter key matches sources and pinned key",
            key_ok,
            f"manifest {key} source {computed} expected {EXPECTED_EXPORTERS_KEY}"
            if not key_ok
            else "",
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
    manifests = [n for n in tree.children if n.tag == "manifest"]
    manifest = manifests[0] if len(manifests) == 1 else None
    applications = list(manifest.descendants("application")) if manifest else []
    application = applications[0] if len(applications) == 1 else None
    activities = list(manifest.descendants("activity")) if manifest else []
    activity = next(
        (a for a in activities if attr_is(a, "name", "android.app.NativeActivity")), None
    )
    metas = list(manifest.descendants("meta-data")) if manifest else []
    check(
        "single manifest and application",
        len(manifests) == 1 and len(applications) == 1,
        f"manifests={len(manifests)} applications={len(applications)}",
    )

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

    def under_queries(node):
        parent = node.parent
        while parent is not None:
            if parent.tag == "queries":
                return True
            parent = parent.parent
        return False

    required_categories = {
        "android.intent.category.LAUNCHER",
        "com.oculus.intent.category.VR",
        "org.khronos.openxr.intent.category.IMMERSIVE_HMD",
    }
    intent_filters = list(activity.descendants("intent-filter")) if activity else []
    launch_filters = []
    for intent_filter in intent_filters:
        filter_actions = {
            action.attr("name")
            for action in intent_filter.descendants("action")
            if action.attr("name")
        }
        filter_categories = {
            category.attr("name")
            for category in intent_filter.descendants("category")
            if category.attr("name")
        }
        if filter_actions == {"android.intent.action.MAIN"} and filter_categories == required_categories:
            launch_filters.append(intent_filter)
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
        "MAIN+LAUNCHER+VR+IMMERSIVE_HMD in the same intent-filter",
        len(launch_filters) == 1,
        f"matching filters={len(launch_filters)} total={len(intent_filters)}",
    )
    check(
        "single exact launch/VR intent-filter",
        len(intent_filters) == 1 and len(launch_filters) == 1,
        f"filters={len(intent_filters)}",
    )
    permission_nodes = (
        [n for n in manifest.descendants() if n.tag in ("uses-permission", "uses-permission-sdk-23")]
        if manifest
        else []
    )
    permissions = {p.attr("name") for p in permission_nodes if p.attr("name")}
    expected_permissions = {
        "org.khronos.openxr.permission.OPENXR",
        "org.khronos.openxr.permission.OPENXR_SYSTEM",
    }
    if variant["require_internet"]:
        expected_permissions.update(
            {
                "android.permission.INTERNET",
                "android.permission.ACCESS_NETWORK_STATE",
            }
        )
    check("OpenXR permission", "org.khronos.openxr.permission.OPENXR" in permissions)
    check(
        "OpenXR system permission",
        "org.khronos.openxr.permission.OPENXR_SYSTEM" in permissions,
    )
    if variant["require_internet"]:
        check("Internet permission", "android.permission.INTERNET" in permissions)
        check(
            "Network state permission (DNS/SRV via ConnectivityManager)",
            "android.permission.ACCESS_NETWORK_STATE" in permissions,
        )
    check(
        "permissions exact (no extra permissions)",
        permissions == expected_permissions
        and len(permission_nodes) == len(permissions)
        and all(p.tag == "uses-permission" for p in permission_nodes),
        f"found={sorted(permissions)} expected={sorted(expected_permissions)}",
    )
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
        "single NativeActivity",
        len(activities) == 1 and activity is not None,
        f"activities={len(activities)}",
    )
    check(
        "NativeActivity exported=true",
        activity is not None and attr_is(activity, "exported", "true"),
        f"exported={activity.attr('exported') if activity else None}",
    )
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
    check(
        "extractNativeLibs=true",
        application is not None and attr_is(application, "extractNativeLibs", "true"),
        f"extractNativeLibs={application.attr('extractNativeLibs') if application else None}",
    )
    allow_backup = bool_attr(application, "allowBackup")
    if variant["require_backup_disabled"]:
        check("allowBackup=false (Starling)", allow_backup is False, f"allowBackup={allow_backup}")
    else:
        check("allowBackup not enabled (probe)", allow_backup is not True, f"allowBackup={allow_backup}")
    debuggable = bool_attr(application, "debuggable")
    check(
        "debuggable not enabled",
        application is None
        or application.attr_entry("debuggable") is None
        or debuggable is False,
        f"debuggable={debuggable}",
    )
    full_backup = application.attr("fullBackupContent") if application else None
    check(
        "fullBackupContent disabled/absent",
        full_backup is None or full_backup.strip().lower() == "false",
        f"fullBackupContent={full_backup!r}",
    )
    risky_true = []
    risky_present = []
    for node in tree.descendants():
        for attr_name in (
            "debuggable",
            "testOnly",
            "allowBackup",
            "usesCleartextTraffic",
            "requestLegacyExternalStorage",
            "preserveLegacyExternalStorage",
            "directBootAware",
            "grantUriPermissions",
        ):
            if node.attr_entry(attr_name) is not None and bool_attr(node, attr_name) is not False:
                risky_true.append(f"{node.tag}:{attr_name}")
        for attr_name in ("sharedUserId", "networkSecurityConfig", "dataExtractionRules"):
            if node.attr_entry(attr_name) is not None:
                risky_present.append(f"{node.tag}:{attr_name}")
        if node.tag == "application" and node.attr_entry("name") is not None:
            risky_present.append("application:name")
    check(
        "no risky XML attributes",
        not risky_true and not risky_present,
        ", ".join(sorted(set(risky_true + risky_present))[:8]),
    )
    component_tags = {"activity", "activity-alias", "service", "receiver", "provider"}
    unexpected_components = []
    if manifest is not None:
        for node in manifest.descendants():
            if node.tag in component_tags and not under_queries(node):
                if node is activity:
                    continue
                unexpected_components.append(
                    f"{node.tag}:{node.attr('name') or node.attr('authorities') or ''}"
                )
    check(
        "no components outside <queries> except NativeActivity",
        not unexpected_components,
        ", ".join(unexpected_components[:8]),
    )
    allowed_root_tags = {
        "uses-sdk",
        "uses-permission",
        "uses-feature",
        "queries",
        "application",
    }
    root_tags = {child.tag for child in manifest.children} if manifest else set()
    check(
        "manifest top-level elements expected",
        manifest is not None and root_tags <= allowed_root_tags and "application" in root_tags,
        ", ".join(sorted(root_tags - allowed_root_tags)),
    )
    app_tags = {child.tag for child in application.children} if application else set()
    check(
        "application children only meta-data/activity",
        application is not None
        and app_tags <= {"meta-data", "activity"}
        and "activity" in app_tags,
        ", ".join(sorted(app_tags - {"meta-data", "activity"})),
    )
    activity_tags = {child.tag for child in activity.children} if activity else set()
    check(
        "activity children only meta-data/intent-filter",
        activity is not None
        and activity_tags <= {"meta-data", "intent-filter"}
        and "intent-filter" in activity_tags,
        ", ".join(sorted(activity_tags - {"meta-data", "intent-filter"})),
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
    expected_authorities = {
        "org.khronos.openxr.runtime_broker",
        "org.khronos.openxr.system_runtime_broker",
    }
    expected_actions = {
        "org.khronos.openxr.OpenXRRuntimeService",
        "org.khronos.openxr.OpenXRApiLayerService",
    }
    check(
        "OpenXR loader broker queries",
        queries is not None
        and authorities == expected_authorities
        and actions == expected_actions
        and {
            p.tag for p in queries.children
        }
        <= {"provider", "intent"},
        f"authorities={sorted(authorities)} actions={sorted(actions)}",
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
        if variant["normalize_zip"]:
            bad_times = sorted(
                info.filename for info in entries if info.date_time != FIXED_ZIP_TIME
            )
            check(
                "ZIP entry timestamps normalized",
                not bad_times,
                ", ".join(bad_times[:5]),
            )
            bad_modes = sorted(
                info.filename
                for info in entries
                if not info.filename.startswith("META-INF/")
                and (
                    info.create_system != 3
                    or info.external_attr != (0o100644 << 16)
                )
            )
            check(
                "ZIP entry permissions normalized",
                not bad_modes,
                ", ".join(bad_modes[:5]),
            )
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
            expected_lib_hash = EXPECTED_LAUNCHER_SHA256.get(Path(name).name)
            if expected_lib_hash is not None:
                actual_hash = hashlib.sha256(data).hexdigest()
                check(
                    f"{Path(name).name} SHA-256 pinned",
                    actual_hash == expected_lib_hash,
                    f"{actual_hash} != {expected_lib_hash}"
                    if actual_hash != expected_lib_hash
                    else "",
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
            program = run([readelf, "-l", out]).stdout
            dyn = run([readelf, "-d", out]).stdout
            if name in {
                f"lib/{ABI}/libstarling_java.so",
                f"lib/{ABI}/libstarling_javac.so",
            }:
                entry_point = re.search(
                    r"Entry point address:\s+(0x[0-9a-fA-F]+)", hdr
                )
                has_interp = re.search(r"(?m)^\s*INTERP\s", program) is not None
                flags_1_pie = any(
                    "(FLAGS_1)" in line and re.search(r"\bPIE\b", line)
                    for line in dyn.splitlines()
                )
                check(
                    f"{Path(name).name} is a PIE executable (PT_INTERP + DT_FLAGS_1 PIE)",
                    re.search(r"Type:\s+DYN\b", hdr) is not None
                    and entry_point is not None
                    and int(entry_point.group(1), 16) != 0
                    and has_interp
                    and flags_1_pie,
                    f"interp={has_interp} pie={flags_1_pie}",
                )
                check(
                    f"{Path(name).name} imports dlopen and dlsym",
                    has_imported_symbol(readelf, out, "dlopen")
                    and has_imported_symbol(readelf, out, "dlsym"),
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
            load_lines = [line for line in program.splitlines() if line.strip().startswith("LOAD")]
            check(f"{Path(name).name} has LOAD segments", bool(load_lines))
            aligns = [line.split()[-1] for line in load_lines]
            check(
                f"{Path(name).name} 16 KiB LOAD alignment",
                bool(aligns) and all(int(a, 16) >= 0x4000 for a in aligns),
                ", ".join(aligns),
            )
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
            check(
                "libc++_shared.so packaged even though game lib does not NEED it",
                libcxx in names and "libc++_shared.so" not in needed_by_lib.get(game_lib, []),
            )

    if failures:
        print(f"FAILED {len(failures)} check(s): {', '.join(failures)}")
        return 1
    print("All static APK checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
