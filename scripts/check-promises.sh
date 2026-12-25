#!/usr/bin/env bash
# Runs the daemon and the interface, and proves that they open no network socket and change no project file.
set -euo pipefail

cd "$(dirname "$0")/.."
binary=${1:-target/release/knockon}
bench=$(dirname "$binary")/knockon-bench
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cp -r fixtures/nest-sample "$work/project"
git -C "$work/project" init --quiet
echo 'node_modules/' > "$work/project/.gitignore"
git -C "$work/project" add --all
fingerprint() { (cd "$work/project" && find . -path ./.git -prune -o -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum); }

before=$(fingerprint)
strace --follow-forks --quiet=all --trace=socket,connect,execve --output="$work/trace" \
  "$bench" usages "$work/project" > "$work/report" &
strace --follow-forks --quiet=all --trace=socket,connect,execve --output="$work/trace-ui" \
  "$bench" git "$work/project" > "$work/report-ui" &
# Tracing makes everything slow, so missed time limits don't matter here.
wait
after=$(fingerprint)

grep --quiet "Files" "$work/report" || { echo "The daemon never became ready"; cat "$work/report"; exit 1; }
grep --quiet "AF_UNIX" "$work/trace" || { echo "The trace saw no sockets at all"; exit 1; }
grep --quiet 'execve(.*"git".*"status"' "$work/trace-ui" || { echo "The interface never asked Git"; exit 1; }
if grep --extended-regexp "AF_INET|AF_NETLINK|execve\(.*(npm|node|curl|wget)\"" "$work/trace" "$work/trace-ui"; then
  echo "Network access or a package manager was found, see above"
  exit 1
fi
[[ "$before" == "$after" ]] || { echo "A project file changed"; exit 1; }
echo "No network sockets, no package manager, no changed files"
