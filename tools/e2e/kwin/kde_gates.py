#!/usr/bin/python3
"""The tidy-panels checks on a nested headless KWin with XWayland (kwin.sh): Rimba as it runs on a
Plasma Wayland desktop. Run on the host from the repository root, after `just build`:

    DBUS_DAEMON=... python3 -I tools/e2e/kwin/kde_gates.py [bundle dir] [screenshot dir]

The bundle defaults to target/bundle. Prints PASS/FAIL lines like the other checks and saves the
screenshots it judged by. Rimba runs in the rimba-dev toolbox with its own data folder, on the
nested XWayland display, talking to the private bus; xdotool's input goes through XWayland's XTEST
into KWin (no prompt: kwin.sh allows it)."""
import json, os, subprocess, sys, threading, time, http.server, socketserver
import dbus
from PIL import Image

# One memory limit for the whole run (this script, the private KWin, its bus and portal, Rimba),
# a KWin of the run's own, teardown on every way out: harness.py.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness
harness.enter_slice()

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '../../..'))
BUNDLE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'target/bundle')
SHOTS = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else os.path.join(harness.KWIN_ROOT, 'shots')
os.makedirs(SHOTS, exist_ok=True)
CDP = '9341'
PORT = 8177
LIGHT, DARK, PAGE = (231, 240, 226), (33, 54, 37), (255, 0, 255)
failed = 0


def check(name, ok, detail=''):
    global failed
    failed += 0 if ok else 1
    print(f"{'PASS' if ok else 'FAIL'} {name}{' — ' + detail if detail else ''}", flush=True)


# ---- the nested KWin, this run's own
RUN = harness.Run()
DIR = RUN.dir
DISPLAY = RUN.display
bus = dbus.SessionBus()
shot_if = dbus.Interface(bus.get_object('org.kde.KWin', '/org/kde/KWin/ScreenShot2'), 'org.kde.KWin.ScreenShot2')


def shot(name=None):
    W, H, st, fmt, data = harness.capture(shot_if)
    im = Image.frombuffer('RGBA', (W, H), data, 'raw', 'RGBA' if fmt in (16, 17, 18) else 'BGRA', st, 1).convert('RGB')
    if name:
        im.save(os.path.join(SHOTS, name + '.png'))
    return im


def kscript(body=None):
    args = []
    if body:
        f = os.path.join(DIR, 'gate.js')
        open(f, 'w').write(body)
        args = [f]
    return subprocess.run(['python3', '-I', os.path.join(HERE, 'kscript.py')] + args, capture_output=True, text=True).stdout.strip()


def drawn(im, f):
    """How many pixels of the sidebar's top (nav row, address pill) are not the surface colour:
    a sidebar that is there and drawn has its controls there."""
    x0, y0 = f[0] + 16, f[1] + 16
    return sum(1 for x in range(x0, x0 + sw(f[2]) - 16, 2) for y in range(y0, y0 + 110, 2) if not near(im.getpixel((x, y)), LIGHT, 6))


TB = ['toolbox', 'run', '-c', 'rimba-dev', 'env', '-u', 'WAYLAND_DISPLAY', f'DISPLAY={DISPLAY}', 'XAUTHORITY=',
      f'CDP_PORT={CDP}', f"DBUS_SESSION_BUS_ADDRESS=unix:path={DIR}/bus"]
# Rimba runs in the toolbox, outside this script's scope (podman puts it in the container's
# cgroup): a scope of its own there, in the run's slice, under the run's one limit.
SCOPE = harness.scope_cmd()


def tb(*cmd, text=True):
    return subprocess.run(TB + list(cmd), capture_output=True, text=text).stdout.strip()


def xdo(*args):
    tb('xdotool', *map(str, args))


def js(url_part, expr):
    out = tb('node', os.path.join(HERE, 'cdp.mjs'), 'eval', url_part, expr)
    return json.loads(out.splitlines()[-1]) if out else None


def bridge(cmd, **params):
    tb('node', os.path.join(HERE, 'cdp.mjs'), 'bridge', cmd, json.dumps(params))


# Rimba's window. Since phase 10 its title is "Settings" while Settings is open (it was always the
# page's), and it has the window manager's frame: the checks measure inside it (the client area).
RIMBA_TITLE = "(s[i].caption.indexOf('Page ') == 0 || s[i].caption.indexOf('Settings') == 0 || s[i].caption.indexOf('Box ') == 0)"
WIN = "var w = null; var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (" + RIMBA_TITLE + " && !s[i].minimized && !s[i].hidden) w = s[i];"


def frame():
    out = kscript(WIN + " result = w ? [w.clientGeometry.x, w.clientGeometry.y, w.clientGeometry.width, w.clientGeometry.height].map(Math.round).join(' ') : '';")
    return tuple(map(int, out.split())) if out and out != 'NO RESULT' else None


def sw(w):
    return min(320, max(240, w // 5))


def near(a, b, d=3):
    return all(abs(x - y) <= d for x, y in zip(a, b))


# ---- pages, served from the host (the toolbox shares its network)
PAGES = {
    'a': ('Page A', '#ff00ff'), 'b': ('Page B', '#ff00ff'), 'c': ('Page C', '#00ff00'),
}


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        k = self.path.strip('/').split('.')[0]
        title, bg = PAGES.get(k, ('Page X', '#ff00ff'))
        body = f'<!doctype html><title>{title}</title><style>body{{margin:0;background:{bg};color:#fff;font:20px sans-serif}}</style><h1 style="margin:0 0 0 400px">{title}</h1>'
        self.send_response(200)
        self.send_header('content-type', 'text/html')
        self.end_headers()
        self.wfile.write(body.encode())

    def log_message(self, *a):
        pass


socketserver.TCPServer.allow_reuse_address = True
srv = socketserver.TCPServer(('127.0.0.1', PORT), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()

# ---- Rimba
data = os.path.join(DIR, f'rdata-{int(time.time())}')
os.makedirs(data)
# The log outlives the run's folder (removed at the end unless E2E_KEEP=1).
log = open(os.path.join(SHOTS, 'rimba.log'), 'w')
PIDFILE = RUN.rimba_pidfile
# Its own session inside the toolbox (the PID space is the host's): stopped by its group id.
rimba = subprocess.Popen(TB + [f'XDG_DATA_HOME={data}', 'RIMBA_DEBUG=1', *SCOPE, 'setsid', '-w', 'bash', '-c',
                               f'echo $$ > {PIDFILE}; cd {BUNDLE} && exec ./rimba --ozone-platform=x11 --remote-debugging-port={CDP} http://localhost:{PORT}/a.html'],
                         stdout=log, stderr=log)
try:
    for _ in range(60):
        try:
            if js('#sidebar', '1') == 1:
                break
        except Exception:
            pass
        time.sleep(0.5)
    time.sleep(1.5)
    bridge('settings.set', key='theme', value='light')
    bridge('tab.open', url=f'http://localhost:{PORT}/b.html')
    time.sleep(1)
    bridge('tab.open', url=f'http://localhost:{PORT}/c.html')
    time.sleep(1.5)
    bridge('tab.activate', id=str(js('#sidebar', "+document.querySelector('[data-tab]').dataset.tab")))
    time.sleep(1.5)
    kscript(WIN + " w.frameGeometry = {x: 200, y: 125, width: 1280, height: 800}; result = 'placed';")
    time.sleep(1)
    xdo('mousemove', 900, 600, 'click', 1)
    bridge('sidebar.pin', on='1')
    time.sleep(1.5)

    def margins(f):
        x, y, w, h = f
        s = sw(w)
        return [(x + 3, y + h // 2), (x + 8 + s + 4, y + h // 2), (x + w - 4, y + h // 2), (x + w // 2, y + 3), (x + w // 2, y + h - 4)]

    # ===== 1: the margins around the page card, light and dark (the portal says the desktop is
    # dark, as Plasma's does). CEF puts the theme's own window colour (#1f1f1f on a dark desktop)
    # back when a new tab's page joins its window: tabs opened after the theme is set, then shown.
    for theme, want in (('light', LIGHT), ('dark', DARK)):
        bridge('settings.set', key='theme', value=theme)
        time.sleep(1.2)
        before = js('#sidebar', "Array.from(document.querySelectorAll('[data-tab]')).map(e => +e.dataset.tab)")
        for k in ('a', 'b'):
            bridge('tab.open', url=f'http://localhost:{PORT}/{k}.html?{theme}')
            time.sleep(1.2)
        fresh = [t for t in js('#sidebar', "Array.from(document.querySelectorAll('[data-tab]')).map(e => +e.dataset.tab)") if t not in before]
        for t in fresh + before[:1]:
            bridge('tab.activate', id=str(t))
            time.sleep(1.2)
            f = frame()
            im = shot(f'k1-{theme}-tab{t}')
            got = [im.getpixel(p) for p in margins(f)]
            check(f'K1 {theme}, tab {t}{" (new)" if t in fresh else ""}: the margins around the card are the surface colour', all(near(g, want) for g in got), str(got))
        for t in fresh:
            bridge('tab.close', id=str(t))
            time.sleep(0.6)
    tabs = js('#sidebar', "Array.from(document.querySelectorAll('[data-tab]')).map(e => +e.dataset.tab)")
    bridge('settings.set', key='theme', value='light')
    time.sleep(1)

    # ===== 6: the sidebar never alone
    f = frame()
    spot = (f[0] + 8 + 20, f[1] + f[3] - 60)  # the sidebar's settings button row: sidebar, not page
    im = shot('k6-pinned')
    side_px = im.getpixel(spot)
    ref = drawn(im, f)
    check('K6 pinned: the sidebar is on screen beside its card, drawn', not near(side_px, (0, 0, 0)) and not near(side_px, PAGE) and ref > 300, f'{side_px} {ref} px of controls')
    kscript("if (workspace.desktops.length < 2) workspace.createDesktop(1, 'two'); workspace.currentDesktop = workspace.desktops[1]; result = 'two';")
    time.sleep(1.5)
    im = shot('k6-other-desktop')
    check('K6 on another virtual desktop nothing of Rimba is on screen (no sidebar alone)', near(im.getpixel(spot), (0, 0, 0)) and near(im.getpixel((f[0] + 600, f[1] + 400)), (0, 0, 0)), str(im.getpixel(spot)))
    kscript("workspace.currentDesktop = workspace.desktops[0]; result = 'one';")
    time.sleep(1.5)
    check('K6 back on its desktop the sidebar is there again', near(shot().getpixel(spot), side_px))
    kscript(WIN + " w.minimized = true; result = 'min';")
    time.sleep(1.2)
    im = shot('k6-minimised')
    check('K6 minimised: no sidebar on screen', near(im.getpixel(spot), (0, 0, 0)), str(im.getpixel(spot)))
    kscript("var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (" + RIMBA_TITLE + " && s[i].minimized) { s[i].minimized = false; workspace.activeWindow = s[i]; } result = 'restored';")
    time.sleep(1.5)
    check('K6 restored: the sidebar is back', near(shot().getpixel(spot), side_px))
    for what, js_set in (('moved', '{x: 120, y: 60, width: 1280, height: 800}'), ('resized', '{x: 120, y: 60, width: 1050, height: 680}')):
        kscript(WIN + f" w.frameGeometry = {js_set}; result = 'ok';")
        time.sleep(1.5)
        f2 = frame()
        im = shot(f'k6-{what}')
        s2 = (f2[0] + 8 + 20, f2[1] + f2[3] - 60)
        n = drawn(im, f2)
        check(f'K6 {what}: the sidebar is in the window at its new place, drawn (not blank, not the page)', near(im.getpixel(s2), side_px) and n > ref // 2, f'{im.getpixel(s2)} {n} px of controls')
    kscript(WIN + " w.setMaximize(true, true); result = 'max';")
    time.sleep(1.8)
    f3 = frame()
    im = shot('k6-maximised')
    n = drawn(im, f3)
    check('K6 maximised: the sidebar is in the window, drawn', near(im.getpixel((f3[0] + 28, f3[1] + f3[3] - 60)), side_px) and n > ref // 2, f'{f3} {n} px of controls')
    kscript(WIN + " w.setMaximize(false, false); result = 'unmax';")
    time.sleep(1.5)
    kscript(WIN + " w.frameGeometry = {x: 200, y: 125, width: 1280, height: 800}; result = 'placed';")
    time.sleep(1.2)
    # switches: no frame with the sidebar and no window next to it
    alone = 0
    for t in tabs + tabs:
        bridge('tab.activate', id=str(t))
        for _ in range(3):
            im = shot()
            if not near(im.getpixel(spot), (0, 0, 0)) and near(im.getpixel((f[0] + 700, f[1] + 400)), (0, 0, 0)):
                alone += 1
    check('K6 six tab switches, frames taken during each: the sidebar is never on screen without its window', alone == 0, f'{alone} frames')

    # ===== 4: Settings like a tab
    xdo('key', 'ctrl+comma')
    time.sleep(1.8)
    f = frame()
    tops = kscript()
    im = shot('k4-settings-pinned')
    card = (f[0] + 8 + sw(f[2]) + 8, f[1] + 8)
    # Phase 10: the one window's title is "Settings" while Settings is open; Settings' own panel
    # window is "Rimba Settings", and that must not be a window KWin manages.
    check('K4 Settings is not a window of its own (KWin manages only the tab window)', 'Rimba Settings' not in tops and len([l for l in tops.splitlines() if ' M ' in l and 'Page ' not in l and 'Settings' not in l]) == 0, tops.replace('\n', ' | '))
    check('K4 pinned: Settings is drawn exactly in the page card (its top left is Settings, the margin beside it the surface colour)', not near(im.getpixel((card[0] + 30, card[1] + 30)), PAGE) and near(im.getpixel((card[0] - 4, card[1] + 300)), LIGHT), f'{im.getpixel((card[0] + 30, card[1] + 30))}')
    bridge('sidebar.pin', on='0')
    time.sleep(1.5)
    im = shot('k4-settings-unpinned')
    check('K4 unpinned: Settings fills the tab window edge to edge, nothing of the page shows', not near(im.getpixel((f[0] + 30, f[1] + 300)), PAGE) and not near(im.getpixel((f[0] + f[2] - 30, f[1] + f[3] - 30)), PAGE))
    xdo('mousemove', f[0] + 400, f[1] + 400, 'sleep', 0.3, 'mousemove', f[0] + 60, f[1] + 400, 'sleep', 0.1, 'mousemove', f[0] + 3, f[1] + 400)
    time.sleep(1.2)
    im = shot('k4-settings-unpinned-sidebar')
    check('K4 unpinned: the sidebar floats over Settings on edge hover', near(im.getpixel(spot), side_px), str(im.getpixel(spot)))
    xdo('key', 'ctrl+comma')
    bridge('sidebar.pin', on='1')
    time.sleep(1.5)

    # ===== 5: the dragged tab, real input: a press on a tab row, small steps over the sidebar's edge.
    # One xdotool process holds the button for the whole drag: XWayland hands XTEST to KWin as an
    # emulated input device, which lets go of the button when that client goes away.
    f = frame()
    rows = js('#sidebar', "Array.from(document.querySelectorAll('[data-tab]')).map(el => { const r = el.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })")
    edge = f[0] + 8 + sw(f[2])
    x0, y0 = int(f[0] + 8 + 40), int(f[1] + 8 + rows[1][1])
    xm = edge - 14 - 120
    steps = ' '.join(f'mousemove {x} {y0} sleep 0.03' for x in range(x0 + 4, x0 + 17, 4))
    steps2 = ' '.join(f'mousemove {x} {y0} sleep 0.02' for x in range(x0 + 20, xm + 1, 6))
    hold = subprocess.Popen(TB + ['xdotool', 'mousemove', str(x0), str(y0), 'sleep', '0.3', 'mousedown', '1', 'sleep', '0.2']
                            + steps.split() + ['sleep', '2.5'] + steps2.split() + ['mousemove', str(xm), str(y0), 'sleep', '3.5', 'key', 'Escape', 'mouseup', '1'])
    time.sleep(2.6)  # toolbox start, the press, the first steps (16 px, still in the sidebar)
    early = kscript()
    check("K5 a few px into the drag, still in the sidebar, the chip is its own window above all (KWin's top layer)", early.strip().splitlines()[-1].split()[5] == 'L9' and ' U ' in early.strip().splitlines()[-1], early.strip().splitlines()[-1])
    time.sleep(3.0)
    im = shot('k5-chip-mid-drag')
    cy = y0 + 12 + 20
    left, right, side = im.getpixel((edge - 30, cy)), im.getpixel((edge + 30, cy)), im.getpixel((f[0] + 14, cy))
    check("K5 mid-drag the chip is whole across the sidebar's edge: the same chip colour on both sides, not the sidebar, not the page", near(left, right, 4) and not near(left, side) and not near(right, PAGE, 40), f'{left} {right} sidebar {side}')
    hold.wait()
    time.sleep(1)
    check('K5 put back (Esc): the chip is gone', ' 352 152 L9 ' not in kscript())

    # ===== 2: the command bar: opaque, and no glitch while typing
    bridge('tab.activate', id=str(tabs[0]))
    time.sleep(1.2)
    xdo('mousemove', 1000, 600, 'click', 1, 'sleep', 0.3, 'key', 'ctrl+l')
    time.sleep(1.2)
    f = frame()
    cardx, cardw = f[0] + 8 + sw(f[2]) + 8, f[2] - (8 + sw(f[2]) + 8) - 8
    bw = min(640, cardw - 48)
    bx, by = cardx + (cardw - bw) // 2, f[1] + 8 + (f[3] - 16) * 14 // 100
    bar_over_magenta = shot('k2-bar-over-magenta').getpixel((bx + bw - 120, by + 26))
    typer = subprocess.Popen(TB + ['bash', '-c', 'xdotool type --delay 90 "page b page c page a"; sleep 0.3; for i in $(seq 20); do xdotool key BackSpace; sleep 0.09; done'])
    frames, bad, heights, why = 0, 0, set(), []
    xs = range(bx + 24, bx + bw - 24, 37)
    magenta = lambda p: p[0] > 230 and p[1] < 40 and p[2] > 230
    t_type = time.time()
    # Bounded: a typer that hangs must not keep the loop (and its screenshots) going.
    while typer.poll() is None and time.time() - t_type < 30 and frames < 600:
        im = shot()
        frames += 1
        end = next((y for y in range(by + 4, by + 600) if all(magenta(im.getpixel((x, y))) for x in xs)), None)
        heights.add(end)
        err = None
        for y in range(by + 4, (end or by + 600) - 4, 2):
            row = [im.getpixel((x, y)) for x in xs]
            if any(magenta(p) for p in row):
                err = f'page inside the bar at y={y}'
                break
            if any(p == (0, 0, 0) for p in row):
                err = f'black inside the bar at y={y}'
                break
        if end and not err:
            for y in range(end, min(end + 150, f[1] + f[3] - 12), 3):
                if not all(magenta(im.getpixel((x, y))) for x in xs):
                    err = f'bar below its end at y={y}'
                    break
        if err:
            bad += 1
            if len(why) < 3:
                why.append(err)
                im.save(os.path.join(SHOTS, f'k2-bad-{frames}.png'))
    check('K2 typing 20 characters and deleting them: frames were taken and the bar changed height', frames > 30 and len(heights) >= 2, f'{frames} frames, ends {sorted(h for h in heights if h)}')
    check('K2 no frame shows the page inside the bar, a hole in it, or a part of it below its end', bad == 0, f'{bad} bad: {why}')
    xdo('key', 'Escape')
    bridge('tab.activate', id=str(tabs[2]))
    time.sleep(1.5)
    xdo('mousemove', 1000, 600, 'click', 1, 'sleep', 0.3, 'key', 'ctrl+l')
    time.sleep(1.2)
    bar_over_green = shot('k2-bar-over-green').getpixel((bx + bw - 120, by + 26))
    check('K2 opaque: the bar is the same colour over a magenta page and over a green one', near(bar_over_magenta, bar_over_green, 1), f'{bar_over_magenta} {bar_over_green}')
    # A click on the page closes the bar (the keyboard goes back to the page's window).
    xdo('mousemove', bx + bw // 2, f[1] + f[3] - 60, 'click', 1)
    time.sleep(1.2)
    im = shot('k2-after-click')
    check('K2 a click on the page closes the bar', near(im.getpixel((bx + bw - 120, by + 26)), (0, 255, 0), 8), str(im.getpixel((bx + bw - 120, by + 26))))
finally:
    srv.shutdown()
    RUN.teardown()
print(f'{"ALL PASS" if failed == 0 else str(failed) + " FAILED"}', flush=True)
sys.exit(1 if failed else 0)
