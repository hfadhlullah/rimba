# Another application's window for the stacking checks: `python3 foreign.py <x> <y> <w> <h>` maps
# a plain window named "Foreign app" (its own process, so Rimba sees it as another application)
# and stays until it is killed, or after [seconds] (default 600) whatever happens.
import sys, time
from Xlib import display, X
x, y, w, h = map(int, sys.argv[1:5])
life = float(sys.argv[5]) if len(sys.argv) > 5 else 600
t0 = time.time()
d = display.Display()
s = d.screen()
win = s.root.create_window(x, y, w, h, 0, s.root_depth, X.InputOutput, X.CopyFromParent,
                           background_pixel=0xCC3300, event_mask=X.ExposureMask)
win.set_wm_name('Foreign app')
win.set_wm_normal_hints(flags=0x4 | 0x8, min_width=w, min_height=h)
win.map()
d.sync()
while time.time() - t0 < life:
    time.sleep(1)
    d.sync()
