#!/usr/bin/env bash
# Unpacks an archive somewhere else and uses it like a new user: check-package.sh ARCHIVE
set -euo pipefail

archive=$(realpath "$1")
cd "$(dirname "$0")/.."
work=$(mktemp -d)
daemon=
trap '[[ -z $daemon ]] || kill "$daemon"; rm -rf "$work"' EXIT

(cd "$(dirname "$archive")" && sha256sum --check --quiet "$(basename "$archive").sha256")
mkdir -p "$work/lib" "$work/bin" "$work/run"
chmod 700 "$work/run"
tar --extract --gzip --file "$archive" --directory "$work/lib"
installed=$work/lib/knockon
ln -s "$installed/knockon" "$work/bin/knockon"

cp -r fixtures/nest-sample "$work/project"
git -C "$work/project" init --quiet
clean() { env --ignore-environment HOME="$work" XDG_RUNTIME_DIR="$work/run" PATH="$work/bin:/usr/bin:/bin" "$@"; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ $(clean knockon --version) == "knockon $version" ]] || { echo "knockon isn't version $version"; exit 1; }
clean knockon daemon "$work/project" > "$work/daemon.log" 2>&1 &
daemon=$!
for ((try = 0; try < 100; try++)); do
  if [[ -n $(find "$work/run" -type s) ]]; then break; fi
  sleep 0.1
done
clean knockon routes --project "$work/project" > "$work/routes" || { cat "$work/routes" "$work/daemon.log"; exit 1; }
grep --quiet "/users/:id" "$work/routes" || { echo "The routes of the sample app are missing"; cat "$work/routes"; exit 1; }

for text in LICENSE-MIT LICENSE-APACHE THIRD-PARTY.txt engine/LICENSE engine/NOTICE.txt; do
  [[ -s $installed/$text ]] || { echo "$text is missing"; exit 1; }
done

if [[ $archive == *desktop* ]]; then
  ln -s "$installed/knockon-desktop" "$work/bin/knockon-desktop"
  if ldd "$installed/knockon-desktop" | grep "not found"; then exit 1; fi
  [[ $(clean knockon-desktop --version) == "knockon-desktop $version" ]] || { echo "The app isn't version $version"; exit 1; }
  [[ -s $installed/THIRD-PARTY-DESKTOP.txt ]] || { echo "THIRD-PARTY-DESKTOP.txt is missing"; exit 1; }
fi

oldest=$(objdump --dynamic-syms "$installed"/knockon* | grep --only-matching 'GLIBC_[0-9.]*' | sort --version-sort --unique | tail -1)
echo "$(basename "$archive") works, and needs ${oldest/_/ } or newer"
