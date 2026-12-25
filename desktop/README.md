# knockon for the desktop

You give Claude a task, it works in a copy of your project, and you see what its work breaks before you accept it. Linux only, and still early. It doesn't replace the terminal version: both stay, and share one daemon.

![Claude's changes in the middle, and what they break on the right](../docs/images/desktop.png)

To install or build it, see [the guide](../docs/install-desktop.md).

## Several tasks

`+` or `Ctrl+N` starts another task while the first one works. Each has its own Claude and its own copy, and the list above the conversation says how it is doing: working, asking you, or what it breaks.

![Two tasks: one breaks four things, the other breaks nothing](../docs/images/desktop-tasks.png)

Copies hear of each other through your project. When you accept one task, the others get its change as soon as they are done, and are checked again. Your own edits reach a copy with your next message, and before you accept. If your project changed the same lines, nothing is written, and "Let Claude merge" gives Claude both versions.

## Edit a file

Click the pencil of a file, click a line twice, or press `F4`. This works for your project and for Claude's copy, so you can fix a detail before you accept it. After a save the app checks again and underlines what broke.

![A file open for editing, with two broken lines underlined](../docs/images/desktop-edit.png)

If Claude or another program changed the file since you opened it, nothing is written until you choose whose text stays. Unsaved text is never dropped without a question.

For larger work, "Open in WebStorm" or `Shift+F4` opens the same line in your own editor. The app uses `$VISUAL` or `$EDITOR` if that has a window, and otherwise looks for a known one, such as WebStorm, VS Code, Cursor or Zed.

## Keys

| Key | |
|---|---|
| Enter | Send the task |
| Ctrl+N | New task |
| Ctrl+Tab, Ctrl+Shift+Tab | Next and previous task |
| Esc | Stop the agent |
| Shift+Tab | Next mode |
| Alt+1, Alt+2 | Open or close the panels "Claude" and "What breaks" |
| Ctrl+1, Ctrl+2 | Claude's changes, your changes |
| F4, Shift+F4 | Edit this file here, or in your own editor |
| Ctrl+S, Esc | Save the open file, go back to the changes |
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

Edits reach it only when you accept them. The agent works in a Git worktree under `~/.local/state/knockon/copies`, which starts with your uncommitted edits. Its edits there need no question, and neither do knockon's own tools, which only read. Everything else that Claude asks about, such as running a command, waits for your yes. A command can reach files outside the copy, your project included, so read it before you say yes. In Auto, Claude decides what it asks, so a command may run without your yes. What you type into a file here is written when you save it, and at no other time. Accept applies the patch on the screen, all of it or nothing, and Undo takes it back. A copy with work that you did not accept stays when you quit.

The copy shares your `node_modules`. If you let the agent install packages, they change for your project too.

## Test and measure

```sh
cargo test                                             # needs `cargo build` in the root first
cargo deny check                                       # licences, and no network libraries
cargo build --release --features measure,driver
rustc --edition 2024 -O examples/measure.rs -o target/measure
target/measure start target/release/knockon-desktop PROJECT
KNOCKON_AGENT=tests/support/agent.sh target/measure task target/release/knockon-desktop PROJECT "edit src/a.ts"
env -u WAYLAND_DISPLAY target/release/knockon-desktop PROJECT   # prints delays and drawing times
scripts/type.py 300                                    # in another terminal, types into that window
```
