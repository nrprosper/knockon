#!/usr/bin/env bash
# Packs release builds into target/packages: package.sh terminal|desktop
# The desktop archive holds both versions, because the app needs knockon beside it.
set -euo pipefail

cd "$(dirname "$0")/.."
case ${1:-} in
  terminal) archive=knockon-linux-x64.tar.gz ;;
  desktop) archive=knockon-desktop-linux-x64.tar.gz ;;
  *) echo "package.sh terminal|desktop" >&2 && exit 2 ;;
esac

mkdir -p target/packages
work=$(mktemp -d -p target)
trap 'rm -rf "$work"' EXIT
folder=$work/knockon
mkdir "$folder"

cp target/release/knockon LICENSE-MIT LICENSE-APACHE "$folder"
cp -r target/engine "$folder/engine"
scripts/third-party.sh Cargo.toml > "$folder/THIRD-PARTY.txt"
if [[ $1 == desktop ]]; then
  cp desktop/target/release/knockon-desktop "$folder"
  scripts/third-party.sh desktop/Cargo.toml > "$folder/THIRD-PARTY-DESKTOP.txt"
fi

# The same commit gives the same archive, whoever packs it.
tar --create --gzip --file "target/packages/$archive" --directory "$work" \
  --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$(git log -1 --format=%ct)" knockon
(cd target/packages && sha256sum "$archive" > "$archive.sha256" && du -h "$archive")
