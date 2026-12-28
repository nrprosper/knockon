#!/usr/bin/env bash
# Installs what the desktop app needs to build, on Ubuntu and Debian.
set -euo pipefail

sudo apt-get update --quiet
sudo apt-get install --yes --no-install-recommends \
  build-essential pkg-config libfontconfig-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev
