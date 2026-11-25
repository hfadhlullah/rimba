#!/usr/bin/env python3
"""Watch top-level windows being mapped and print the _NET_WM_STATE each one has at that moment.
usage: xmapwatch.py DURATION_MS   (DISPLAY must be set). Prints one line per event:
  MAP <ms> <window id> skip_taskbar=<0|1> skip_pager=<0|1> type=<types> state=<atoms>
  LIST <ms> + <window id> skip_taskbar=<0|1> type=<types>     (a window joined _NET_CLIENT_LIST)
  LIST <ms> - <window id>                        (a window left it)
The state and the window type are read right after the server reports the map, so a window that is marked as left out
of the taskbar before it is mapped shows 1 here, and one that is marked afterwards shows 0."""
import ctypes, ctypes.util, struct, sys, time
dur = int(sys.argv[1])
X = ctypes.CDLL(ctypes.util.find_library('X11'))
VP, UL, I = ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int
X.XOpenDisplay.restype = VP
X.XDefaultRootWindow.restype = UL
X.XDefaultRootWindow.argtypes = [VP]
X.XInternAtom.restype = UL
X.XInternAtom.argtypes = [VP, ctypes.c_char_p, I]
X.XGetAtomName.restype = ctypes.c_char_p
X.XGetAtomName.argtypes = [VP, UL]
X.XSelectInput.argtypes = [VP, UL, ctypes.c_long]
X.XPending.argtypes = [VP]
X.XNextEvent.argtypes = [VP, VP]
X.XGetWindowProperty.argtypes = [VP, UL, UL, ctypes.c_long, ctypes.c_long, I, UL, ctypes.POINTER(UL), ctypes.POINTER(I), ctypes.POINTER(UL), ctypes.POINTER(UL), ctypes.POINTER(VP)]
X.XFree.argtypes = [VP]
X.XSetErrorHandler(ctypes.CFUNCTYPE(I, VP, VP)(lambda d, e: 0))
_keep = None
d = X.XOpenDisplay(None)
root = X.XDefaultRootWindow(d)
atom = lambda n: X.XInternAtom(d, n.encode(), 0)
STATE, LIST, TYPE = atom('_NET_WM_STATE'), atom('_NET_CLIENT_LIST'), atom('_NET_WM_WINDOW_TYPE')

def prop(win, name, kind=0):
    t, f, n, left, data = UL(), I(), UL(), UL(), VP()
    if X.XGetWindowProperty(d, win, name, 0, 1024, 0, kind, ctypes.byref(t), ctypes.byref(f), ctypes.byref(n), ctypes.byref(left), ctypes.byref(data)) != 0 or not data.value:
        return []
    vals = list((UL * n.value).from_address(data.value)) if f.value == 32 else []
    X.XFree(data)
    return vals

def state(win):
    names = [X.XGetAtomName(d, a).decode() for a in prop(win, STATE)]
    return names

def wtype(win):
    return ','.join(X.XGetAtomName(d, a).decode().replace('_NET_WM_WINDOW_TYPE_', '') for a in prop(win, TYPE))

X.XSelectInput(d, root, (1 << 19) | (1 << 22))  # SubstructureNotify, PropertyChange
t0 = time.time(); known = set(prop(root, LIST))
ms = lambda: (time.time() - t0) * 1000
while ms() < dur:
    if not X.XPending(d):
        time.sleep(0.0002)
        continue
    buf = ctypes.create_string_buffer(192)
    X.XNextEvent(d, buf)
    typ = struct.unpack_from('i', buf, 0)[0]
    if typ == 19:  # MapNotify
        win, override = struct.unpack_from('Li', buf, 40)
        if override:
            continue
        s = state(win)
        print(f"MAP {ms():.1f} {win:#x} skip_taskbar={int('_NET_WM_STATE_SKIP_TASKBAR' in s)} skip_pager={int('_NET_WM_STATE_SKIP_PAGER' in s)} type={wtype(win)} state={','.join(x.replace('_NET_WM_STATE_', '') for x in s)}", flush=True)
    elif typ == 28:  # PropertyNotify
        win, a = struct.unpack_from('LL', buf, 32)
        if win == root and a == LIST:
            now = set(prop(root, LIST))
            for w in sorted(now - known):
                print(f"LIST {ms():.1f} + {w:#x} skip_taskbar={int('_NET_WM_STATE_SKIP_TASKBAR' in state(w))} type={wtype(w)}", flush=True)
            for w in sorted(known - now):
                print(f"LIST {ms():.1f} - {w:#x}", flush=True)
            known = now
