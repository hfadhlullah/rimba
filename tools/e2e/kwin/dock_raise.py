#!/usr/bin/python3
"""Kaizen run 2026-12-03-dock-raise, on the private headless KWin with XWayland (kwin.sh): another
application is in front, and Rimba is activated the way a taskbar or dock does it (KWin activates
the window). Rimba must come to the front. Run on the host from the repository root, after
`just build`:

    DBUS_DAEMON=... python3 -I tools/e2e/kwin/dock_raise.py [bundle dir] [screenshot dir]

  D1 activating Rimba while another application covers it puts Rimba's window above that
     application in KWin's stacking order, and Rimba's page shows where the other window was
  D2 the same with Rimba maximised
  D3 the same with a playing video in the shown tab (the tooltip in the report showed media controls)
  D4 the same after Rimba was minimised and restored from the taskbar
  D5 after each activation, the X focus is in one of Rimba's windows (keys go to Rimba)
  D6 activating the other application again puts it above Rimba (no Rimba window stays on top)
  D7 (run 2026-12-11-downloads-dock) clicking Rimba in the dock, the way Plasma's task manager does
     it (active: minimise; otherwise: unminimise and activate), flips Rimba's minimised state on
     every one of 20 clicks, and the state still holds 1.5 s later, in four states: plain, with the
     sidebar revealed, with a playing video, and right after a toast"""
import json, os, subprocess, sys, threading, time, http.server, socketserver
import dbus
from dbus.mainloop.glib import DBusGMainLoop
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness
harness.enter_slice()

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '../../..'))
BUNDLE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'target/bundle')
SHOTS = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else os.path.join(harness.KWIN_ROOT, 'dock-raise-shots')
os.makedirs(SHOTS, exist_ok=True)
CDP, PORT = '9347', 8183
PAGE = (255, 0, 255)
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
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
shot_if = dbus.Interface(bus.get_object('org.kde.KWin', '/org/kde/KWin/ScreenShot2'), 'org.kde.KWin.ScreenShot2')
TB = ['toolbox', 'run', '-c', 'rimba-dev', 'env', '-u', 'WAYLAND_DISPLAY', f'DISPLAY={DISPLAY}', 'XAUTHORITY=',
      f'CDP_PORT={CDP}', f"DBUS_SESSION_BUS_ADDRESS=unix:path={DIR}/bus"]
SCOPE = harness.scope_cmd()


def shot(name):
    W, H, st, fmt, data = harness.capture(shot_if)
    im = Image.frombuffer('RGBA', (W, H), data, 'raw', 'RGBA' if fmt in (16, 17, 18) else 'BGRA', st, 1).convert('RGB')
    im.save(os.path.join(SHOTS, name + '.png'))
    return im


def kscript(body):
    f = os.path.join(DIR, 'dr-gate.js')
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
        if self.path.startswith('/v.webm'):
            self.send_response(404)
            self.end_headers()
            return
        name = self.path.split('name=')[-1][:1] if 'name=' in self.path else 'X'
        body = (f'<!doctype html><title>Page {name}</title><body style="margin:0;background:#ff00ff"><h1 style="margin:0 0 0 400px">Page {name}</h1>'
                '<canvas id="c" width="64" height="64" style="position:fixed;left:600px;top:400px"></canvas>'
                '<video id="v" muted loop playsinline style="position:fixed;left:700px;top:400px;width:64px;height:64px"></video>'
                '<script>const c=document.getElementById("c"),x=c.getContext("2d");let n=0;'
                'setInterval(()=>{x.fillStyle=n++%2?"#00ff00":"#00aa00";x.fillRect(0,0,64,64)},100);'
                'window.play=()=>{const v=document.getElementById("v");v.srcObject=c.captureStream(10);return v.play().then(()=>"playing",e=>String(e))};</script>')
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


def rimba_js():
    return ("function rimba(w) { return w && w.pid == %d && w.managed && w.normalWindow; }" % RIMBA_PID[0])


WIN = "RIMBA_FN var w = null; var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (rimba(s[i])) w = s[i];"
FG = "var f = null; var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (s[i].caption.indexOf('Foreign') == 0) f = s[i];"


def win_js():
    return WIN.replace('RIMBA_FN', rimba_js())


def order():
    """Indexes in KWin's stacking order of Rimba's window and the foreign one, which is active."""
    out = kscript(win_js() + FG + " var ri = -1, fi = -1; for (var i = 0; i < s.length; i++) { if (s[i] === w) ri = i; if (s[i] === f) fi = i; }"
                  " var a = workspace.activeWindow; result = [ri, fi, a === w ? 'rimba' : a === f ? 'foreign' : (a ? a.caption : 'none'), w ? w.minimized : '?'].join('|');")
    p = out.split('|')
    return (int(p[0]), int(p[1]), p[2], p[3]) if len(p) == 4 else (-1, -1, out, '?')


def x_focus_is_rimba():
    """The X input focus window belongs to Rimba's process (its top-level or a child of it)."""
    out = tb('python3', '-I', '-c',
             'from Xlib import display\n'
             'd = display.Display(); f = d.get_input_focus().focus\n'
             'pid = None\n'
             'w = f\n'
             'while w and pid is None:\n'
             '    try:\n'
             '        p = w.get_full_property(d.intern_atom("_NET_WM_PID"), 0)\n'
             '        pid = p.value[0] if p else None\n'
             '        t = w.query_tree(); w = t.parent if t.parent and t.parent.id != t.root.id else None\n'
             '    except Exception:\n'
             '        break\n'
             'print(f.id if hasattr(f, "id") else f, pid)\n')
    parts = out.split()
    return (len(parts) == 2 and parts[1] == str(RIMBA_PID[0])), out


def activate(which):
    kscript((win_js() if which == 'rimba' else FG) + f" workspace.activeWindow = {'w' if which == 'rimba' else 'f'}; result = 'ok';")
    time.sleep(1.2)


def round_(label, probe):
    activate('foreign')
    ri, fi, act, _ = order()
    im = shot(f'{label}-foreign')
    check(f'D6 {label}: the other application, activated, is above Rimba', fi > ri >= 0 and act == 'foreign' and near(im.getpixel(probe), FOREIGN),
          f'rimba {ri} foreign {fi} active {act} pixel {im.getpixel(probe)}')
    activate('rimba')
    ri, fi, act, _ = order()
    im = shot(f'{label}-rimba')
    check(f'D1 {label}: Rimba, activated, is above the other application and its page shows', ri > fi >= 0 and act == 'rimba' and near(im.getpixel(probe), PAGE),
          f'rimba {ri} foreign {fi} active {act} pixel {im.getpixel(probe)}')
    ok, out = x_focus_is_rimba()
    check(f'D5 {label}: the X focus is in a Rimba window', ok, out)


data = os.path.join(DIR, f'drdata-{int(time.time())}')
os.makedirs(data)
logf = os.path.join(SHOTS, 'dock-raise-rimba.log')
log = open(logf, 'w')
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
    time.sleep(2)
    kscript(win_js() + " w.frameGeometry = {x: 60, y: 60, width: 1000, height: 700}; result = 'ok';")
    foreign = subprocess.Popen(TB + [*SCOPE, 'python3', '-I', os.path.join(ROOT, 'tools/e2e/foreign.py'), '300', '200', '500', '400', '300'])
    time.sleep(2.5)
    kscript(FG + " f.frameGeometry = {x: 300, y: 200, width: f.frameGeometry.width, height: f.frameGeometry.height}; result = 'ok';")
    time.sleep(0.8)
    probe = (550, 450)  # inside the other window, inside Rimba's page

    round_('normal', probe)
    round_('normal-again', probe)

    kscript(win_js() + " w.setMaximize(true, true); result = 'm';")
    time.sleep(1.8)
    round_('maximised', probe)

    played = js('p.html', 'window.play()')
    time.sleep(1.5)
    print(f'video: {played}', flush=True)
    round_('playing', probe)

    kscript(win_js() + " w.minimized = true; result = 'min';")
    time.sleep(1.2)
    activate('foreign')
    kscript(win_js() + " w.minimized = false; workspace.activeWindow = w; result = 'restore';")
    time.sleep(1.2)
    ri, fi, act, mn = order()
    im = shot('restored')
    check('D4 restored from minimised: Rimba is above the other application and its page shows', ri > fi >= 0 and act == 'rimba' and near(im.getpixel(probe), PAGE),
          f'rimba {ri} foreign {fi} active {act} minimised {mn} pixel {im.getpixel(probe)}')
    round_('after-restore', probe)

    # D7: the dock's click, 20 times in a row, per state.
    TOGGLE = (" var a = workspace.activeWindow; var was = w.minimized;"
              " var act = a === w ? 'rimba' : (a ? a.caption + (a.pid == %d ? ' (rimba pid)' : '') : 'none');"
              " if (a === w) { w.minimized = true; } else { w.minimized = false; workspace.activeWindow = w; }"
              " result = [was, act].join('|');")
    kscript(win_js() + " w.setMaximize(false, false); result = 'n';")
    time.sleep(1.2)

    def dock_round(label, before=None):
        bad = []
        for n in range(20):
            if before:
                before()
            out = kscript(win_js() + TOGGLE % RIMBA_PID[0])
            was, act = (out.split('|', 1) + [''])[:2]
            time.sleep(0.4)
            now = kscript(win_js() + " result = String(w.minimized) + '|' + (workspace.activeWindow === w ? 'rimba' : (workspace.activeWindow ? workspace.activeWindow.caption : 'none'));")
            time.sleep(1.1)
            later = kscript(win_js() + " result = String(w.minimized) + '|' + (workspace.activeWindow === w ? 'rimba' : (workspace.activeWindow ? workspace.activeWindow.caption : 'none'));")
            want = 'false' if was == 'true' else 'true'
            print(f'  D7 {label} #{n + 1}: was minimised {was}, active {act} -> {now} -> {later}', flush=True)
            if now.split('|')[0] != want or later.split('|')[0] != want:
                bad.append(f'#{n + 1} was {was} active {act} -> {now} -> {later}')
        check(f'D7 {label}: 20 dock clicks each flip minimise/restore and the state holds', not bad, '; '.join(bad[:4]))
        # Leave Rimba shown and active for the next state.
        kscript(win_js() + " w.minimized = false; workspace.activeWindow = w; result = 'ok';")
        time.sleep(1.0)

    dock_round('plain')
    def reveal():
        bridge('sidebar.expand', ts='0')
    dock_round('sidebar', before=lambda: (kscript(win_js() + " result = String(w.minimized);") == 'false') and reveal())
    dock_round('video')  # the video from the "playing" round still plays
    def toast():
        bridge('drop.item', kind='text', data='dock toggle test')
    dock_round('toast', before=lambda: (kscript(win_js() + " result = String(w.minimized);") == 'false') and toast())
finally:
    if foreign:
        foreign.terminate()
    RUN.kill_rimba()
    log.close()
    srv.shutdown()
print('ALL PASS' if failed == 0 else f'{failed} FAILED', flush=True)
RUN.teardown()
sys.exit(1 if failed else 0)
