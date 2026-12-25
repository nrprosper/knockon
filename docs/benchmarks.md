# Benchmarks

Measured on 2026-12-25 on a laptop (Intel i7-1355U, 32 GB, Linux 7.0) with the release build. A target passes when its **p95** is under the limit.

## Interface

A real terminal session against the real binary, 40 starts and 200 key presses each. The terminal program's own drawing time is not included.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| First frame, no daemon running | 3.9 ms | 5.1 ms | 5.5 ms | 50 ms | pass |
| First frame, binary not in the file cache | 4.4 ms | 5.6 ms | 7.2 ms | 50 ms | pass |
| Key to redraw, daemon quiet | 1.3 ms | 1.8 ms | 2.1 ms | 16 ms | pass |
| Key to redraw, daemon floods messages | 0.9 ms | 1.2 ms | 1.4 ms | 16 ms | pass |
| Key to redraw, daemon hangs | 1.3 ms | 1.8 ms | 2.0 ms | 16 ms | pass |
| Key to redraw, daemon crashed | 1.4 ms | 1.8 ms | 1.9 ms | 16 ms | pass |
| Key to redraw, daemon slow | 1.4 ms | 1.8 ms | 2.0 ms | 16 ms | pass |

The first frame is sensitive to other disk work. In one run beside other programs, "not in the file cache" reached 24.8 ms at p95, and one start took 280 ms.

## Git

The large project is made up: 10,000 commits, and one file with 10,000 lines of which nine in ten changed. Each screen gets 150 key presses.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Key to redraw, 10,000-line diff | 1.6 ms | 2.1 ms | 2.4 ms | 16 ms | pass |
| Key to redraw, 10,000 commits | 1.1 ms | 1.9 ms | 2.9 ms | 16 ms | pass |

Time from starting knockon until the changed files are on screen, over 20 starts. It has no target yet.

| Project | p50 | p95 | Worst |
|---|---|---|---|
| Sample app | 11.4 ms | 14.7 ms | 14.7 ms |
| `novu`, 10,843 TypeScript files | 62.2 ms | 70.9 ms | 76.4 ms |

## Usages on a large monorepo

`novuhq/novu` at `e239502`: 10,843 files in 59 projects, asked through the daemon's socket. Each group has 8 symbols, asked 15 times.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Rare symbols | 10.6 ms | 57.8 ms | 64.3 ms | 200 ms | pass |
| Common symbols | 37.0 ms | 89.3 ms | 178.9 ms | 200 ms | pass |
| Very common names | 5.7 ms | 16.5 ms | 19.2 ms | 200 ms | pass |

| Fact | Value |
|---|---|
| Cold index | 10.9 s |
| Memory, settled and peak | 3.0 GB |
| Usages found for 200 random symbols | 3,105 |

- **Cold index** means every project is loaded and usages can be asked. It doesn't include checking every type.
- Groups are chosen by how often a name appears in the text. A very common name can still have few real usages.
- Neither cold index nor memory has a target yet. Suggested limits for a repo this size: **20 s** and **4 GB**.

## Engines

See the comparison in [decisions.md](decisions.md).

## Can these checks fail?

Each was broken on purpose:

| Broken on purpose | Result |
|---|---|
| 20 ms delay in every redraw | All five redraw checks miss |
| 18 ms delay in drawing a diff | Both Git redraw checks miss |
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
```
