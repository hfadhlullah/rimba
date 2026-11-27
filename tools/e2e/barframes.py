# barframes.py x y w h step: read the command bar's part of the screen over and over (until
# SIGINT) and check each frame: from the bar's top down the bar's own pixels (never the page's
# #ff00ff, never black), then from where it ends only the page. Prints a JSON summary.
import sys, json, signal
from Xlib import display, X
x, y, w, h, step = map(int, sys.argv[1:6])
d = display.Display(); root = d.screen().root
stop = []
signal.signal(signal.SIGINT, lambda *a: stop.append(1))
page = lambda p: p[0] > 230 and p[1] < 40 and p[2] > 230
frames, bad, heights, why = 0, 0, set(), []
xs = list(range(24, w - 24, 37))
import time
t_end = time.time() + 120  # never past two minutes, whatever the caller does
while not stop and time.time() < t_end:
    img = root.get_image(x, y, w, h, X.ZPixmap, 0xffffffff).data
    px = lambda cx, cy: (img[(cy * w + cx) * 4 + 2], img[(cy * w + cx) * 4 + 1], img[(cy * w + cx) * 4])
    frames += 1
    end = next((cy for cy in range(4, h) if all(page(px(cx, cy)) for cx in xs)), h)
    heights.add(end)
    err = None
    for cy in range(4, end - 4, step):
        row = [px(cx, cy) for cx in xs]
        if any(page(p) for p in row): err = f'page inside the bar at {cy}'; break
        if any(p == (0, 0, 0) for p in row): err = f'black inside the bar at {cy}'; break
    if not err:
        for cy in range(end, h, step):
            if not all(page(px(cx, cy)) for cx in xs): err = f'bar below its end at {cy}'; break
    if err:
        bad += 1
        if len(why) < 5: why.append(f'frame {frames}: {err}')
print(json.dumps({'frames': frames, 'bad': bad, 'heights': sorted(heights), 'why': why}))
