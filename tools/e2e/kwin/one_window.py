#!/usr/bin/python3
"""Phase 10 (kaizen run 2026-11-27-one-window) on the private headless KWin with XWayland (kwin.sh):
Rimba is one decorated window that holds every tab. Run on the host from the repository root, after
`just build`:

    DBUS_DAEMON=... python3 -I tools/e2e/kwin/one_window.py [bundle dir] [screenshot dir]

Run it on the bundle of the commit before (frameless, a window per tab) to see the switch checks
(K10, K11) catch the window manager's animation there.
  K10 switches give KWin no window added, removed, shown, hidden or minimised for Rimba, and the X
      root no map or unmap of a top-level window
  K11 the sidebar does not move: screenshots taken through each switch (pinned, and unpinned with the
      sidebar held open) all have the same window geometry and the same sidebar top row and footer
  K12 the p95 of the `[timing] tab switch` lines is under 50 ms
  K13 Rimba's four outer corners are those of another application's window under the same frame,
      active and inactive, with the pointer outside, after a resize and after maximise then restore;
      the window has no X shape of its own
  K14 one managed, decorated Rimba window; its title is the shown page's, "Settings" while Settings
      is open, "Rimba" with no page
  K15 the edge reveal is inside the frame; pinned, the card is 8 px from the client edges and 8 px
      right of the sidebar; Settings sits at the card
  K16 a video's fullscreen covers the output with no frame; Esc gives the same geometry back

KWin reads XDG_CONFIG_DIRS: it is set to the system's only, so the frame is Breeze (the machine's
own look, e.g. an Aurorae theme in ~/.config/kdedefaults, is not in the private data folder)."""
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
CDP, PORT = '9343', 8179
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


def near(a, b, d=3):
    return all(abs(x - y) <= d for x, y in zip(a, b))


# KWin's Rimba window: the top-most one whose caption is a page's, "Settings" or "Rimba" (a window
# per tab on the old bundle, the one window now).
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


def managed():
    return [r for r in kscript(rimba_js() + " var s = workspace.stackingOrder; var o = []; for (var i = 0; i < s.length; i++) if (rimba(s[i]) && s[i].managed) o.push(s[i].caption); result = o.join('\\n');").splitlines() if r and r != 'NO RESULT']


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        name = self.path.split('name=')[-1][:1] if 'name=' in self.path else 'X'
        body = (f'<!doctype html><title>Page {name}</title><body style="margin:0;background:#ff00ff"><h1 style="margin:0 0 0 400px">Page {name}</h1>'
                '<button id="fs" style="position:fixed;left:600px;top:300px;width:200px;height:80px" onclick="document.getElementById(\'v\').requestFullscreen()">fullscreen</button>'
                '<video id="v" muted style="position:fixed;left:600px;top:400px;width:200px;height:100px;background:#00ff00"></video>')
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
fav_url = lambda n: f'http://f{n.lower()}.localhost:{PORT}/p.html?name={n}'

# A window watcher on the XWayland root: top-level map and unmap events.
XWATCH = r'''
import ctypes, ctypes.util, struct, sys, time
X = ctypes.CDLL(ctypes.util.find_library('X11'))
VP, UL, I = ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int
X.XOpenDisplay.restype = VP; X.XDefaultRootWindow.restype = UL; X.XDefaultRootWindow.argtypes = [VP]
X.XSelectInput.argtypes = [VP, UL, ctypes.c_long]; X.XPending.argtypes = [VP]; X.XNextEvent.argtypes = [VP, VP]
d = X.XOpenDisplay(None); root = X.XDefaultRootWindow(d); X.XSelectInput(d, root, 1 << 19)
print('ready', flush=True)
t0 = time.time()
while time.time() - t0 < float(sys.argv[1]):
    if not X.XPending(d): time.sleep(0.0005); continue
    buf = ctypes.create_string_buffer(192); X.XNextEvent(d, buf)
    t = struct.unpack_from('i', buf, 0)[0]
    if t in (18, 19):
        w, ov = struct.unpack_from('Li', buf, 40)
        print(('UNMAP' if t == 18 else 'MAP') + ' ' + hex(w), flush=True)
'''
KWATCH = """
function say(s) { callDBus('org.rimba.Watch', '/', 'org.rimba.Watch', 'Ev', s); }
function hook(w) {
  if (!rimba(w)) return;
  ['hiddenChanged', 'minimizedChanged', 'windowShown', 'windowHidden'].forEach(function (n) { try { w[n].connect(function () { say(n + ' ' + w.caption); }); } catch (e) {} });
}
workspace.windowList().forEach(hook);
workspace.windowAdded.connect(function (w) { if (rimba(w)) say('windowAdded ' + w.caption); hook(w); });
workspace.windowRemoved.connect(function (w) { if (rimba(w)) say('windowRemoved ' + w.caption); });
say('ready');
"""
events = []


class Watch(dbus.service.Object):
    @dbus.service.method('org.rimba.Watch', in_signature='s', out_signature='')
    def Ev(self, s):
        events.append(s)


wname = dbus.service.BusName('org.rimba.Watch', bus)
Watch(bus, '/')


def watched(run, secs):
    """KWin's and the X root's window events while `run()` runs (in a thread)."""
    events.clear()
    f = os.path.join(DIR, 'ow-watch.js')
    open(f, 'w').write(rimba_js() + KWATCH)
    sc = dbus.Interface(bus.get_object('org.kde.KWin', '/Scripting'), 'org.kde.kwin.Scripting')
    pname = 'rimbaow%d' % int(time.time() * 1000)
    sid = sc.loadScript(f, pname, signature='ss')
    dbus.Interface(bus.get_object('org.kde.KWin', '/Scripting/Script%d' % sid), 'org.kde.kwin.Script').run()
    xw = subprocess.Popen(['python3', '-I', '-c', XWATCH, str(secs)], env={**os.environ, 'DISPLAY': DISPLAY}, stdout=subprocess.PIPE, text=True)
    xw.stdout.readline()
    loop = GLib.MainLoop()
    res = {}

    def body():
        try:
            res['v'] = run()
        finally:
            GLib.idle_add(loop.quit)
    threading.Thread(target=body, daemon=True).start()
    # Never longer than the watcher's own time, whatever `run` does.
    GLib.timeout_add_seconds(int(secs), loop.quit)
    loop.run()
    sc.unloadScript(pname)
    xw.terminate()
    xev = [l.strip() for l in xw.stdout.read().splitlines() if l.strip()]
    return [e for e in events if e != 'ready'], xev, res.get('v')


data = os.path.join(DIR, f'owdata-{int(time.time())}')
os.makedirs(data)
# The log outlives the run's folder (removed at the end unless E2E_KEEP=1).
logf = os.path.join(SHOTS, 'one-window-rimba.log')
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
    time.sleep(1.5)
    bridge('settings.set', key='theme', value='light')
    for n in 'BC':
        bridge('tab.open', url=url(n))
        time.sleep(1.2)
    bridge('tab.open', url=fav_url('F'))
    time.sleep(1.5)
    bridge('fav.add')
    time.sleep(1.2)
    favs = js('#sidebar', "Array.from(document.querySelectorAll('.favs [data-fav]')).map(e => +e.dataset.fav)") or []
    tabs = js('#sidebar', "Array.from(document.querySelectorAll('[data-tab]')).map(e => +e.dataset.tab)") or []
    bridge('tab.activate', id=str(tabs[0]))
    time.sleep(1.5)
    w = win()
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " w.frameGeometry = {x: 200, y: 100, width: 1280, height: 830}; result = 'placed';")
    time.sleep(1.2)
    xdo('mousemove', 900, 600, 'click', 1)
    time.sleep(0.5)
    w = win()
    print('   window:', w, flush=True)
    if w is None:
        print('   KWin windows:', subprocess.run(['python3', '-I', os.path.join(HERE, 'kscript.py')], capture_output=True, text=True).stdout, flush=True)

    # ===== K14 frame and title
    m = managed()
    check('K14 one managed Rimba window, decorated (noBorder false, a frame around the client)', len(m) == 1 and not w['noBorder'] and w['frame'][3] > w['client'][3], f'{m} frame {w["frame"]} client {w["client"]}')

    # ===== K10 + K11 + K12: switches
    # Screenshots through each switch. Only the pixels the check reads are kept, never whole images
    # (an unbounded list of full screenshots took the machine to 21.5 GB once, see 03-impl.md):
    # at most FRAMES_PER_SWITCH frames and SWITCH_S seconds per switch, the first frame that differs
    # from the first one saved to disk, and a switch that does not return is left after its time.
    FRAMES_PER_SWITCH, SWITCH_S = 60, 2.0

    def switch_all(pinned, points):
        seq = []
        for i in range(4):
            seq.append(('ctrl+Tab', lambda: xdo('key', 'ctrl+Tab')))
        for k in '123123':
            seq.append((f'ctrl+{k}', lambda k=k: xdo('key', f'ctrl+{k}')))
        for t in tabs + tabs[:1]:
            seq.append(('sidebar.activate', lambda t=t: bridge('tab.activate', id=str(t))))
        for i in range(3):
            seq.append(('favorite', lambda: bridge('fav.open', id=str(favs[0]))))
            seq.append(('tab', lambda: bridge('tab.activate', id=str(tabs[1]))))
        samples, titles, stuck, first_diff = [], [], [], None
        for name, run in seq:
            th = threading.Thread(target=run, daemon=True)
            th.start()
            t0, n = time.time(), 0
            while n < FRAMES_PER_SWITCH and time.time() - t0 < SWITCH_S and (time.time() - t0 < 0.45 or th.is_alive()):
                im = shot()
                px = tuple(im.getpixel(p) for p in points)
                if samples and first_diff is None and any(not near(a, b, 2) for a, b in zip(px, samples[0])):
                    first_diff = len(samples)
                    im.save(os.path.join(SHOTS, f'k11-{"pinned" if pinned else "held"}-moved.png'))
                samples.append(px)
                n += 1
                del im
            th.join(timeout=5)
            if th.is_alive():
                stuck.append(name)
            time.sleep(0.15)
            titles.append((win() or {}).get('caption', ''))
        return seq, samples, titles, stuck

    n_timing = open(logf).read().count('[timing] tab switch')
    bridge('sidebar.pin', on='1')
    time.sleep(1.5)
    w = win()
    cx, cy, cw, ch = w['client']
    rows = [(x, cy + 30) for x in range(cx + 16, cx + 200, 6)] + [(x, cy + ch - 30) for x in range(cx + 16, cx + 200, 6)]
    kev, xev, (seq, frames, titles, stuck) = watched(lambda: switch_all(True, rows), 120)
    if stuck:
        print('   switches that did not return in time:', stuck, flush=True)
    check(f'K10 pinned, {len(seq)} switches (Ctrl+Tab, Ctrl+1..3, the tab list, a favorite): KWin reports no window added, removed, shown, hidden or minimised', len(kev) == 0, f'{len(kev)} events {kev[:6]}')
    check('K10 the X root sees no top-level window mapped or unmapped', len(xev) == 0, f'{len(xev)} events {xev[:6]}')
    moved = [i for i, px in enumerate(frames) if any(not near(a, b, 2) for a, b in zip(px, frames[0]))]
    geo_now = win()
    check(f'K11 pinned: in {len(frames)} screenshots taken through the switches the sidebar\'s top row and footer never change and the window keeps its place', not moved and geo_now['frame'] == w['frame'], f'{len(moved)} frames differ (first {moved[:3]}), frame {w["frame"]} -> {geo_now["frame"]}; {len(frames) / max(1, len(seq)):.1f} frames per switch')
    bad_titles = [t for t in titles if not t.startswith('Page ')]
    check('K14 after each switch the title is a page\'s title', not bad_titles, str(titles[:8]))
    # unpinned, the sidebar held open (find box focused)
    bridge('sidebar.pin', on='0')
    time.sleep(1.2)
    xdo('key', 'ctrl+f')
    time.sleep(1.5)
    kev2, xev2, (seq2, frames2, _, stuck2) = watched(lambda: switch_all(False, rows), 120)
    moved2 = [i for i, px in enumerate(frames2) if any(not near(a, b, 2) for a, b in zip(px, frames2[0]))]
    check('K10 unpinned with the sidebar held open: no window event in KWin or on the X root', not kev2 and not xev2, f'{kev2[:4]} {xev2[:4]}')
    check(f'K11 unpinned, sidebar held open: in {len(frames2)} screenshots the sidebar\'s top row and footer never change', not moved2, f'{len(moved2)} frames differ (first {moved2[:3]})')
    xdo('key', 'Escape')
    time.sleep(0.6)
    times = sorted(float(l.split('tab switch ')[1].split(' ms')[0]) for l in [l for l in open(logf).read().splitlines() if '[timing] tab switch' in l][n_timing:])
    p95 = times[min(len(times) - 1, int(len(times) * 0.95 + 0.999) - 1)] if times else 1e9
    check('K12 tab switch p95 under 50 ms', len(times) >= 20 and p95 < 50, f'n={len(times)} median {times[len(times) // 2] if times else None} p95 {p95} max {times[-1] if times else None} ms')

    # ===== K14 Settings and the new-tab state titles
    xdo('key', 'ctrl+comma')
    time.sleep(1.8)
    t_settings = win()['caption']
    shot('k14-settings')
    xdo('key', 'ctrl+comma')
    time.sleep(1.2)
    check('K14 the title is "Settings" while Settings is open', t_settings == 'Settings', t_settings)

    # ===== K15 layout inside the frame
    bridge('sidebar.pin', on='1')
    time.sleep(1.5)
    w = win()
    cx, cy, cw, ch = w['client']
    sw = min(320, max(240, cw // 5))
    im = shot('k15-pinned')
    card_l, card_t = cx + 8 + sw + 8, cy + 8
    ok = near(im.getpixel((card_l + 4, card_t + 40)), PAGE, 20) and not near(im.getpixel((card_l - 4, card_t + 40)), PAGE, 40) \
        and not near(im.getpixel((card_l + 40, card_t - 4)), PAGE, 40) and near(im.getpixel((cx + cw - 8 - 4, cy + ch // 2)), PAGE, 20) \
        and not near(im.getpixel((cx + cw - 4, cy + ch // 2)), PAGE, 40)
    check('K15 pinned: the card starts 8 px right of the sidebar and 8 px below the client top, ends 8 px from its right edge', ok,
          f'{im.getpixel((card_l + 4, card_t + 40))} {im.getpixel((card_l - 4, card_t + 40))} {im.getpixel((card_l + 40, card_t - 4))}')
    xdo('key', 'ctrl+comma')
    time.sleep(1.8)
    im = shot('k15-settings-pinned')
    check('K15 Settings sits at the card (its top left is not the page, the margin left of it is not either)', not near(im.getpixel((card_l + 30, card_t + 30)), PAGE, 40) and not near(im.getpixel((card_l - 4, card_t + 300)), PAGE, 40), str(im.getpixel((card_l + 30, card_t + 30))))
    xdo('key', 'ctrl+comma')
    time.sleep(1.2)
    bridge('sidebar.pin', on='0')
    time.sleep(1.5)
    xdo('mousemove', cx + 600, cy + 400)
    time.sleep(0.4)
    xdo('mousemove', cx + 60, cy + 400, 'sleep', 0.1, 'mousemove', cx + 3, cy + 400, 'sleep', 0.1, 'mousemove', cx + 3, cy + 401)
    time.sleep(1.2)
    im = shot('k15-reveal')
    check('K15 unpinned: the pointer 3 px inside the client\'s left edge reveals the sidebar', not near(im.getpixel((cx + 40, cy + 300)), PAGE, 40), str(im.getpixel((cx + 40, cy + 300))))
    xdo('mousemove', cx + 700, cy + 400)
    time.sleep(1.5)

    # ===== K13 corners against another application under the same frame
    fw, fh = 640, 420
    # In the run's slice, and gone after 300 s even if the kill below only reaches `toolbox run`.
    foreign = subprocess.Popen(TB + [*SCOPE, 'python3', '-I', os.path.join(ROOT, 'tools/e2e/foreign.py'), '900', '120', str(fw), str(fh), '300'])
    time.sleep(2.5)
    kscript("var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (s[i].caption.indexOf('Foreign') == 0) s[i].frameGeometry = {x: 1000, y: 120, width: s[i].frameGeometry.width, height: s[i].frameGeometry.height}; result = 'ok';")
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " w.frameGeometry = {x: 60, y: 100, width: 880, height: 700}; result = 'ok';")
    time.sleep(1.5)
    FG = "var f = null; var s = workspace.stackingOrder; for (var i = 0; i < s.length; i++) if (s[i].caption.indexOf('Foreign') == 0) f = s[i];"

    def fgeo():
        out = kscript(FG + " result = f ? [f.frameGeometry.x, f.frameGeometry.y, f.frameGeometry.width, f.frameGeometry.height].map(Math.round).join(' ') : '';")
        return tuple(map(int, out.split())) if out and out != 'NO RESULT' else None

    def corner_mask(im, g, k, n=14):
        x, y, wd, ht = g
        ox, oy = (x, y) if k == 0 else (x + wd - n, y) if k == 1 else (x + wd - n, y + ht - n) if k == 2 else (x, y + ht - n)
        return sum(1 for i in range(n) for j in range(n) if near(im.getpixel((ox + i, oy + j)), (0, 0, 0), 6))

    def compare(label):
        im = shot('k13-' + label)
        rg, fg = win()['frame'], fgeo()
        r = [corner_mask(im, rg, k) for k in range(4)]
        f = [corner_mask(im, fg, k) for k in range(4)]
        check(f'K13 {label}: Rimba\'s outer corners match another app\'s under the same frame', all(abs(a - b) <= 3 for a, b in zip(r, f)), f'Rimba {r} other {f} (desktop pixels in each 14 px corner square)')

    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " workspace.activeWindow = w; result = 'a';")
    time.sleep(1.0)
    compare('Rimba-active')
    kscript(FG + " workspace.activeWindow = f; result = 'f';")
    time.sleep(1.0)
    compare('Rimba-inactive')
    xdo('mousemove', 1600, 1000)
    time.sleep(0.8)
    compare('pointer-outside')
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " workspace.activeWindow = w; w.frameGeometry = {x: 60, y: 100, width: 820, height: 640}; result = 'r';")
    time.sleep(1.5)
    compare('after-resize')
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " w.setMaximize(true, true); result = 'm';")
    time.sleep(1.8)
    im = shot('k13-maximised')
    mg = win()['frame']
    sq = [corner_mask(im, mg, k, 6) for k in range(4)]
    check('K13 maximised: the corners are square (no desktop shows at them)', all(v == 0 for v in sq), f'{sq} frame {mg}')
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " w.setMaximize(false, false); result = 'u';")
    time.sleep(1.8)
    compare('after-maximise-and-restore')
    # KWin's windowId is not the X id for an XWayland window here: ask X for the active window.
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " workspace.activeWindow = w; result = 'a';")
    time.sleep(0.8)
    try:
        xid = int(tb('xdotool', 'getactivewindow') or 0)
    except ValueError:
        xid = 0
    shp = tb('python3', '-I', os.path.join(ROOT, 'tools/e2e/shape.py'), hex(xid)) if xid else ''
    g = win()['client']
    check('K13 the window has no X shape of its own (its bounding shape is the whole client)', bool(shp) and tuple(map(int, shp.split())) in ((g[0], g[1], g[0] + g[2], g[1] + g[3]), (g[0], g[1], g[0], g[1])), f'{shp} client {g}')

    # The pinned card's corners: smooth under KWin (see-through top-level pieces), and never over
    # another application in front of Rimba.
    LIGHT, FOREIGN = (231, 240, 226), (204, 51, 0)
    bridge('sidebar.pin', on='1')
    time.sleep(1.5)
    cx, cy, cw, ch = win()['client']
    card_l, card_t, card_r = cx + 8 + min(320, max(240, cw // 5)) + 8, cy + 8, cx + cw - 8
    im = shot('k13-card-corners')
    sq = [im.getpixel((card_l + i, card_t + j)) for i in range(10) for j in range(10)]
    blended = sum(1 for p in sq if not near(p, LIGHT, 6) and not near(p, PAGE, 6))
    check('K13 pinned: the card\'s corner is rounded and anti-aliased (window colour at the corner, blended pixels on the arc)', near(sq[0], LIGHT, 6) and blended >= 3, f'corner {sq[0]}, {blended} blended')
    kscript(FG + f" f.frameGeometry = {{x: {card_r - 200}, y: {card_t - 60}, width: f.frameGeometry.width, height: f.frameGeometry.height}}; workspace.activeWindow = f; result = 'f';")
    time.sleep(1.5)
    im = shot('k13-card-corner-under-other-app')
    sq = [im.getpixel((card_r - 10 + i, card_t + j)) for i in range(10) for j in range(10)]
    covered = sum(1 for p in sq if near(p, FOREIGN, 8))
    check('K13 another application in front of the card\'s corner: none of the corner shows over it', covered == len(sq), f'{covered}/{len(sq)} pixels are the other app\'s')
    bridge('sidebar.pin', on='0')
    time.sleep(1.2)
    foreign.terminate()
    foreign = None
    time.sleep(1)

    # ===== K16 page fullscreen
    kscript(WIN.replace('RIMBA_FN', rimba_js()) + " w.frameGeometry = {x: 200, y: 100, width: 1280, height: 830}; workspace.activeWindow = w; result = 'p';")
    time.sleep(1.5)
    bridge('tab.activate', id=str(tabs[0]))
    time.sleep(1.2)
    before = win()
    bx, by, bw, bh = before['client']
    xdo('mousemove', bx + 700, by + 340, 'click', 1)
    time.sleep(2.0)
    fs = win()
    im = shot('k16-fullscreen')
    centre = im.getpixel((im.width // 2, im.height // 2))
    check('K16 a video fullscreen: the window is fullscreen over the whole output with no frame, the video (not the page) covers it',
          fs['fullscreen'] and fs['frame'] == (0, 0, im.width, im.height) and fs['client'] == fs['frame'] and not near(centre, PAGE, 40),
          f'{fs} centre {centre}')
    xdo('key', 'Escape')
    time.sleep(1.8)
    after = win()
    check('K16 Esc gives the window back its geometry and frame', not after['fullscreen'] and after['frame'] == before['frame'], f'{before["frame"]} -> {after["frame"]}')

    # ===== K14 the new-tab state
    for _ in range(len(tabs) + 1):
        xdo('key', 'ctrl+w')
        time.sleep(0.9)
    time.sleep(1.2)
    xdo('key', 'Escape')
    time.sleep(0.8)
    w = win()
    check('K14 with no page shown the window stays, titled "Rimba"', w is not None and w['caption'] == 'Rimba' and len(managed()) == 1, f'{w and w["caption"]} {managed()}')
finally:
    if foreign:
        foreign.terminate()
    srv.shutdown()
    RUN.teardown()
print('ALL PASS' if not failed else f'{failed} FAILED')
sys.exit(1 if failed else 0)
