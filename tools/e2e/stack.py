# The top-level windows on the display from bottom to top (the stacking order, override-redirect
# windows included, which _NET_CLIENT_LIST_STACKING leaves out): "<id> <name>" per mapped window.
# A window manager's frame is named after the window it holds.
from Xlib import display, X
d = display.Display()
def name(w):
    try:
        n = w.get_full_property(d.intern_atom('_NET_WM_NAME'), 0)
        if n and n.value: return n.value.decode() if isinstance(n.value, bytes) else str(n.value)
        n = w.get_wm_name()
        if n: return n
    except Exception: pass
    return ''
for w in d.screen().root.query_tree().children:
    try:
        if w.get_attributes().map_state != X.IsViewable: continue
        n = name(w)
        if not n:
            for c in w.query_tree().children:
                n = name(c)
                if n: break
        g = w.get_geometry()
        print(f'{w.id} {g.x} {g.y} {g.width} {g.height} {n}')
    except Exception: pass
