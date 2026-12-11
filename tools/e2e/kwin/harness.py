"""What the checks on the private KWin (one_window.py, kde_gates.py) share: one memory limit for the
whole run, a private KWin of the run's own, screenshots that cannot hang, and teardown on every way
out.

Memory: the run is one systemd slice, `rimbae2e<pid>.slice`, with MemoryMax=E2E_MEM (default 4G)
and no swap. The script, the private KWin, its bus and portal (started from the script, they stay
in its scope) and Rimba (in the toolbox, which joins the same slice with
`systemd-run --scope --slice`) all count against that one limit. Without systemd-run the check
refuses to start: it never runs uncapped (a screenshot loop once took the machine to 21.5 GB, see
03-impl.md of kaizen run 2026-11-27-one-window).

The KWin's folder is the run's own (target/e2e-tmp/kwin/run-*): `kwin.sh stop` there stops only
this run's KWin, bus, portal and Rimba."""
import atexit, os, shutil, signal, subprocess, sys, tempfile, threading

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '../../..'))
# KWIN_ROOT overrides it where the checkout's path is too long for the private bus's socket (a
# unix socket path is at most 107 bytes; a kaizen worktree's is longer).
KWIN_ROOT = os.environ.get('KWIN_ROOT') or os.path.join(ROOT, 'target/e2e-tmp/kwin')
CAP_MAX = 8 << 30


def capped():
    """Whether this process's cgroup, or one above it, has a memory limit of at most 8 GiB."""
    try:
        path = [l for l in open('/proc/self/cgroup').read().splitlines() if l.startswith('0::')][0][3:]
    except (OSError, IndexError):
        return False
    while True:
        try:
            v = open(f'/sys/fs/cgroup{path}/memory.max').read().strip()
            if v != 'max' and int(v) <= CAP_MAX:
                return True
        except (OSError, ValueError):
            pass
        if path in ('', '/'):
            return False
        path = os.path.dirname(path)


def enter_slice():
    """Re-execute the running script in the run's slice (see the module comment); returns the
    slice's name once inside it."""
    s = os.environ.get('RIMBA_E2E_SLICE')
    if s:
        if not capped():
            sys.exit(f'refusing to run: RIMBA_E2E_SLICE={s} is set but this process has no memory limit')
        return s
    if not shutil.which('systemd-run') or not shutil.which('systemctl'):
        sys.exit('refusing to run: systemd-run and systemctl are needed to cap the memory of this check '
                 '(E2E_MEM, default 4G); it never runs without a limit')
    s = f'rimbae2e{os.getpid()}.slice'
    mem = os.environ.get('E2E_MEM', '4G')
    if subprocess.run(['systemctl', '--user', 'set-property', '--runtime', s, f'MemoryMax={mem}', 'MemorySwapMax=0']).returncode:
        sys.exit(f'refusing to run: could not set the memory limit of {s}')
    os.environ['RIMBA_E2E_SLICE'] = s
    os.environ['RIMBA_E2E_SLICE_OWNER'] = '1'
    os.execvp('systemd-run', ['systemd-run', '--user', '--scope', '-q', f'--slice={s}',
                              sys.executable, '-I', os.path.abspath(sys.argv[0])] + sys.argv[1:])


def scope_cmd():
    """The command prefix that puts a process started in the toolbox into the run's slice."""
    return ['systemd-run', '--user', '--scope', '-q', '--slice=' + os.environ['RIMBA_E2E_SLICE']]


class Run:
    """A private KWin of this run's own (kwin.sh, in a folder of its own), and its teardown."""

    def __init__(self):
        os.makedirs(KWIN_ROOT, exist_ok=True)
        self.dir = tempfile.mkdtemp(prefix='run-', dir=KWIN_ROOT)
        self.rimba_pidfile = os.path.join(self.dir, 'rimba.pid')
        self.done = False
        os.environ['KWIN_DIR'] = self.dir
        # Every way out tears down: a normal end and an exception (atexit, and the caller's
        # `finally`), SIGTERM from `timeout`, SIGINT, SIGHUP (turned into an exit). Only SIGKILL
        # can leave this run's KWin: then `KWIN_DIR=<dir> kwin.sh stop`.
        atexit.register(self.teardown)
        for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            signal.signal(sig, self._on_signal)
        subprocess.run([os.path.join(HERE, 'kwin.sh'), 'start'], check=True, timeout=60)
        self.display = open(os.path.join(self.dir, 'env')).read().strip().split('=', 1)[1]
        os.environ['DBUS_SESSION_BUS_ADDRESS'] = f'unix:path={self.dir}/bus'

    def _on_signal(self, sig, frame):
        sys.exit(128 + sig)

    def kill_rimba(self):
        """Rimba's process group (it wrote its pid there), and wait up to 5 s for it to end."""
        try:
            pg = int(open(self.rimba_pidfile).read().strip())
        except (OSError, ValueError):
            return
        try:
            os.killpg(pg, signal.SIGTERM)
            for _ in range(50):
                os.killpg(pg, 0)
                threading.Event().wait(0.1)
            os.killpg(pg, signal.SIGKILL)
        except OSError:
            pass

    def teardown(self):
        if self.done:
            return
        self.done = True
        for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            signal.signal(sig, signal.SIG_IGN)
        try:
            self.kill_rimba()
        finally:
            subprocess.run([os.path.join(HERE, 'kwin.sh'), 'stop'], env={**os.environ, 'KWIN_DIR': self.dir}, timeout=30)
            if os.environ.get('RIMBA_E2E_SLICE_OWNER'):
                subprocess.run(['systemctl', '--user', 'revert', os.environ['RIMBA_E2E_SLICE']],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)
            if os.environ.get('E2E_KEEP') != '1':
                subprocess.run(['find', self.dir, '-depth', '-delete'], stderr=subprocess.DEVNULL, timeout=60)


def capture(shot_if, timeout=10):
    """One screenshot of the whole workspace through KWin's ScreenShot2: (width, height, stride,
    format, bytes). Never hangs: the D-Bus call and the read have a time limit, the reader thread
    does not keep the process alive, and the pipe is closed whatever happens."""
    import dbus
    r, w = os.pipe()
    out = []

    def read():
        with os.fdopen(r, 'rb') as f:
            out.append(f.read())
    t = threading.Thread(target=read, daemon=True)
    t.start()
    try:
        res = shot_if.CaptureWorkspace({'native-resolution': True}, dbus.types.UnixFd(w), timeout=timeout)
    finally:
        os.close(w)
    t.join(timeout)
    if not out:
        raise RuntimeError(f'screenshot: KWin sent no image in {timeout} s')
    return int(res['width']), int(res['height']), int(res['stride']), int(res['format']), out[0]
