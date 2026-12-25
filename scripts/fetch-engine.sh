#!/usr/bin/env bash
# Puts the pinned TypeScript engine in target/engine. Development only, knockon never downloads.
set -euo pipefail

version=7.1.2
sha512=LSv/JtN5OWFCbptROBUlqgGaYF1f7oF8jDCvrZiGIUQJZZEfCWI6QPVzV3L/o8at0PavPSzrjVhfUPdpJvg0cg==
url=https://registry.npmjs.org/@typescript/typescript-linux-x64/-/typescript-linux-x64-$version.tgz

cd "$(dirname "$0")/.."
if [[ "$(cat target/engine/version 2>/dev/null)" == "$version" && -f target/engine/LICENSE ]]; then
  echo "TypeScript $version is already in target/engine"
  exit 0
fi

mkdir -p target
archive=$(mktemp)
unpacked=$(mktemp -d -p target)
trap 'rm -rf "$archive" "$unpacked"' EXIT
curl --fail --silent --show-error --location --output "$archive" "$url"

if [[ "$(openssl dgst -sha512 -binary "$archive" | base64 --wrap=0)" != "$sha512" ]]; then
  echo "The checksum of TypeScript $version does not match" >&2
  exit 1
fi

tar --extract --gzip --file "$archive" --directory "$unpacked" --strip-components=2 package/lib
tar --extract --gzip --file "$archive" --directory "$unpacked" --strip-components=1 package/LICENSE package/NOTICE.txt
echo "$version" > "$unpacked/version"
rm -rf target/engine
mv "$unpacked" target/engine
chmod 755 target/engine
echo "TypeScript $version is in target/engine"
