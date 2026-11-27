#!/usr/bin/env bash
# Run scripted checks on a private virtual display (never your screen), inside the rimba-dev
# toolbox after `just build`:
#   toolbox run -c rimba-dev env E2E_DISPLAY=:94 tools/e2e/run.sh g10-tabs.mjs [more checks...]
# Each check starts and stops its own Rimba (see lib.mjs). Needs Xvfb, openbox, xdotool,
# ImageMagick and node. BITWARDEN_DIR=<unpacked extension> enables the --bitwarden checks.
set -u
# Everything below (Xvfb, the window manager, every Rimba and sampler a check starts) runs in a
# memory-limited scope of its own: a check that runs away is killed, not the desktop (a KWin check
# once grew to 21.5 GB and the kernel took the user's launcher with it). E2E_MEM sets the limit.
# Without systemd-run nothing runs (never uncapped); lib.mjs also refuses to start Rimba outside a
# memory limit, so a check run with plain `node` fails instead of running uncapped.
if [ -z "${RIMBA_E2E_SCOPE:-}" ]; then
  command -v systemd-run >/dev/null || { echo "refusing to run: systemd-run is needed to cap the checks' memory (E2E_MEM, default 4G)" >&2; exit 2; }
  export RIMBA_E2E_SCOPE=1
  exec systemd-run --user --scope -q -p MemoryMax="${E2E_MEM:-4G}" -p MemorySwapMax=0 "$0" "$@"
fi
here="$(cd "$(dirname "$0")" && pwd)"
disp="${E2E_DISPLAY:-:94}"; num="${disp#:}"
# Test profiles (about 100-150 MB each) go in one folder per run under target/, on the home
# disk rather than the small /tmp, and the folder is removed when the run ends. Set
# E2E_KEEP=1 to keep it for a look afterwards.
root="$(cd "$here/../.." && pwd)"
mkdir -p "$root/target/e2e-tmp"
runtmp="$(mktemp -d "$root/target/e2e-tmp/run-XXXXXX")"
export E2E_TMP="$runtmp" TMPDIR="$runtmp"
cleanup_tmp() { [ "${E2E_KEEP:-0}" = 1 ] || find "$runtmp" -mindepth 0 -delete 2>/dev/null; }
trap cleanup_tmp EXIT
unset WAYLAND_DISPLAY
export DISPLAY="$disp" E2E_DISPLAY="$disp"
size="${E2E_SIZE:-1440x900}"
Xvfb "$disp" -screen 0 "${size}x24" -nolisten tcp >/dev/null 2>&1 & xvfb=$!
for _ in $(seq 60); do [ -S "/tmp/.X11-unix/X$num" ] && break; sleep 0.2; done
sleep 1
openbox --config-file "$here/openbox-rc.xml" >/dev/null 2>&1 & wm=$!
sleep 1
# A compositing manager (E2E_COMPOSITOR=xcompmgr|picom) makes 32-bit windows see-through; the
# default (none) is the fallback the panels must also handle.
comp="${E2E_COMPOSITOR:-none}"; cm=""
case "$comp" in
  xcompmgr) xcompmgr -n >/dev/null 2>&1 & cm=$! ;;
  picom) picom --backend xrender --config /dev/null --no-fading-openclose >/dev/null 2>&1 & cm=$! ;;
esac
if [ -n "$cm" ]; then
  for _ in $(seq 50); do
    python3 -I -c "
from Xlib import display
d = display.Display()
raise SystemExit(0 if d.get_selection_owner(d.intern_atom('_NET_WM_CM_S0')) != 0 else 1)" 2>/dev/null && break
    sleep 0.2
  done
fi
export E2E_COMPOSITOR="$comp"
rc=0
for check in "$@"; do
  echo "### $check"
  (cd "$here" && node "$check") || rc=1
done
kill $cm "$wm" "$xvfb" 2>/dev/null
wait 2>/dev/null
echo "leftover: $(pgrep -c -x Xvfb) Xvfb, $(pgrep -c -x rimba) rimba, $(pgrep -c "^(xcompmgr|picom)$") compositor"
exit $rc
