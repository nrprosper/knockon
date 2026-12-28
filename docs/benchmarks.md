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

**Slow disk or slow knockon?** Before each uncached start, the benchmark also times a plain read of the program. That number has no limit. It only shows how fast the disk was at that moment.

| p95 | First frame, not in the file cache | Disk alone | Result |
|---|---|---|---|
| Quiet laptop | 13.9 ms | 8.1 ms | pass |
| Another program writing to the disk | 323.7 ms | 296.9 ms | miss |

A miss stays a miss, also when the disk is the reason.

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

## Terminals

Letters are typed into a shell inside knockon, and timed until the shell's answer is drawn. For the flood, a program prints without a pause while the help is opened and closed. 150 key presses each, 20 starts.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Letter typed in a shell, sample app | 1.4 ms | 10.5 ms | 10.6 ms | 16 ms | pass |
| Letter typed in a shell, `novu` | 1.4 ms | 1.8 ms | 10.8 ms | 16 ms | pass |
| Redraw while a program floods, sample app | 1.5 ms | 2.6 ms | 4.1 ms | 16 ms | pass |
| Redraw while a program floods, `novu` | 1.7 ms | 2.9 ms | 5.4 ms | 16 ms | pass |
| Shell ready for typing, `novu` | 12.9 ms | 13.8 ms | 13.9 ms | - | - |
| Scripts on screen, `novu` | 86.9 ms | 101.2 ms | 152.8 ms | - | - |

- **Letters** sometimes wait up to 8 ms, because output is drawn at most once in that time.
- **The first version missed:** 43 ms at p95 during a flood, because the program took every turn at the screen. The interface now goes first.
- **Memory** of the interface is 17 MB after the flood.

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

## Commands and agents on a large monorepo

`novu` again, with a warm daemon. A command is timed from its start until it has ended. An agent's call is timed from its request until the answer. Each includes waiting for the latest edits and finding the symbol. 8 symbols per group, asked 10 times.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Command, usages, rare names | 24.3 ms | 74.1 ms | 125.4 ms | 200 ms | pass |
| Command, usages, common names | 52.2 ms | 82.1 ms | 192.3 ms | 200 ms | pass |
| Command, usages, very common names | 15.2 ms | 29.7 ms | 34.5 ms | 200 ms | pass |
| Agent, usages, rare names | 21.8 ms | 72.3 ms | 100.4 ms | 200 ms | pass |
| Agent, usages, common names | 49.2 ms | 82.9 ms | 192.1 ms | 200 ms | pass |
| Agent, usages, very common names | 13.3 ms | 25.6 ms | 29.1 ms | 200 ms | pass |
| Agent, outline of a file | 5.7 ms | 10.4 ms | 11.6 ms | - | - |

- **The first question** starts the daemon, which takes about 12 s on this project. Agents get progress meanwhile.
- **Worst cases** come close to the limit. In two other runs, one call of 80 took 299 and 338 ms.
- **Memory** of the agent's server is 6 MB. The daemon is shared with the interface.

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

## Impact on a large monorepo

The same repository. The benchmark edits one symbol at a time, asks what that breaks, and puts the file back. Each group has three symbols, so these numbers show the size of the wait, not a precise p95. Impact has no target yet.

| Edit | Changed symbols on screen | Last error, p50 | Everything, p50 | Everything, worst |
|---|---|---|---|---|
| Inside a function | 0.15 s | none | 2.4 s | 3.2 s |
| New parameter or member, rare symbols | 0.15 s | 0.5 s | 3.1 s | 3.2 s |
| New parameter or member, common symbols | 0.16 s | 1.6 s | 2.3 s | 12.6 s |
| New parameter or member, very common names | 0.16 s | 0.3 s | 2.3 s | 3.0 s |

- **Measured in power-saver mode**, after the walk over callers began to ask several questions at once. Before that, the slowest case took 20.5 s in the same mode.
- **NestJS made this slower.** Before it, everything took 0.7 to 1.5 s at p50. The app is now read as well, to find routes and missing providers. Direct errors still come first.
- **The first one after indexing** takes about two seconds longer, because the engine is still warming up.
- **The slowest case** is a component used in 64 places. Its 64 errors were all on screen after 1.9 s. The rest of the time goes into following callers of callers to the tests.
- **Usages stay fast** while a wide edit is followed: p95 87 ms and worst 144 ms over 40 questions, with a limit of 200 ms.
- **Memory** settles at 4.6 GB, against about 3 GB without impact.

Three edits were also compared with a check of the whole repository before and after:

| Edit | New errors | Found | Wrong |
|---|---|---|---|
| Another return type | 0 | 0 | 0 |
| A member of an entity renamed | 2 | 2 | 0 |
| A member of a widely used base class renamed | 945 | 922 | 0 |

The last one is the widest edit that was tried, with 1,070 usages. Its first errors appear after 5 s, and the whole answer takes 34 s. It reaches the limit of 600 questions, so 23 errors are missed, and the answer is marked as partial.

### Agents in copies

`knockon-bench copies` makes three copies of `novu`, makes the same edits in them as above, and asks the project's engine. What it finds is the same as in the project itself.

| Edit in a copy | Last error, p50 | Everything, p50 | Everything, worst |
|---|---|---|---|
| Inside a function | none | 4.4 s | 6.0 s |
| New parameter or member, rare symbols | 2.1 s | 4.0 s | 4.8 s |
| New parameter or member, common symbols | 1.6 s | 2.4 s | 17.1 s |
| New parameter or member, very common names | 0.5 s | 2.2 s | 3.2 s |

- **Making a copy** takes 2.0 s.
- **Memory** settles at 4.8 GB for the project and three copies, and peaks at the same. With an engine for each copy it was 3 to 4.8 GB more for every agent.
- **Slower than in the project** for the first edits, by one to two seconds. An earlier run was closer, with 3.1 s inside a function and 4.3 GB.

## Reading a NestJS app

The same repository, which holds 83 modules, 1,196 providers and 578 routes. This is what the NestJS screen waits for. It has no target yet.

| Measure | Runs | p50 | Worst |
|---|---|---|---|
| First read after indexing | 1 | 3.5 s | 3.5 s |
| Read again, nothing changed | 10 | 1.6 s | 2.2 s |
| Read after an edit to a module or controller | 10 | 1.8 s | 2.5 s |

- **On screen** the old answer stays until the new one is complete.
- **Most of the time** goes into asking the engine what names stand for. Everything else takes about 0.15 s.
- **Memory** settles at 4.6 GB, which is above the suggested 4 GB.

## Refactoring on a large monorepo

The same repository. *Preview* is the time until the diff is on screen, and *checked* until everything it could break is known. There are few runs of each, so these numbers show the size of the wait. They have no target yet.

| Plan | Runs | Preview, p50 | Preview, worst | Checked, p50 | Checked, worst |
|---|---|---|---|---|---|
| Rename, rare symbols | 4 | 0.47 s | 1.32 s | 0.78 s | 1.74 s |
| Rename, common symbols | 4 | 0.12 s | 1.01 s | 0.18 s | 7.24 s |
| Rename, very common names | 3 | 0.08 s | 0.24 s | 0.16 s | 0.62 s |
| Move a file | 12 | 0.54 s | 0.82 s | 1.45 s | 12.18 s |
| New parameter | 6 | 0.04 s | 0.07 s | 0.17 s | 0.50 s |

- **Writing** 7 files takes 9 ms.
- **Slow previews of renames** come from looking the new name up in the edited code, to find names that would mean something else.
- **Slow checks** come from files in the largest package, which the engine reads again for each plan. The changes can be written before the check is done.
- **Memory** settles at 4.8 GB, which is above the suggested 4 GB.

**Are the previews right?** 34 renames and moves of random symbols and files were written, 132 file changes in all. The whole repository was checked before and after: no new error appeared. In the first round the preview had warned of three errors that were old ones with a new name in their text. That is fixed, and the same plans now warn of nothing. Undoing left no trace.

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
| Old errors counted as new | An impact test fails |
| Users of a change not checked | At least five impact tests fail |
| Edits inside a body that check every user | Two impact tests fail |
| Types compared by name only | An impact test fails |
| Window that ignores edits | Tests fail, one of them in a real terminal |
| Unsure counted as missing | A NestJS test fails |
| Lost guards ignored | A NestJS test fails |
| Syntax remembered although the text changed | Six tests fail |
| Files that come later left out of their project | An engine test fails. It was written because the first try went unnoticed |
| Guards that lead to no route | An impact test fails |
| Every request in a test counted for every route | Two impact tests fail |
| NestJS screen that ignores edits | Two tests fail |
| Impact benchmark that leaves its edit behind | `check-promises.sh` fails |
| Files that changed since the preview are overwritten | Two refactoring tests fail |
| `Enter` that writes a preview | An interface test fails |
| Confirmation sent again after a lost connection | An interface test fails. It was written because the first try went unnoticed |
| Plan that can be written twice | A daemon test fails |
| Failed write that isn't taken back | A refactoring test fails |
| Undo that is saved too late | A refactoring test fails |
| Barrels that keep the old name | Two refactoring tests fail |
| Names that would mean something else ignored | A refactoring test fails |
| `jest.mock` forgotten in a move | Three refactoring tests fail |
| Scripts that run without a yes | Two interface tests fail |
| `Enter` that counts as a yes to running code | An interface test fails |
| Keys that reach knockon while a program has them | Three interface tests fail |
| Quitting without asking while a program runs | An interface test fails |
| Only the first process of a program stopped | A test with real programs fails |
| Every print announced | A test with real programs fails. It was made stricter because the first try went unnoticed |
| Uncertain test names used | Two tests of the `run` crate fail |
| Special letters in test names not escaped | A test of the `run` crate fails |
| Programs that ask for the cursor get no answer | A terminal test fails |
| Letters typed before the shell is there are lost | An interface test fails. It was written because the first try went unnoticed |
| Unreadable colours allowed | A theme test fails |
| Answers that don't wait for the latest edit | An agent test fails. It was made stricter because the first try went unnoticed |
| Any typed answer taken as a yes | A command test fails |
| Answers to calls that were cancelled | An agent test fails |
| Work that goes on after the agent has left | An agent test fails. It was written because the first try went unnoticed |
| Files outside the project allowed | An agent test and a command test fail |
| A name with several meanings answered with the first one | A command test fails |
| Broken edits that exit with 0 | Two command tests fail |
| Commit hook that only sees the usual index | A test with a real hook fails |
| New daemon that gives up while the old one stops | A daemon test fails |
| Git allowed to guess an address | A test of the `git` crate fails |
| Edit made in the same second as staging | A test of the `git` crate fails. It was rewritten because the first try went unnoticed |
| A copy answered as if it were the project | An app test fails |
| Other tasks not told about an accepted one | An app test fails |
| Text typed for another task lost | An app test fails |
| Messages sent to an agent that is gone | An app test fails |
| Save that writes over somebody else's change | A test of the app fails |
| Quitting with unsaved text without asking | An app test fails |
| Accepting without the unsaved text | An app test fails |
| Open file that ignores what is on disk | An app test fails |
| Engine that opens a network socket | `check-promises.sh` fails |
| Engine that edits a project file | `check-promises.sh` fails |
| Version that indexed only part of a monorepo | Fails: "had 1 usages, then 5" |

## Run them

```sh
scripts/prepare-fixture.sh
target/release/knockon-bench ui target/nest-sample
target/release/knockon-bench git <git root>
target/release/knockon-bench run <git root>
target/release/knockon-bench usages <git root>
target/release/knockon-bench agents <git root>
target/release/knockon-bench code <git root>
target/release/knockon-bench impact <git root>     # only on a project without changes
target/release/knockon-bench copies <git root>     # the same, and it makes three copies
target/release/knockon-bench nest <git root>       # the same
target/release/knockon-bench refactor <git root>   # the same
target/release/knockon-bench problems <git root>
```

## Desktop trial

Measured on the same laptop in its **power-saver mode**, with the window at 1440 by 880. The limits are the ones of the terminal version, for comparison. Nobody has set any for the app yet.

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| First frame, 20 starts | 283 ms | 402 ms | 433 ms | 50 ms | miss |
| First frame, program not in the file cache, 5 starts | 395 ms | 423 ms | 423 ms | 50 ms | miss |
| Key to picture, 320 keys | 9.1 ms | 14.5 ms | 29.0 ms | 16 ms | pass |
| Drawing one frame | 2.5 ms | 3.8 ms | 32.0 ms | - | - |
| Drawing one frame, patch of 2,400 lines | 2.7 ms | 4.6 ms | 35.8 ms | - | - |

In the same mode, the terminal version draws its first frame in 3.8 ms. A window also has to find the graphics card, set up its drawing programs and read fonts.

Keys were real X11 events. The toolkit counted 161 delays for 320 keys, because keys between two frames count once.

| From the task to | Sample app, 3 runs | `novu`, 10,843 TypeScript files, 2 runs |
|---|---|---|
| The copy is made | 235 to 277 ms | 2.6 to 2.7 s |
| The first edit is shown | 498 to 675 ms | 8.3 to 8.7 s |
| The edit is checked | 845 to 1,189 ms | 25.3 to 26.2 s |

This uses an agent with a script that edits at once, so it is the time that knockon adds. On `novu` most of it is reading the whole copy for the first time.

| Memory | |
|---|---|
| The window | 85 MB |
| With a Claude session on the sample app, everything together | 417 MB |
| of which Claude and its adapter | 214 MB |
| of which the engine for the copy | 107 MB |

| Build | |
|---|---|
| Size of the program | 75 MB |
| From nothing | 7 min 48 s |
| After a change | about 20 s |

### With the JetBrains-like look

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| First frame, 20 starts | 347 ms | 538 ms | 609 ms | 50 ms | miss |
| First frame, program not in the file cache, 5 starts | 475 ms | 491 ms | 491 ms | 50 ms | miss |
| Key to picture, 320 keys | 8.4 ms | 13.8 ms | 15.4 ms | 16 ms | pass |
| Drawing one frame | 2.8 ms | 3.8 ms | 53.5 ms | - | - |

The first frame was slower than in the trial, so both versions were run in turns, 20 starts each. Other programs were busy during both runs.

| First frame, p50 / p95 | Round 1 | Round 2 |
|---|---|---|
| Before the new look | 264 / 304 ms | 256 / 387 ms |
| With the new look | 266 / 322 ms | 250 / 313 ms |

The look doesn't slow the start. On the sample app an edit is shown 426 to 437 ms after the task and checked after 767 to 789 ms, 3 runs. The window uses 78 MB.

### With several agents

| Measure | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| First frame, 20 starts | 267 ms | 301 ms | 341 ms | 50 ms | miss |
| First frame, program not in the file cache, 5 starts | 414 ms | 442 ms | 442 ms | 50 ms | miss |

The window uses 76 MB. Typing was not measured again, because nothing about it changed.

| From the task to | Sample app, 3 runs | `novu`, the two files from the trial, 2 runs each |
|---|---|---|
| The copy is made | 154 to 174 ms | 2.6 to 2.8 s |
| The first edit is shown | 362 to 374 ms | 3.5 to 4.3 s, before 8.3 to 8.7 s |
| The edit is checked | 419 to 455 ms | 8.1 to 12.9 s, before 25.3 to 26.2 s |

The window was open for two seconds before each task, so on `novu` the project was still being read for the first time. Later tasks don't wait for that.

### Editing a file

640 real key events each, with the window at 1440 by 880, in power-saver mode. The worst case is opening the file.

| Key to picture | p50 | p95 | Worst | Limit | Result |
|---|---|---|---|---|---|
| Text box for messages | 8.7 ms | 14.7 ms | 16.0 ms | 16 ms | pass |
| File of 25 lines | 8.3 ms | 14.2 ms | 136 ms | 16 ms | pass |
| File of 3,000 lines, 2 runs | 7.7 and 8.2 ms | 22.9 and 21.9 ms | 158 and 270 ms | 16 ms | miss |

The file of 25 lines was measured before folding was turned off, which took the large file from 27.0 to about 22 ms.

### Network

A traced session with the scripted agent opened only local sockets.
