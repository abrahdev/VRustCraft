"""The public-tree check scans HEAD's history, not every branch's."""
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest

from tools import check_public_tree

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "tools/check_public_tree.py"


def git(repo, *args):
    subprocess.run(["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.com", *args],
                   check=True, capture_output=True)


def check(repo, *args):
    return subprocess.run(["python3", str(SCRIPT), *args], cwd=repo, capture_output=True, text=True)


def commit_file(repo, path, content):
    destination = Path(repo) / path
    destination.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(content, str):
        content = content.encode()
    destination.write_bytes(content)
    git(repo, "add", "-f", path)
    git(repo, "commit", "-qm", path)


class HistoryScopeTests(unittest.TestCase):
    def repo_with_artifact_on_a_branch(self, directory):
        git(directory, "init", "-q", "-b", "main")
        (Path(directory) / "readme.md").write_text("public\n")
        git(directory, "add", "readme.md")
        git(directory, "commit", "-qm", "main")
        git(directory, "checkout", "-qb", "other")
        (Path(directory) / "Leak.java").write_text("class Leak {}\n")
        git(directory, "add", "Leak.java")
        git(directory, "commit", "-qm", "artifact")
        git(directory, "checkout", "-q", "main")

    def test_an_artifact_only_on_another_branch_does_not_fail_head_history(self):
        with TemporaryDirectory() as directory:
            self.repo_with_artifact_on_a_branch(directory)
            result = check(directory, "--history")
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_an_artifact_in_head_history_fails(self):
        with TemporaryDirectory() as directory:
            self.repo_with_artifact_on_a_branch(directory)
            git(directory, "merge", "-q", "--no-edit", "other")
            result = check(directory, "--history")
            self.assertEqual(result.returncode, 1)
            self.assertIn("Leak.java", result.stderr)

    def test_the_api_pr3_oracle_is_allowed_and_another_java_tool_is_not(self):
        with TemporaryDirectory() as directory:
            git(directory, "init", "-q", "-b", "main")
            tools = Path(directory) / "tools/refactors/api-pr3"
            tools.mkdir(parents=True)
            (tools / "JsonNbtOracle.java").write_text("class JsonNbtOracle {}\n")
            git(directory, "add", "-A")
            git(directory, "commit", "-qm", "oracle")
            self.assertEqual(check(directory, "--history").returncode, 0)
            (tools / "Other.java").write_text("class Other {}\n")
            git(directory, "add", "-A")
            git(directory, "commit", "-qm", "other")
            self.assertEqual(check(directory, "--history").returncode, 1)


class PathRuleTests(unittest.TestCase):
    def test_allowed_public_sources_assets_and_pinned_binaries(self):
        for path in [
            "releases/0.1.0-probe/VRustCraft-0.1.0-probe-arm64-v8a.apk",
            "packaging/vr/vendor/openxr/libopenxr_loader.so",
            "packaging/vr/vrustcraft-debug.keystore",
            "tools/ci/vendor/pyyaml-6.0.3.zip",
            "packaging/android/java/io/github/juanluci/starling/GameActivity.java",
            "packaging/android/native/java_launcher.c",
            "tests/java/JfrFixture.java",
            "tools/fixtures/paper-trace-plugin/PaperTrace.java",
            "mods/horizon/src/test/java/dev/horizonlab/parity/NewOracle.java",
            "mods/horizon/src/test/java/dev/horizonlab/parity/nested/NewOracle.java",
            "mods/horizon/src/bench/java/dev/horizonlab/bench/VanillaBench.java",
            "mods/horizon/src/neoforge-oracle/java/dev/horizonlab/neoforge/FactsExporter.java",
            "crates/horizon-client/assets/bedrock-touch.json",
            "crates/horizon-client/assets/horizon/lang/es_es.json",
            "crates/horizon-client/assets/horizon/textures/gui/mark.png",
            "crates/horizon-client/assets/touch/attack.png",
            "packaging/lowbudget/pack/assets/minecraft/textures/gui/footer_separator.png",
            "crates/horizon-client-render/src/jei_recipes/slot.png",
            "crates/horizon-theme/fonts/Geist-Regular.ttf",
            "crates/horizon-mod-package/src/sdk/bomb.tar.xz",
        ]:
            with self.subTest(path=path):
                self.assertFalse(check_public_tree.prohibited(path), path)

    def test_rejected_binaries_assets_and_new_java_paths(self):
        for path in [
            "other/libfoo.so",
            "other/probe.apk",
            "other/payload.zip",
            "other/debug.keystore",
            "crates/example/src/Foo.class",
            "crates/example/src/classes.dex",
            "crates/example/src/game.jar",
            "crates/example/assets/foo.png",
            "crates/example/assets/payload.apk",
            "crates/horizon-client/assets/minecraft/textures/block/stone.png",
            "crates/horizon-client/assets/horizon/sounds/ambient.ogg",
            "crates/horizon-client/assets/horizon/textures/block/stone.png",
            "crates/horizon-client/assets/horizon/lang/evil.class",
            "crates/horizon-client/assets/touch/payload.zip",
            "crates/horizon-client/assets/touch/notes.txt",
            "packaging/lowbudget/pack/assets/.mcassetsroot",
            "mods/horizon/src/main/java/dev/horizonlab/New.java",
            "mods/horizon/src/bench/java/dev/horizonlab/bench/NewBench.java",
            "mods/horizon/src/test/java/dev/horizonlab/parity/../Evil.java",
            "mods/horizon-lab/src/main/java/dev/horizonlab/New.java",
            "packaging/android/java/io/github/juanluci/starling/NewActivity.java",
            "tools/private.ogg",
        ]:
            with self.subTest(path=path):
                self.assertTrue(check_public_tree.prohibited(path), path)


class ArtifactIntegrityTests(unittest.TestCase):
    def test_allowlisted_binary_with_wrong_bytes_fails(self):
        with TemporaryDirectory() as directory:
            git(directory, "init", "-q", "-b", "main")
            path = "releases/0.1.0-probe/VRustCraft-0.1.0-probe-arm64-v8a.apk"
            commit_file(directory, path, b"not the verified probe\n")
            result = check(directory)
            self.assertEqual(result.returncode, 1)
            self.assertIn(path, result.stderr)
            self.assertIn("SHA-256 mismatch", result.stderr)

    def test_allowed_asset_with_non_image_bytes_fails(self):
        with TemporaryDirectory() as directory:
            git(directory, "init", "-q", "-b", "main")
            path = "crates/horizon-client/assets/touch/fake.png"
            commit_file(directory, path, b"\x7fELF not a png")
            result = check(directory)
            self.assertEqual(result.returncode, 1)
            self.assertIn(path, result.stderr)
            self.assertIn("PNG signature", result.stderr)

    def test_valid_allowed_assets_pass_and_history_rejects_unknown_apk(self):
        with TemporaryDirectory() as directory:
            git(directory, "init", "-q", "-b", "main")
            commit_file(directory, "crates/horizon-client/assets/touch/ok.png", b"\x89PNG\r\n\x1a\n")
            commit_file(directory, "crates/horizon-client/assets/horizon/lang/ok.json", "{}\n")
            self.assertEqual(check(directory).returncode, 0)
            self.assertEqual(check(directory, "--history").returncode, 0)
            commit_file(directory, "somewhere/other.apk", b"not allowed\n")
            result = check(directory, "--history")
            self.assertEqual(result.returncode, 1)
            self.assertIn("somewhere/other.apk", result.stderr)


if __name__ == "__main__":
    unittest.main()
