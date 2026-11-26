#!/usr/bin/env python3
"""Ask the window manager to close a window the way a taskbar or Alt+F4 does (_NET_CLOSE_WINDOW)."""
import sys
from Xlib import X, display, protocol
d = display.Display()
w = d.create_resource_object('window', int(sys.argv[1], 0))
root = d.screen().root
ev = protocol.event.ClientMessage(window=w, client_type=d.intern_atom('_NET_CLOSE_WINDOW'), data=(32, [X.CurrentTime, 1, 0, 0, 0]))
root.send_event(ev, event_mask=X.SubstructureRedirectMask | X.SubstructureNotifyMask)
d.flush(); d.sync()
