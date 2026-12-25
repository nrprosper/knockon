# Benchmarks

Measured on 2026-12-25 on a laptop (Intel i7-1355U, 32 GB, Linux 7.0) with the release build. A target passes when its **p95** is under the limit.

## Interface

A real terminal session against the real binary, 40 starts and 200 key presses each. The terminal program's own drawing time is not included.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| First frame, no daemon running | 3.2 ms | 4.0 ms | 6.2 ms | 50 ms | pass |
| First frame, binary not in the file cache | 3.8 ms | 4.9 ms | 6.4 ms | 50 ms | pass |
| Key to redraw, daemon quiet | 0.8 ms | 1.1 ms | 1.2 ms | 16 ms | pass |
| Key to redraw, daemon floods messages | 0.4 ms | 0.6 ms | 0.8 ms | 16 ms | pass |
| Key to redraw, daemon hangs | 0.7 ms | 1.0 ms | 1.2 ms | 16 ms | pass |
| Key to redraw, daemon crashed | 0.7 ms | 1.1 ms | 1.3 ms | 16 ms | pass |
| Key to redraw, daemon slow | 0.6 ms | 1.0 ms | 1.1 ms | 16 ms | pass |

## Usages on a large monorepo

`novuhq/novu` at `e239502`: 10,843 files in 59 projects, asked through the daemon's socket. Each group has 8 symbols, asked 15 times.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Rare symbols | 12.2 ms | 63.6 ms | 76.6 ms | 200 ms | pass |
| Common symbols | 40.4 ms | 70.5 ms | 98.2 ms | 200 ms | pass |
| Very common names | 6.8 ms | 19.4 ms | 24.1 ms | 200 ms | pass |

| Fact | Value |
|---|---|
| Cold index | 12.1 s |
| Memory, settled and peak | 3.2 GB |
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
| Engine that opens a network socket | `check-promises.sh` fails |
| Engine that edits a project file | `check-promises.sh` fails |
| Version that indexed only part of a monorepo | Fails: "had 1 usages, then 5" |

## Run them

```sh
scripts/prepare-fixture.sh
target/release/knockon-bench ui target/nest-sample
target/release/knockon-bench usages <git root>
```
