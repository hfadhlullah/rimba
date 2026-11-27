# The bounding box of a window's drawn shape (ShapeBounding) in screen coordinates: "x0 y0 x1 y1"
# (geometry and shape are read together, so a window that is sliding gives one consistent answer). An off-screen panel that slides is partly outside its
# tab window but its shape keeps only what is inside.
import sys
from Xlib import display
from Xlib.ext import shape
d = display.Display()
w = d.create_resource_object('window', int(sys.argv[1], 0))
g = w.get_geometry()
o = w.translate_coords(d.screen().root, 0, 0)
ox, oy = -o.x, -o.y
rs = w.shape_get_rectangles(shape.SK.Bounding).rectangles
if not rs:
    print(ox, oy, ox, oy)
else:
    print(ox + min(r.x for r in rs), oy + min(r.y for r in rs), ox + max(r.x + r.width for r in rs), oy + max(r.y + r.height for r in rs))
