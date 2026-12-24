# Contributing to Clint

Code written with AI agents is welcome. Say which model did the work.

## Before you start

1. Read [GLOSSARY.md](GLOSSARY.md) and the decisions in [docs/adr/](docs/adr/) for the area you touch.
2. Search the open issues and pull requests for the same topic.
3. For a feature, open an issue first and wait until it is labelled `ready-for-agent` or `ready-for-human`. Simplicity beats features, so not every good idea fits.

## Pull requests

- One topic per pull request, on its own branch. No unrelated refactoring or reformatting.
- Title and commits: `type(scope): message`, the scope is optional. Types: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `chore`, `ci`, `build`. Write it as a user would read it.
- Fill in the template. Report only what you really ran, and name what you could not test.
- A visible change needs a screenshot. Use sample media, never private videos or photos.
- `scripts/check.sh` must pass. CI runs it too.
- A decision that is hard to reverse needs an ADR in `docs/adr/`.

## Code and licences

- Clint is MIT-licensed. Do not add code or libraries whose licence would change that, such as GPL. FFmpeg is linked only as an LGPL build.
- Code reused from other projects keeps its copyright notice.
- Do not copy code or assets from Windows Movie Maker, decompiled or not.
