#!/usr/bin/env python3
"""Build VRustCraft's OpenXR Android APK.

    python3 packaging/vr/build_vr_apk.py                      # build vr-probe + APK (default)
    python3 packaging/vr/build_vr_apk.py --variant starling   # build Starling VR-first + APK
    python3 packaging/vr/build_vr_apk.py --no-build           # package the library already built for --profile (skip cargo ndk)
    python3 packaging/vr/build_vr_apk.py --install            # adb install -r the APK

The APK declares the platform NativeActivity directly (``android:hasCode="false"``, no dex, no
Java/Kotlin) and carries either the F1 probe cdylib ``libvr_probe.so`` or Starling's
``libhorizon_android.so``, plus the Khronos OpenXR loader (``vendor/openxr``). It ships no
Minecraft assets or binaries.
"""

import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
# Public debug-only signing key (PKCS#12/JKS alias `vrustcraft`, store/key password `android`).
# It is not a secret and is committed so clean builds reproduce the same signer certificate that
# `verify_apk.py` pins (SHA-256 683163fb...649d). Never use it for a release build.
DEBUG_KEYSTORE = HERE / "vrustcraft-debug.keystore"

APPLICATION_ID = "dev.vrustcraft.probe"
LABEL = "VRustCraft VR"
LIB_NAME = "vr_probe"
PACKAGE = "vr-probe"
ABI = "arm64-v8a"
TRIPLE = "aarch64-linux-android"
MIN_SDK = 32
TARGET_SDK = 34
VERSION_CODE = 1
VERSION_NAME = "0.1.0-probe"
PLATFORM = "android-36"
BUILD_TOOLS = "35.0.0"
NDK = "28.2.13676358"

STARLING_APPLICATION_ID = "dev.vrustcraft"
STARLING_LABEL = "VRustCraft"
STARLING_LIB_NAME = "horizon_android"
STARLING_PACKAGE = "horizon-android"
STARLING_VERSION_CODE = 2
STARLING_VERSION_NAME = "0.2.0-vr-dev"

VARIANTS = {
    "probe": {
        "application_id": APPLICATION_ID,
        "label": LABEL,
        "lib_name": LIB_NAME,
        "cargo_package": PACKAGE,
        "version_code": VERSION_CODE,
        "version_name": VERSION_NAME,
        "manifest": "AndroidManifest.xml",
        "strip_flag": "--strip-debug",
        "build_std": False,
    },
    "starling": {
        "application_id": STARLING_APPLICATION_ID,
        "label": STARLING_LABEL,
        "lib_name": STARLING_LIB_NAME,
        "cargo_package": STARLING_PACKAGE,
        "version_code": STARLING_VERSION_CODE,
        "version_name": STARLING_VERSION_NAME,
        "manifest": "AndroidManifest.starling.xml",
        "strip_flag": "--strip-unneeded",
        "build_std": True,
    },
}

PAGE_FLAGS = "-C link-arg=-Wl,-z,max-page-size=16384"
BUILD_ID_FLAGS = "-C link-arg=-Wl,--build-id=sha1"
# Same as packaging/android/build_apk.py: Android's pthread-key TLS runs out on the game's
# thread_locals, so std is built with native thread-local storage (-Zbuild-std, RUSTC_BOOTSTRAP)
# and linked with the NDK compiler runtime whose emutls object provides __emutls_get_address.
TLS_FLAGS = "-Z has-thread-local=yes"
BUILD_STD = "-Zbuild-std=std,panic_unwind"


def variant_settings(variant: str) -> dict:
    try:
        return VARIANTS[variant]
    except KeyError:
        sys.exit(f"build_vr_apk: unknown variant {variant!r}")


def sdk_dir() -> Path:
    env = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if env:
        return Path(env)
    return Path.home() / "Android" / "Sdk"


def tool(directory: Path, name: str) -> Path:
    for suffix in ("", ".exe", ".bat", ".cmd"):
        path = directory / (name + suffix)
        if path.is_file():
            return path
    sys.exit(f"build_vr_apk: {name} not found in {directory}")


def ndk_dir(sdk: Path) -> Path:
    env = os.environ.get("ANDROID_NDK_HOME")
    if env and (Path(env) / "toolchains").is_dir():
        return Path(env)
    pinned = sdk / "ndk" / NDK
    if pinned.is_dir():
        return pinned
    candidates = sorted((sdk / "ndk").glob("*"), key=lambda p: p.name)
    if candidates:
        print(f"build_vr_apk: NDK {NDK} not found, using {candidates[-1]}", flush=True)
        return candidates[-1]
    sys.exit("build_vr_apk: Android NDK not found (set ANDROID_NDK_HOME)")


def run(*args, env=None, capture=False, cwd=None):
    args = [str(a) for a in args]
    print("+", " ".join(args), flush=True)
    if capture:
        return subprocess.check_output(args, env=env, cwd=cwd, text=True)
    subprocess.run(args, check=True, env=env, cwd=cwd)


def build_env(ndk: Path, sdk: Path) -> dict:
    env = dict(os.environ)
    cargo_bin = Path.home() / ".cargo" / "bin"
    if cargo_bin.is_dir():
        env["PATH"] = f"{cargo_bin}:{env.get('PATH', '')}"
    env.setdefault("CARGO_HOME", str(Path.home() / ".cargo"))
    env.setdefault("RUSTUP_HOME", str(Path.home() / ".rustup"))
    env["ANDROID_NDK_HOME"] = str(ndk)
    env["ANDROID_HOME"] = str(sdk)
    env["ANDROID_SDK_ROOT"] = str(sdk)
    env["RUSTFLAGS"] = " ".join(x for x in (env.get("RUSTFLAGS", ""), PAGE_FLAGS, BUILD_ID_FLAGS) if x)
    return env


def cargo_target_dir() -> Path:
    return Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))


def emutls_runtime(ndk: Path) -> str:
    """NDK compiler runtime whose emutls.c provides __emutls_get_address for TLS_FLAGS."""
    clang = ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "lib" / "clang"
    found = sorted(clang.glob("*/lib/linux/libclang_rt.builtins-aarch64-android.a"))
    if not found:
        sys.exit(f"build_vr_apk: no libclang_rt.builtins-aarch64-android.a under {clang}")
    path = found[-1].as_posix()
    if " " in path:
        sys.exit(f"build_vr_apk: {path} has a space, which RUSTFLAGS would split: move the NDK")
    return path


def build_library(variant: str, profile: str, ndk: Path, sdk: Path):
    settings = variant_settings(variant)
    env = build_env(ndk, sdk)
    if shutil.which("cargo-ndk", path=env["PATH"]) is None:
        sys.exit("build_vr_apk: cargo-ndk is required (cargo install cargo-ndk --locked)")
    build_args = []
    if settings["build_std"]:
        env["RUSTFLAGS"] = " ".join(
            x for x in (env["RUSTFLAGS"], TLS_FLAGS, f"-C link-arg={emutls_runtime(ndk)}") if x
        )
        env["RUSTC_BOOTSTRAP"] = "1"
        # Matches packaging/android/build_apk.py: keep incremental compilation out of the symbol
        # hashes of the workspace crates, wherever the build runs.
        env["CARGO_INCREMENTAL"] = "0"
        sysroot = subprocess.check_output(
            ["rustc", "--print", "sysroot"], cwd=ROOT, text=True, env=env
        ).strip()
        if not (Path(sysroot) / "lib" / "rustlib" / "src" / "rust" / "library").is_dir():
            sys.exit("build_vr_apk: the Rust toolchain has no rust-src, which the std build needs: "
                     "rustup component add rust-src")
        build_args.append(BUILD_STD)
    build_args += ["--profile", profile, "-p", settings["cargo_package"]]
    # The dependency tree is shared with Starling; avoid a concurrent build holding Cargo's lock
    # for the same target directory.
    run(
        "cargo", "ndk", "-t", ABI, "--platform", str(MIN_SDK),
        "build", *build_args,
        cwd=ROOT, env=env,
    )


def library_path(lib_name: str, profile: str) -> Path:
    out_dir = {"dev": "debug", "quick": "quick", "fast": "fast", "release": "release"}.get(profile, profile)
    return cargo_target_dir() / TRIPLE / out_dir / f"lib{lib_name}.so"


def read_needed(ndk: Path, library: Path) -> list[str]:
    readelf = tool(ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "bin", "llvm-readelf")
    out = subprocess.check_output([str(readelf), "-d", str(library)], text=True)
    needed = []
    for line in out.splitlines():
        if "(NEEDED)" in line and "[" in line:
            needed.append(line.split("[", 1)[1].split("]", 1)[0])
    return needed


def check_emutls_resolved(ndk: Path, library: Path):
    nm = tool(ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "bin", "llvm-nm")
    out = subprocess.check_output([str(nm), "-D", "--undefined-only", str(library)], text=True)
    if "__emutls_get_address" in out.split():
        sys.exit(
            f"build_vr_apk: {library.name} leaves __emutls_get_address undefined, and no phone "
            "defines it"
        )


def strip_library(ndk: Path, src: Path, dst: Path, strip_flag: str):
    strip = tool(ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "bin", "llvm-strip")
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    run(strip, strip_flag, dst)


def write_manifest(out: Path, template: str, application_id: str, label: str,
                   lib_name: str) -> Path:
    source = HERE / template
    if not source.is_file():
        sys.exit(f"build_vr_apk: manifest template {source} not found")
    manifest = source.read_text(encoding="utf-8")
    manifest = manifest.replace("@APPLICATION_ID@", application_id).replace("@LABEL@", label)
    manifest = manifest.replace("@LIB_NAME@", lib_name)
    path = out / "AndroidManifest.xml"
    path.write_text(manifest, encoding="utf-8")
    return path


def package_apk(profile: str, out: Path, sdk: Path, ndk: Path, env: dict,
                variant: str, application_id: str, label: str) -> Path:
    settings = variant_settings(variant)
    lib_name = settings["lib_name"]
    version_code = settings["version_code"]
    version_name = settings["version_name"]
    build_tools = sdk / "build-tools" / BUILD_TOOLS
    android_jar = sdk / "platforms" / PLATFORM / "android.jar"
    out.mkdir(parents=True, exist_ok=True)

    src_lib = library_path(lib_name, profile)
    if not src_lib.is_file():
        sys.exit(f"build_vr_apk: {src_lib} not found; run without --no-build first")
    staged = out / "lib" / ABI
    shutil.rmtree(out / "lib", ignore_errors=True)
    staged.mkdir(parents=True)
    staged_lib = staged / f"lib{lib_name}.so"
    strip_library(ndk, src_lib, staged_lib, settings["strip_flag"])
    if settings["build_std"]:
        check_emutls_resolved(ndk, staged_lib)

    vendor = HERE / "vendor" / "openxr" / "libopenxr_loader.so"
    if not vendor.is_file():
        sys.exit(f"build_vr_apk: missing {vendor}")
    loader_sha = hashlib.sha256(vendor.read_bytes()).hexdigest()
    if loader_sha != "49a3cb45735a23e596711ba3127e407cd34a0ce2ed09dbd4f1d1839006b96d0f":
        sys.exit(f"build_vr_apk: vendored OpenXR loader changed (sha256 {loader_sha})")
    shutil.copyfile(vendor, staged / "libopenxr_loader.so")

    # Rust's Android std needs no shared libc++; copy it only if a dependency asks for it.
    needed = read_needed(ndk, staged_lib)
    if "libc++_shared.so" in needed:
        sysroot = ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "sysroot"
        libcxx = sysroot / "usr" / "lib" / "aarch64-linux-android" / "libc++_shared.so"
        if not libcxx.is_file():
            sys.exit(f"build_vr_apk: lib{lib_name}.so needs libc++_shared.so but it is not in the NDK")
        shutil.copyfile(libcxx, staged / "libc++_shared.so")
    print("build_vr_apk: NEEDED", needed, flush=True)

    manifest = write_manifest(out, settings["manifest"], application_id, label, lib_name)
    base = out / "base.apk"
    base.unlink(missing_ok=True)
    run(
        tool(build_tools, "aapt2"), "link", "-o", base,
        "--manifest", manifest,
        "-I", android_jar,
        "--min-sdk-version", str(MIN_SDK), "--target-sdk-version", str(TARGET_SDK),
        "--version-code", str(version_code), "--version-name", version_name,
        env=env,
    )

    unsigned = out / "unsigned.apk"
    shutil.copyfile(base, unsigned)
    with zipfile.ZipFile(unsigned, "a") as apk:
        # Stored uncompressed so zipalign -P 16 can page-align the shared objects in the APK.
        for lib in sorted(staged.iterdir()):
            apk.write(lib, f"lib/{ABI}/{lib.name}", compress_type=zipfile.ZIP_STORED)

    aligned = out / "aligned.apk"
    run(tool(build_tools, "zipalign"), "-P", "16", "-f", "4", unsigned, aligned, env=env)

    keystore = DEBUG_KEYSTORE
    if not keystore.is_file():
        sys.exit(f"build_vr_apk: missing debug keystore {keystore}")
    final = out / f"VRustCraft-{version_name}-{ABI}.apk"
    final.unlink(missing_ok=True)
    run(
        tool(build_tools, "apksigner"), "sign",
        "--ks", keystore, "--ks-key-alias", "vrustcraft",
        "--ks-pass", "pass:android", "--key-pass", "pass:android",
        "--out", final, aligned, env=env,
    )
    run(tool(build_tools, "apksigner"), "verify", "--verbose", final, env=env)
    print(f"build_vr_apk: wrote {final} ({final.stat().st_size} bytes, sha256 "
          f"{hashlib.sha256(final.read_bytes()).hexdigest()})", flush=True)
    return final


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", default="quick", help="Cargo profile (default: quick)")
    parser.add_argument(
        "--variant",
        choices=sorted(VARIANTS),
        default="probe",
        help="APK to build: the F1 probe (default) or Starling VR-first",
    )
    parser.add_argument(
        "--no-build",
        action="store_true",
        help="skip cargo ndk and package the library already built for --profile",
    )
    parser.add_argument("--install", action="store_true", help="adb install -r the APK")
    parser.add_argument("--application-id", default=None, help="override the variant's application id")
    parser.add_argument("--label", default=None, help="override the variant's label")
    parser.add_argument("--out", default=str(cargo_target_dir() / "vr"))
    args = parser.parse_args()

    settings = variant_settings(args.variant)
    sdk = sdk_dir()
    ndk = ndk_dir(sdk)
    env = build_env(ndk, sdk)
    if not args.no_build:
        build_library(args.variant, args.profile, ndk, sdk)
    out = Path(args.out)
    apk = package_apk(
        args.profile, out, sdk, ndk, env, args.variant,
        args.application_id or settings["application_id"],
        args.label or settings["label"],
    )
    if args.install:
        adb = shutil.which("adb") or sys.exit("build_vr_apk: adb not found")
        run(adb, "install", "-r", apk, env=env)


if __name__ == "__main__":
    main()
