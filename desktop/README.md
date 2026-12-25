# knockon for the desktop

A trial. You give Claude a task, it works in a copy of your project, and you see what its work breaks before you accept it. Linux only.

## Build

It needs a few system packages, on Ubuntu:

```sh
sudo apt install pkg-config libfontconfig-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev
```

Then, from the root of the repository:

```sh
cargo build --release                  # knockon itself
cd desktop && cargo build --release    # about 8 minutes the first time
```

## Run

The app needs Claude Code, signed in, and its adapter for the [Agent Client Protocol](https://agentclientprotocol.com):

```sh
npm install --prefix ../target/agents/claude --ignore-scripts --omit=optional @agentclientprotocol/claude-agent-acp@0.119.2
export KNOCKON_AGENT=../target/agents/claude/node_modules/.bin/claude-agent-acp
export KNOCKON_PROGRAM=../target/release/knockon
target/release/knockon-desktop ~/code/my-project
```

Enter sends a task, Esc stops the agent, Ctrl+1 and Ctrl+2 switch between its changes and yours, and Ctrl+Q quits.

## What reaches your project

Only what you accept. The agent works in a Git worktree under `~/.local/state/knockon/copies`, which starts with your uncommitted edits. Its edits there need no question. Everything else that Claude asks about, such as running a command, waits for your yes. Accept applies the patch on the screen, all of it or nothing, and Undo takes it back. A copy with work that you did not accept stays when you quit.

The copy shares your `node_modules`. If you let the agent install packages, they change for your project too.

## Test and measure

```sh
cargo test                                             # needs `cargo build` in the root first
cargo build --release --features measure,driver
rustc --edition 2024 -O examples/measure.rs -o target/measure
target/measure start target/release/knockon-desktop PROJECT
KNOCKON_AGENT=tests/support/agent.sh target/measure task target/release/knockon-desktop PROJECT "edit src/a.ts"
env -u WAYLAND_DISPLAY target/release/knockon-desktop PROJECT   # prints delays and drawing times
scripts/type.py 300                                    # in another terminal, types into that window
```
