# pix.py x y [x y ...]: the screen's pixels at those points (one read of the root window),
# "r,g,b" per line. With a compositor the root holds what is on screen.
import sys
from Xlib import display, X
d = display.Display(); root = d.screen().root
pts = list(zip(map(int, sys.argv[1::2]), map(int, sys.argv[2::2])))
x0, y0 = min(p[0] for p in pts), min(p[1] for p in pts)
x1, y1 = max(p[0] for p in pts) + 1, max(p[1] for p in pts) + 1
img = root.get_image(x0, y0, x1 - x0, y1 - y0, X.ZPixmap, 0xffffffff)
w = x1 - x0
for x, y in pts:
    o = ((y - y0) * w + (x - x0)) * 4
    b, g, r = img.data[o], img.data[o + 1], img.data[o + 2]
    print(f'{r},{g},{b}')
