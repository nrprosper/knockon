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
# These edit files and put them back, so each gets its own committed copy.
for what in impact nest refactor; do
  cp -r "$work/project" "$work/$what"
  git -C "$work/$what" -c user.name=Ada -c user.email=ada@example.com -c commit.gpgSign=false commit --quiet --message "chore: save"
done
fingerprint() { (cd "$work" && find project impact nest refactor -name .git -prune -o -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum); }

before=$(fingerprint)
for what in usages git run code problems impact nest refactor agents; do
  project=project
  if [[ -d $work/$what ]]; then project=$what; fi
  # Programs in the background of a script ignore Ctrl+C, unless told otherwise.
  env --default-signal=INT strace --follow-forks --quiet=all --trace=socket,connect,execve --string-limit=400 --output="$work/trace-$what" \
    "$bench" "$what" "$work/$project" > "$work/report-$what" &
done
# Tracing makes everything slow, so missed time limits don't matter here.
wait
after=$(fingerprint)

for what in usages code problems impact nest refactor agents; do
  grep --quiet "Files:" "$work/report-$what" || { echo "The daemon never became ready"; cat "$work/report-$what"; exit 1; }
  grep --quiet "AF_UNIX" "$work/trace-$what" || { echo "The trace saw no sockets at all"; exit 1; }
done
grep --quiet 'execve(.*"git".*"status"' "$work/trace-git" || { echo "The interface never asked Git"; exit 1; }
grep --quiet "Memory after the flood" "$work/report-run" || { echo "The terminals were never measured"; exit 1; }
grep --quiet 'execve("/bin/sh", \["/bin/sh"\]' "$work/trace-run" || { echo "No shell ran in a terminal"; exit 1; }
grep --quiet 'execve(.*"git".*"diff"' "$work/trace-impact" || { echo "The impact never asked Git for the edits"; exit 1; }
grep --quiet --extended-regexp '^Routes: [1-9]' "$work/report-nest" || { echo "No routes were found"; exit 1; }
grep --quiet --extended-regexp '^Files written: [1-9]' "$work/report-refactor" || { echo "No refactoring was written and undone"; exit 1; }
grep --quiet --extended-regexp '^Lines answered to the agent: [1-9]' "$work/report-agents" || { echo "The agent never got an answer"; exit 1; }
own_typescript='typescript/lib/tsc\.js.*"--noEmit"'
grep --quiet "$own_typescript" "$work/trace-problems" || { echo "The project's own TypeScript never ran"; exit 1; }
if grep --extended-regexp "AF_INET|AF_NETLINK|execve\(.*(npm|node|curl|wget)\"" "$work"/trace-* | grep --invert-match "$own_typescript"; then
  echo "Network access or a package manager was found, see above"
  exit 1
fi
[[ "$before" == "$after" ]] || { echo "A project file changed"; exit 1; }
echo "No network sockets, no package manager, no changed files"
