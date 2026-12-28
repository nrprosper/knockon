# knockon

**See what a change breaks before you commit it.**

knockon is a terminal IDE for TypeScript and NestJS on Linux. It connects Git to code intelligence: change a method, and it shows who uses it, which types no longer fit and which tests are affected. It is keyboard-driven and has no text editor of its own, so files open in yours.

![Two edits, the ten errors they cause, and the routes and tests that run them](docs/images/impact.png)

> **Status: every phase below is done.** knockon is young, so expect rough edges and please [report them](https://github.com/nrprosper/knockon/issues).

## Roadmap

| Phase | What you get | Status |
|---|---|---|
| 0. Spike | Daemon, protocol, empty interface, engine choice, benchmarks | Done |
| 1. Git | Changed files, diffs, stage, commit, log, branches, blame | Done |
| 2. Intelligence | File and symbol search, definition, usages, type errors | Done |
| 3. Impact | Usages, new type errors and affected tests for each change | Done |
| 4. NestJS | Module graph, DI providers, routes, guards | Done |
| 5. Refactoring | Rename, move, change signature | Done |
| 6. Run | Scripts, tests, terminal panes | Done |
| 7. Agents | CLI and MCP server for coding agents | Done |
| Desktop app | Claude works in a copy, and you see what it breaks | Done |
| 8. Side by side | Several agents, each in a copy, sharing one engine | Done |
| 9. Small edits | Edit a file in the desktop app, or open it in your editor | Done |

## Promises

- **Private.** No telemetry and no network calls. CI traces a real run to prove it. Only programs that you start yourself can use the network.
- **Careful.** Your files never change without a preview and your confirmation.
- **Fast.** First frame under 50 ms, key presses under 16 ms, usages under 200 ms. Measured results, including misses, are in [docs/benchmarks.md](docs/benchmarks.md).

## Install

There are two versions, and they share one engine. Both need Linux on x86-64 and Git. The downloads also need glibc 2.39 or newer, as in Ubuntu 24.04, Debian 13 and Fedora 40.

### Terminal version

**Download** it, from version 0.2.0 on:

```sh
cd "$(mktemp -d)"
curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-linux-x64.tar.gz
curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-linux-x64.tar.gz.sha256
sha256sum --check knockon-linux-x64.tar.gz.sha256

mkdir -p ~/.local/lib ~/.local/bin
tar -xzf knockon-linux-x64.tar.gz -C ~/.local/lib
ln -sf ~/.local/lib/knockon/knockon ~/.local/bin/
```

**Or build it** with [rustup](https://rustup.rs) and a C compiler:

```sh
git clone https://github.com/nrprosper/knockon && cd knockon
scripts/fetch-engine.sh                  # the pinned TypeScript engine, once
cargo build --release --package knockon

mkdir -p ~/.local/lib/knockon ~/.local/bin
cp -r target/release/knockon target/engine ~/.local/lib/knockon/
ln -sf ~/.local/lib/knockon/knockon ~/.local/bin/
```

Then open a project with `knockon ~/code/my-nest-app`. If your shell can't find `knockon`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.bashrc` or `~/.zshrc`. How to update and remove it: [the whole guide](docs/install-terminal.md).

### Desktop app

It gives Claude a task and shows what its work breaks before you accept it. The download holds the terminal version too:

```sh
cd "$(mktemp -d)"
curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-desktop-linux-x64.tar.gz
curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-desktop-linux-x64.tar.gz.sha256
sha256sum --check knockon-desktop-linux-x64.tar.gz.sha256

mkdir -p ~/.local/lib ~/.local/bin
tar -xzf knockon-desktop-linux-x64.tar.gz -C ~/.local/lib
ln -sf ~/.local/lib/knockon/knockon ~/.local/lib/knockon/knockon-desktop ~/.local/bin/

npm install --global --prefix ~/.local --ignore-scripts --omit=optional @agentclientprotocol/claude-agent-acp@0.119.2
```

The last command installs the adapter for Claude, which needs Node.js 22 and Claude Code. System packages, building it yourself and what to do when it doesn't start: [the whole guide](docs/install-desktop.md).

![The desktop app: Claude's changes in the middle, and what they break on the right](docs/images/desktop.png)

The rest of this page is about the terminal version. The desktop app has [a page of its own](desktop/README.md).

## Use it

```sh
knockon ~/code/my-nest-app
```

| Key | Action |
|---|---|
| `f` | Find a file. `users:42` goes to line 42 |
| `s` | Find a class, function, method or other symbol |
| `1` to `7` | Changes, history, branches, problems, impact, NestJS, run |
| `j` `k`, arrows, `g` `G` | Move, first, last |
| `Tab` | Between the list and the diff |
| `n` `p` | Next and previous change in a diff |
| `Space` | Stage or unstage a file, a section or one hunk |
| `a` `u` | Stage all, unstage all |
| `c` `C` | Commit here, or write the message in your editor |
| `e` | Open the file in your editor, at that line |
| `b` | Who changed each line |
| `Enter` | Open what is selected: code at a line of a diff, a commit, or a branch after a preview |
| `N` | New branch, from the branches screen |
| `U` | Undo the last refactoring, after a preview |
| `?` `r` `q` | All keys, refresh, quit |

### What your edits break

Press `5`. On the left is each class, method, property or function you changed. On the right is what that change does:

- **Breaks:** type errors that weren't there before your edits. Old errors are left out.
- **Routes that run it:** the NestJS routes whose handler or guards reach the change.
- **Tests that run it:** tests that reach the change, directly, through other code or by requesting one of those routes.
- **Used by:** the code that uses it.

`a` switches between everything that isn't committed, only what is staged, and the whole branch. The same check runs on the staged files while you write a commit message.

An edit that keeps the type of a function can't break its users, so knockon says so quickly. In a monorepo, a package may only see the last build of another one. knockon then names that package, because the errors would show up only after a build.

### What a NestJS app needs to start

Some edits pass the type checker and still break the app. Here one edit takes an import out of a module, and another takes a guard off a controller:

![An edit that keeps the app from starting, and two routes that lost their guard](docs/images/nest.png)

- **Nest can't start without:** a class asks for a provider that its module no longer has.
- **Routes that lost a guard, routes that are gone:** compared with the last commit.

Press `6` for the app itself. `a` goes from routes to modules to providers, `/` filters, and `Enter` opens the code. Routes show their whole path with prefix and version, and every guard in the order they run.

![The modules of an app, and what one of them holds](docs/images/modules.png)

knockon reads all this from the code and never runs it. A module that is put together while the app runs is marked *partly known*, and nothing is reported as missing from it.

### Refactoring

With the cursor on a name in a file, press `R` to rename it, `P` to change its parameters or `M` to move the file. Here a rename would break the code that builds a user, and you see that before anything is written:

![A rename as a diff, and the two errors that it would cause](docs/images/rename.png)

- **Rename** follows a name through barrels, aliases, destructuring and tests. It warns when the new name already means something else somewhere.
- **Move** a file or a whole folder. Imports follow, and so do the paths in `jest.mock`, `vi.mock` and `import()`.
- **Parameters** can be added, removed, reordered and reworded. Every call is updated, and you say what existing calls pass for a new one.

Only `y` writes the changes. `U` takes the last one back, also after a restart, and refuses if you edited those files since. Names in comments, strings and other kinds of files stay as they are. Files that still mention a moved path are listed.

### Scripts, tests and terminals

Press `7`. The scripts of every `package.json` are on the left, and what runs is on the right, in a real terminal with colours. Full-screen programs such as `htop` and `nano` work too.

![A server and a failing test side by side, with the place in the code marked](docs/images/run.png)

| Key | Action |
|---|---|
| `Enter` | Run a script. On a running program, type into it |
| `Ctrl+G` | Leave the terminal. Every other key goes to the program |
| `t` | Open your shell |
| `x` `R` | Stop, run again |
| `v` | Keep on screen beside the others |
| `Tab` | Scroll the output |
| `n` `p` | Next and previous place in your code that the output names. `Enter` opens it |

**Tests** start where you need them. In a test file, `t` runs the test under the cursor and `T` the whole file. On the impact screen, `t` runs the tests that your change reaches. `Esc` takes you back.

knockon runs tests with your own `test` script, and only adds which files to run. It knows Jest, Vitest, Mocha and `node --test`.

Before the first script or test of a project, knockon asks whether its code may run. When you quit, everything you started is stopped.

### For coding agents

An agent that searches text finds too much and misses aliases. knockon gives it what the compiler knows. In your project's folder, for Claude Code:

```sh
claude mcp add knockon -- ~/.local/bin/knockon mcp
```

Other agents take the same command in their own settings:

```json
{ "mcpServers": { "knockon": { "command": "/path/to/knockon", "args": ["mcp"] } } }
```

| Tool | What the agent gets |
|---|---|
| `check_impact` | What its edits break, and the routes and tests they reach |
| `check_files` | Type errors in the files it edited |
| `find_symbol` `find_usages` `describe_symbol` `outline_file` | Where things are, who uses them, and their types |
| `read_nest_app` | Routes with guards, modules, providers |
| `preview_rename` `preview_move` `preview_parameters` | Every edit that is needed, and what it would break |

Answers include edits made a moment ago. **No tool writes a file.** After a preview, the agent can tell you the command that does.

### For scripts and hooks

The same answers work in a shell. This edit lets `findOne` return `undefined`:

```console
$ knockon impact
Edits that aren't committed break 5 things, compared with the last commit

Changed
  changed method UsersService.findOne  src/modules/users/services/users.ts:15  5 usages

New errors
  src/modules/orders/services/orders.ts:19  TS2532: Object is possibly 'undefined'.  (because of UsersService.findOne)
  …
```

The exit code is 1 when something breaks, so this pre-commit hook stops a broken commit:

```sh
#!/bin/sh
exec knockon impact --staged
```

`knockon usages UsersService.findOne`, `knockon routes`, `knockon problems` and others are listed by `knockon --help`. Add `--json` for scripts. `knockon rename`, `move` and `undo` show a preview and write only after you type `y`.

### Reading code

![Changed files on the left, and the diff of the selected one on the right](docs/images/changes.png)

In a file, `h` and `l` move from name to name:

| Key | Action |
|---|---|
| `Enter` | Go to the definition. On the definition itself, show the usages |
| `u` `i` | Usages, implementations |
| `o` | Everything declared in this file |
| `R` `M` `P` | Rename, move the file or its folder, change parameters |
| `t` `T` | Run the test under the cursor, or the whole test file |
| `Esc` | Back |

![Every usage of a method, with the code beside it](docs/images/usages.png)

**Type errors** in the files you changed show up by themselves. `a` on the problems screen checks the whole project. knockon finds errors with TypeScript 7 and can confirm them with the version your project uses. That runs code from the project's `node_modules`, so knockon asks once per project first.

**Your editor** comes from `$VISUAL`, then `$EDITOR`. If you set neither, knockon looks for a known one with a window, such as WebStorm or VS Code. Terminal editors such as Neovim, Helix and nano take over the screen until you close them. VS Code, Cursor, Zed, Sublime Text and the JetBrains editors open beside it.

**Colours** follow your terminal when it says whether it is light or dark. To choose, set `KNOCKON_THEME` to `light` or `dark`.

The first run starts a background daemon for the project. It stays warm for 30 minutes after you quit, so opening the project again is quick. To change that, set `KNOCKON_IDLE_MINUTES`.

Projects on TypeScript 5.x work without changes, including those that use `baseUrl`.

## Learn more

- [Design](DESIGN.md): the product, targets and phases
- [Architecture](docs/architecture.md): how the parts fit together
- [Decisions](docs/decisions.md): what was chosen, and the evidence
- [Contributing](CONTRIBUTING.md) and [security policy](SECURITY.md)

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever you prefer. The TypeScript engine is made by Microsoft and licensed under Apache-2.0.
