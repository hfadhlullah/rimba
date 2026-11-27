#!/usr/bin/env bash
# A private, headless KWin (Wayland, the host's kwin_wayland) with XWayland, for checking Rimba the
# way it runs on a Plasma desktop: as an X client of XWayland under KWin. Never the user's session:
# its own D-Bus, its own XDG folders under target/e2e-tmp/kwin, its own Wayland socket; KWin picks a
# free X display number for XWayland.
#
#   tools/e2e/kwin/kwin.sh start     # prints DISPLAY=:<n>; also written to target/e2e-tmp/kwin/env
#   tools/e2e/kwin/kwin.sh stop      # stops only what start started (pid files)
#
# Run on the host (kwin_wayland is not in the toolbox). Needs python3 with dbus and gi (the host
# has them) and a dbus-daemon: DBUS_DAEMON names one (a command, e.g.
# "toolbox run -c rimba-dev /path/to/dbus-daemon"); else `dbus-daemon` on PATH. Fedora's host has
# only dbus-broker, which cannot run a private bus: `dnf download dbus-daemon` in the toolbox and
# unpack it (rpm2cpio | cpio -id) is enough, no root needed.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
dir="$root/target/e2e-tmp/kwin"
cmd="${1:-start}"

stop() {
  for f in rimba kwin child portal bus; do
    [ -f "$dir/$f.pid" ] || continue
    p=$(cat "$dir/$f.pid")
    [ "$f" = rimba ] && kill -- -"$p" 2>/dev/null
    kill "$p" 2>/dev/null
    rm -f "$dir/$f.pid"
  done
}

if [ "$cmd" = stop ]; then stop; rm -f "$dir/env"; exit 0; fi

mkdir -p "$dir"/{cfg,data,cache,state,rt}
chmod 700 "$dir/rt"
# The bus.
cat > "$dir/bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:path=$dir/bus</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
EOF
rm -f "$dir/bus"
daemon="${DBUS_DAEMON:-dbus-daemon}"
setsid $daemon --config-file="$dir/bus.conf" --nofork --print-pid > "$dir/bus.pid" 2> "$dir/bus.log" < /dev/null &
for _ in $(seq 50); do [ -S "$dir/bus" ] && break; sleep 0.1; done
[ -S "$dir/bus" ] || { echo "no private bus (set DBUS_DAEMON)" >&2; exit 1; }
export DBUS_SESSION_BUS_ADDRESS="unix:path=$dir/bus"
# KWin's settings: XWayland's XTEST input (xdotool) without the "Remote Control" prompt, scale 1
# like the user's.
cat > "$dir/cfg/kwinrc" <<EOF
[Xwayland]
Scale=1
XwaylandEisNoPrompt=true
EOF
# A dark desktop, as the user's Plasma tells applications through the portal.
setsid python3 -I "$here/portal.py" ${PORTAL:-dark} > "$dir/portal.log" 2>&1 < /dev/null &
echo $! > "$dir/portal.pid"
cat > "$dir/child.sh" <<EOF
#!/bin/bash
echo \$\$ > "$dir/child.pid"
env | grep -E "^DISPLAY=" > "$dir/env"
# KWin starts it with the XWayland display set; it waits until stop ends it.
exec sleep 86400
EOF
chmod +x "$dir/child.sh"
rm -f "$dir/env"
(
  export XDG_CONFIG_HOME="$dir/cfg" XDG_DATA_HOME="$dir/data" XDG_CACHE_HOME="$dir/cache" \
    XDG_STATE_HOME="$dir/state" XDG_RUNTIME_DIR="$dir/rt" KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 \
    QT_LOGGING_RULES="kwin_scripting=true" QT_FORCE_STDERR_LOGGING=1
  unset WAYLAND_DISPLAY DISPLAY XAUTHORITY SESSION_MANAGER
  setsid kwin_wayland --virtual --xwayland --no-lockscreen --socket "rimba-kwin-$$" \
    --width "${KWIN_W:-1680}" --height "${KWIN_H:-1050}" "$dir/child.sh" > "$dir/kwin.log" 2>&1 < /dev/null &
  echo $! > "$dir/kwin.pid"
)
for _ in $(seq 100); do [ -s "$dir/env" ] && break; sleep 0.1; done
[ -s "$dir/env" ] || { echo "KWin did not start (see $dir/kwin.log)" >&2; stop; exit 1; }
sleep 1
cat "$dir/env"
