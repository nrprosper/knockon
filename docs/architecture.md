# Architecture

```
 knockon (one binary)
 ┌───────────────┐   Unix socket    ┌──────────────┐   JSON-RPC    ┌─────────────────┐
 │ tui, cli, mcp │ ───────────────▶ │ daemon       │ ────────────▶ │ TypeScript 7.1  │
 │ over client   │ ◀─────────────── │ one/project  │ ◀──────────── │ language server │
 └───────────────┘  versioned JSON  └──────────────┘               └─────────────────┘
```

The interface holds no code intelligence. It asks Git directly, so Git keeps working when the daemon doesn't. The daemon stays warm between sessions, so reopening a project is instant. The commands and the MCP server use the same `client` crate and protocol.

## Crates

`protocol` ← `engine` ← `daemon`, and `protocol` ← `client` ← `tui`. `ask` uses `client` too, and `cli` and `mcp` are built on `ask`. `git` depends on none of them. `nest` reads an app with `engine` and `git`. `impact` joins all three for the daemon. `refactor` plans edits with `engine` and `git`, and is the only crate that edits project files itself. `run` depends on none of them. `tui` uses `git` and `run` directly. Only the `knockon` binary knows them all. A test enforces this. The desktop app in `desktop/` is a workspace of its own, next to the terminal version. It uses `ask`, `client`, `git`, `protocol` and `run`.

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
- **Latest edits.** Since version 1.6, `Sync` answers once every edit made before it has reached the engine. The daemon creates an empty file in its own folder, which the system reports after everything that was written earlier.
- **File watching** covers the project's own folders. It skips `node_modules`, build output and hidden folders, and passes on changes after 30 ms of quiet, or 300 ms when changes keep coming. It also watches Git's branch, index and refs.

## Engine

`CodeEngine` is the only thing the daemon knows about TypeScript. The native adapter starts the language server, then opens its API session to load every project.

- **Adjusted configs.** TypeScript 7 rejects `baseUrl` and changed defaults that 5.x projects rely on. The adapter gives the server a corrected copy of `tsconfig.json` in memory, and the file on disk stays as it is.
- **Each file once.** A root config that would take every package's files keeps only those that no package owns.
- **Errors only where asked.** It checks the files it is given. The whole project is checked on request, one config at a time, and results arrive as they are found.
- **One scratch document.** Old and staged texts are outlined in a document that stays open. Opening a new one makes the server look through every project.
- **Warm search.** The first symbol search builds an index, so the daemon runs one as soon as the project is loaded.
- **No downloads.** By default the server runs `npm install` to fetch type packages. A setting turns this off, and an empty `PATH` makes it impossible.

- **Copies as versions.** An agent's copy is an unsaved version of the project: its edited files on top of what is loaded. Paths and lines are translated both ways. The last four versions stay loaded until a file changes. A folder that isn't a copy of the project is refused, and a copy with another `tsconfig.json` needs an engine of its own.

## Impact

The `impact` crate compares the edits with an older version: the last commit, or where the branch started. The engine holds both versions at once, and reads the old one from memory.

1. **What changed.** Git gives the edited lines. The outline of both versions tells which symbols they belong to. Comments, blank lines and formatting don't count.
2. **Who can notice.** If the type of a symbol is the same as before, its users can't break, and only its own file is checked.
3. **Who uses it.** Usages come from the new code. For a name that is gone, they come from the old code.
4. **What breaks.** The files that use the change are checked, the closest first. An error counts when the old version didn't have it. Each error is given to the change it points at, or else to the closest one. Importers of a moved file, an edited barrel or a file whose imports now lead elsewhere are checked too.
5. **What the app loses.** If the edits touch how a NestJS app is put together, it is read in both versions, and new missing providers, lost routes and lost guards are reported.
6. **Which routes and tests run it.** The code around each usage has users too. The walk goes on until it reaches route handlers, guards and tests. A test also counts when it requests one of those routes by its path.

Pages arrive after each step, so most errors show long before the walk ends. Two limits keep the largest edits in check: 600 usage questions and 1,500 files. When one is reached, the answer is marked as partial.

**It can't see** other calls that TypeScript can't see, such as an event name that two classes share.

## NestJS

The `nest` crate asks Git which files hold NestJS decorators, reads their syntax through the engine, and works out the rest itself. It never runs the app.

- **Values.** Decorators often get their lists from constants, spreads, functions and other files. A small evaluator follows these. What it can't follow becomes *unknown*, and marks the module as partly known.
- **Names.** The engine says what a name stands for, through barrels, aliases and packages. These questions go out in batches, because one round trip per name is slow.
- **Providers.** Each constructor parameter becomes a token, which is looked up the way Nest does: in the module, in what its imports export, then in global modules. The answer is *found*, *missing*, *unknown* or *from a library*. Only what is certainly missing is reported.
- **Routes.** The path joins the global prefix, the version, `RouterModule`, the controller and the method. Guards come from the app, the controller and the method, also through decorators that wrap others.
- **Memory.** Syntax is kept until a file's text changes, so reading the app again only parses what was edited.

**Not covered yet:** GraphQL resolvers, WebSocket gateways and `@RequestMapping` have no routes here. Interceptors and pipes aren't linked to routes. Versions sent in a header or media type aren't shown.

## Refactoring

The `refactor` crate turns a request into a **plan**: the old and new text of each file, perhaps a move, and notes about places it leaves alone. Planning writes nothing.

1. **Plan.** The engine suggests edits for renames and moves. knockon adds what it leaves out, and works out parameter changes by itself.
2. **Preview.** The daemon sends the plan as a patch, then checks the new code in memory and sends what it would break: type errors, missing providers and lost routes.
3. **Confirm.** Only `Apply` with the number of a plan writes. The daemon keeps the last 8 plans, and each can be written once.
4. **Write.** If any file differs from the preview, nothing is written. The undo is saved first, then each file is replaced in one step. If one fails, the others are put back.
5. **Undo** is a plan too, with its own preview. The last 10 are kept in `$XDG_STATE_HOME/knockon/refactors`, readable only by the user.

What knockon adds to the engine:

- **Renames** go on where the engine would write `Client as User` in a barrel. Usages are compared before and after, to find names that would silently mean something else.
- **Moves** also update `jest.mock`, `vi.mock`, `require` and `import()`, and keep path aliases such as `@common`.
- **Parameters** change in the function, in the interfaces and classes that share it, and in every call.

**Not possible yet:** moving one symbol to another file, moving a folder with its own `package.json` or `tsconfig.json`, and changing overloaded functions. A call that spreads its arguments may only get a note. Edits to `paths` in some `tsconfig.json` files are left to you, with a note.

## Running programs

The `run` crate finds what a project can run, and runs it. The interface uses it directly, and the daemon isn't involved.

- **A terminal each.** A program gets its own pseudo-terminal and session. knockon starts itself with a hidden option for this: that process takes over the terminal, then becomes the program.
- **Never in the way.** Each program has threads for reading, writing and waiting. Output is announced once until someone looks at it, and the interface goes first when both want the screen.
- **Stopping** reaches every process of the session, also those in the background. Whatever ignores it for 2 seconds is killed. Quitting stops everything.
- **Screens** are kept by the `vt100` library, with the last 5,000 rows. The 16 basic colours come from knockon's theme, and text that would be unreadable on its background is shown in black or white.
- **Scripts** run through the package manager that the project uses.
- **Tests** run the project's own test script without a package manager. Its file patterns, watch mode and coverage are left out, and the wanted files are added.
- **One test** runs by its name. If the name is only known while the test runs, as with `it.each`, the whole file runs.
- **Places** such as `src/users.ts:12:5` are found in the output when the user asks for the next one. Only files of the project count.

**Not possible yet:** a program that detaches itself on purpose isn't followed, hooks such as `pretest` don't run before a single test, and the mouse isn't passed on.

## Commands and agents

The `ask` crate turns a question into a whole answer. `cli` prints it, and `mcp` hands it to a coding agent.

1. **Connect.** Each question has a connection of its own, so an agent that waits keeps no daemon alive.
2. **Sync.** Every question first waits for the latest edits. If that fails, there is no answer instead of an old one.
3. **Find the symbol.** `UsersService.findOne`, `FILE:NAME`, `FILE:LINE:NAME` and `FILE:LINE:COLUMN` all work. When a name fits several symbols, the answer lists them. Paths outside the project are refused.
4. **Answer** as text grouped by file, or as JSON with paths from the project's root. Control characters are left out of the text.

**Commands** exit with 1 when something is broken or was not written, and with 2 when there is no answer. In a hook of `git commit --all` or `git commit FILE`, Git keeps the staged files in a temporary index that the daemon can't see. `impact --staged` then checks every uncommitted edit and says so.

**The MCP server** reads one JSON message per line and runs calls at the same time. It speaks version 2026-07-28, where each request stands alone, and 2025-11-25 and 2025-06-18, which start with a handshake. Calls can be cancelled and report progress while the project is read. Lists stop at 200 rows and say how many are left.

**Nothing here writes for an agent.** `mcp` never sends `Apply` or `SetTrust`. `cli` sends `Apply` only after a `y` from a terminal.

## The project's own TypeScript

Errors come from TypeScript 7 first. The version in the project's `node_modules` can then confirm them.

- It runs only after the user allowed it for this project. The same answer counts for scripts and tests. It is kept in `$XDG_STATE_HOME/knockon/trust`, and the daemon refuses without it.
- It checks the project of each changed file, and writes nothing.
- Errors are matched by file and line. The two versions number and word some of them differently.

## Git

The `git` crate runs the `git` program and reads its machine formats.

- **Safe to read.** Reading takes no locks and downloads nothing. The user's colour, prefix and external diff settings can't change the output.
- **Copies catch up.** The project's changes are merged into a copy with `git merge-tree`, which needs Git 2.40. If both changed the same lines, the copy stays as it is until the user asks for conflict marks.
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
