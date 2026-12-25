# Install the desktop app

You need Linux on x86-64, Git 2.40 or newer, Node.js 22 or newer, and [Claude Code](https://code.claude.com/docs), signed in. The download also holds the [terminal version](install-terminal.md).

## 1. Install what it needs from your system

On Ubuntu and Debian:

```sh
sudo apt install libxcb1 libxkbcommon-x11-0 libwayland-client0 libvulkan1 mesa-vulkan-drivers
```

On Fedora:

```sh
sudo dnf install libxcb libxkbcommon-x11 libwayland-client vulkan-loader mesa-vulkan-drivers
```

Most desktops have all of it already. With an NVIDIA card, use the driver from NVIDIA or your distribution.

## 2. Install the app

The first release with ready-made programs is the one after 0.1.0. Until it is on the [releases page](https://github.com/nrprosper/knockon/releases), [build from source](#build-from-source).

The program needs glibc 2.39 or newer, which `ldd --version` shows. Ubuntu 24.04, Debian 13 and Fedora 40 have it, and so do later versions. On an older system, build from source.

```sh
cd "$(mktemp -d)"
curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-desktop-linux-x64.tar.gz
curl -fLO https://github.com/nrprosper/knockon/releases/latest/download/knockon-desktop-linux-x64.tar.gz.sha256
sha256sum --check knockon-desktop-linux-x64.tar.gz.sha256

mkdir -p ~/.local/lib ~/.local/bin
tar -xzf knockon-desktop-linux-x64.tar.gz -C ~/.local/lib
ln -sf ~/.local/lib/knockon/knockon ~/.local/lib/knockon/knockon-desktop ~/.local/bin/
```

If your shell can't find `knockon-desktop`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.bashrc` or `~/.zshrc` and open a new terminal.

## 3. Install the adapter for Claude

The app talks to Claude Code through its adapter for the [Agent Client Protocol](https://agentclientprotocol.com). It isn't open source, so knockon can't include it.

```sh
npm install --global --prefix ~/.local --ignore-scripts --omit=optional @agentclientprotocol/claude-agent-acp@0.119.2
```

## 4. Open a project

```sh
knockon-desktop ~/code/my-nest-app
```

Start it from a terminal. It has no entry in the menu of your desktop yet. Keys, modes and what can reach your project are in the [README of the app](../desktop/README.md).

## Build from source

You need Git, [rustup](https://rustup.rs), about 10 GB of free space, and some system packages. On Ubuntu and Debian, `scripts/install-desktop-libraries.sh` installs those with `sudo apt-get`.

```sh
git clone https://github.com/nrprosper/knockon && cd knockon
scripts/install-desktop-libraries.sh
scripts/fetch-engine.sh                          # downloads the pinned TypeScript engine, once
cargo build --release
(cd desktop && cargo build --release)            # about 8 minutes the first time
KNOCKON_PROGRAM=target/release/knockon desktop/target/release/knockon-desktop ~/code/my-nest-app
```

To install that build, run `scripts/package.sh desktop`, which also needs `jq`. Then use the archive in `target/packages` in step 2.

## When it doesn't start

| Message | What to do |
|---|---|
| `can't find the program claude-agent-acp` | Do step 3, or set `KNOCKON_AGENT` to where the adapter is |
| `can't find the program knockon` | Keep both programs in the same folder, or set `KNOCKON_PROGRAM` |
| `the TypeScript engine is missing` | The folder `engine` has to be beside `knockon`. Unpack the archive again |
| Nothing opens, or an error about Vulkan | Install the packages of step 1. `vulkaninfo --summary` lists the graphics cards that work |

## Update

Close the app, stop the background program, and remove the old version. Then repeat step 2:

```sh
pkill -x knockon
rm -r ~/.local/lib/knockon
```

## Remove

```sh
pkill -x knockon
rm -r ~/.local/lib/knockon
rm ~/.local/bin/knockon ~/.local/bin/knockon-desktop
npm uninstall --global --prefix ~/.local @agentclientprotocol/claude-agent-acp
```

Work of Claude that you didn't accept is still in `~/.local/state/knockon/copies`. Look there before you delete that folder.
