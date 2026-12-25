# knockon for the desktop

You give Claude a task, it works in a copy of your project, and you see what its work breaks before you accept it. Linux only, and still early. It doesn't replace the terminal version: both stay, and share one daemon.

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

| Key | |
|---|---|
| Enter | Send the task |
| Esc | Stop the agent |
| Shift+Tab | Next mode |
| Alt+1, Alt+2 | Open or close the panels "Claude" and "What breaks" |
| Ctrl+1, Ctrl+2 | Claude's changes, your changes |
| Ctrl+Q | Quit |

Colours follow the system. `KNOCKON_THEME=light` or `dark` decides otherwise.

## Modes

The menu under the text box has the modes of Claude Code:

| Mode | |
|---|---|
| Manual | Asks before it runs a command. The app starts in this mode |
| Accept edits | Claude Code's own mode for editing without questions |
| Plan | Writes a plan first, and starts when you agree |
| Auto | Claude decides what it has to ask |

"Bypass permissions" is left out. In that mode Claude could write to your project itself, and you would not see it first.

## What reaches your project

Edits reach it only when you accept them. The agent works in a Git worktree under `~/.local/state/knockon/copies`, which starts with your uncommitted edits. Its edits there need no question, and neither do knockon's own tools, which only read. Everything else that Claude asks about, such as running a command, waits for your yes. A command can reach files outside the copy, your project included, so read it before you say yes. In Auto, Claude decides what it asks, so a command may run without your yes. Accept applies the patch on the screen, all of it or nothing, and Undo takes it back. A copy with work that you did not accept stays when you quit.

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
