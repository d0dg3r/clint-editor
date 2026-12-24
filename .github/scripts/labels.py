"""Labels a new issue or pull request with its area and platform (CONTRIBUTING.md, "Labels").

Run by .github/workflows/labels.yml. An issue is read from the answers in its form, or else from
its title; a pull request from the paths it changes. It only adds labels and runs once, when
something is opened, so it never undoes a correction.

To see what it would do, without changing anything: python3 .github/scripts/labels.py --dry-run <number>
"""

import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request

REPOSITORY = os.environ.get("GITHUB_REPOSITORY", "d0dg3r/clint-editor")
AREA_QUESTION = "Part of Clint"  # the same question as in the issue forms
SYSTEM_QUESTION = "Operating system"
TRIAGE = {"needs-triage", "needs-info", "ready-for-agent", "ready-for-human", "wontfix"}
# A change that touches more areas than this is about none of them.
MOST_AREAS = 4

# Name (also the answer in the forms): description, words in an issue title, paths in a pull request.
AREAS = {
    "film strip": (
        "Clips on the main track: order, trim, split, speed, transitions, title cards",
        r"film strip|main track|clips?|trim\w*|split\w*|speed|transitions?|title cards?",
        r"crates/app/src/view/(strip/(?!sound_lanes|text_lane|overlay_lanes|waveforms)|speed|title_card|transition)"
        r"|crates/editor/src/(speed|transition|thumbnails)\.rs|crates/editor/src/render/transition\.",
    ),
    "texts and overlays": (
        "What lies over the picture",
        r"texts?|overlays?|fonts?",
        r"crates/app/src/view/(strip/(text_lane|overlay_lanes)|text|overlay|handles)\.rs"
        r"|crates/editor/(src/(texts\.rs|overlays\.rs|text/|render/over\.)|fonts/)",
    ),
    "picture": (
        "Effects, colours, borders, rotation and aspect ratio",
        r"effects?|colou?rs?|borders?|rotat\w*|aspect ratio",
        r"crates/app/src/view/(look|framing)\.rs"
        r"|crates/editor/src/(look\.rs|framing\.rs|render/(picture|backdrop)\.)",
    ),
    "sound": (
        "Music, noises, voice-over, volume and fades",
        r"sounds?|audio|music|volume|fades?|voice-over",
        r"crates/app/src/(sound\.rs|view/(levels|pin|strip/(sound_lanes|waveforms))\.rs)"
        r"|crates/editor/src/(sounds|mix|waveforms|media/(audio|tempo))\.rs",
    ),
    "playback": (
        "Preview and player",
        r"play|playback|preview|playhead|seek\w*",
        r"crates/app/src/(transport|measure|view/preview)\.rs|crates/editor/src/(playback|quality)\.rs",
    ),
    "media files": (
        "Adding and reading videos, photos and sound files",
        r"import\w*|heic|codecs?|hevc|photos?|media",
        r"crates/app/src/view/media\.rs"
        r"|crates/editor/src/(import\.rs|media/(decoder|frame|heif|libraries|mod|video)\.rs)",
    ),
    "export": (
        "Writing the finished film",
        r"export\w*|presets?|mp4|encod\w*",
        r"crates/app/src/export|crates/editor/src/export/",
    ),
    "project": (
        "Saving, opening and undo",
        r"projects?|sav(e|es|ed|ing)|reopen\w*|autosave|undo|redo",
        r"crates/app/src/view/(project|close|start)\.rs"
        r"|crates/editor/src/(project_file|saver|files|claim|history)\.rs",
    ),
    "packages": (
        "Installing, packages, build and releases",
        r"install\w*|packages?|packaging|flatpak|arch|appimage|releases?|nightly|build",
        r"packaging/|xtask/|\.github/workflows/(build|nightly|release)",
    ),
}
PLATFORMS = {
    "linux": (r"linux|wayland|x11|flatpak|arch|appimage", r"packaging/linux/"),
    "windows": (r"windows(?! movie maker)", r"packaging/windows/"),
}


def answer(body: str, question: str) -> list[str]:
    """What was chosen for a question of the issue form; GitHub writes it below a heading."""
    found = re.search(rf"^### {re.escape(question)}\s*\n+([^\n#]+)", body.replace("\r\n", "\n"), re.MULTILINE)
    return [part.strip().lower() for part in found[1].split(",")] if found else []


def in_title(words: str, title: str) -> bool:
    return re.search(rf"\b({words})\b", title, re.IGNORECASE) is not None


def issue_labels(title: str, body: str, present: set[str]) -> list[str]:
    chosen = answer(body, AREA_QUESTION)
    if chosen:
        areas = [name for name in AREAS if name in chosen]
    else:
        areas = [name for name, (_, words, _) in AREAS.items() if in_title(words, title)]
    chosen = answer(body, SYSTEM_QUESTION)
    if chosen:
        platforms = [name for name in PLATFORMS if name in chosen]
    else:
        platforms = [name for name, (words, _) in PLATFORMS.items() if in_title(words, title)]
    labels = named(areas, platforms)
    if not present & TRIAGE:
        labels.append("needs-triage")
    return labels


def pull_request_labels(paths: list[str]) -> list[str]:
    def touched(pattern: str) -> bool:
        return any(re.match(pattern, path) for path in paths)

    areas = [name for name, (_, _, pattern) in AREAS.items() if touched(pattern)]
    platforms = [name for name, (_, pattern) in PLATFORMS.items() if touched(pattern)]
    labels = named(areas, platforms)
    if paths and all(path.endswith(".md") for path in paths):
        labels.append("documentation")
    return labels


def named(areas: list[str], platforms: list[str]) -> list[str]:
    if len(areas) > MOST_AREAS:
        areas = []
    return [f"area: {name}" for name in areas] + [f"platform: {name}" for name in platforms]


def look_of(label: str) -> dict[str, str]:
    """Colour and description for a label that does not exist yet."""
    group, _, name = label.partition(": ")
    if group == "area":
        return {"color": "70dc9f", "description": AREAS[name][0]}
    if group == "platform":
        return {"color": "0fc2d4", "description": f"Only or mainly on {name.capitalize()}"}
    return {"color": "ededed", "description": ""}


def token() -> str:
    return os.environ.get("GITHUB_TOKEN") or subprocess.check_output(["gh", "auth", "token"], text=True).strip()


def request(method: str, path: str, payload=None):
    call = urllib.request.Request(
        f"https://api.github.com/repos/{REPOSITORY}/{path}",
        method=method,
        data=None if payload is None else json.dumps(payload).encode(),
        headers={"Authorization": f"Bearer {token()}", "Accept": "application/vnd.github+json"},
    )
    with urllib.request.urlopen(call, timeout=30) as response:
        return json.load(response)


def changed_paths(number: int) -> list[str]:
    paths, page = [], 1
    while files := request("GET", f"pulls/{number}/files?per_page=100&page={page}"):
        paths += [file["filename"] for file in files]
        page += 1
    return paths


def create_missing(label: str) -> None:
    try:
        request("POST", "labels", {"name": label, **look_of(label)})
    except urllib.error.HTTPError as error:
        if error.code != 422:  # 422: it exists already
            raise


def main() -> None:
    dry_run = "--dry-run" in sys.argv
    number = int(sys.argv[-1])
    issue = request("GET", f"issues/{number}")
    present = {label["name"] for label in issue["labels"]}
    if "pull_request" in issue:
        wanted = pull_request_labels(changed_paths(number))
    else:
        wanted = issue_labels(issue["title"], issue["body"] or "", present)
    new = [label for label in wanted if label not in present]
    print(f"#{number}: {', '.join(new) or 'nothing to add'}")
    if new and not dry_run:
        for label in new:
            create_missing(label)
        request("POST", f"issues/{number}/labels", {"labels": new})


if __name__ == "__main__":
    main()
