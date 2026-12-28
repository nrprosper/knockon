# Decisions

Newest first. Each entry says what was chosen, why, and what would change it. Results of the finished daemon are in [benchmarks.md](benchmarks.md).

## 2026-12-28: Look for an editor when none is set

**Problem.** On a desktop where neither `$VISUAL` nor `$EDITOR` is set, `e` in the terminal version only explained how to set one. The desktop app already found WebStorm there by itself.

**Decision.** The terminal version now looks for the same known editors, and says which one it opens. `$VISUAL` and `$EDITOR` still come first. This replaces the planned config setting, because knockon has no config file and those two variables already are one.

**Without a screen**, for example over SSH, no window can open. knockon then explains how to set `$EDITOR`, as before.

## 2026-12-25: Small edits in the app, larger ones in your own editor

**Decision.** The desktop app can edit a file, in the project or in an agent's copy. It has highlighting, search, undo and error marks, but no completion and no list of files. For more, a button opens the same line in the user's own editor.

**Who writes.** Until now only `crates/refactor` and an accepted patch changed project files. The app now also saves what the user typed, and only when they save. Typing the text is the preview, and saving it is the yes.

**Text never gets lost silently.**

- A save compares the file with what was read. If somebody else changed it, nothing is written until the user chooses.
- Going back, opening another file, accepting and quitting all ask first when something is unsaved.
- A file without unsaved text follows the disk, so an agent's edits appear in it.
- Line endings, a byte order mark and permissions stay as they were. Files that would lose something are refused: mixed line endings, other encodings, more than 1 MB, and anything outside of the folder, such as `node_modules` in a copy.

**Which editor.** `$VISUAL` or `$EDITOR` if it has a window, and otherwise the first known one that is installed. The commands of JetBrains Toolbox are found too, because programs started from a menu often don't have them in their `PATH`. The code is shared with the terminal version and lives in `crates/run`.

**Limits.**

- Errors are checked after a save, not while typing.
- In a file of 3,000 lines typing misses the 16 ms, see [benchmarks.md](benchmarks.md#editing-a-file). Folding is off, which helped a little.

## 2026-12-25: Several agents, one engine

**Decision.** Each task has its own agent in its own copy, and all of them share the engine of the project. Until now every copy had an engine that read the whole project again. On the large repository that cost 3 to 4.8 GB and most of a 25 second wait, for each agent.

**How.** The daemon answers about a copy as an unsaved version of the project: the edited files of the copy, on top of what is already loaded. A client asks with `Query::InCopy`, and an agent's server is started with `knockon mcp COPY --copy-of PROJECT`.

**Is it as right as an engine of its own?** A test asks both about every symbol of the sample app after six kinds of edits, and compares usages, definitions, implementations and errors. Every impact test also runs in a copy. The test found three mistakes on the way, among them usages in files that nobody edited, which change because a type elsewhere did.

**What changes in the project reaches the copies.** Git merges it with the agent's work before each new message, after another task was accepted or undone, and before Accept. So a task that relies on a method another one removed says so. If both changed the same lines, nothing is written. The user can then let Claude merge, which puts both versions into the copy between conflict marks.

**Edits show before they are checked.** One thread reads them and another asks what they break, so a long check no longer hides the next edit.

**Limits.**

- Merging needs Git 2.40.
- A copy with another `tsconfig.json` still gets an engine of its own, because that changes how everything is read.
- Previews of a rename, a move or new parameters work in a copy only before its first edit. After that the agent edits and checks the impact.
- For a symbol that only the copy has, the list of implementations names the symbol itself.
- An edit that touches a NestJS app still takes about 1.7 s on the large repository to read how the app is put together. Type errors come before that.
- Nobody tells the app about edits in a copy, so it looks after each step of the agent and once a second, or less often where looking takes long.

## 2026-12-25: Releases hold ready-made programs

**Decision.** A release has two archives for Linux x86-64: the terminal version, and both versions together. The app needs `knockon` beside it, so an archive with the app alone would not work.

**Why plain archives.** One format works on every distribution and needs no root. Packages for apt and others can follow when someone asks.

**Built the same way for every pull request**, then unpacked in an empty folder and used. A release only repeats what was already checked. Release builds don't use a cache, because a pull request could have filled it.

**Licences.** Each archive lists every package it was built from, with their licence texts, and the licence of the TypeScript engine.

**Limit.** The programs need glibc 2.39, because CI builds them on Ubuntu 24.04. Claude's adapter can't be included, so the guide has a step for it.

## 2026-12-25: The desktop app goes on, next to the terminal version

**Decision.** After the numbers of the trial, the app goes on. The terminal version stays, and neither replaces the other. Both use the same daemon.

**Modes.** The app offers the modes of Claude Code: Manual, Accept edits, Plan and Auto. It shows the mode that is really in effect, also when Claude refuses a switch or falls back to another one.

**Left out: "Bypass permissions".** Claude could then write to the project itself, without a preview and a yes. An answer to a plan that leads there is not shown either.

**knockon's own tools run without a question.** They only read. This holds only for the server that the app itself starts, not for another one with the same name.

**The look follows JetBrains IDEs.** A toolbar with the project and its branch, icons at both sides that open and close panels, rounded panels, tabs and a status bar. Colours are close to their dark and light schemes and still always mean the same. It uses none of their icons, fonts or names. A test checks that every text has a contrast of at least 4.5 to 1.

**Limit.** In Auto, Claude decides what it asks. A command it runs without asking can reach files outside the copy.

## 2026-12-25: A desktop app, as a trial

**Question.** Can a Rust app run a coding agent and show what its work breaks before you accept it, and stay fast? This trial has one window and one Claude session. Whether it goes on is decided from the numbers in [benchmarks.md](benchmarks.md#desktop-trial).

**Decision.** GPUI Kit draws the window, and the Agent Client Protocol talks to the agent. The app lives in `desktop/`, a workspace of its own, and uses the same daemon as the terminal version.

**Why a workspace of its own.** The toolkit brings 800 packages, among them network libraries for other systems. On Linux none of them is compiled in, and `desktop/deny.toml` makes sure of it. It allows more licences than knockon's own list, which stays as strict as before.

**The agent works in a copy.** The copy is a detached Git worktree that starts with the user's uncommitted edits. Edits inside it need no question, because nothing in it counts until it is accepted. Every other question of the agent goes to the user, and answers such as "always allow" are not offered. Which steps need a question is up to the agent, and the app starts it in the mode that asks. Accept applies exactly the patch on the screen, all or nothing. Undo takes it back.

**Accept writes project files through `crates/git`.** Until now only `crates/refactor` wrote them. The rule behind it is the same: a preview, a yes, and a way back.

**Found on the way.** An edit from before the engine was listening was not shown, and quitting then deleted the copy with that edit in it. Both are fixed, and tests cover them.

**Limits.**

- GPUI is before 1.0, so updates will break things.
- The toolkit can't take pictures of its own window on Linux yet, so tests check what the window says, not how it looks.
- Claude's adapter is a separate download of 86 MB that is not open source and needs Node.
- The copy shares `node_modules` with the project, so packages that the agent installs with the user's yes change for both.
- A text of hundreds of letters without a space makes typing slow, 21 ms of layout per key.

**Tried and dropped.** The toolkit's other drawing backend was no faster and used the same memory.

## 2026-12-25: Git never guesses who commits

**Problem.** Without an email address in its settings, Git makes one from the name of the computer. For that it may ask a DNS server, which breaks the promise of no network calls. CI found this.

**Decision.** knockon tells Git to use only configured addresses. A commit without one is refused, and Git explains how to set it. Switching a branch still works, and Git's own log of it says `unknown`.

**Cost.** Whoever relied on a guessed address has to set one.

## 2026-12-25: Agents can look, but not write

**Decision.** No MCP tool writes a file or allows a project's code to run. Renames, moves and new parameters are previews, and come with the command that a person can run. That command asks for `y` and refuses when it isn't in a terminal. There is no `--yes`.

**Why.** The promise is that files change only after a preview and the user's own yes. An agent must not give that yes.

**Limit.** An agent that may run any command can open a terminal by itself and type `y`, just as it can edit files directly. What an agent may run is up to the agent's own settings.

**Would change it:** agents that show the user a confirmation on behalf of a server. The protocol has a way for that, but not every agent supports it.

## 2026-12-25: Answers wait for the latest edits

**Problem.** An agent edits a file and asks right away what broke. The daemon hears about edits a little later, so the answer could be about the old file.

**Decision.** Every question first asks the daemon to catch up. It creates an empty file of its own, and the system reports file changes in order, so everything before it has been seen too.

**Why not a fixed pause.** It would be too short on a busy computer and wasted time on an idle one.

**Evidence.** A test edits and asks 10 times in a row without a pause. Without this step it fails.

## 2026-12-25: The MCP server is written by hand

**Decision.** `crates/mcp` speaks JSON-RPC over standard input and output with `serde_json`, and adds no dependency.

**Why.** It needs four methods and two notifications. A library would bring an async runtime and network code, which `deny.toml` bans.

**Both kinds of clients.** The version of 2026-07-28 removed the handshake, but many agents still start with one. The server answers both.

**Evidence.** Tests cover both kinds, cancelling, progress and bad input. Claude Code connected to it.

## 2026-12-25: Three small crates for commands and agents

**Decision.** `ask` finds symbols, collects pages and writes answers. `cli` and `mcp` only add how they are asked.

**Why.** A person and an agent get the same words, and each rule about writing stands in one small place.

## 2026-12-25: Programs belong to the interface, not to the daemon

**Decision.** Scripts, tests and shells are started by the window that shows them, and stop when it closes.

**Why.** The daemon outlives every window, so a forgotten server would keep its port for half an hour. It also promises to run no code of the project beyond its TypeScript.

**Cost.** A server doesn't survive a restart of knockon. knockon asks before it quits while something runs.

**Would change it:** wanting to leave a server running and come back to it.

## 2026-12-25: `vt100` understands what programs print

**Decision.** The `vt100` library, pinned at 0.18.1, turns the output of a program into a screen. It is MIT licensed, has no network code and adds two more packages, `vte` and `arrayvec`.

**Why not our own.** Terminals have decades of special cases, and shells, editors and test runners use many of them.

**What knockon adds:** answers to programs that ask where the cursor is, and basic colours that fit its own background.

**Evidence.** A test prints 200,000 random pieces of terminal codes while the size changes. zsh, `htop`, `nano`, `vi` and `git log` were tried by hand.

## 2026-12-25: Tests run the project's script, not the package manager

**Decision.** knockon reads the `test` script, leaves out its file patterns, and runs the rest in a shell with the wanted files added.

**Why.** Projects set variables, configs and setup files there. Package managers pass extra words on in different ways, and some download themselves first.

**When unsure, run more.** A name that isn't certain would make a runner skip every test and still report success. So knockon runs the whole file then, and also when several tests are wanted.

**Evidence.** The three runners compare the pattern with all descriptions joined by spaces, according to their own source.

## 2026-12-25: One question about trust

**Decision.** One yes per project covers its scripts, its tests and its own TypeScript. The question comes before the first of them, with the command that is about to run. `Enter` is no answer.

**Why.** All three run whatever the project contains, so separate questions would only look safer.

## 2026-12-25: A refactoring is a plan before it is an edit

**Decision.** Rename, move and new parameters all produce the same thing: a plan with the old and new text of each file. It is shown as a diff, checked in memory for what it would break, and written only after `y`. Undo is a plan as well.

**Why `y`.** `Enter` asks for the preview, so a second `Enter` by accident must not write it.

**Undo** compares files with the plan and refuses when they changed since. It is saved before anything is written, so a full disk can't leave a change that can't be undone.

**Not chosen:** undoing with Git. That would mix with the user's own uncommitted work.

## 2026-12-25: Follow names through barrels

**Problem.** Asked to rename `User` to `Client`, the engine edits a barrel to `export { Client as User }` and stops. That is safe, but the old name lives on in every file behind it. The engine has a setting for this, which then breaks shorthand properties such as `{ user }`.

**Decision.** knockon keeps the safe setting. Where the engine wants to add such an alias, it writes the new name and asks again from that place.

**Known limit.** If the project is a library, programs outside it that import the old name aren't visible.

## 2026-12-25: Change parameters without the engine

**Finding.** Neither engine can change a signature. The native one does find all calls, `new` and `super` included, and everything that shares the method through an interface or a base class.

**Decision.** knockon edits the lists itself, from the syntax tree. What can't be decided is refused or noted, never guessed: overloads, a parameter called `this`, a function passed on without a call, or a removed argument that does something, such as `next()`.

## 2026-12-25: Read a NestJS app from its code

**Choice.** Starting the app would give exact answers, but it runs the project's code and needs its database, its secrets and every package. Reading decorators by text is simple, but misses what lists are built from. knockon reads the syntax and follows values and names.

**Evidence.** The hand-written labels of the sample app all match: modules, injections, routes, guards, and the edits that keep it from starting. On `novu`, 83 modules, 1,196 providers and 578 routes were found, 15 modules are partly known, and nothing is wrongly called missing.

**Cost.** knockon has its own copy of Nest's rules, which can change with a new major version of Nest.

## 2026-12-25: Say "missing" only when it is certain

**Decision.** A provider is reported only when every place Nest would look at is known. A token from a library is reported only when the app had it itself before the edit.

**Why.** A false alarm before every commit teaches people to ignore the check.

**Known limit.** Something missing from a partly known module isn't reported. Neither are parameters typed as an interface or as plain text without a token.

## 2026-12-25: Read the app after the type errors

**Problem.** Impact read the app beside its other work. Both wait for the same engine, so type errors came later: 1.0 s instead of 0.8 s for rare symbols on `novu`.

**Decision.** The app is read once the direct errors are on screen, which brings that back to 0.7 s. The whole answer takes 1 to 2 s longer than without NestJS on a repository of that size.

**Known limit.** Errors further away, in callers of callers, come after the app is read. One group of edits on `novu` shows its last error after 1.9 s instead of 0.3 s.

**Would change it:** an engine that answers questions in parallel, or keeping the app of the last commit in memory.

## 2026-12-25: Compare errors by place, not by number

**Problem.** The project's own TypeScript confirms what TypeScript 7 found, but the two number some errors differently. In the sample app, one mistake is TS2741 in version 7 and TS2345 in 5.9.

**Decision.** Two errors are the same when they are on the same line of the same file. Only an error that one version doesn't have at all is marked.

**Would change it:** projects where two different errors often share a line.

## 2026-12-25: Check the whole project only on request

**Problem.** Checking everything is slow and makes the engine keep every type it saw. On `novu` it takes 40 s and memory grows from 2.9 to 5.4 GB. One file takes 5 ms.

**Decision.** knockon checks changed files by itself, and everything when the user presses `a`. After more edits it says that the result is old instead of starting again.

**Consequence for Phase 3.** The impact of a change can't come from a full check. It has to follow usages.

## 2026-12-25: Ask before running a project's TypeScript

**Problem.** The compiler in `node_modules` is code from the project, and opening a stranger's repository must not run it.

**Decision.** knockon asks once per project and keeps the answer outside the project, so a repository can't bring its own yes. The daemon enforces it for every client. Enter does nothing in that dialog, only `y` allows.

## 2026-12-25: Colour code with a small lexer

**Options.** A highlighting library such as `syntect` or `tree-sitter`, or a few hundred lines of our own.

**Decision.** Our own. It only tells comments, strings, keywords, types and names apart, and it also finds the names that the cursor moves between. It adds no dependency and never slows the first frame.

**Known limit.** It guesses whether `/` starts a regular expression, so rare lines may get odd colours. Definitions and usages never depend on it.

## 2026-12-25: Replace an older daemon

**Problem.** A daemon outlives the window that started it. After an update, the new window would talk to the old daemon, which can't answer the new questions.

**Decision.** The new client asks the old daemon how many windows use it, and replaces it if there are no others. Otherwise it says so and keeps working with what the old one knows.

**Known limit.** Only a newer protocol counts as an update. A daemon with the same protocol keeps running until it is idle.

## 2026-12-25: Compare types to skip harmless edits

**Problem.** Most edits change the inside of a function. Following all its users each time would be slow, and it could never find an error.

**Decision.** knockon asks the engine for the type of the symbol before and after. If the text of both is the same, only the edited file is checked for errors. Usages and tests are still shown, because the behaviour may have changed.

**Same name, other type.** Two files can both declare `User`, so types are compared with the file they come from. When an edited import takes a name from another file, the lines that use the name don't change. knockon then checks every file that imports the edited one.

**Known limit.** Such an import isn't listed as a change, and only direct importers are checked.

## 2026-12-25: Say when a package only sees the last build

**Problem.** In many monorepos, packages import each other's build output. An edit to the source then breaks nobody until the next build, and "breaks nothing" would be a dangerous answer.

**Decision.** For each edited package, knockon asks whether one other package that imports it reads the source. If not, the screen names the package. knockon never runs the build, because that is code from the project.

**Known limit.** Only one importing package is asked. If another one is set up differently, that isn't noticed.

## 2026-12-25: Keep one scratch document open

**Problem.** The changed symbols took 1.5 s to appear on `novu`. Each opened text made the engine look through every project, for about 0.7 s.

**Decision.** One document per language stays open, and only its text is replaced. That takes 4 ms. The changed symbols now appear after about 0.15 s.

## 2026-12-25: Use the native TypeScript 7 engine

**Decision.** The daemon runs TypeScript 7.1.2, the native version written in Go. It sits behind the `CodeEngine` trait, so it can be replaced.

**The rule, fixed before measuring.** Wrong or missing usages rule an engine out. Next come the 200 ms target, then what Phase 3 needs, then memory.

**Correctness.** Both engines give every hand-labelled answer on the fixture. On `novuhq/novu` (`apps/api`, 3,021 files) they agree on all 15 symbols and all 6,516 problems. Most of those problems are missing modules, because the repo's own packages were not built.

| `novu`, `apps/api` | Native 7.1.2 | Node 6.0.3 |
|---|---|---|
| First answer, cold | 8.5 s | 15.7 s |
| All problems | 11.9 s | 33.2 s |
| Usages p95, rare / common / very common | 91 / 99 / 151 ms | 132 / 156 / 246 ms |
| Usages after an edit | 159 ms | 751 ms |
| Check a second version of the code | 11.4 s, +5 MB | 59.9 s, +1,146 MB |
| Memory, settled / peak | 2,948 / 3,392 MB | 2,331 / 3,914 MB |

Native is faster everywhere and can hold two versions of the code cheaply, which Phase 3 is built on. Node settles at about 600 MB less.

**What native lacks.** It has rename and import updates for moved files, but its `codeAction` request returned no refactorings in a real test. Phase 5 needs its own work or the Node service as a helper. Neither engine offers "change signature".

**Would change it:** wrong answers on a real project, or a breaking change to the API session, which is new.

## 2026-12-25: Give the engine a corrected `tsconfig.json` in memory

**Problem.** TypeScript 7 rejects `baseUrl`. The engine still starts, but silently misses usages, which is the worst possible failure for this tool.

**Decision.** The daemon opens `tsconfig.json` in the engine with `baseUrl` turned into absolute `paths`. Projects on TypeScript 5 also get back the old defaults they rely on. The file on disk is never touched.

**Evidence.** Without this, 12 fixture checks fail. With it, none do.

## 2026-12-25: Load each file once, with its nearest config

**Problem.** Monorepos often have a root `tsconfig.json` that names no files, so TypeScript gives it every file in the repo. The engine then holds each package twice, and walks the giant copy on every query.

**Decision.** In memory, such a config keeps only the files that no project below it owns. Editors assign files the same way. The daemon also follows `references`, because many projects keep their code in `tsconfig.app.json`.

**Evidence.** On `novu`, 200 random symbols lost no usages and gained 2 real ones.

| `novu`, whole repo | Before | After |
|---|---|---|
| Usages p95, 200 random symbols | 276 ms | 73 ms |
| Cold index | 18.2 s | 11.6 s |
| Memory, settled | 5.1 GB | 3.2 GB |

**Known limit.** A `tsconfig.json` added while the daemon runs is only fully indexed after a restart.

## 2026-12-25: Block the engine from installing packages

**Problem.** By default the engine runs `npm install` at startup to fetch type packages. That breaks the promise of no network calls.

**Decision.** Two independent blocks: `disableAutomaticTypeAcquisition` in the engine's user preferences, and an empty `PATH` so that `npm` can't be found.

**Evidence.** A fake `npm` was called once with the defaults, and never with either block. `scripts/check-promises.sh` repeats a traced run in CI.

## 2026-12-25: Threads instead of an async runtime

**Decision.** The daemon uses plain threads and channels. The plan allowed `tokio`, but one project has a handful of clients, so it would add a large dependency for no gain.

**Would change it:** many clients per daemon.

## 2026-12-25: Impact must check only what a change can reach

**Finding.** Checking a complete second version of a large project takes 11 to 15 seconds, on top of the normal index.

**Decision.** Phase 3 starts from the changed symbols and checks only the files that depend on them. Full checks run in the background.

## 2026-12-25: The interface asks Git directly

**Decision.** The interface uses the `git` crate on background threads instead of going through the daemon. The daemon only says that something changed.

**Why.** Changed files appear before the daemon has started, and Git keeps working when the daemon is down. Commits run with the user's own environment, which hooks, signing and editors need.

**Cost.** The CLI and MCP server have to use the same crate. That is one more dependency, not a second implementation.

## 2026-12-25: Shades instead of boxes

**Decision.** Panels are separated by shades of grey and have no borders. The selected row is a lighter shade. Colour is kept for things with a meaning: added, removed, warnings and branch names. The approach comes from Rex and opencode.

**Rules.** knockon sets every colour itself, in a dark and a light version, so it looks the same everywhere. A test requires a contrast of 4.5 for text on every panel. Terminals without full colour get the closest of 256.

**Known limit.** Most terminals don't say whether they are light, so those users have to set `KNOCKON_THEME=light`.

## 2026-12-25: Product choices

- **Type errors:** the engine's result comes first, then the project's own TypeScript confirms it (Phase 2).
- **Impact baseline:** all uncommitted changes against `HEAD`, with keys for staged only and the whole branch (Phase 3).
- **Editors:** terminal editors take over the screen, and GUI editors open beside it.
- **Project:** the Git worktree root, with one daemon each.
- **Licence:** MIT or Apache-2.0.
