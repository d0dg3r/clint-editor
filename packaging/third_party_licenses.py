#!/usr/bin/env python3
"""Writes the licences of the third-party code in Clint.

    python3 packaging/third_party_licenses.py FILE     write them to FILE
    python3 packaging/third_party_licenses.py --check  only check that they are complete

packaging/notices.sh runs it for every package, so the result is not in git. It lists every
crate the app links on a platform we release for, with the licence files in the crate. Build
and dev dependencies are not in the program and are left out. A crate without a licence file
gets the standard text from packaging/licenses/ and the authors its Cargo.toml names; the
script fails when that text is missing. FFmpeg is a separate file, see packaging/FFMPEG.txt.

Needs cargo and the sources of the crates, no build.
Adapted from Rusty Teams, MIT License, Copyright (c) 2026 Daniel Däschle.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Iterable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEXTS = ROOT / "packaging" / "licenses"
APP = "clint"

# The platforms build.yml releases.
TARGETS = (
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
)

# Name, SPDX license, files with the notice.
ASSETS = (
    (
        "Rust standard library",
        "Apache-2.0 OR MIT, and others",
        ["packaging/licenses/rust-std.txt", "packaging/licenses/Apache-2.0.txt"],
    ),
    ("Fonts Noto Sans, Noto Serif, Caveat, Anton, Nunito and Courier Prime", "OFL-1.1", ["crates/editor/fonts/OFL.txt"]),
)

# This crate's files have only the notice of the icons in it, so it gets the text of its license too.
WITHOUT_OWN_TEXT = {"gpui-kit-assets"}
# A file that is only the path of one outside the crate (a symlink packed as text).
POINTER = re.compile(r"(\.{1,2}/)+\S+")
# Every license text disclaims warranty. A file without that only names the license.
TERMS = re.compile(r"warrant|\bas[- ]is\b", re.IGNORECASE)

# PATENTS is the grant next to an AV1 license, FTL.TXT the license of FreeType.
NOTICE_FILE = re.compile(
    r"^((un)?licen[cs]es?|copying|copyright|notices?|patents|ftl|third[-_ ]?party[-_ ]?(licen[cs]es?|notices?))"
    r"([-_.].*)?$",
    re.IGNORECASE,
)
# `copying.rs` is code, `copyright.svg` an icon.
NOT_NOTICE = {
    ".rs",
    ".svg",
    ".png",
    ".html",
    ".toml",
    ".json",
    ".py",
    ".c",
    ".h",
    ".hunspell",
    ".orig",
    ".rej",
}
# Folders of a crate that are not compiled into it.
NOT_SHIPPED = {"tests", "test", "benches", "examples", "scripts", "cmake", "target"}

RULE = "=" * 80
HEADER = """\
Third-party licenses

Clint itself is under the MIT license, see LICENSE. It contains the third-party code
and assets listed here, each under its own license. The list comes first, the license texts
follow; the numbers in brackets point to them. The source of a crate is at
https://crates.io/crates/<name>/<version>.
"""


class LicenseError(Exception):
    pass


def shipped_packages(metadata: dict) -> list[dict]:
    """The third-party packages the app links: reachable from it without build or dev dependencies."""
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    members = set(metadata["workspace_members"])
    pending = [member for member in members if packages[member]["name"] == APP]
    if not pending:
        raise LicenseError(f"no workspace package named {APP}")
    reached: set[str] = set()
    while pending:
        package_id = pending.pop()
        if package_id in reached:
            continue
        reached.add(package_id)
        for dependency in nodes[package_id]["deps"]:
            if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                pending.append(dependency["pkg"])
    third_party = [packages[package_id] for package_id in reached - members]
    return sorted(third_party, key=lambda package: (package["name"], package["version"]))


def shipped_on_any(targets: Iterable[dict]) -> list[dict]:
    """The packages the app links on at least one target, from the metadata of each target."""
    shipped = {package["id"]: package for metadata in targets for package in shipped_packages(metadata)}
    return sorted(shipped.values(), key=lambda package: (package["name"], package["version"]))


def notice_files(folder: Path) -> list[Path]:
    found = []
    for path in folder.rglob("*"):
        inside = path.relative_to(folder).parts
        if any(part in NOT_SHIPPED for part in inside[:-1]) or path.suffix.lower() in NOT_NOTICE:
            continue
        # `LICENSES/MIT.txt`, `.licenses/Ann-MIT`: the folder has the telling name, not the file.
        in_license_folder = len(inside) > 1 and inside[-2].lower().lstrip(".") in ("licenses", "license")
        if (NOTICE_FILE.match(path.name) or in_license_folder) and path.is_file():
            found.append(path)
    return sorted(found, key=lambda path: path.relative_to(folder).as_posix())


def read(path: Path) -> str:
    lines = path.read_text(encoding="utf-8-sig", errors="replace").splitlines()
    return "\n".join(line.rstrip() for line in lines).strip("\n")


def standard_texts(package: dict, texts: Path) -> list[str]:
    """For a crate without a license text: the one we keep under its name, else the first license of
    its expression we have a text for."""
    own = texts / f"{package['name']}.txt"
    if own.is_file():
        return [read(own)]
    expression = package["license"] or ""
    # `MIT/Apache-2.0` is the old spelling of OR. AND needs every text. Splitting a nested
    # expression could lose a license it needs, so that one fails below.
    alternatives = [] if "(" in expression else re.split(r"\s+OR\s+|/", expression)
    for alternative in alternatives:
        paths = [texts / f"{name.strip()}.txt" for name in alternative.split(" AND ")]
        if all(path.is_file() for path in paths):
            authors = ", ".join(re.sub(r"\s*<[^>]*>", "", author) for author in package["authors"])
            holder = f"Copyright (c) {authors or 'the ' + package['name'] + ' authors'}"
            return [f"{holder}\n\n{read(path)}" for path in paths]
    raise LicenseError(
        f"{package['name']} {package['version']} has no license text, and packaging/licenses/ "
        f"has no text for its license ({expression or 'none given'})"
    )


def render(packages: list[dict], assets: list[tuple[str, str, list[str]]], texts: Path) -> str:
    numbers: dict[str, int] = {}
    bodies: list[str] = []

    def number(text: str) -> int:
        # The same license comes with other line breaks in every second crate.
        key = " ".join(text.split())
        if key not in numbers:
            bodies.append(text)
            numbers[key] = len(bodies)
        return numbers[key]

    def references(found: list[str]) -> str:
        return " ".join(f"[{index}]" for index in dict.fromkeys(map(number, found)))

    lines = [HEADER, RULE, "Assets and native libraries", RULE, ""]
    for name, license_name, found in assets:
        lines.append(f"{name}: {license_name} {references(found)}")
    lines += ["", RULE, "Rust crates", RULE, ""]
    for package in packages:
        folder = Path(package["manifest_path"]).parent
        found = [text for path in notice_files(folder) if (text := read(path)) and not POINTER.fullmatch(text)]
        if not any(map(TERMS.search, found)) or package["name"] in WITHOUT_OWN_TEXT:
            found += standard_texts(package, texts)
        license_name = package["license"] or "see text"
        lines.append(f"{package['name']} {package['version']}: {license_name} {references(found)}")
    for index, body in enumerate(bodies, 1):
        lines += ["", RULE, f"[{index}]", RULE, "", body]
    return "\n".join(lines) + "\n"


def generate(root: Path) -> str:
    # One target per call: on a Mac, cargo 1.100 panics when it filters for Linux and Windows together.
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform"]
    packages = shipped_on_any(
        json.loads(subprocess.run([*command, target], cwd=root, check=True, stdout=subprocess.PIPE).stdout)
        for target in TARGETS
    )
    assets = [
        (name, license_name, [read(root / file) for file in files]) for name, license_name, files in ASSETS
    ]
    return render(packages, assets, TEXTS)


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("output", nargs="?", type=Path, metavar="FILE", help="where to write the notices")
    target.add_argument("--check", action="store_true", help="write nothing, exit 1 when a notice is missing")
    arguments = parser.parse_args()
    try:
        text = generate(ROOT)
    except LicenseError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    if arguments.output:
        # Not write_text: its newline needs Python 3.10, the Xcode tools bring 3.9.
        with arguments.output.open("w", encoding="utf-8", newline="\n") as file:
            file.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
