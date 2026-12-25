# CLAUDE.md

knockon is a terminal IDE for TypeScript and NestJS on Linux. It shows what a change breaks before you commit it. Product, targets and phases: [DESIGN.md](DESIGN.md). Work on one phase at a time, then stop and report.

## Layout

| Path | Purpose |
|---|---|
| `crates/protocol` | Messages, version, framing, socket location. No I/O |
| `crates/engine` | The `CodeEngine` trait and the native TypeScript 7 adapter |
| `crates/git` | Reads and changes Git through the `git` program, and makes the copies that agents work in. No other crate runs it |
| `crates/nest` | Reads modules, providers, routes and guards from the code. Uses `engine` and `git` |
| `crates/impact` | Follows edits to usages, routes, tests and new type errors. Uses `engine`, `git` and `nest` |
| `crates/refactor` | Plans renames, moves and new parameters, writes them and undoes them. The only crate that edits project files itself. Uses `engine` and `git` |
| `crates/run` | Finds scripts, tests and the user's editor, and runs programs in terminals of their own. Depends on no other crate |
| `crates/daemon` | Socket server, sessions, lifecycle, file watching |
| `crates/client` | Connects to the daemon and starts it. Shared by every front end |
| `crates/ask` | Asks the daemon a whole question and gives the answer as text or JSON. Shared by `cli` and `mcp` |
| `crates/cli` | Commands such as `knockon usages`. Writes a plan only after a typed yes |
| `crates/mcp` | The server for coding agents, `knockon mcp`. Never writes, and never sends `Query::Apply` or `Query::SetTrust` |
| `crates/tui` | The Ratatui interface: `screens/`, shared `widgets/`, `code/` for reading source, and `tests/` that drive it against real repositories |
| `crates/knockon` | The binary, and the only place that wires crates together |
| `desktop/` | The desktop app, which runs several agents, each in a copy. `src/window/project.rs` is what moves between copies and the project. It stays next to the terminal version. A workspace of its own, see [its README](desktop/README.md) |
| `tools/bench` | Measures the targets against the real binary |
| `tools/engine-compare` | Compares the native and Node engines |
| `fixtures/nest-sample` | Sample NestJS app. `expected.json` is labelled by hand |

How it works: [docs/architecture.md](docs/architecture.md). Decisions and evidence: [docs/decisions.md](docs/decisions.md).

## Commands

```sh
scripts/fetch-engine.sh                       # pinned TypeScript engine, once
pnpm --dir fixtures/nest-sample install --ignore-workspace --ignore-scripts

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check

cargo build --workspace --release
scripts/prepare-fixture.sh                    # the sample app as its own Git project
target/release/knockon target/nest-sample     # try it
target/release/knockon impact --project target/nest-sample   # the same from a shell, see --help
target/release/knockon-bench ui target/nest-sample
target/release/knockon-bench git target/nest-sample   # large diff, long history
target/release/knockon-bench run target/nest-sample   # typing in a terminal, a flood of output
target/release/knockon-bench usages <git root>
target/release/knockon-bench code <git root>          # search, definitions, errors in one file
target/release/knockon-bench agents <git root>        # commands and the MCP server
target/release/knockon-bench impact <git root>        # edits files and puts them back. Refuses a project with changes
target/release/knockon-bench copies <git root>        # the same edits in three copies. Makes worktrees
target/release/knockon-bench nest <git root>          # edits files like impact does
target/release/knockon-bench refactor <git root>      # writes one rename and undoes it. Refuses a project with changes
target/release/knockon-bench problems <git root>      # checks everything, slow on a large repo
scripts/check-promises.sh                     # no network, no changed files
pnpm --dir tools/engine-compare fixture       # both engines against the labels

(cd desktop && cargo clippy --all-targets -- -D warnings && cargo test && cargo deny check)   # the desktop app, after `cargo build`

scripts/package.sh terminal                   # or desktop. Packs release builds into target/packages
scripts/check-package.sh target/packages/knockon-linux-x64.tar.gz   # uses the archive like a new user
```

## Hard rules

1. **Never change project files** without a preview and a confirmation. Refactors must be undoable. Only `crates/refactor` edits them, and only for `Query::Apply`. The desktop app applies an agent's patch through `crates/git`, only on Accept, and saves what the user typed in `desktop/src/text_file.rs`, only on Save.
2. **No network and no telemetry.** `deny.toml` bans network crates and `scripts/check-promises.sh` traces a real run. The engine starts without a `PATH`, because it would otherwise run `npm`.
3. **Never run a destructive Git command** without asking the user.
4. **Never block the interface.** Socket, engine and Git work happen on other threads.
5. **Never lower a target quietly.** Report the number.
6. **Keep crate boundaries.** `crates/knockon/tests/boundaries.rs` lists what each crate may use.
7. **Never run a project's own code**, its TypeScript included, before the user allowed it for that project. The daemon enforces this for TypeScript, and `App::run_programs` for scripts and tests.
8. **Expected fixture answers are written by hand**, never copied from an engine's output.
9. **No private code.** Nothing from a private repository goes into this one, including names and benchmark output.
10. **Ask before adding a dependency.** Pin exact versions.

## Style

- Small files with one job. Names don't repeat their folder.
- Comments are short one-liners, and only where the code can't explain itself.
- Screens use shades, not borders. Colours come from `theme.rs` and always mean something.
- Every check must be shown to fail when it should.
- Conventional Commits with a scope, and no AI attribution.
- PR descriptions end with every commit, one per paragraph. The changelog is built from them ([CONTRIBUTING.md](CONTRIBUTING.md)).
