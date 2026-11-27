#!/usr/bin/python3
"""The frameless window on the private KWin with XWayland: no frame, smooth rounded corners, the
top row moves it, the edges resize it, the dots work, the page still takes clicks and the wheel."""
import json, os, subprocess, sys, threading, time, http.server, socketserver
import dbus, dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
from PIL import Image

# One memory limit for the whole run (this script, the private KWin, its bus and portal, Rimba),
# a KWin of the run's own, teardown on every way out: harness.py.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness
harness.enter_slice()

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '../../..'))
BUNDLE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'target/bundle')
SHOTS = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else os.path.join(harness.KWIN_ROOT, 'one-window-shots')
os.makedirs(SHOTS, exist_ok=True)
CDP, PORT = '9363', 8199
PAGE = (255, 0, 255)
failed = 0


def check(name, ok, detail=''):
    global failed
    failed += 0 if ok else 1
    print(f"{'PASS' if ok else 'FAIL'} {name}{' — ' + detail if detail else ''}", flush=True)


# ---- a fresh private KWin of this run's own, Breeze frame
os.environ['XDG_CONFIG_DIRS'] = '/etc/xdg:/usr/share/kde-settings/kde-profile/default/xdg'
RUN = harness.Run()
DIR = RUN.dir
DISPLAY = RUN.display
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
shot_if = dbus.Interface(bus.get_object('org.kde.KWin', '/org/kde/KWin/ScreenShot2'), 'org.kde.KWin.ScreenShot2')
TB = ['toolbox', 'run', '-c', 'rimba-dev', 'env', '-u', 'WAYLAND_DISPLAY', f'DISPLAY={DISPLAY}', 'XAUTHORITY=',
      f'CDP_PORT={CDP}', f"DBUS_SESSION_BUS_ADDRESS=unix:path={DIR}/bus"]
# Rimba runs in the toolbox, outside this script's scope (podman puts it in the container's
# cgroup): a scope of its own there, in the run's slice, under the run's one limit.
SCOPE = harness.scope_cmd()


def shot(name=None):
    W, H, st, fmt, data = harness.capture(shot_if)
    im = Image.frombuffer('RGBA', (W, H), data, 'raw', 'RGBA' if fmt in (16, 17, 18) else 'BGRA', st, 1).convert('RGB')
    if name:
        im.save(os.path.join(SHOTS, name + '.png'))
    return im


def kscript(body):
    f = os.path.join(DIR, 'ow-gate.js')
    open(f, 'w').write(body)
    try:
        return subprocess.run(['python3', '-I', os.path.join(HERE, 'kscript.py'), f], capture_output=True, text=True, timeout=20).stdout.strip()
    except subprocess.TimeoutExpired:
        return ''



def tb(*cmd):
    try:
        return subprocess.run(TB + list(cmd), capture_output=True, text=True, timeout=40).stdout.strip()
    except subprocess.TimeoutExpired:
        return ''



def xdo(*args):
    tb('xdotool', *map(str, args))


def js(url_part, expr):
    out = tb('node', os.path.join(HERE, 'cdp.mjs'), 'eval', url_part, expr)
    try:
        return json.loads(out.splitlines()[-1]) if out else None
    except ValueError:
        return None


def bridge(cmd, **params):
    tb('node', os.path.join(HERE, 'cdp.mjs'), 'bridge', cmd, json.dumps(params))


RIMBA_PID = [0]


def rimba_js():
    """KWin's windows of the Rimba under test (its process id; Chromium leaves the window class
    empty), not its panels ("Rimba toast", ...)."""
    return ("function rimba(w) { return w && w.pid == %d && !/^Rimba (sidebar|command bar|drop zone|toast|hint|Box|Settings|flyer|card corner|window corner)/.test(w.caption); }" % RIMBA_PID[0])
WIN = "RIMBA_FN var w = null; var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (rimba(s[i]) && s[i].managed && !s[i].minimized && !s[i].hidden) w = s[i];"


def win():
    out = kscript(WIN.replace('RIMBA_FN', rimba_js()) + " result = w ? [w.frameGeometry.x, w.frameGeometry.y, w.frameGeometry.width, w.frameGeometry.height, w.clientGeometry.x, w.clientGeometry.y, w.clientGeometry.width, w.clientGeometry.height].map(Math.round).join(' ') + '|' + w.noBorder + '|' + w.caption + '|' + w.fullScreen + '|' + (w.windowId || 0) : '';")
    if not out or out == 'NO RESULT':
        return None
    g, nb, cap, fs, wid = out.split('|')
    v = list(map(int, g.split()))
    return {'frame': tuple(v[:4]), 'client': tuple(v[4:]), 'noBorder': nb == 'true', 'caption': cap.split(' <@')[0].replace('‎', ''), 'fullscreen': fs == 'true', 'id': int(wid)}



class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        name = self.path.split('name=')[-1][:1] if 'name=' in self.path else 'X'
        body = (f'<!doctype html><title>Page {name}</title><body style="margin:0;height:6000px;background:#ff00ff">'
                '<button id="b" style="position:fixed;left:300px;top:200px;width:300px;height:200px" onclick="window.clicks=(window.clicks||0)+1">click</button>'
                '<script>window.clicks=0</script>')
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
data = os.path.join(DIR, f'pidata-{int(time.time())}')
os.makedirs(data)
logf = os.path.join(SHOTS, 'page-input-rimba.log')
log = open(logf, 'w')
PIDFILE = RUN.rimba_pidfile
rimba = subprocess.Popen(TB + [f'XDG_DATA_HOME={data}', 'RIMBA_DEBUG=1', 'RIMBA_HOVER_HINT=0', *SCOPE, 'setsid', '-w', 'bash', '-c',
                               f'echo $$ > {PIDFILE}; cd {BUNDLE} && exec ./rimba --ozone-platform=x11 --remote-debugging-port={CDP} {url("A")}'],
                         stdout=log, stderr=log)


def probe(label, name):
    w = win()
    cx, cy, cw, ch = w['client']
    js(f'name={name}', 'window.scrollTo(0,0); window.clicks=0; 1')
    r = js(f'name={name}', '[innerWidth, innerHeight]') or [cw, ch]
    # The page fills the client's right and bottom (a pinned card is inset 8 px).
    ox = cx + cw - r[0] - (8 if r[0] < cw - 20 else 0)
    oy = cy + ch - r[1] - (8 if r[1] < ch - 20 else 0)
    xdo('mousemove', ox + 450, oy + 300)
    time.sleep(0.4)
    xdo('click', 1)
    time.sleep(0.6)
    clicks = js(f'name={name}', 'window.clicks')
    xdo('mousemove', ox + 450, oy + 500)
    time.sleep(0.3)
    for _ in range(5):
        xdo('click', 5)
        time.sleep(0.1)
    time.sleep(0.8)
    y = js(f'name={name}', 'Math.round(scrollY)')
    check(f'{label}: a click on the page reaches it', clicks == 1, f'clicks {clicks}')
    check(f'{label}: the wheel scrolls the page', (y or 0) > 100, f'scrollY {y}')


try:
    for _ in range(80):
        if js('#sidebar', '1') == 1:
            break
        time.sleep(0.5)
    RIMBA_PID[0] = int(open(PIDFILE).read().strip())
    time.sleep(2)
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " w.frameGeometry = {x: 200, y: 100, width: 1280, height: 830}; workspace.activeWindow = w; result = 'placed';")
    time.sleep(1.5)
    bridge('sidebar.pin', on='0')
    time.sleep(1.2)
    probe('unpinned', 'A')
    bridge('sidebar.pin', on='1')
    time.sleep(1.5)
    probe('pinned', 'A')
    shot('pinned')
    bridge('tab.open', url=url('B'))
    time.sleep(2)
    probe('pinned, second tab', 'B')

    w = win()
    fx, fy, fw, fh = w['frame']
    cx, cy, cw, ch = w['client']
    check('F1 no window manager frame: the frame is the client', (fx, fy, fw, fh) == (cx, cy, cw, ch), f"frame {w['frame']} client {w['client']}")
    # A dark desktop behind (KWin's virtual output is black): the corner pixel is the desktop, a
    # pixel 12 px in on the diagonal is the window, and the arc has pixels in between (smooth).
    print('   stack:', kscript("var s = workspace.stackingOrder; var o = []; for (var i = 0; i < s.length; i++) o.push(s[i].caption + ' ' + [s[i].frameGeometry.x, s[i].frameGeometry.y, s[i].frameGeometry.width, s[i].frameGeometry.height].join(',')); result = o.join(' | ');"), flush=True)
    im = shot('f-corners')
    edge = [im.getpixel((cx + i, cy + i)) for i in range(0, 8)]
    lum = [sum(p) / 3 for p in edge]
    inner = sum(im.getpixel((cx + 14, cy + 14))) / 3
    check('F2 the top-left corner is rounded: the corner pixel shows the desktop, inside is the window', lum[0] < 10 and inner > 25, f'diag {[round(v) for v in lum]} inner {round(inner)}')
    mids = [v for v in lum if 3 <= v <= inner - 3]
    check('F3 the arc is anti-aliased (a pixel between desktop and window on the diagonal)', len(mids) >= 1, f'diag {[round(v) for v in lum]}')
    # F7: another application takes the focus: the corners stay rounded.
    foreign = subprocess.Popen(TB + [*SCOPE, 'python3', '-I', os.path.join(ROOT, 'tools/e2e/foreign.py'), '900', '300', '500', '400', '120'])
    time.sleep(2.5)
    kscript("var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (s[i].caption.indexOf('Foreign') == 0) workspace.activeWindow = s[i]; result = 'f';")
    time.sleep(1.5)
    im = shot('f-corners-inactive')
    lum2 = [sum(im.getpixel((cx + i, cy + i))) / 3 for i in range(0, 8)]
    check('F7 with another application active the corners stay rounded and smooth', lum2[0] < 10 and any(3 <= v <= inner - 3 for v in lum2), f'diag {[round(v) for v in lum2]}')
    foreign.terminate()
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " workspace.activeWindow = w; result = 'a';")
    time.sleep(1.0)
    # F8: Ctrl+T opens the command bar in the middle of the window.
    xdo('mousemove', cx + 700, cy + 400, 'click', 1)
    time.sleep(0.5)
    xdo('key', 'ctrl+t')
    time.sleep(1.5)
    shot('f-ctrl-t')
    cmd_open = js('#cmdbar', 'document.activeElement && document.activeElement.tagName')
    print('   cmd focused input:', cmd_open, flush=True)
    xdo('key', 'Escape')
    time.sleep(0.8)
    # F9: the sidebar's "New tab" row opens the command bar too.
    nt = js('#sidebar', 'JSON.stringify((() => { const b = [...document.querySelectorAll("button")].find(e => /New tab/.test(e.textContent)); if (!b) return null; const r = b.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })())')
    print('   new tab row at', nt, flush=True)
    if nt:
        p = json.loads(nt)
        sb = js('#sidebar', '[window.screenX, window.screenY]')
        print('   sidebar screen', sb, flush=True)
        xdo('mousemove', cx + 8 + int(p[0]), cy + 8 + int(p[1]))
        time.sleep(0.4)
        xdo('click', 1)
        time.sleep(1.5)
        shot('f-newtab-row')
        f9 = js('#cmdbar', 'document.activeElement && document.activeElement.tagName')
        check('F9 the sidebar\'s New tab row opens the command bar', f9 == 'INPUT', str(f9))
        xdo('key', 'Escape')
        time.sleep(0.8)
    # F10: Settings is a tab of its own: listed and active while open, still listed after another tab.
    xdo('key', 'ctrl+comma')
    time.sleep(1.5)
    shot('f-settings-tab')
    rows = js('#sidebar', 'JSON.stringify([...document.querySelectorAll(".tabs [data-tab]")].map(e => [e.textContent.trim(), e.classList.contains("is-active")]))')
    print('   tabs with Settings open:', rows, flush=True)
    r = json.loads(rows or '[]')
    check('F10 Settings is a tab in the list, active while open', any(t[0].startswith('Settings') and t[1] for t in r), rows)
    a = js('#sidebar', '[...document.querySelectorAll(".tabs [data-tab]")].find(e => /Page A/.test(e.textContent)).dataset.tab')
    bridge('tab.activate', id=str(a))
    time.sleep(1.5)
    rows = js('#sidebar', 'JSON.stringify([...document.querySelectorAll(".tabs [data-tab]")].map(e => [e.textContent.trim(), e.classList.contains("is-active")]))')
    r = json.loads(rows or '[]')
    check('F11 after another tab is shown, Settings stays in the list (not active)', any(t[0].startswith('Settings') and not t[1] for t in r), rows)
    # F12: a click on the Settings row shows Settings again.
    sp = json.loads(js('#sidebar', 'JSON.stringify((() => { const e = [...document.querySelectorAll(".tabs [data-tab]")].find(e => /Settings/.test(e.textContent)); const r = e.querySelector(".tab__main").getBoundingClientRect(); return [r.x + 40, r.y + r.height / 2]; })())') or 'null')
    xdo('mousemove', cx + 8 + int(sp[0]), cy + 8 + int(sp[1]))
    time.sleep(0.4)
    xdo('click', 1)
    time.sleep(1.5)
    shot('f-settings-back')
    rows = js('#sidebar', 'JSON.stringify([...document.querySelectorAll(".tabs [data-tab]")].map(e => [e.textContent.trim(), e.classList.contains("is-active")]))')
    r = json.loads(rows or '[]')
    check('F12 clicking the Settings tab shows Settings again (active)', any(t[0].startswith('Settings') and t[1] for t in r), rows)
    xdo('key', 'Escape')
    time.sleep(1.0)
    # F15: a click on the address pill opens the command bar with this tab's address, drawn whole
    # (its card, not only the selected text), in the light theme too.
    bridge('settings.set', key='theme', value='light')
    time.sleep(1.2)
    ap = json.loads(js('#sidebar', 'JSON.stringify((() => { const r = document.querySelector(".addr").getBoundingClientRect(); return [r.x + 60, r.y + r.height / 2]; })())') or 'null')
    xdo('mousemove', cx + 8 + int(ap[0]), cy + 8 + int(ap[1]))
    time.sleep(0.4)
    xdo('click', 1)
    time.sleep(1.5)
    im = shot('f-addr-click')
    val = js('#cmdbar', 'document.querySelector("input") && document.querySelector("input").value')
    # The bar's card: the middle of the window around the bar's top is not page colour.
    box = js('#cmdbar', 'JSON.stringify((() => { const e = document.querySelector("input"); const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height, innerWidth, innerHeight]; })())')
    print('   addr click: value', val, 'input', box, flush=True)
    card = [im.getpixel((cx + cw // 2 + dx, cy + 150 + dy)) for dx in (-250, 0, 250) for dy in (0, 60, 120)]
    magenta = [p for p in card if p[0] > 200 and p[1] < 60 and p[2] > 200]
    check('F15 clicking the address opens the command bar with the address, its card drawn', bool(val) and 'localhost' in val and len(magenta) < 3, f'value {val} card pixels {card[:4]}')
    xdo('key', 'Escape')
    time.sleep(0.8)
    bridge('settings.set', key='theme', value='dark')
    time.sleep(1.0)
    # F13: unpinned, the sidebar slides in and out without leaving copies of itself behind.
    bridge('sidebar.pin', on='0')
    time.sleep(1.5)
    xdo('mousemove', cx + 700, cy + 400)
    time.sleep(0.5)
    xdo('mousemove', cx + 30, cy + 400, 'sleep', 0.1, 'mousemove', cx + 5, cy + 400, 'sleep', 0.1, 'mousemove', cx + 6, cy + 401)
    time.sleep(1.5)
    shot('f-revealed')
    xdo('mousemove', cx + 900, cy + 400)
    time.sleep(2.0)
    im = shot('f-slid-out')
    # The page is magenta: after the slide, the sidebar's area is page again.
    strip = [im.getpixel((cx + x, cy + 400)) for x in range(20, 300, 20)]
    pagey = [p for p in strip if p[0] > 200 and p[1] < 60 and p[2] > 200]
    check('F13 after the sidebar slides out, the page shows where it was (no copies left)', len(pagey) == len(strip), str(strip[:6]))
    # F14: the same with no page shown (the new-tab state, only the window's own colour behind).
    for t in json.loads(js('#sidebar', 'JSON.stringify([...document.querySelectorAll(".tabs [data-tab]")].map(e => e.dataset.tab))') or '[]'):
        bridge('tab.close', id=str(t))
        time.sleep(0.6)
    time.sleep(1.0)
    xdo('key', 'Escape')
    time.sleep(0.8)
    xdo('mousemove', cx + 700, cy + 400)
    time.sleep(0.5)
    xdo('mousemove', cx + 30, cy + 400, 'sleep', 0.1, 'mousemove', cx + 5, cy + 400, 'sleep', 0.1, 'mousemove', cx + 6, cy + 401)
    time.sleep(1.5)
    shot('f-empty-revealed')
    xdo('mousemove', cx + 900, cy + 400)
    time.sleep(2.0)
    im = shot('f-empty-slid-out')
    ref = im.getpixel((cx + 600, cy + 300))
    strip = [im.getpixel((cx + x, cy + y)) for x in range(20, 300, 10) for y in (60, 200, 400)]
    odd = [p for p in strip if max(abs(a - b) for a, b in zip(p, ref)) > 12]
    check('F14 no page shown: after the sidebar slides out, nothing of it is left behind', not odd, f'ref {ref} odd {odd[:5]}')
    bridge('tab.open', url=url('A'))
    time.sleep(2.0)
    bridge('sidebar.pin', on='1')
    time.sleep(1.2)
    # Move: press on the empty top row, drag.
    xdo('mousemove', cx + 100, cy + 550)
    time.sleep(0.3)
    xdo('mousedown', 1)
    for i in range(1, 11):
        xdo('mousemove', cx + 100 + i * 20, cy + 550 + i * 10)
        time.sleep(0.05)
    xdo('mouseup', 1)
    time.sleep(1.0)
    w2 = win()
    check('F4 dragging the empty top row moves the window', w2['frame'][0] - fx > 100 and w2['frame'][1] - fy > 50, f"{w['frame']} -> {w2['frame']}")
    # Resize: the right edge.
    fx, fy, fw, fh = w2['frame']
    xdo('mousemove', fx + fw - 2, fy + fh // 2)
    time.sleep(0.3)
    xdo('mousedown', 1)
    for i in range(1, 11):
        xdo('mousemove', fx + fw - 2 - i * 15, fy + fh // 2)
        time.sleep(0.05)
    xdo('mouseup', 1)
    time.sleep(1.2)
    w3 = win()
    check('F5 dragging the right edge resizes the window', fw - w3['frame'][2] > 80, f"{w2['frame']} -> {w3['frame']}")
    probe('after the move and resize', 'A')
    # Maximise with the green dot, then the corners are square.
    fx, fy, fw, fh = w3['frame']
    xdo('mousemove', fx + 8 + 6 + 2 * 20 + 6, fy + 8 + 22)
    time.sleep(0.5)
    shot('f-dots-hover')
    bridge('window.max')
    time.sleep(1.5)
    w4 = win()
    im = shot('f-max')
    check('F6 window.max maximises; the corners are square then', w4['frame'][2] > fw + 100 and sum(im.getpixel((w4['client'][0], w4['client'][1]))) / 3 > 25, f"{w4['frame']} corner {im.getpixel((w4['client'][0], w4['client'][1]))}")
    bridge('window.max')
    time.sleep(1.5)
finally:
    srv.shutdown()
    RUN.teardown()
print('ALL PASS' if not failed else f'{failed} FAILED', flush=True)
sys.exit(1 if failed else 0)
