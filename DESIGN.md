# Design

knockon is a terminal IDE for TypeScript and NestJS on Linux. It is keyboard-driven, has no text editor of its own, and opens files in yours.

**Core idea:** connect Git to code intelligence, so you see what a change breaks before you commit it.

## 1. Principles

- **Correct first.** A missing usage is worse than a slow one.
- **Never block.** The screen always responds. Partial results and progress show while work continues.
- **Your code is yours.** Nothing changes without a preview and a confirmation, and refactors can be undone.
- **Private.** No telemetry and no network calls of its own.
- **Honest numbers.** A missed target is reported, never lowered quietly.

## 2. Targets

| Target | Limit |
|---|---|
| First frame, even with a cold daemon | 50 ms |
| Key press to redraw | 16 ms |
| Warm usages query | 200 ms |

A target is met when its 95th percentile is under the limit. Results: [docs/benchmarks.md](docs/benchmarks.md).

## 3. Behaviour already decided

- **Baseline.** A change is compared with `HEAD` and includes staged and unstaged edits. Keys switch to staged only or to the whole branch.
- **Impact.** Only errors that the edits cause are shown, each with the change it comes from. The analysis reads code and never runs it.
- **NestJS.** The app is read from its code. What only a running app knows is marked, never guessed, so knockon stays silent rather than report a provider as missing when it may exist.
- **Refactoring.** Every edit is shown as a diff, with what it would break, before anything is written. The last ten can be undone, also after a restart. An undo never throws away later edits.
- **Running.** Scripts, tests and shells run in terminals inside knockon. Code of a project runs only after a yes for that project, and stops when knockon quits.
- **Agents.** They get answers and previews, and never write. Only a person at a terminal can confirm.
- **Type errors.** The main engine answers first. The project's own TypeScript then confirms in the background, and differences are marked.
- **Editor.** `$VISUAL`, then `$EDITOR`, then a known editor with a window that is installed. Terminal editors take over the screen, GUI editors open alongside, and both open at the exact line.
- **Project.** A project is a Git worktree root. Packages in a monorepo share one daemon.

## 4. Phases

One phase at a time. Each ends with tests, benchmarks and a review.

| Phase | Delivers |
|---|---|
| 0. Spike | Daemon, socket, empty UI, engine comparison, benchmarks |
| 1. Git | Changed files, diffs, stage, commit, log, branches, blame |
| 2. Intelligence | File and symbol search, definition, usages, diagnostics |
| 3. Impact | For each changed symbol: usages, new type errors, affected tests |
| 4. NestJS | Module graph, DI providers, routes, guards |
| 5. Refactoring | Rename, move, change signature |
| 6. Run | Scripts, tests, terminal panes |
| 7. Agents | CLI and MCP server |
| 8. Side by side | Several agents in the desktop app, each in a copy, sharing one engine |
| 9. Small edits | Edit a file in the desktop app, or open it in your own editor |

How the parts fit together: [docs/architecture.md](docs/architecture.md). Why they are that way: [docs/decisions.md](docs/decisions.md).
