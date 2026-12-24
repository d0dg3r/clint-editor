"""Tests for labels.py. Run: python3 .github/scripts/test_labels.py"""

import re
import unittest
from pathlib import Path

import labels

ROOT = Path(__file__).resolve().parents[2]


class Issues(unittest.TestCase):
    def test_the_form_decides(self):
        body = "### Part of Clint\n\nSound\n\n### Operating system\n\nWindows\n\n### Computer and media\n\n_No response_"
        self.assertEqual(
            labels.issue_labels("Export stops", body, {"bug", "needs-triage"}), ["area: sound", "platform: windows"]
        )

    def test_not_sure_gives_no_area(self):
        self.assertEqual(labels.issue_labels("Export stops", "### Part of Clint\n\nNot sure", {"needs-triage"}), [])

    def test_without_a_form_the_title_decides(self):
        self.assertEqual(
            labels.issue_labels("Flatpak and Arch package", "", {"ready-for-agent"}),
            ["area: packages", "platform: linux"],
        )

    def test_an_issue_without_a_triage_label_needs_triage(self):
        self.assertEqual(labels.issue_labels("Hello", "", set()), ["needs-triage"])
        self.assertEqual(labels.issue_labels("Hello", "", {"needs-info"}), [])

    def test_words_are_matched_whole(self):
        self.assertEqual(labels.issue_labels("Search the archive", "", {"needs-triage"}), [])


class PullRequests(unittest.TestCase):
    def test_paths_decide(self):
        self.assertEqual(
            labels.pull_request_labels(["crates/app/src/view/strip/sound_lanes.rs", "crates/editor/src/mix.rs"]),
            ["area: sound"],
        )
        self.assertEqual(
            labels.pull_request_labels(["packaging/windows/installer.iss"]), ["area: packages", "platform: windows"]
        )

    def test_only_markdown_is_documentation(self):
        self.assertEqual(labels.pull_request_labels(["README.md", "docs/adr/0001-x.md"]), ["documentation"])
        self.assertEqual(labels.pull_request_labels(["README.md", "Cargo.toml"]), [])

    def test_a_change_of_everything_has_no_area(self):
        files = [str(path.relative_to(ROOT)) for path in ROOT.glob("crates/*/src/**/*.rs")]
        self.assertEqual(labels.pull_request_labels(files), [])


class Repository(unittest.TestCase):
    def test_the_forms_offer_exactly_the_areas(self):
        for form in ("bug_report", "feature_request"):
            text = (ROOT / f".github/ISSUE_TEMPLATE/{form}.yml").read_text()
            options = re.search(rf"label: {labels.AREA_QUESTION}\n\s+options: \[(.+)\]", text)
            self.assertIsNotNone(options, form)
            self.assertEqual([o.strip().lower() for o in options[1].split(",")], [*labels.AREAS, "not sure"], form)

    def test_every_area_has_files(self):
        """Moving a whole area must not silently lose its label."""
        paths = [str(path.relative_to(ROOT)) for path in ROOT.glob("crates/**/*") if path.is_file()]
        for name, (_, _, pattern) in labels.AREAS.items():
            if name != "packages":
                self.assertTrue(any(re.match(pattern, path) for path in paths), name)

    def test_descriptions_fit_github(self):
        for name in labels.AREAS:
            self.assertLessEqual(len(labels.look_of(f"area: {name}")["description"]), 100)


if __name__ == "__main__":
    unittest.main()
