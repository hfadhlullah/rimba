#!/usr/bin/python3
"""Screenshot of the nested KWin (private bus) through org.kde.KWin.ScreenShot2: kshot.py out.png"""
import os, sys, threading, dbus
from PIL import Image
bus = dbus.SessionBus()
obj = bus.get_object('org.kde.KWin', '/org/kde/KWin/ScreenShot2')
iface = dbus.Interface(obj, 'org.kde.KWin.ScreenShot2')
r, w = os.pipe()
chunks = []
def reader():
    with os.fdopen(r, 'rb') as f:
        chunks.append(f.read())
t = threading.Thread(target=reader); t.start()
res = iface.CaptureWorkspace({'native-resolution': True}, dbus.types.UnixFd(w))
os.close(w); t.join()
data = b''.join(chunks)
W, H, stride, fmt = int(res['width']), int(res['height']), int(res['stride']), int(res['format'])
img = Image.frombuffer('RGBA', (W, H), data, 'raw', 'RGBA' if fmt in (16, 17, 18) else 'BGRA', stride, 1).convert('RGB')
img.save(sys.argv[1])
print(W, H, fmt)
