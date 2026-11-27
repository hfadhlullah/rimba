# Reads the x position of a window as fast as it can until a stop file appears, and writes
# [[seconds, x], ...] for every change (the off-screen sidebar slides by moving its window).
#   slide.py <window id> <out.json> <stop-file>
import json, os, sys, time
from Xlib import display
d = display.Display()
w = d.create_resource_object('window', int(sys.argv[1], 0))
out, stop = sys.argv[2], sys.argv[3]
t0, last, log = time.time(), None, []
while not os.path.exists(stop):
    try:
        x = w.get_geometry().x
    except Exception:
        x = None
    if x != last:
        log.append([round(time.time() - t0, 4), x])
        last = x
json.dump(log, open(out, 'w'))
