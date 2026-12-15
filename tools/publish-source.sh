#!/usr/bin/env bash
# Copy the committed source to the public source repository, without this repository's history.
#
# Usage: tools/publish-source.sh CHECKOUT     fills CHECKOUT (a clone of the public repository) and commits
# It does not push: look at the result, then push it. Do this whenever packages or an ISO are published,
# so that the public source is the source they were built from.
#
# Left out: the working notes for the AI agents. It stops if it finds a key, or any line of
# ~/.config/valkyrieos/personal-terms (one word or name per line; never put that file in a repository).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$(cd "${1:?usage: tools/publish-source.sh CHECKOUT}" && pwd)"
terms="${XDG_CONFIG_HOME:-$HOME/.config}/valkyrieos/personal-terms"
[[ -d "$out/.git" && "$out" != "$root" ]] || { echo "Error: $out is not a clone of the public repository." >&2; exit 1; }
[[ -s "$terms" ]] || { echo "Error: $terms is missing; list the names and words that must never be published." >&2; exit 1; }
[[ -z "$(git -C "$root" status --porcelain)" ]] || { echo "Error: commit your changes first." >&2; exit 1; }

new="$(mktemp -d)"
trap 'rm -rf "$new"' EXIT
git -C "$root" archive HEAD | tar -x -C "$new"
rm -f "$new/AGENTS.md" "$new/CLAUDE.md"

if found="$(grep -rnIiwF -f <(grep -v '^[[:space:]]*$' "$terms") "$new")"; then
  echo "Error: personal words found, nothing was copied:" >&2
  sed "s|^$new/||" <<<"$found" | cut -c1-200 >&2
  exit 1
fi
if grep -rlaE -e '^-----BEGIN [A-Z ]*PRIVATE KEY' -e 'gh[pousr]_[A-Za-z0-9]{30}' -e 'github_pat_[A-Za-z0-9_]{30}' "$new"; then
  echo "Error: the files above hold a key or token, nothing was copied." >&2
  exit 1
fi

find "$out" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
cp -a "$new/." "$out/"
git -C "$out" add -A
if git -C "$out" diff --cached --quiet; then echo "==> The public source is already up to date."; exit 0; fi
git -C "$out" -c user.name=DarkSaber203 -c user.email=51129540+DarkSaber203@users.noreply.github.com \
  commit -q -m "ValkyrieOS source, $(date +%Y-%m-%d)

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
echo "==> Committed in $out:"
git -C "$out" log --oneline -1
