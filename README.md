# knockon

**See what a change breaks before you commit it.**

knockon is a terminal IDE for TypeScript and NestJS on Linux. It connects Git to code intelligence: change a method, and it shows who uses it, which types no longer fit and which tests are affected. It is keyboard-driven and has no text editor of its own, so files open in yours.

> **Status: early development.** Today it has an engine, a background daemon and an empty interface. The features below arrive one phase at a time.

## Roadmap

| Phase | What you get | Status |
|---|---|---|
| 0. Spike | Daemon, protocol, empty interface, engine choice, benchmarks | In review |
| 1. Git | Changed files, diffs, stage, commit, log, branches, blame | Planned |
| 2. Intelligence | File and symbol search, definition, usages, diagnostics | Planned |
| 3. Impact | Usages, new type errors and affected tests for each change | Planned |
| 4. NestJS | Module graph, DI providers, routes, guards | Planned |
| 5. Refactoring | Rename, move, change signature | Planned |
| 6. Run | Scripts, tests, terminal panes | Planned |
| 7. Agents | CLI and MCP server for coding agents | Planned |

## Promises

- **Private.** No telemetry and no network calls. CI traces a real run to prove it.
- **Careful.** Your files never change without a preview and your confirmation.
- **Fast.** First frame under 50 ms, key presses under 16 ms, usages under 200 ms. Measured results, including misses, are in [docs/benchmarks.md](docs/benchmarks.md).

## Try it

There are no releases yet, so build it from source. You need Linux on x86-64, Git, [rustup](https://rustup.rs) and a C compiler.

```sh
git clone https://github.com/nrprosper/knockon && cd knockon
scripts/fetch-engine.sh          # downloads the pinned TypeScript engine, once
cargo build --release
target/release/knockon ~/code/my-nest-app
```

| Key | Action |
|---|---|
| `?` | Show or hide help |
| `Esc` | Close help |
| `q` | Quit |

The first run starts a background daemon for the project. It stays warm for 30 minutes after you quit, so opening the project again is quick. To change that, set `KNOCKON_IDLE_MINUTES`.

Projects on TypeScript 5.x work without changes, including those that use `baseUrl`.

## Learn more

- [Design](DESIGN.md): the product, targets and phases
- [Architecture](docs/architecture.md): how the parts fit together
- [Decisions](docs/decisions.md): what was chosen, and the evidence
- [Contributing](CONTRIBUTING.md) and [security policy](SECURITY.md)

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever you prefer. The TypeScript engine is made by Microsoft and licensed under Apache-2.0.
