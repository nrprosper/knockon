# Benchmarks

Measured on 2026-12-25 on a laptop (Intel i7-1355U, 32 GB, Linux 7.0) with the release build. A target passes when its **p95** is under the limit.

## Interface

A real terminal session against the real binary, 40 starts and 200 key presses each. The terminal program's own drawing time is not included.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| First frame, no daemon running | 4.0 ms | 5.2 ms | 5.8 ms | 50 ms | pass |
| First frame, binary not in the file cache | 12.9 ms | 18.1 ms | 55.4 ms | 50 ms | pass |
| Key to redraw, daemon quiet | 1.4 ms | 1.9 ms | 2.1 ms | 16 ms | pass |
| Key to redraw, daemon floods messages | 1.4 ms | 2.6 ms | 6.7 ms | 16 ms | pass |
| Key to redraw, daemon hangs | 1.0 ms | 1.7 ms | 2.0 ms | 16 ms | pass |
| Key to redraw, daemon crashed | 1.4 ms | 1.8 ms | 2.1 ms | 16 ms | pass |
| Key to redraw, daemon slow | 1.4 ms | 1.7 ms | 2.5 ms | 16 ms | pass |

The first frame is sensitive to other disk work. In the run above, one start of 40 took 55 ms. In an earlier run beside other programs, one took 280 ms.

## Git

The large project is made up: 10,000 commits, and one file with 10,000 lines of which nine in ten changed. Each screen gets 150 key presses.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Key to redraw, 10,000-line diff | 1.5 ms | 1.9 ms | 2.3 ms | 16 ms | pass |
| Key to redraw, 10,000 commits | 1.1 ms | 1.8 ms | 2.3 ms | 16 ms | pass |
| Key to redraw, 10,000 lines of code | 1.5 ms | 2.2 ms | 2.7 ms | 16 ms | pass |

Time from starting knockon until the changed files are on screen, over 20 starts. It has no target yet.

| Project | p50 | p95 | Worst |
|---|---|---|---|
| Sample app | 8.8 ms | 10.0 ms | 10.2 ms |
| `novu`, 10,843 TypeScript files | 62.2 ms | 70.9 ms | 76.4 ms |

## Usages on a large monorepo

`novuhq/novu` at `e239502`: 10,843 files in 59 projects, asked through the daemon's socket. Each group has 8 symbols, asked 15 times.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Rare symbols | 14.6 ms | 75.7 ms | 111.5 ms | 200 ms | pass |
| Common symbols | 44.2 ms | 80.2 ms | 111.2 ms | 200 ms | pass |
| Very common names | 7.4 ms | 21.0 ms | 30.8 ms | 200 ms | pass |

| Fact | Value |
|---|---|
| Cold index, three runs | 10.9 to 13.4 s |
| Memory, settled and peak | 3.2 GB |
| Usages found for 200 random symbols | 3,105 |

- **Cold index** means every project is loaded and usages can be asked. It doesn't include checking every type.
- Groups are chosen by how often a name appears in the text. A very common name can still have few real usages.
- Neither cold index nor memory has a target yet. Suggested limits for a repo this size: **20 s** and **4 GB**.

## Search and type errors on a large monorepo

The same repository, with 119 symbols picked in the same way. Each one is searched by its first four letters and by its full name.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Symbol search | 89.6 ms | 181.4 ms | 1,028 ms | 200 ms | pass |
| Definition | 0.8 ms | 4.1 ms | 8.5 ms | 200 ms | pass |
| Type of a name | 1.0 ms | 14.5 ms | 181.5 ms | 200 ms | pass |
| Outline of a file | 1.4 ms | 5.9 ms | 20.1 ms | 200 ms | pass |
| Key to redraw, typing a file name | 1.6 ms | 2.2 ms | 2.7 ms | 16 ms | pass |
| Files that fit on screen | 16.0 ms | 21.3 ms | 30.1 ms | - | - |
| Type errors, one file | 4.7 ms | 37.0 ms | 169.0 ms | - | - |

| Checked once | Time |
|---|---|
| First symbol search after indexing, which the daemon does by itself | 1.0 s |
| Type errors of the whole repository, 13,338 of them | 40.2 s |
| One project with its own TypeScript 5.8.3 | 2.5 s |

- **Symbol search is close to its limit.** Its p95 was 155 ms in another run, and the slowest single search took a second. The engine compares the text with every name of the repository.
- **Checking everything** raises memory from 2.9 to 5.4 GB, so it only runs on request. Most of the errors are missing modules, because the repository's own packages were not built.
- **The project's own TypeScript** starts from nothing each time, so a large project can take much longer than this one.

## Engines

See the comparison in [decisions.md](decisions.md).

## Can these checks fail?

Each was broken on purpose:

| Broken on purpose | Result |
|---|---|
| 20 ms delay in every redraw | All five redraw checks miss |
| 18 ms delay in drawing a diff | Both Git redraw checks miss |
| 20 ms delay while typing a file name | The new redraw check misses |
| Search that ignores an early Enter | Two tests fail, one of them in a real terminal |
| Daemon that runs the project's TypeScript without a yes | A daemon test fails |
| Confirmation that may write files | An engine test and `check-promises.sh` fail |
| Older daemon left running after an update | A daemon test fails |
| Terminal closed under a running knockon | The old build kept running at 100% CPU, and the test fails |
| Engine that opens a network socket | `check-promises.sh` fails |
| Engine that edits a project file | `check-promises.sh` fails |
| Version that indexed only part of a monorepo | Fails: "had 1 usages, then 5" |

## Run them

```sh
scripts/prepare-fixture.sh
target/release/knockon-bench ui target/nest-sample
target/release/knockon-bench git <git root>
target/release/knockon-bench usages <git root>
target/release/knockon-bench code <git root>
target/release/knockon-bench problems <git root>
```
