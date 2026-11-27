#!/usr/bin/env python3
"""Frame sampler for g45-flash.mjs: reads the private X display as fast as it can until a stop
file appears, and reports frames in which a watched rectangle shows an unshaped or white window.
  frames.py <out.json> <stop-file> name:x,y,w,h[:corners] ...
A region must hold only the page (flat #ff00ff) or the overlay's own painted panel. A frame is
bad when (a) one of the region's corner pixels (corners = tl,tr,bl,br letters, default all, `none` for no corner test) is
not the page colour, i.e. the window is shown square, or (b) 25% or more of the sampled points
are near-white (all channels >= 0xf8), i.e. the empty default background."""
import json, os, sys, time
from Xlib import X, display

out, stop = sys.argv[1], sys.argv[2]
regions = []
for a in sys.argv[3:]:
    p = a.split(':')
    x, y, w, h = map(int, p[1].split(','))
    regions.append((p[0], x, y, w, h, p[2] if len(p) > 2 else 'tl,tr,bl,br'))
d = display.Display()
root = d.screen().root
bad, frames, t0 = [], 0, time.time()
last = t0
gaps = []
MAG = (0xff, 0x00, 0xff)
t_end = t0 + 120  # never past two minutes, whatever the caller does
while not os.path.exists(stop) and time.time() < t_end:
    for name, x, y, w, h, corners in regions:
        raw = root.get_image(x, y, w, h, X.ZPixmap, 0xffffffff).data
        def px(cx, cy):
            i = (cy * w + cx) * 4
            return (raw[i + 2], raw[i + 1], raw[i])
        why = []
        pos = {'tl': (0, 0), 'tr': (w - 1, 0), 'bl': (0, h - 1), 'br': (w - 1, h - 1)}
        for c in corners.split(','):
            if c in pos and px(*pos[c]) != MAG:
                why.append('corner ' + c + ' ' + '%02x%02x%02x' % px(*pos[c]))
        pts = white = 0
        for cy in range(2, h, 8):
            for cx in range(2, w, 8):
                pts += 1
                r, g, b = px(cx, cy)
                if r >= 0xf8 and g >= 0xf8 and b >= 0xf8:
                    white += 1
        if pts and white / pts >= 0.25:
            why.append('white %.0f%%' % (100 * white / pts))
        if why:
            bad.append({'t': round(time.time() - t0, 3), 'region': name, 'why': why})
    frames += 1
    now = time.time()
    gaps.append(now - last)
    last = now
gaps.sort()
json.dump({'frames': frames, 'secs': round(time.time() - t0, 2), 'p95_gap_ms': round(1000 * gaps[int(len(gaps) * .95)], 1) if gaps else 0, 'bad': bad[:400], 'bad_count': len(bad)}, open(out, 'w'))
