#!/usr/bin/env bash
# G-13: the phase-1 scripted checks, against the current build, on a private display.
#   toolbox run -c rimba-dev env BITWARDEN_DIR=<unpacked extension> E2E_TMP=<dir> tools/e2e/phase1.sh
# Runs g03-nav, g05-hold (unpinned), g-bridge, the typed rimba:// check, g07-drop, g07-file (both also
# check that the drop was really saved into the Box: RIMBA_DATA is the profile) and the
# Bitwarden fresh start three times with the slow-start page. Everything runs on :95 with Openbox.
set -u
# Everything (Xvfb, Openbox, every Rimba) in one memory-limited scope, as in run.sh; never uncapped.
if [ -z "${RIMBA_E2E_SCOPE:-}" ]; then
  command -v systemd-run >/dev/null || { echo "refusing to run: systemd-run is needed to cap the checks' memory (E2E_MEM, default 4G)" >&2; exit 2; }
  export RIMBA_E2E_SCOPE=1
  exec systemd-run --user --scope -q -p MemoryMax="${E2E_MEM:-4G}" -p MemorySwapMax=0 "$0" "$@"
fi
R="$(cd "$(dirname "$0")/../.." && pwd)"; T="${E2E_TMP:-$R/target/e2e-tmp}"; mkdir -p "$T"; OUT="${OUT:-$T/phase1-out}"; mkdir -p "$OUT"
# Each start gets its own profile under $T (100-150 MB each); remove them when the script ends.
trap '[ "${E2E_KEEP:-0}" = 1 ] || for p in "$T"/p1.*; do [ -d "$p" ] && find "$p" -mindepth 0 -delete 2>/dev/null; done' EXIT
unset WAYLAND_DISPLAY; export DISPLAY=:95 E2E_DISPLAY=:95
Xvfb :95 -screen 0 1440x900x24 -nolisten tcp >/dev/null 2>&1 & XV=$!
for _ in $(seq 60); do [ -S /tmp/.X11-unix/X95 ] && break; sleep 0.2; done; sleep 1
openbox --config-file "$R/tools/e2e/openbox-rc.xml" >/dev/null 2>&1 & OB=$!; sleep 1
(cd "$R/tools/adblock-test" && exec python3 -m http.server 8124 > "$T/p1-hs.log" 2>&1) & HS=$!
N=0
start() { N=$((N+1)); D=$(mktemp -d -p "$T" p1.XXXX)
  if [ "${EXT:-0}" = 1 ]; then mkdir -p "$D/rimba/extensions"; ln -s "$BITWARDEN_DIR" "$D/rimba/extensions/bitwarden"; fi
  LOG="$T/p1-$N.log"
  (cd "$R/target/bundle" && XDG_DATA_HOME="$D" RIMBA_DEBUG=1 exec setsid ./rimba --ozone-platform=x11 --remote-debugging-port=9222 "$@" > "$LOG" 2>&1) & RP=$!
  sleep "${WAIT:-6}"; }
stop() { kill -TERM -"$RP" 2>/dev/null; kill "$RP" 2>/dev/null; wait "$RP" 2>/dev/null; sleep 2; }
title() { node -e "import('$R/tools/e2e/lib.mjs').then(async m=>{const t=(await m.targets()).find(x=>x.type==='page'&&x.url.includes('$1'));console.log(t?t.title||'(blank)':'(none)')})"; }
cd "$R/tools/e2e"
echo "### g03-nav";   EXT=0 start http://localhost:8124/index.html; node g03-nav.mjs "$OUT"; stop
echo "### g05-hold (sidebar not pinned)"; EXT=0 start http://localhost:8124/index.html; node g05-hold.mjs "$OUT"; stop
echo "### g-bridge";  EXT=0 start http://localhost:8124/bridge-attack.html; RIMBA_LOG="$LOG" node g-bridge.mjs; stop
echo "### typed rimba://"; EXT=0 start http://localhost:8124/index.html; node g-typed-rimba.mjs; stop
echo "### g07-drop";  EXT=0 start http://localhost:8124/drag.html; RIMBA_LOG="$LOG" RIMBA_DATA="$D" node g07-drop.mjs "$OUT"; stop
echo "### g07-file";  EXT=0 start http://localhost:8124/drag.html; RIMBA_LOG="$LOG" RIMBA_DATA="$D" node g07-file.mjs "$OUT"; stop
if [ -n "${BITWARDEN_DIR:-}" ]; then
  for k in 1 2 3; do EXT=1 WAIT=12 start http://localhost:8124/index.html
    echo "bitwarden fresh start $k: page title: $(title localhost:8124) | workaround fired: $(grep -a -c 'first navigation did not start' "$LOG")"; stop; done
  (exec python3 slowstart.py 8125 > "$T/p1-slow.log" 2>&1) & SL=$!; sleep 1; EXT=1 WAIT=14 start http://127.0.0.1:8125/start
  echo "bitwarden + slow start: requests: $(grep -c 'REQUEST /start' "$T/p1-slow.log") workaround fired: $(grep -a -c 'first navigation did not start' "$LOG") title: $(title 8125/start)"; stop; kill $SL
fi
kill $HS $OB $XV 2>/dev/null; wait 2>/dev/null
echo "leftover: $(pgrep -c -x Xvfb) Xvfb, $(pgrep -c -x rimba) rimba"
