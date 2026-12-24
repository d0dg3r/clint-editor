# Contributing to Clint

Code written with AI agents is welcome. Say which model did the work.

Everyone here follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

1. Read [GLOSSARY.md](GLOSSARY.md) and the decisions in [docs/adr/](docs/adr/) for the area you touch.
2. Search the open issues and pull requests for the same topic.
3. For a feature, open an issue first and wait until it is labelled `ready-for-agent` or `ready-for-human`. Simplicity beats features, so not every good idea fits.
4. Comment on an issue before you work on it, so that nobody does it twice.

How to build and test is in [AGENTS.md](AGENTS.md#build-test-format), also for people.

## Pull requests

- One topic per pull request, on its own branch. No unrelated refactoring or reformatting.
- Title and commits: `type(scope): message`, the scope is optional. Types: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `chore`, `ci`, `build`. Write it as a user would read it.
- Fill in the template. Report only what you really ran, and name what you could not test.
- A visible change needs a screenshot. Use sample media, never private videos or photos.
- A change of behaviour in `crates/editor` needs a test that fails without it. For a bug, write that test first. The interface is checked by hand.
- `scripts/check.sh` must pass. CI runs it too.
- Without write access, work in a fork. A [maintainer](README.md#maintainers) reviews and merges.
- A decision that is hard to reverse needs an ADR in `docs/adr/`.

## Labels

A bot adds the area and platform once, when an issue or pull request is opened. Correct them freely; it does not come back.

| Label | Meaning | Set by |
|---|---|---|
| `area: …`, `platform: …` | What it is about. Issues: from the form or the title. Pull requests: from the changed files, no area if there are more than four | Bot |
| `documentation` | A pull request that changes only Markdown files | Bot |
| `bug`, `enhancement` | Kind of issue. For pull requests the title says it | Issue form |
| `needs-triage` | No maintainer has looked at the issue yet | Issue form, bot |
| `needs-info` | Waiting for the author | Maintainers |
| `ready-for-agent`, `ready-for-human` | Accepted, work can start: by anyone including AI agents, or only by a person | Maintainers |
| `wontfix` | Will not be done | Maintainers |
| `good first issue`, `help wanted` | A good place to start | Maintainers |

The rules are in [labels.py](.github/scripts/labels.py).

## Code and licences

- Clint is MIT-licensed, and so is what you contribute. Do not add code or libraries whose licence would change that, such as GPL. CI checks the licence of every crate against [deny.toml](deny.toml). FFmpeg is linked only as an LGPL build.
- Code reused from other projects keeps its copyright notice.
- Do not copy code or assets from Windows Movie Maker, decompiled or not.
