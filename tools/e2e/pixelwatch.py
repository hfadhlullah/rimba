#!/usr/bin/env python3
"""Watch one screen pixel and print every colour change with its time in ms.
usage: pixelwatch.py X Y DURATION_MS   (DISPLAY must be set). Reads the root window with
XGetImage, about every 0.2 ms, so frames of the window manager's background show up.
With PIXEL_EPOCH=1 the times printed are epoch milliseconds, to compare with other clocks."""
import ctypes, ctypes.util, os, sys, time
x, y, dur = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])
X = ctypes.CDLL(ctypes.util.find_library('X11'))
X.XOpenDisplay.restype = ctypes.c_void_p
X.XDefaultRootWindow.restype = ctypes.c_ulong
X.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
X.XGetImage.restype = ctypes.c_void_p
X.XGetImage.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int, ctypes.c_uint, ctypes.c_uint, ctypes.c_ulong, ctypes.c_int]
X.XGetPixel.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
X.XGetPixel.restype = ctypes.c_ulong
X.XDestroyImage.argtypes = [ctypes.c_void_p]
d = X.XOpenDisplay(None)
root = X.XDefaultRootWindow(d)
t0 = time.time(); last = None
while (time.time() - t0) * 1000 < dur:
    img = X.XGetImage(d, root, x, y, 1, 1, 0xFFFFFFFF, 2)
    p = X.XGetPixel(img, 0, 0)
    X.XDestroyImage(img)
    if p != last:
        print(f"{time.time() * 1000 if os.environ.get('PIXEL_EPOCH') else (time.time() - t0) * 1000:.1f} {p:06x}", flush=True)
        last = p
