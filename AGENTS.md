# Clint

A simple video editor in Rust for people without editing experience. "Clint" is short for "Clips Lined-up In No Time". The repository still has its working title, `rust-movie-maker`.

Everything in this repo is in English: code, docs, issues and commits. The app itself ships in German and English.

## Rules

This file is the single source for all agents. `CLAUDE.md`, `GEMINI.md` and `.github/copilot-instructions.md` only point here, so change rules here.

- **Before you change anything:** read `GLOSSARY.md` and the ADRs for the area. Use the glossary's terms. If your work contradicts an ADR, say so instead of silently overriding it.
- **Simplicity beats features.** Build what the issue asks for, nothing on top.
- **Worktrees:** make changes in your own git worktree and branch. The main folder stays on `main`.
- **Commit, push and merge only when the user asks.** Never force-push `main`.
- **Commits and PR titles:** `type(scope): message`, scope optional. The types are in `CONTRIBUTING.md`.
- **Pull requests:** fill in `.github/pull_request_template.md` completely, including the AI model.
- **Checks:** run `scripts/check.sh` before every commit. With the first crate, add formatting, clippy and tests on Linux and Windows to it and to CI.
- **Report honestly:** write "tested" only for what you ran, and name what you could not test, such as Windows.
- **Prototypes** are throwaway: a `prototype/<name>` branch, never merged. Record the result in an ADR.
- **Licences:** no GPL code or libraries in the app. Keep the copyright notice of reused MIT code.
- **Private data:** no private media, names, paths, addresses or tokens in code, tests, issues or screenshots. Capture only the app's own window, never the whole desktop.
- **Name and logo:** do not use the names, faces, quotes or likenesses of real people in the app, docs or marketing. Do not call the product "Movie Maker".

## References (not part of this repo, gitignored)

- `gerbera-studio/`: .NET/WPF model for features and engine (MIT, keep the copyright notice when reusing code)
- `WindowsMovieMakerDecomp/`: lookup only, for how the original behaves; do not copy code or assets

## Agent skills

### Issue tracker

Issues and specs live as GitHub issues in `d0dg3r/rust-movie-maker` (CLI `gh`). See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the root. See `docs/agents/domain.md`.
