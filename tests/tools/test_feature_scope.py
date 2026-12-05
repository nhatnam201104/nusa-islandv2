"""Unit test cho tools/feature-scope.sh (nền chung T10)."""
import subprocess
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPT = REPO / "tools" / "feature-scope.sh"


def run_scope(feature: str, paths: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(SCRIPT), feature, "--stdin"],
        input="\n".join(paths) + ("\n" if paths else ""),
        capture_output=True,
        text=True,
        check=False,
    )


class FeatureScopeTest(unittest.TestCase):
    def test_in_scope_files_pass_cleanly(self):
        res = run_scope(
            "media",
            [
                "crates/nusa-island/src/feature/media/mod.rs",
                "crates/nusa-island/src/feature/media/view/music.rs",
                "extension/features/media.js",
                "tests/unit/mediaState.test.mjs",
                "tests/headless/harness/mediaFakePlayer.js",
                "docs/milestone-2-plan.md",
            ],
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertEqual(res.stderr, "")

    def test_shared_files_warn_but_exit_zero(self):
        res = run_scope(
            "system",
            [
                "crates/nusa-island/src/feature/system/state.rs",
                "docs/protocol.md",
                "Cargo.toml",
                "extension/schemas/org.gnome.shell.extensions.nusa-island.gschema.xml",
            ],
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("warning:", res.stderr)
        self.assertIn("docs/protocol.md", res.stderr)

    def test_other_feature_files_fail(self):
        res = run_scope(
            "media",
            [
                "crates/nusa-island/src/feature/media/mod.rs",
                "crates/nusa-island/src/feature/system/mod.rs",
            ],
        )
        self.assertEqual(res.returncode, 1)
        self.assertIn("error:", res.stderr)
        self.assertIn("feature/system/mod.rs", res.stderr)

    def test_core_files_fail(self):
        res = run_scope(
            "clipboard",
            [
                "crates/nusa-island/src/model.rs",
                "extension/session.js",
            ],
        )
        self.assertEqual(res.returncode, 1)
        self.assertIn("model.rs", res.stderr)
        self.assertIn("session.js", res.stderr)

    def test_unknown_feature_exits_two(self):
        res = run_scope("bogus", ["README.md"])
        self.assertEqual(res.returncode, 2)
        self.assertIn("unknown feature", res.stderr)


if __name__ == "__main__":
    unittest.main()
