#!/usr/bin/env bash
# Checks the project rules from AGENTS.md that a machine can check. CI runs it too.
# Usage: scripts/check.sh ["PR title"]
# RULES_ONLY=1 leaves out the Rust checks; in CI, test.yml runs those on Linux and Windows.
set -u
cd "$(dirname "$0")/.." || exit 1
failed=0
fail() { echo "FAIL: $1"; failed=1; }

[ "$(cat CLAUDE.md)" = "@AGENTS.md" ] || fail "CLAUDE.md must only contain @AGENTS.md"
[ "$(cat GEMINI.md)" = "@AGENTS.md" ] || fail "GEMINI.md must only contain @AGENTS.md"
grep -q 'AGENTS.md' .github/copilot-instructions.md || fail ".github/copilot-instructions.md must point to AGENTS.md"

tracked=$(git ls-files -- gerbera-studio WindowsMovieMakerDecomp prototypes)
[ -z "$tracked" ] || fail "reference projects and prototypes must not be committed here"

for adr in docs/adr/*.md; do
    [[ $(basename "$adr") =~ ^[0-9]{4}-[a-z0-9-]+\.md$ ]] || fail "$adr: name must look like 0001-short-title.md"
    status=$(sed -n 's/^status: //p' "$adr" | head -1)
    [[ -z $status || $status =~ ^(proposed|accepted|rejected|deprecated|superseded.*)$ ]] || fail "$adr: unknown status '$status'"
done

# Relative links in Markdown files must lead somewhere.
while IFS=: read -r file link; do
    target=${link#*](}; target=${target%)}; target=${target%%#*}
    [[ -z $target || $target =~ ^[a-z]+: ]] && continue
    [ -e "$(dirname "$file")/$target" ] || fail "$file: broken link $target"
done < <(git ls-files -co --exclude-standard -- '*.md' | xargs grep -oHE '\]\([^) ]+\)')

if python3 --version >/dev/null 2>&1; then
    python3 -B .github/scripts/test_labels.py || fail "label rules, see .github/scripts/labels.py"
else
    echo "Skipped the label rules: no python3"
fi

if [ $# -gt 0 ]; then
    [[ $1 =~ ^(feat|fix|perf|refactor|docs|test|chore|ci|build)(\([a-z0-9-]+\))?!?:\ .+ ]] || fail "title must look like 'type(scope): message': $1"
fi

if [ "${RULES_ONLY:-0}" != 1 ]; then
    cargo fmt --all --check || fail "formatting, run: cargo fmt --all"
    cargo clippy --locked --workspace --all-targets -- -D warnings || fail "clippy"
    # A test that exports names the pinned FFmpeg program. The one of the system, which CI
    # does not have, must not stand in for it unnoticed.
    CLINT_FFMPEG=/nonexistent/ffmpeg \
        cargo test --locked --workspace --no-fail-fast || fail "tests"
fi

[ $failed -eq 0 ] && echo "All checks passed."
exit $failed
