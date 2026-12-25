# Contributing

## Setup

You need Linux, Git, [rustup](https://rustup.rs) (it reads `rust-toolchain.toml`), Node.js 24 and pnpm. Node is only used by development tools.

The commands are listed in [CLAUDE.md](CLAUDE.md).

## Pull requests

- Keep each one small, with one concern.
- Use [Conventional Commits](https://www.conventionalcommits.org): `feat(tui): show indexing progress`.
- Scopes: `protocol`, `engine`, `daemon`, `client`, `tui`, `ask`, `cli`, `mcp`, `bench`, `fixtures`, `repo`, `deps`, `ci`.
- Add tests for logic, and confirm a new check can fail.
- Explain any new dependency and pin its exact version.
- If a benchmark gets slower, say so in the description.

- List every commit at the end of the description, with a blank line between them. CI checks this.

  ```sh
  git log --reverse --format='%s%n' origin/main..HEAD
  ```

## Releases

Pull requests are squash merged, and the description becomes the commit message. [release-please](https://github.com/googleapis/release-please) reads the listed commits from it, so each one gets its own line in the changelog.

It keeps a release pull request open with the next version and `CHANGELOG.md`. Merging that one creates the tag and the GitHub release. If CI didn't start on it, close and reopen it.

## Private code

Never add names, paths, code or benchmark output from a private repository.

## Licence

Contributions are dual licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), without additional terms.
