#!/usr/bin/env bash
# Prints the licences of every package that a program is built from: third-party.sh MANIFEST
set -euo pipefail
shopt -s nullglob

packages=$(cargo metadata --manifest-path "$1" --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu |
  jq --raw-output '.packages[] | select(.source != null) | [.name, .version, .license // "see its files", .repository // "", .manifest_path] | @tsv' | sort)

echo "This program is built from these packages:"
echo
awk -F '\t' '{ printf "%s %s, %s, %s\n", $1, $2, $3, $4 }' <<< "$packages"

declare -A printed
while IFS=$'\t' read -r name version _ _ manifest; do
  for file in "$(dirname "$manifest")"/{LICENSE,LICENCE,COPYING,NOTICE}*; do
    [[ -f $file ]] || continue
    # Many packages share the same text, once is enough.
    sum=$(sha256sum < "$file")
    [[ -z ${printed[$sum]:-} ]] || continue
    printed[$sum]=yes
    printf '\n--- %s %s, %s\n\n' "$name" "$version" "$(basename "$file")"
    cat "$file"
  done
done <<< "$packages"
