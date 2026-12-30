#!/usr/bin/env bash
# Check target/dist/Rimba-x86_64.AppImage in a clean container of a distribution, with few packages:
# an X server, a window manager and what any graphical system has. Needs podman and node (>= 22).
#   tools/appimage/check.sh fedora|arch|ubuntu24|ubuntu22|debian12     in a container
#   tools/appimage/check.sh here                                       on this system, in the current
#                            environment (needs Xvfb, openbox, xdotool, ImageMagick: the toolbox)
# The log and screenshots go to target/appimage/check/<name>/.
set -euo pipefail
cd "$(dirname "$0")/../.."
name="${1:?which system?}"
image=target/dist/Rimba-x86_64.AppImage
out=target/appimage/check/$name
export E2E_DISPLAY="${E2E_DISPLAY:-:701}" CDP_PORT="${CDP_PORT:-9901}"
[ -s "$image" ] || { echo "no $image: run just appimage" >&2; exit 1; }
rm -rf "$out" && mkdir -p "$out"

if [ "$name" = here ] || [ "$name" = inside ]; then
  if [ "$name" = here ] && [ -z "${RIMBA_CHECK_SCOPE:-}" ]; then
    export RIMBA_CHECK_SCOPE=1
    exec systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0 "$0" "$@"
  fi
  dir="${CHECK_OUT:-$PWD/$out}"
  unset WAYLAND_DISPLAY; export DISPLAY="$E2E_DISPLAY"
  Xvfb "$DISPLAY" -screen 0 1440x900x24 -nolisten tcp >/dev/null 2>&1 & x=$!
  sleep 2; openbox --config-file "$PWD/tools/e2e/openbox-rc.xml" >/dev/null 2>&1 & w=$!
  sleep 1; rc=0
  node tools/appimage/check.mjs "$PWD/$image" "$dir" || rc=$?
  kill $w $x 2>/dev/null || true
  exit $rc
fi

case $name in
  fedora) from=registry.fedoraproject.org/fedora:latest
    install='dnf -y -q install xorg-x11-server-Xvfb openbox xdotool xwininfo ImageMagick fuse3 mesa-libgbm mesa-dri-drivers dejavu-sans-fonts procps-ng libatomic' ;;
  arch) from=docker.io/library/archlinux:latest
    install='pacman -Syu --noconfirm --needed xorg-server-xvfb openbox xdotool xorg-xwininfo imagemagick fuse3 mesa ttf-dejavu procps-ng libatomic' ;;
  ubuntu24) from=docker.io/library/ubuntu:24.04 ;;
  ubuntu22) from=docker.io/library/ubuntu:22.04 ;;
  debian12) from=docker.io/library/debian:12 ;;
  *) echo "unknown: $name" >&2; exit 2 ;;
esac
: "${install:=apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends xvfb openbox xdotool x11-utils imagemagick fuse3 libdbus-1-3 libgbm1 libgl1-mesa-dri libpango-1.0-0 libpangocairo-1.0-0 ca-certificates fonts-dejavu-core procps libatomic1}"
tag=localhost/rimba-appimage-check:$name
printf 'FROM %s\nRUN %s\nRUN useradd -m tester\n' "$from" "$install" | podman build -q -t "$tag" - >/dev/null
# SYS_ADMIN, /dev/fuse and no seccomp filter stand in for what a desktop user has outside a
# container: mounting the AppImage and making user namespaces. The program itself runs as an
# ordinary user. The kernel, its AppArmor/SELinux and sysctl settings are the host's.
podman run --rm --name "rimba-appimage-check-$name" --memory 4g --memory-swap 4g --shm-size 1g \
  --device /dev/fuse --cap-add SYS_ADMIN --security-opt seccomp=unconfined --security-opt label=disable \
  -v "$PWD/tools:/w/tools:ro" -v "$PWD/target/dist:/w/target/dist:ro" -v "$PWD/$out:/out" \
  -v "$(readlink -f "$(command -v node)"):/usr/local/bin/node:ro" \
  -e E2E_DISPLAY -e CDP_PORT "$tag" bash -c '
    . /etc/os-release; echo "# $PRETTY_NAME, $(ldd --version | head -1)"
    mkdir -p /w/target/appimage/check/inside /tmp/out && chown -R tester /w/target/appimage /tmp/out
    rc=0; su tester -c "CHECK_OUT=/tmp/out PATH=$PATH /w/tools/appimage/check.sh inside" || rc=$?
    cp /tmp/out/*.png /tmp/out/*.log /out/ 2>/dev/null; exit $rc' | tee "$out/result.txt"
