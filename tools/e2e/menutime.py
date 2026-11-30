#!/usr/bin/env python3
"""Time a right-click to the page menu on screen: `menutime.py <window id> <x> <y>` moves the
pointer to x,y (screen), presses and releases button 3 through XTEST and prints the milliseconds
from the press to the MapNotify of the window named "Rimba menu" (a child of <window id>), or -1
after 2 s. DISPLAY must be set."""
import sys, time
from Xlib import X, display
from Xlib.ext import xtest

wid, x, y = int(sys.argv[1], 0), int(sys.argv[2]), int(sys.argv[3])
d = display.Display()
host = d.create_resource_object('window', wid)
host.change_attributes(event_mask=X.SubstructureNotifyMask)
xtest.fake_input(d, X.MotionNotify, x=x, y=y)
d.sync()
time.sleep(0.15)
while d.pending_events():
    d.next_event()
t0 = time.monotonic()
xtest.fake_input(d, X.ButtonPress, 3)
d.sync()
released = False
ms = -1
while time.monotonic() - t0 < 2:
    if not released and time.monotonic() - t0 > 0.03:
        xtest.fake_input(d, X.ButtonRelease, 3)
        d.sync()
        released = True
    if not d.pending_events():
        time.sleep(0.0005)
        continue
    ev = d.next_event()
    if ev.type == X.MapNotify:
        try:
            name = ev.window.get_wm_name()
        except Exception:
            name = None
        if name == 'Rimba menu':
            ms = (time.monotonic() - t0) * 1000
            break
if not released:
    xtest.fake_input(d, X.ButtonRelease, 3)
    d.sync()
print(f'{ms:.1f}')
