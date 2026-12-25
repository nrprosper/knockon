# Contributing

## Setup

You need Linux, Git, [rustup](https://rustup.rs) (it reads `rust-toolchain.toml`), Node.js 24 and pnpm. Node is only used by development tools.

The commands are listed in [CLAUDE.md](CLAUDE.md).

## Pull requests

- Keep each one small, with one concern.
- Use [Conventional Commits](https://www.conventionalcommits.org): `feat(tui): show indexing progress`.
- Scopes: `protocol`, `engine`, `daemon`, `client`, `tui`, `cli`, `bench`, `fixtures`, `repo`, `deps`, `ci`.
- Add tests for logic, and confirm a new check can fail.
- Explain any new dependency and pin its exact version.
- If a benchmark gets slower, say so in the description.

## Private code

Never add names, paths, code or benchmark output from a private repository.

## Licence

Contributions are dual licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), without additional terms.
