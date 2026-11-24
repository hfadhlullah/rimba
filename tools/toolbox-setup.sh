#!/usr/bin/env bash
# Create the rimba-dev toolbox and install everything the build needs.
# Safe to run again. Run on the host: tools/toolbox-setup.sh
set -euo pipefail

NAME=rimba-dev

if ! toolbox list --containers 2>/dev/null | grep -qw "$NAME"; then
  toolbox create -y "$NAME"
fi

toolbox run -c "$NAME" bash -s <<'INNER'
set -euo pipefail
sudo dnf install -y --setopt=install_weak_deps=False \
  gcc gcc-c++ clang lld cmake ninja-build make pkgconf-pkg-config git curl unzip patch \
  gtk3-devel nss-devel nspr-devel alsa-lib-devel libdrm-devel mesa-libgbm-devel \
  libX11-devel libXcomposite-devel libXdamage-devel libXrandr-devel libXtst-devel \
  libXi-devel libXcursor-devel libxkbcommon-devel at-spi2-atk-devel cups-devel \
  dbus-devel xorg-x11-server-Xvfb xdotool xclip xwd ImageMagick procps-ng \
  openssl-devel just nodejs npm libatomic python3-gobject gtk3 xdg-utils
if ! command -v cargo >/dev/null 2>&1 && [ ! -x "$HOME/.cargo/bin/cargo" ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -c rustfmt -c clippy
fi
command -v pnpm >/dev/null 2>&1 || sudo npm install -g pnpm
echo "rimba-dev ready"
INNER
