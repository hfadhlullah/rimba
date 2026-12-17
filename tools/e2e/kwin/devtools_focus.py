#!/usr/bin/python3
"""DevTools and window focus on the private KWin with XWayland: opening DevTools (Ctrl+Shift+I) on a
page gives it the keyboard once; Rimba and DevTools do not take the activation from each other in
a loop (a loop of thousands froze Rimba on the desktop, 2026-12-17)."""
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
CDP, PORT = '9354', 8190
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
    return ("function rimba(w) { return w && w.pid == %d && !/^Rimba (sidebar|command bar|drop zone|toast|hint|Box|Settings|flyer|card corner)/.test(w.caption); }" % RIMBA_PID[0])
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
        body = '<!doctype html><title>Page A</title><body style="margin:0;background:#ff00ff"><h1>Inspect me</h1>'
        self.send_response(200)
        self.send_header('content-type', 'text/html')
        self.end_headers()
        self.wfile.write(body.encode())

    def log_message(self, *a):
        pass


socketserver.TCPServer.allow_reuse_address = True
srv = socketserver.TCPServer(('127.0.0.1', PORT), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
data = os.path.join(DIR, f'dtdata-{int(time.time())}')
os.makedirs(data)
logf = os.path.join(SHOTS, 'devtools-focus-rimba.log')
log = open(logf, 'w')
PIDFILE = RUN.rimba_pidfile
rimba = subprocess.Popen(TB + [f'XDG_DATA_HOME={data}', 'RIMBA_DEBUG=1', 'RIMBA_HOVER_HINT=0', *SCOPE, 'setsid', '-w', 'bash', '-c',
                               f'echo $$ > {PIDFILE}; cd {BUNDLE} && exec ./rimba --ozone-platform=x11 --remote-debugging-port={CDP} http://localhost:{PORT}/a.html'],
                         stdout=log, stderr=log)


def activations():
    return sum(1 for l in open(logf, errors='replace') if l.startswith('[window] CEF: window 0 activation'))


try:
    for _ in range(80):
        if js('#sidebar', '1') == 1:
            break
        time.sleep(0.5)
    RIMBA_PID[0] = int(open(PIDFILE).read().strip())
    time.sleep(2)
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " w.frameGeometry = {x: 200, y: 100, width: 1280, height: 830}; workspace.activeWindow = w; result = 'placed';")
    time.sleep(1.5)
    w = win()
    cx, cy, cw, ch = w['client']
    xdo('mousemove', cx + cw - 300, cy + ch // 2)
    xdo('click', 1)
    time.sleep(0.8)
    def open_devtools(how):
        before = activations()
        if how == 'keys':
            xdo('key', 'ctrl+shift+i')
        else:
            # Right-click the page, then a real click on the menu's Inspect (what the person did).
            xdo('mousemove', cx + cw - 300, cy + ch // 2)
            xdo('click', 3)
            time.sleep(1.2)
            r = None
            for _ in range(10):
                r = js('#menu', "(() => { const e = document.querySelector('[data-id=\"inspect\"]'); if (!e) return null; const b = e.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2, screenX, screenY]; })()")
                if r:
                    break
                time.sleep(0.3)
            if not r:
                check(f'{how}: the page menu shows Inspect', False)
                return
            # The item's own click handler (menu.pick), as a real click on it would run.
            js('#menu', "document.querySelector('[data-id=inspect]').click(), 1")
        time.sleep(10)
        n = activations() - before
        active = kscript("var a = workspace.activeWindow; result = a ? (a.pid + '|' + a.caption + '|' + a.width + 'x' + a.height) : 'none';")
        shot('devtools-' + how)
        print(f'   {how}: activation changes of the main window: {n}; KWin active: {active}', flush=True)
        check(f'{how}: opening DevTools does not start an activation loop', n <= 6, f'{n} activation changes in 10 s')
        check(f'{how}: DevTools is the active window', active.startswith(str(RIMBA_PID[0])) and 'Page A' not in active, active)
        # Close DevTools: back to the page.
        kscript("var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (s[i].pid == %d && s[i].caption.indexOf('Page A') < 0 && s[i].width == 800) s[i].closeWindow(); result = 'x';" % RIMBA_PID[0])
        time.sleep(2)
        kscript(WIN.replace('RIMBA_FN', rimba_js()) + " workspace.activeWindow = w; result = 'a';")
        time.sleep(1)

    open_devtools(sys.argv[3] if len(sys.argv) > 3 else 'menu')
finally:
    srv.shutdown()
    RUN.teardown()
print('ALL PASS' if not failed else f'{failed} FAILED', flush=True)
sys.exit(1 if failed else 0)
