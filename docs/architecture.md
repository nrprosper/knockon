# Architecture

```
 knockon (one binary)
 ┌─────────────┐   Unix socket    ┌──────────────┐   JSON-RPC    ┌─────────────────┐
 │ tui, client │ ───────────────▶ │ daemon       │ ────────────▶ │ TypeScript 7.1  │
 │             │ ◀─────────────── │ one/project  │ ◀──────────── │ language server │
 └─────────────┘  versioned JSON  └──────────────┘               └─────────────────┘
```

The interface holds no code intelligence. The daemon stays warm between sessions, so reopening a project is instant. The CLI and MCP server will use the same `client` crate and protocol.

## Crates

`protocol` ← `engine` ← `daemon`, and `protocol` ← `client` ← `tui`. Only the `knockon` binary knows them all. A test enforces this.

## Protocol

- Each message is a 4-byte big-endian length followed by JSON.
- The client says `hello` with its version. The daemon answers `welcome`, or `rejected` when the major version differs.
- Requests carry an id. They run at the same time, and any of them can be cancelled.
- Long answers arrive in pages of 200, and the last page is marked.
- The daemon pushes index progress to every client.

## Daemon

- **One per project.** A file lock decides who serves. A second daemon exits quietly.
- **Private.** The socket lives in a directory only its owner can open, and the daemon checks the user of each connection.
- **Crash-safe.** The lock disappears with the process, so the next daemon replaces a stale socket.
- **Idle exit** after 30 minutes without clients. `KNOCKON_IDLE_MINUTES` changes this.
- **File watching** covers the project's own folders. It skips `node_modules`, build output and hidden folders, and passes on changes after 30 ms of quiet.

## Engine

`CodeEngine` is the only thing the daemon knows about TypeScript. The native adapter starts the language server, then opens its API session to load every project.

- **Adjusted configs.** TypeScript 7 rejects `baseUrl` and changed defaults that 5.x projects rely on. The adapter gives the server a corrected copy of `tsconfig.json` in memory, and the file on disk stays as it is.
- **Each file once.** A root config that would take every package's files keeps only those that no package owns.
- **No downloads.** By default the server runs `npm install` to fetch type packages. A setting turns this off, and an empty `PATH` makes it impossible.

## Interface

1. Draw the first frame.
2. Connect on a background thread, starting the daemon if needed.
3. Redraw at once for a key press, and at most every 33 ms for daemon messages.

Each frame is wrapped in a synchronized update, so terminals never show half of one. Benchmarks use the end marker to time frames.
