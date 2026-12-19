#!/usr/bin/env python3
"""Reject local game artifacts even when somebody uses git add -f."""

import argparse
import collections
import hashlib
import json
from pathlib import Path, PurePosixPath
import subprocess
import sys

PRIVATE_ROOTS = {".local", "decompiled", "minecraft", "assets", "run", "logs"}
# Game/profiling artifacts and packaged binaries other than the pinned allowlist below.
PRIVATE_EXTENSIONS = {
    ".jar", ".class", ".dex", ".jfr", ".hprof", ".java",
    ".apk", ".aab", ".so", ".zip", ".keystore",
    ".dll", ".dylib", ".exe", ".wasm", ".a", ".o",
    ".mca", ".mcr", ".ogg",
}
ORIGINAL_JDK_TOOLS = {
    # Original observer of public Paper API events, with no server implementation code.
    "tools/fixtures/paper-trace-plugin/PaperTrace.java",
    "tools/JfrSummary.java",
    "tests/java/JfrFixture.java",
    "tests/java/GameFolderChecks.java",
    # Our own comparison driver; it calls the player's pinned vanilla jars at run time and carries none of their code.
    "tools/refactors/api-pr3/JsonNbtOracle.java",
}
# The Android app's own classes (packaging/android/build_apk.py), Horizon's code like the above.
ORIGINAL_ANDROID = {
    "packaging/android/java/io/github/juanluci/starling/StarlingActivity.java",
    "packaging/android/java/io/github/juanluci/starling/DisplayPreferences.java",
    "packaging/android/java/io/github/juanluci/starling/GameActivity.java",
    "packaging/android/java/io/github/juanluci/starling/LauncherActivity.java",
    "packaging/android/java/io/github/juanluci/starling/DiagnosticsActivity.java",
    "packaging/android/java/io/github/juanluci/starling/StartupRecovery.java",
    "packaging/android/java/io/github/juanluci/starling/TextMirror.java",
    "packaging/android/java/io/github/juanluci/starling/UpdateProvider.java",
    "packaging/android/java/io/github/juanluci/starling/NativeMods.java",
    "packaging/android/java/io/github/juanluci/starling/WorkService.java",
    "packaging/android/java/io/github/juanluci/starling/HorizonImport.java",
    "packaging/android/java/io/github/juanluci/starling/GameFolder.java",
    "packaging/android/java/io/github/juanluci/starling/GameFolderProvider.java",
    # The same activity before the app was named Starling, in the history.
    "packaging/android/java/dev/horizon/android/HorizonActivity.java",
}
# Existing Horizon benchmark/export helpers. New Java code is only allowed under the parity test oracle tree.
ORIGINAL_HORIZON_TOOLS = {
    "mods/horizon/src/bench/java/dev/horizonlab/bench/RedstoneDiff.java",
    "mods/horizon/src/bench/java/dev/horizonlab/bench/VanillaBench.java",
    "mods/horizon/src/bench/java/dev/horizonlab/bench/mixin/FrameHookMixin.java",
    "mods/horizon/src/bench/java/dev/horizonlab/bench/mixin/ServerLevelTickMixin.java",
    "mods/horizon/src/bench/java/dev/horizonlab/bench/mixin/TickHookMixin.java",
    "mods/horizon/src/neoforge-bench/java/dev/horizonlab/neoforgebench/NeoForgeBench.java",
    "mods/horizon/src/neoforge-oracle/java/dev/horizonlab/neoforge/FactsExporter.java",
}
PARITY_JAVA_PREFIX = "mods/horizon/src/test/java/dev/horizonlab/parity/"
ALLOWED_JAVA = ORIGINAL_JDK_TOOLS | ORIGINAL_ANDROID | ORIGINAL_HORIZON_TOOLS
# Tracked public binaries: exact path and exact SHA-256. Anything else is prohibited.
ALLOWED_ARTIFACTS = {
    "releases/0.1.0-probe/VRustCraft-0.1.0-probe-arm64-v8a.apk":
        "2c89d5721567c0e8b77310655bdc2057727843c23abc72c6ce14084395974f44",
    "packaging/vr/vendor/openxr/libopenxr_loader.so":
        "49a3cb45735a23e596711ba3127e407cd34a0ce2ed09dbd4f1d1839006b96d0f",
    "packaging/vr/vrustcraft-debug.keystore":
        "4f04c61dbcc4f7f7f53a9a1f3edb028da743b5b4305f4167c5a662ff79a07ec3",
    "tools/ci/vendor/pyyaml-6.0.3.zip":
        "94ac21b4343e15647b3b5b5bd594aab5b7d3cd8d2ce17db15acb7260d489b6fc",
}
# Horizon's own crate assets. Mojang namespaces, audio, archives and binaries are not allowed here.
ALLOWED_CRATE_ASSET_PREFIXES = (
    ("crates/horizon-client/assets/horizon/lang/", {".json"}),
    ("crates/horizon-client/assets/horizon/textures/gui/", {".png"}),
    ("crates/horizon-client/assets/touch/", {".png"}),
)
ALLOWED_CRATE_ASSET_EXACT = {
    "crates/horizon-client/assets/bedrock-touch.json": {".json"},
}
# The low-budget pack is Horizon's own small override of the vanilla namespace.
ALLOWED_MINECRAFT_ASSET_PREFIX = "packaging/lowbudget/pack/assets/"
MOJANG_ASSET_NAMESPACES = {"minecraft", "realms"}
# The prepared folder's files in one file (crates/horizon-core/src/prepared_files.rs): Mojang's data.
PRIVATE_NAMES = {"horizon-data.bin", ".mcassetsroot"}
# Vanilla's 1.13 data fixer tables, copied from its code until 2026-11; horizon-prepare now exports them from the
# player's jar (datafix-tables.json). Their old paths stay in history, so only the current tree is checked.
RETIRED_TABLES = {"crates/horizon-world/src/datafix/flat_tables.rs",
                  "crates/horizon-world/src/datafix/block_state_data.txt"}
# A file with this many entries like those tables' holds a copy of them, whatever its name or format:
# ItemStackTheFlatteningFix's `id.damage` keys, and BlockStateData's `id<TAB>name<TAB>` rows (raw or JSON-escaped).
TABLE_FINGERPRINTS = [r"minecraft:[a-z_]+\.[0-9]+", "[0-9]+(\t|\\\\t)minecraft:[a-z_]+(\t|\\\\t)"]
TABLE_ENTRIES = 50


def is_crate_asset(path):
    parts = PurePosixPath(path).parts
    return len(parts) >= 3 and parts[0] == "crates" and parts[2] == "assets"


def allowed_crate_asset(path):
    parsed = PurePosixPath(path)
    if ".." in parsed.parts:
        return False
    if path in ALLOWED_CRATE_ASSET_EXACT:
        return parsed.suffix.lower() in ALLOWED_CRATE_ASSET_EXACT[path]
    return any(
        path.startswith(prefix) and parsed.suffix.lower() in suffixes
        for prefix, suffixes in ALLOWED_CRATE_ASSET_PREFIXES
    )


def is_mojang_asset_path(path):
    parts = PurePosixPath(path).parts
    for index, part in enumerate(parts[:-1]):
        if part == "assets" and parts[index + 1] in MOJANG_ASSET_NAMESPACES:
            return not path.startswith(ALLOWED_MINECRAFT_ASSET_PREFIX)
    return False


def prohibited(path):
    parsed = PurePosixPath(path)
    if parsed.is_absolute() or ".." in parsed.parts:
        return True
    # Pinned public binaries are accepted here; their bytes are checked separately.
    if path in ALLOWED_ARTIFACTS or path in ALLOWED_JAVA:
        return False
    # Only the parity oracles may add new Java files; original tools stay an exact allowlist.
    if parsed.suffix.lower() == ".java":
        return not path.startswith(PARITY_JAVA_PREFIX)
    if is_crate_asset(path) and not allowed_crate_asset(path):
        return True
    if is_mojang_asset_path(path):
        return True
    return (
        bool(parsed.parts and parsed.parts[0] in PRIVATE_ROOTS)
        or parsed.suffix.lower() in PRIVATE_EXTENSIONS
        or parsed.name in PRIVATE_NAMES
    )


def read_tree_file(path):
    candidate = Path(path)
    if candidate.is_file():
        return candidate.read_bytes()
    return subprocess.check_output(["git", "cat-file", "blob", f":{path}"], stderr=subprocess.DEVNULL)


def artifact_problems(paths):
    """Check pinned binary hashes and the contents of Horizon's allowed crate assets."""
    problems = []
    for path in sorted(set(paths)):
        if not path:
            continue
        if path in ALLOWED_ARTIFACTS:
            try:
                data = read_tree_file(path)
            except (OSError, subprocess.CalledProcessError) as error:
                problems.append((path, f"cannot read pinned artifact: {error}"))
                continue
            actual = hashlib.sha256(data).hexdigest()
            expected = ALLOWED_ARTIFACTS[path]
            if actual != expected:
                problems.append((path, f"SHA-256 mismatch: expected {expected}, got {actual}"))
        elif is_crate_asset(path) and allowed_crate_asset(path):
            try:
                data = read_tree_file(path)
            except (OSError, subprocess.CalledProcessError) as error:
                problems.append((path, f"cannot read asset: {error}"))
                continue
            suffix = PurePosixPath(path).suffix.lower()
            if suffix == ".png" and not data.startswith(b"\x89PNG\r\n\x1a\n"):
                problems.append((path, "PNG signature mismatch"))
            elif suffix == ".json":
                try:
                    json.loads(data.decode("utf-8"))
                except (UnicodeDecodeError, json.JSONDecodeError) as error:
                    problems.append((path, f"invalid JSON asset: {error}"))
    return problems


def copied_tables():
    """Tracked files (in the index) that hold vanilla's retired data fixer tables."""
    found = {path for path in paths_in_repository() if path in RETIRED_TABLES}
    for pattern in TABLE_FINGERPRINTS:
        # Every match, not matching lines: a minified JSON file is one line.
        result = subprocess.run(["git", "grep", "--cached", "-I", "-z", "-o", "-E", "-e", pattern],
                                capture_output=True, text=True)
        if result.returncode not in (0, 1):
            raise RuntimeError(f"git grep failed: {result.stderr.strip()}")
        counts = collections.Counter(line.split("\0", 1)[0] for line in result.stdout.splitlines())
        found.update(path for path, count in counts.items() if count >= TABLE_ENTRIES)
    return found


def paths_in_repository(history=False, revisions=None):
    if not history:
        result = subprocess.check_output(["git", "ls-files", "-z"])
        return result.decode("utf-8").split("\0")
    # An empty push (including deletions only) must not fall back to HEAD or --all.
    if revisions is not None and not revisions:
        return []
    roots = ["--all"] if revisions is None else revisions
    # Include diffs against merge parents so merge-resolution-only artifacts are caught.
    # --no-renames: a rename is listed as a deletion and an addition, so both paths still show, and git skips its
    # rename search on every large merge diff (53 s -> 8 s on main's whole history).
    # Git pushes the stored objects, not the history presented by local replace refs.
    result = subprocess.check_output(["git", "--no-replace-objects", "log", "--format=", "--name-only",
                                      "-z", "-m", "--no-renames", *roots, "--"])
    return [path.lstrip("\n") for path in result.decode("utf-8").split("\0")]


def pushed_revisions(stream):
    """Read Git's pre-push ref updates and retain the non-deleted local object IDs."""
    revisions = []
    for line in stream:
        _local_ref, local_oid, _remote_ref, _remote_oid = line.split()
        if local_oid.strip("0"):
            revisions.append(local_oid)
    return revisions


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--history", action="store_true", help="Inspect paths in the history reachable from HEAD")
    mode.add_argument("--pre-push", action="store_true", help="Inspect history reachable from Git's ref updates on stdin")
    # CI's pull requests: only the commits a merge would add, not every ref's whole history.
    mode.add_argument("--range", metavar="BASE..HEAD", help="Inspect the commits of a revision range")
    args = parser.parse_args()
    # CI checks out every branch, so `--all` would fail main on any other branch's file: scan HEAD's ancestry.
    revisions = (pushed_revisions(sys.stdin) if args.pre_push else [args.range] if args.range
                 else ["HEAD"] if args.history else None)
    history = args.history or args.pre_push or bool(args.range)
    paths = paths_in_repository(history, revisions)
    # Millions of entries in a long history repeat a few thousand paths: judge each path once.
    rejected = sorted(path for path in set(paths) if path and prohibited(path))
    tables = [] if history else sorted(copied_tables())
    # Pinned binaries and allowed assets have their current contents checked in every mode.
    current_paths = paths if not history else paths_in_repository()
    problems = artifact_problems(current_paths)
    if tables:
        print("Vanilla's data fixer tables come from the player's jar (horizon-prepare), not from Git:",
              file=sys.stderr)
        for path in tables:
            print(f"  {path}", file=sys.stderr)
        return 1
    if rejected:
        print("Private game/profiling artifacts must stay outside Git:", file=sys.stderr)
        for path in rejected:
            print(f"  {path}", file=sys.stderr)
        return 1
    if problems:
        print("Allowed public artifacts failed their integrity checks:", file=sys.stderr)
        for path, reason in problems:
            print(f"  {path}: {reason}", file=sys.stderr)
        return 1
    print("Public tree check passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
