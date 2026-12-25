#!/usr/bin/env bash
# Checks that $BODY lists every commit subject from stdin, each after a blank line.
# Squash merging keeps only the description, and the changelog is built from that.
set -euo pipefail

mapfile -t subjects
if ((${#subjects[@]} < 2)); then
  echo "One commit, so the title is enough"
  exit 0
fi

listed=$(tr -d '\r' <<< "$BODY" | awk 'previous == "" { print } { previous = $0 }')
missing=0
for subject in "${subjects[@]}"; do
  if ! grep --quiet --line-regexp --fixed-strings -- "$subject" <<< "$listed"; then
    echo "Missing from the description: $subject"
    missing=1
  fi
done
if ((missing)); then
  echo "Add the output of: git log --reverse --format='%s%n' origin/main..HEAD"
  exit 1
fi
echo "All ${#subjects[@]} commits are listed"
