#!/usr/bin/env python3
"""Tests for release_tool.py: python3 -m unittest discover -s .github/scripts"""

import json
import os
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

TOOL = Path(__file__).resolve().parent / "release_tool.py"

CARGO = textwrap.dedent(
    """\
    [package]
    name = "rbfrt"
    version = "0.1.11"

    [dependencies]
    tokio = { version = "1.52.3", features = ["rt-multi-thread"] }
    thrift = { version = "0.23.0", optional = true }
    """
)

README = textwrap.dedent(
    """\
    ![image](https://img.shields.io/badge/v-0.1.11-yellow)
    rbfrt = { version = "0.1.11", features = ["thrift-support"] }
    """
)

CHANGELOG = textwrap.dedent(
    """\
    # Changelog

    Intro text.

    ## [Unreleased]

    ### Fixed

    - A manual fix.

    ## [0.1.11] - 2026-07-10

    ### Added

    - Older entry.
    """
)

URL = "https://github.com/uni-tue-kn/rbfrt/pull/{}"


class ReleaseToolTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        (self.dir / "Cargo.toml").write_text(CARGO)
        (self.dir / "README.md").write_text(README)
        (self.dir / "CHANGELOG.md").write_text(CHANGELOG)

    def tearDown(self):
        self.tmp.cleanup()

    def run_tool(self, *args, deps=None, check=True):
        env = dict(os.environ)
        env.pop("DEPENDENCIES_JSON", None)
        if deps is not None:
            env["DEPENDENCIES_JSON"] = json.dumps(deps)
        result = subprocess.run(
            [sys.executable, str(TOOL), *args],
            cwd=self.dir,
            env=env,
            capture_output=True,
            text=True,
        )
        if check and result.returncode != 0:
            self.fail(f"release_tool {args} failed:\n{result.stderr}")
        return result

    def add(self, pr, deps=None, title="deps: bump something"):
        return self.run_tool(
            "add-entries", "--pr", str(pr), "--url", URL.format(pr), "--title", title, deps=deps
        )

    def changelog(self):
        return (self.dir / "CHANGELOG.md").read_text()

    def test_version(self):
        self.assertEqual(self.run_tool("version").stdout.strip(), "0.1.11")

    def test_add_entries_groups_and_folds_dependencies(self):
        self.add(16, [
            {"dependencyName": "tokio", "prevVersion": "1.52.3", "newVersion": "1.53.0"},
            {"dependencyName": "serde", "prevVersion": "1.0.228", "newVersion": "1.0.229"},
        ])
        self.add(17, [{"dependencyName": "actions/checkout", "prevVersion": "4", "newVersion": "7"}])
        self.add(18, [{"dependencyName": "tokio", "prevVersion": "1.53.0", "newVersion": "1.54.0"}])
        # Re-running for an already recorded PR changes nothing.
        self.add(18, [{"dependencyName": "tokio", "prevVersion": "1.53.0", "newVersion": "1.54.0"}])
        self.add(19, None, title="deps: bump the cargo group with 3 updates")

        expected_unreleased = textwrap.dedent(
            f"""\
            ## [Unreleased]

            ### Fixed

            - A manual fix.

            ### Dependencies

            - Bump `tokio` from 1.52.3 to 1.54.0 ([#16]({URL.format(16)}), [#18]({URL.format(18)}))
            - Bump `serde` from 1.0.228 to 1.0.229 ([#16]({URL.format(16)}))
            - deps: bump the cargo group with 3 updates ([#19]({URL.format(19)}))

            ### CI

            - Bump `actions/checkout` from 4 to 7 ([#17]({URL.format(17)}))

            ## [0.1.11] - 2026-07-10
            """
        )
        self.assertIn(expected_unreleased, self.changelog())

    def test_add_entries_creates_unreleased_section(self):
        (self.dir / "CHANGELOG.md").write_text("# Changelog\n\n## [0.1.11] - 2026-07-10\n\n- Old.\n")
        self.add(20, [{"dependencyName": "log", "prevVersion": "0.4.33", "newVersion": "0.4.34"}])
        self.assertEqual(
            self.changelog(),
            "# Changelog\n\n## [Unreleased]\n\n### Dependencies\n\n"
            f"- Bump `log` from 0.4.33 to 0.4.34 ([#20]({URL.format(20)}))\n\n"
            "## [0.1.11] - 2026-07-10\n\n- Old.\n",
        )

    def test_prepare_patch_release(self):
        self.add(16, [{"dependencyName": "tokio", "prevVersion": "1.52.3", "newVersion": "1.53.0"}])
        out = self.run_tool("prepare", "--released-version", "0.1.11", "--date", "2027-01-01")
        self.assertEqual(out.stdout.strip(), "0.1.12")
        self.assertIn('version = "0.1.12"', (self.dir / "Cargo.toml").read_text())
        self.assertIn('tokio = { version = "1.52.3"', (self.dir / "Cargo.toml").read_text())
        readme = (self.dir / "README.md").read_text()
        self.assertIn("badge/v-0.1.12-yellow", readme)
        self.assertIn('rbfrt = { version = "0.1.12"', readme)
        self.assertEqual(
            self.changelog(),
            textwrap.dedent(
                f"""\
                # Changelog

                Intro text.

                ## [Unreleased]

                ## [0.1.12] - 2027-01-01

                ### Fixed

                - A manual fix.

                ### Dependencies

                - Bump `tokio` from 1.52.3 to 1.53.0 ([#16]({URL.format(16)}))

                ## [0.1.11] - 2026-07-10

                ### Added

                - Older entry.
                """
            ),
        )
        notes = self.run_tool("notes", "--version", "0.1.12").stdout
        self.assertTrue(notes.startswith("### Fixed\n\n- A manual fix.\n"))

    def test_prepare_reuses_pending_release_and_explicit_bump(self):
        self.run_tool("prepare", "--released-version", "0.1.11", "--date", "2027-01-01")
        self.add(21, [{"dependencyName": "log", "prevVersion": "0.4.33", "newVersion": "0.4.34"}])
        # The 0.1.12 release PR was closed unmerged; the next run asks for a minor bump.
        out = self.run_tool(
            "prepare", "--released-version", "0.1.11", "--bump", "minor", "--date", "2027-02-01"
        )
        self.assertEqual(out.stdout.strip(), "0.2.0")
        changelog = self.changelog()
        self.assertNotIn("[0.1.12]", changelog)
        self.assertIn(
            "## [Unreleased]\n\n## [0.2.0] - 2027-02-01\n\n### Fixed\n\n- A manual fix.\n\n"
            f"### Dependencies\n\n- Bump `log` from 0.4.33 to 0.4.34 ([#21]({URL.format(21)}))\n\n"
            "## [0.1.11]",
            changelog,
        )
        self.assertIn("badge/v-0.2.0-yellow", (self.dir / "README.md").read_text())

    def test_prepare_keeps_manually_set_higher_version(self):
        cargo = self.dir / "Cargo.toml"
        cargo.write_text(cargo.read_text().replace('version = "0.1.11"', 'version = "1.0.0"', 1))
        out = self.run_tool("prepare", "--released-version", "0.1.11", "--date", "2027-01-01")
        self.assertEqual(out.stdout.strip(), "1.0.0")
        self.assertIn("## [1.0.0] - 2027-01-01", self.changelog())

    def test_prepare_without_entries(self):
        (self.dir / "CHANGELOG.md").write_text("# Changelog\n\n## [Unreleased]\n")
        self.run_tool("prepare", "--released-version", "0.1.11", "--date", "2027-01-01")
        self.assertEqual(
            self.changelog(),
            "# Changelog\n\n## [Unreleased]\n\n## [0.1.12] - 2027-01-01\n\n"
            "- Maintenance release without user-facing changes.\n",
        )

    def test_notes_missing_version_fails(self):
        result = self.run_tool("notes", "--version", "9.9.9", check=False)
        self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
