# xparent.py <window id>: "<parent id> <1 if viewable (it and all its ancestors) else 0>" and, on a
# second line, the parent's children bottom to top (their ids).
import sys
from Xlib import display, X
d = display.Display()
w = d.create_resource_object('window', int(sys.argv[1], 0))
t = w.query_tree()
print(t.parent.id, 1 if w.get_attributes().map_state == X.IsViewable else 0)
print(' '.join(str(c.id) for c in t.parent.query_tree().children))
