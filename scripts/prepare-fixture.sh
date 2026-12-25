#!/usr/bin/env bash
# Copies the sample app to target/nest-sample as its own Git project, ready for benchmarks.
set -euo pipefail

cd "$(dirname "$0")/.."
rm -rf target/nest-sample
mkdir -p target
cp -r fixtures/nest-sample target/nest-sample
git -C target/nest-sample init --quiet
printf 'node_modules/\n' > target/nest-sample/.gitignore
git -C target/nest-sample add --all
