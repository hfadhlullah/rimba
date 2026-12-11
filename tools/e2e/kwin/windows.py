#!/usr/bin/python3
"""Kaizen run 2026-12-11-tab-tearout-split, on the private headless KWin with XWayland (kwin.sh):
split view, several windows and tear-out as they behave under KDE's window manager, with real
xdotool drags. Run on the host from the repository root, after `just build`:

    python3 -I tools/e2e/kwin/windows.py [bundle dir] [screenshot dir]

  W1 (G-10) a tab dropped on the right half of the page splits it: both pages show, each in its
     half, and nothing of either shows outside Rimba's window
  W2 (G-18) a tab let go outside Rimba's window opens a second window there, managed by KWin, in
     the taskbar and the dock (not skip-taskbar), with only that tab
  W3 (G-19) another application activated over both windows shows whole: nothing of Rimba (a
     panel, a pane, a divider) is drawn over it
  W4 (G-19) activating each Rimba window in turn (as the dock does) raises it and gives it the
     sidebar; the other window shows none of the sidebar
  W5 (G-18) the second window's only tab dragged back onto the first window moves there, and the
     second window closes"""
import json, os, subprocess, sys, threading, time, http.server, socketserver
import dbus
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness
harness.enter_slice()

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '../../..'))
BUNDLE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'target/bundle')
SHOTS = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else os.path.join(harness.KWIN_ROOT, 'windows-shots')
os.makedirs(SHOTS, exist_ok=True)
CDP, PORT = '9349', 8185
COL = {'A': (255, 0, 255), 'B': (0, 200, 0), 'C': (0, 80, 255)}
FOREIGN = (0xCC, 0x33, 0x00)
failed = 0


def check(name, ok, detail=''):
    global failed
    failed += 0 if ok else 1
    print(f"{'PASS' if ok else 'FAIL'} {name}{' — ' + detail if detail else ''}", flush=True)


os.environ['XDG_CONFIG_DIRS'] = '/etc/xdg:/usr/share/kde-settings/kde-profile/default/xdg'
RUN = harness.Run()
DIR = RUN.dir
DISPLAY = RUN.display
bus = dbus.SessionBus()
shot_if = dbus.Interface(bus.get_object('org.kde.KWin', '/org/kde/KWin/ScreenShot2'), 'org.kde.KWin.ScreenShot2')
TB = ['toolbox', 'run', '-c', 'rimba-dev', 'env', '-u', 'WAYLAND_DISPLAY', f'DISPLAY={DISPLAY}', 'XAUTHORITY=',
      f'CDP_PORT={CDP}', f"DBUS_SESSION_BUS_ADDRESS=unix:path={DIR}/bus"]
SCOPE = harness.scope_cmd()


def shot(name=None):
    W, H, st, fmt, data = harness.capture(shot_if)
    im = Image.frombuffer('RGBA', (W, H), data, 'raw', 'RGBA' if fmt in (16, 17, 18) else 'BGRA', st, 1).convert('RGB')
    if name:
        im.save(os.path.join(SHOTS, name + '.png'))
    return im


def kscript(body):
    f = os.path.join(DIR, 'win-gate.js')
    open(f, 'w').write(body)
    try:
        return subprocess.run(['python3', '-I', os.path.join(HERE, 'kscript.py'), f], capture_output=True, text=True, timeout=20).stdout.strip()
    except subprocess.TimeoutExpired:
        return ''


def tb(*cmd):
    try:
        return subprocess.run(TB + list(cmd), capture_output=True, text=True, timeout=60).stdout.strip()
    except subprocess.TimeoutExpired:
        return ''


def js(url_part, expr):
    out = tb('node', os.path.join(HERE, 'cdp.mjs'), 'eval', url_part, expr)
    try:
        return json.loads(out.splitlines()[-1]) if out else None
    except ValueError:
        return None


def bridge(cmd, **params):
    tb('node', os.path.join(HERE, 'cdp.mjs'), 'bridge', cmd, json.dumps(params))


def near(a, b, d=40):
    return all(abs(x - y) <= d for x, y in zip(a, b))


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        name = self.path.split('name=')[-1][:1] if 'name=' in self.path else 'A'
        c = '#%02x%02x%02x' % COL.get(name, COL['A'])
        body = f'<!doctype html><title>Page {name}</title><body style="margin:0;background:{c}"><h1 style="margin:0 0 0 400px">Page {name}</h1>'
        self.send_response(200)
        self.send_header('content-type', 'text/html')
        self.end_headers()
        self.wfile.write(body.encode())

    def log_message(self, *a):
        pass


socketserver.TCPServer.allow_reuse_address = True
srv = socketserver.TCPServer(('127.0.0.1', PORT), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
url = lambda n: f'http://localhost:{PORT}/p.html?name={n}'
RIMBA_PID = [0]


def wins():
    """Rimba's managed normal windows, bottom to top: [(x, y, w, h, skipTaskbar, active)]."""
    out = kscript("var s = workspace.stackingOrder; var o = []; for (var i = 0; i < s.length; i++) { var w = s[i];"
                  f" if (w.pid == {RIMBA_PID[0]} && w.managed && w.normalWindow && !w.minimized) {{ var g = w.clientGeometry;"
                  " o.push([Math.round(g.x), Math.round(g.y), Math.round(g.width), Math.round(g.height), w.skipTaskbar ? 1 : 0, workspace.activeWindow === w ? 1 : 0].join(' ')); } }"
                  " result = o.join(';');")
    if not out or out == 'NO RESULT':
        return []
    return [tuple(map(int, l.split())) for l in out.split(';') if l.strip()]


def activate_at(x, y):
    """Activate the Rimba window whose client area holds x, y, as a dock does (KWin activates it)."""
    kscript("var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) { var w = s[i]; var g = w.clientGeometry;"
            f" if (w.pid == {RIMBA_PID[0]} && w.managed && w.normalWindow && {x} >= g.x && {x} < g.x + g.width && {y} >= g.y && {y} < g.y + g.height) workspace.activeWindow = w; }} result = 'ok';")
    time.sleep(1.5)


def names():
    return js('#sidebar', "Array.from(document.querySelectorAll('.tabs [data-tab]')).map(e => e.textContent.trim()).join('|')") or ''


def drag_tab(name, win, to):
    """Drag tab `name`'s row out of the sidebar of window `win` (its client rect) to `to`, a real
    xdotool drag in one run (one toolbox call keeps the steps' timing)."""
    r = js('#sidebar', "(() => { const e = Array.from(document.querySelectorAll('.tabs [data-tab]')).find(e => e.textContent.includes('Page %s'));"
                       " if (!e) return null; const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()" % name)
    if not r:
        return False
    sx, sy = win[0] + int(r[0]), win[1] + int(r[1])
    tx, ty = to
    steps = [f'xdotool mousemove {sx} {sy}', 'sleep 0.3', 'xdotool mousedown 1', 'sleep 0.2']
    steps += [f'xdotool mousemove {sx + i * 4} {sy + i * 3}; sleep 0.04' for i in range(1, 7)]
    steps += [f'xdotool mousemove {int(sx + 24 + (tx - sx - 24) * i / 20)} {int(sy + 18 + (ty - sy - 18) * i / 20)}; sleep 0.05' for i in range(1, 21)]
    steps += [f'xdotool mousemove {tx + 1} {ty}', 'sleep 0.2', f'xdotool mousemove {tx} {ty}', 'sleep 0.6', 'xdotool mouseup 1']
    tb('bash', '-c', '; '.join(steps))
    time.sleep(2.5)
    return True


data = os.path.join(DIR, f'wdata-{int(time.time())}')
os.makedirs(data)
log = open(os.path.join(SHOTS, 'windows-rimba.log'), 'w')
PIDFILE = RUN.rimba_pidfile
rimba = subprocess.Popen(TB + [f'XDG_DATA_HOME={data}', 'RIMBA_DEBUG=1', 'RIMBA_HOVER_HINT=0', *SCOPE, 'setsid', '-w', 'bash', '-c',
                               f'echo $$ > {PIDFILE}; cd {BUNDLE} && exec ./rimba --ozone-platform=x11 --remote-debugging-port={CDP} {url("A")}'],
                         stdout=log, stderr=log)
foreign = None
try:
    for _ in range(80):
        if js('#sidebar', '1') == 1:
            break
        time.sleep(0.5)
    RIMBA_PID[0] = int(open(PIDFILE).read().strip())
    time.sleep(1.5)
    bridge('settings.set', key='theme', value='light')
    bridge('tab.open', url=url('B'))
    time.sleep(1.2)
    bridge('tab.open', url=url('C'))
    time.sleep(1.2)
    bridge('tab.activate', id=str(js('#sidebar', "+document.querySelector('.tabs [data-tab]').dataset.tab")))
    time.sleep(1)
    bridge('sidebar.pin', on='1')
    kscript(f"var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (s[i].pid == {RIMBA_PID[0]} && s[i].managed && s[i].normalWindow)"
            " s[i].frameGeometry = {x: 40, y: 40, width: 1000, height: 700}; result = 'placed';")
    time.sleep(1.5)
    w0 = wins()[-1]
    x, y, w, h = w0[:4]

    # ---- W1 split: B on the right half
    drag_tab('B', w0, (x + w - 200, y + h // 3))
    im = shot('w1-split')
    left = im.getpixel((x + 400, y + h // 2))
    right = im.getpixel((x + w - 60, y + h // 2))
    outside = [im.getpixel((x + w + 6, y + h // 2)), im.getpixel((x + w - 60, y + h + 6))]
    check('W1 split on KDE: A on the left, B on the right', near(left, COL['A']) and near(right, COL['B']), f'{left} {right}')
    check('W1 nothing of a pane shows outside the window', not any(near(p, COL['A']) or near(p, COL['B']) for p in outside), str(outside))

    # ---- W2 tear C out to the right of the screen
    drag_tab('C', w0, (1400, 500))
    ws = wins()
    im = shot('w2-tearout')
    new = [v for v in ws if v[:4] != w0[:4]]
    check('W2 tear-out on KDE: a second window, managed by KWin', len(ws) == 2 and len(new) == 1, str(ws))
    if new:
        n = new[0]
        check('W2 the new window holds the drop point', n[0] <= 1400 < n[0] + n[2] and n[1] <= 500 < n[1] + n[3], str(n))
        check('W2 both windows are in the taskbar and dock (not skip-taskbar)', all(v[4] == 0 for v in ws), str(ws))
        # The page right of the sidebar, where the command bar would sit if it were open.
        spots = [(min(n[0] + n[2] - 60, 1670), n[1] + n[3] // 2), (min(n[0] + 640, 1670), n[1] + 160), (min(n[0] + 640, 1670), n[1] + 300)]
        px = [im.getpixel(p) for p in spots]
        check('W2 the new window shows C, and no command bar over it', all(near(p, COL['C']) for p in px), str(px))
        activate_at(n[0] + n[2] // 2, n[1] + n[3] // 2)
        got = names()
        check('W2 its sidebar lists only C', 'Page C' in got and 'Page A' not in got and 'Page B' not in got, got)

        # ---- W3 another application over both
        foreign = subprocess.Popen(TB + [*SCOPE, 'python3', '-I', os.path.join(ROOT, 'tools/e2e/foreign.py'), '600', '200', '800', '500', '300'])
        time.sleep(2.5)
        kscript("var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (s[i].caption.indexOf('Foreign') == 0) workspace.activeWindow = s[i]; result = 'ok';")
        time.sleep(1.5)
        im = shot('w3-foreign')
        bad = [(px, py) for px in range(605, 1395, 20) for py in range(240, 695, 20) if not near(im.getpixel((px, py)), FOREIGN, 12)]
        check('W3 another application over both windows shows whole (nothing of Rimba on it)', not bad, f'{len(bad)} points, first {bad[:3]}')
        foreign.terminate()
        foreign = None
        time.sleep(1)

        # ---- W4 each window activated in turn, as the dock does
        for label, tx, ty, want, other in (('first', x + w // 2, y + h // 2, 'A', n), ('second', n[0] + n[2] // 2, n[1] + n[3] // 2, 'C', w0)):
            activate_at(tx, ty)
            ws = wins()
            top = ws[-1] if ws else None
            got = names()
            im = shot(f'w4-{label}')
            check(f'W4 the {label} window, activated, is on top and its sidebar lists its tabs', top is not None and top[5] == 1 and f'Page {want}' in got
                  and top[0] <= tx < top[0] + top[2], f'{ws} {got}')
            side_x, side_y = other[0] + 120, other[1] + 140
            # The other window's sidebar area: no sidebar controls (the sidebar moved to the active one).
            # Only judged where that spot is not covered by the active window.
            if not (top[0] <= side_x < top[0] + top[2] and top[1] <= side_y < top[1] + top[3]):
                p = [im.getpixel((side_x + dx, side_y)) for dx in range(0, 120, 6)]
                flat = max(max(c) for c in p) - min(min(c) for c in p) < 24 or all(near(c, p[0], 8) for c in p)
                check(f'W4 the {label} window active: the other window shows no sidebar', flat, str(p[:4]))

        # ---- W5 C back onto the first window
        activate_at(n[0] + n[2] // 2, n[1] + n[3] // 2)
        drag_tab('C', n, (x + 500, y + 600))
        ws = wins()
        check('W5 the second window\'s last tab dragged onto the first: the second window closes', len(ws) == 1, str(ws))
        activate_at(x + 300, y + 300)
        got = names()
        check('W5 the first window lists C again', 'Page C' in got and 'Page A' in got, got)
        shot('w5-back')
finally:
    if foreign:
        foreign.terminate()
    RUN.kill_rimba()
    log.close()
    srv.shutdown()
print('ALL PASS' if failed == 0 else f'{failed} FAILED', flush=True)
RUN.teardown()
sys.exit(1 if failed else 0)
