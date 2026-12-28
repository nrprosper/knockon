# Install the terminal version

You need Linux on x86-64 and Git. To install the desktop app too, follow [its guide](install-desktop.md) instead, because that download holds both.

## Download

Every release from 0.2.0 on has ready-made programs. If the [releases page](https://github.com/nrprosper/knockon/releases) has no such version yet, [build from source](#build-from-source).

The program needs glibc 2.39 or newer, which `ldd --version` shows. Ubuntu 24.04, Debian 13 and Fedora 40 have it, and so do later versions. On an older system, build from source.

1. Download the archive and check it:

   ```sh
   cd "$(mktemp -d)"
   curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-linux-x64.tar.gz
   curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-linux-x64.tar.gz.sha256
   sha256sum --check knockon-linux-x64.tar.gz.sha256
   ```

2. Unpack it into your home folder and link the program:

   ```sh
   mkdir -p ~/.local/lib ~/.local/bin
   tar -xzf knockon-linux-x64.tar.gz -C ~/.local/lib
   ln -sf ~/.local/lib/knockon/knockon ~/.local/bin/
   ```

3. Open a project:

   ```sh
   knockon ~/code/my-nest-app
   ```

If your shell can't find `knockon`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.bashrc` or `~/.zshrc` and open a new terminal.

Keep the files in `~/.local/lib/knockon` together. The TypeScript engine is in there, and knockon never downloads one.

## Build from source

You need Git, [rustup](https://rustup.rs) and a C compiler (`sudo apt install build-essential` on Ubuntu).

```sh
git clone https://github.com/nrprosper/knockon && cd knockon
scripts/fetch-engine.sh          # downloads the pinned TypeScript engine, once
cargo build --release --package knockon
target/release/knockon ~/code/my-nest-app
```

To install that build:

```sh
mkdir -p ~/.local/lib/knockon ~/.local/bin
cp -r target/release/knockon target/engine ~/.local/lib/knockon/
ln -sf ~/.local/lib/knockon/knockon ~/.local/bin/
```

## Connect a coding agent

For Claude Code, in the folder of your project:

```sh
claude mcp add knockon -- ~/.local/bin/knockon mcp
```

The [README](../README.md#for-coding-agents) has the settings for other agents.

## Update

Close knockon, stop its background program, and remove the old version. Then repeat the steps above:

```sh
pkill -x knockon
rm -r ~/.local/lib/knockon
```

## Remove

```sh
pkill -x knockon
rm -r ~/.local/lib/knockon
rm ~/.local/bin/knockon
```
