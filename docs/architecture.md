# Architecture

```
 knockon (one binary)
 ┌─────────────┐   Unix socket    ┌──────────────┐   JSON-RPC    ┌─────────────────┐
 │ tui, client │ ───────────────▶ │ daemon       │ ────────────▶ │ TypeScript 7.1  │
 │             │ ◀─────────────── │ one/project  │ ◀──────────── │ language server │
 └─────────────┘  versioned JSON  └──────────────┘               └─────────────────┘
```

The interface holds no code intelligence. It asks Git directly, so Git keeps working when the daemon doesn't. The daemon stays warm between sessions, so reopening a project is instant. The CLI and MCP server will use the same `client` crate and protocol.

## Crates

`protocol` ← `engine` ← `daemon`, and `protocol` ← `client` ← `tui`. `git` depends on none of them. `impact` joins `engine` and `git` for the daemon, and `tui` uses `git` directly. Only the `knockon` binary knows them all. A test enforces this.

## Protocol

- Each message is a 4-byte big-endian length followed by JSON.
- The client says `hello` with its version. The daemon answers `welcome`, or `rejected` when the major version differs.
- Requests carry an id. They run at the same time, and any of them can be cancelled.
- Long answers arrive in pages of 200, and the last page is marked.
- The daemon pushes index progress to every client. Since version 1.1 it also says when files or Git's state changed.
- New questions raise the minor version. Both sides skip a message they don't know, so an older window keeps working.

## Daemon

- **One per project.** A file lock decides who serves. A second daemon exits quietly.
- **Private.** The socket lives in a directory only its owner can open, and the daemon checks the user of each connection.
- **Crash-safe.** The lock disappears with the process, so the next daemon replaces a stale socket.
- **Replaced after an update.** A newer client stops an older daemon and starts its own, unless another window still uses it.
- **Idle exit** after 30 minutes without clients. `KNOCKON_IDLE_MINUTES` changes this.
- **File watching** covers the project's own folders. It skips `node_modules`, build output and hidden folders, and passes on changes after 30 ms of quiet, or 300 ms when changes keep coming. It also watches Git's branch, index and refs.

## Engine

`CodeEngine` is the only thing the daemon knows about TypeScript. The native adapter starts the language server, then opens its API session to load every project.

- **Adjusted configs.** TypeScript 7 rejects `baseUrl` and changed defaults that 5.x projects rely on. The adapter gives the server a corrected copy of `tsconfig.json` in memory, and the file on disk stays as it is.
- **Each file once.** A root config that would take every package's files keeps only those that no package owns.
- **Errors only where asked.** It checks the files it is given. The whole project is checked on request, one config at a time, and results arrive as they are found.
- **One scratch document.** Old and staged texts are outlined in a document that stays open. Opening a new one makes the server look through every project.
- **Warm search.** The first symbol search builds an index, so the daemon runs one as soon as the project is loaded.
- **No downloads.** By default the server runs `npm install` to fetch type packages. A setting turns this off, and an empty `PATH` makes it impossible.

## Impact

The `impact` crate compares the edits with an older version: the last commit, or where the branch started. The engine holds both versions at once, and reads the old one from memory.

1. **What changed.** Git gives the edited lines. The outline of both versions tells which symbols they belong to. Comments, blank lines and formatting don't count.
2. **Who can notice.** If the type of a symbol is the same as before, its users can't break, and only its own file is checked.
3. **Who uses it.** Usages come from the new code. For a name that is gone, they come from the old code.
4. **What breaks.** The files that use the change are checked, the closest first. An error counts when the old version didn't have it. Each error is given to the change it points at, or else to the closest one. Importers of a moved file, an edited barrel or a file whose imports now lead elsewhere are checked too.
5. **Which tests run it.** The code around each usage has users too. The walk goes on until it reaches tests.

Pages arrive after each step, so most errors show long before the walk ends. Two limits keep the largest edits in check: 600 usage questions and 1,500 files. When one is reached, the answer is marked as partial.

**It can't see** calls that TypeScript can't see, such as an HTTP request to a route or a provider asked for by a string. Phase 4 adds those.

## The project's own TypeScript

Errors come from TypeScript 7 first. The version in the project's `node_modules` can then confirm them.

- It runs only after the user allowed it for this project. The answer is kept in `$XDG_STATE_HOME/knockon/trust`, and the daemon refuses without it.
- It checks the project of each changed file, and writes nothing.
- Errors are matched by file and line. The two versions number and word some of them differently.

## Git

The `git` crate runs the `git` program and reads its machine formats.

- **Safe to read.** Reading takes no locks and downloads nothing. The user's colour, prefix and external diff settings can't change the output.
- **Exact bytes.** Diffs are kept as Git printed them, so one hunk can be staged from any file, whatever its name, encoding or line endings.
- **The user's own Git for commits.** Hooks, signing and identity work as they do in a shell.
- **Nothing discards work.** There is no command that throws away changes, and Git itself refuses a switch that would overwrite them.

## Interface

1. Draw the first frame.
2. Ask Git for the changes, and connect to the daemon, both on background threads.
3. Redraw at once for a key press, and at most every 33 ms for daemon messages.

`App` turns an event into new state and a list of effects. The runner carries the effects out, so tests can drive the whole interface without a terminal.

- **Questions** to the daemon are kept per topic. A new one cancels the one before, and all of them wait while the project loads.
- **Pages** such as a file or a list of usages stack on top of a tab, and `esc` goes back one.
- **Reads** have one thread per kind. While one is busy, only the newest request waits, because moving fast through a list needs only the last diff.
- **Actions** run one after the other, and none is skipped.
- **Drawing** touches only the visible rows, so a huge diff costs the same as a small one.
- **An editor in the terminal** gets the keyboard for itself until it closes.

Each frame is wrapped in a synchronized update, so terminals never show half of one. Benchmarks use the end marker to time frames.
