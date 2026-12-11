#!/usr/bin/python3
"""Kaizen run 2026-12-11-downloads-dock: a read-only trace of the live desktop while the person
clicks Rimba's dock icon. Follows the active window (root _NET_ACTIVE_WINDOW) and the state of
Rimba's main window and its helper windows (_NET_WM_STATE, WM_STATE), with timestamps, so a click
that did not minimise or restore shows what was active and what changed just before it.

    python3 -I tools/e2e/kwin/dock_trace.py <seconds> <log file>

Changes nothing on the display: it only runs `xprop -spy`."""
import os, re, subprocess, sys, threading, time

secs = float(sys.argv[1]) if len(sys.argv) > 1 else 90
out = open(sys.argv[2] if len(sys.argv) > 2 else 'dock-trace.log', 'w')
t0 = time.monotonic()
lock = threading.Lock()


def log(tag, line):
    with lock:
        out.write(f'{time.monotonic() - t0:8.3f} {tag:10} {line}\n')
        out.flush()


def clients():
    txt = subprocess.run(['xprop', '-root', '_NET_CLIENT_LIST'], capture_output=True, text=True).stdout
    return re.findall(r'0x[0-9a-f]+', txt)


def name_pid(w):
    txt = subprocess.run(['xprop', '-id', w, 'WM_NAME', '_NET_WM_PID'], capture_output=True, text=True).stdout
    n = re.search(r'WM_NAME\([^)]*\) = "(.*)"', txt)
    p = re.search(r'_NET_WM_PID\(CARDINAL\) = (\d+)', txt)
    return (n.group(1) if n else '?'), (p.group(1) if p else '?')


names = {}
rimba = []
for w in clients():
    n, p = name_pid(w)
    names[w] = f'{n[:40]} pid={p}'
    if 'Rimba' in n or (p != '?' and os.path.exists(f'/proc/{p}/exe') and 'rimba' in os.path.realpath(f'/proc/{p}/exe')):
        rimba.append(w)
for w in rimba:
    log('window', f'{w} {names[w]}')


def spy(tag, args):
    pr = subprocess.Popen(['xprop', '-spy'] + args, stdout=subprocess.PIPE, text=True)
    procs.append(pr)
    for line in pr.stdout:
        line = line.strip()
        m = re.search(r'window id # (0x[0-9a-f]+)', line)
        if tag == 'active' and m:
            w = m.group(1)
            if w not in names:
                names[w] = '%s pid=%s' % name_pid(w)
            line += f'  [{names[w]}]'
        log(tag, line)


procs = []
threading.Thread(target=spy, args=('active', ['-root', '_NET_ACTIVE_WINDOW']), daemon=True).start()
for w in rimba:
    threading.Thread(target=spy, args=(w, ['-id', w, '_NET_WM_STATE', 'WM_STATE']), daemon=True).start()
time.sleep(secs)
for p in procs:
    p.terminate()
log('end', '')
