#!/usr/bin/python3
"""Run a KWin script in the nested KWin (kwin.sh) and print its `result`; without an argument,
KWin's own view of the windows, bottom to top: id x y w h layer managed minimised hidden class
caption. Usage: kscript.py [file with a script body that sets `result`]"""
import os, sys, time, json, dbus, dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
here = os.path.dirname(os.path.abspath(__file__))
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
got = []
loop = GLib.MainLoop()
class Probe(dbus.service.Object):
    @dbus.service.method('org.rimba.Probe', in_signature='s', out_signature='')
    def Out(self, s):
        got.append(s); loop.quit()
name = dbus.service.BusName('org.rimba.Probe', bus)
Probe(bus, '/')
body = open(sys.argv[1]).read() if len(sys.argv) > 1 else """
var s = workspace.stackingOrder; var out = [];
for (var i = 0; i < s.length; i++) { var w = s[i]; var g = w.frameGeometry;
  out.push([w.windowId || 0, Math.round(g.x), Math.round(g.y), Math.round(g.width), Math.round(g.height),
    'L' + w.layer, w.managed ? 'M' : 'U', w.minimized ? 'min' : '-', w.hidden ? 'hid' : 'vis', w.resourceClass, JSON.stringify(w.caption)].join(' ')); }
result = out.join('\\n');
"""
js = "var result = '';\n" + body + "\ncallDBus('org.rimba.Probe', '/', 'org.rimba.Probe', 'Out', String(result));\n"
import tempfile
fd, f = tempfile.mkstemp(suffix='.js', dir=os.path.join(here, '../../../target/e2e-tmp/kwin')); os.write(fd, js.encode()); os.close(fd)
sc = dbus.Interface(bus.get_object('org.kde.KWin', '/Scripting'), 'org.kde.kwin.Scripting')
pname = 'rimbaprobe%d' % int(time.time() * 1000)
sid = sc.loadScript(f, pname, signature='ss')
dbus.Interface(bus.get_object('org.kde.KWin', '/Scripting/Script%d' % sid), 'org.kde.kwin.Script').run()
GLib.timeout_add(3000, loop.quit)
loop.run()
sc.unloadScript(pname)
os.unlink(f)
print(got[0] if got else 'NO RESULT')
