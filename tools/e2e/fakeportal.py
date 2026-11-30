#!/usr/bin/env python3
"""A private session bus with a fake XDG desktop portal FileChooser, for the checks: Rimba's real
portal code runs against it and nothing ever reaches the desktop's own portal.

usage: fakeportal.py <bus socket path> <answer file path> <log path>
Starts dbus-broker on <socket> (socket activation), owns org.freedesktop.portal.Desktop and answers
every OpenFile/SaveFile with file://<answer> (a SaveFile with "cancel" in its title is cancelled).
Each call is logged as one JSON line: method, parent window, title, options. Runs until killed."""
import json, os, socket, subprocess, sys, time
import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

sock_path, answer, log_path = sys.argv[1:4]
if os.path.exists(sock_path):
    os.unlink(sock_path)
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.bind(sock_path)
s.listen(16)

def child():
    os.dup2(s.fileno(), 3)
    os.environ['LISTEN_FDS'] = '1'
    os.environ['LISTEN_PID'] = str(os.getpid())

broker = subprocess.Popen(['dbus-broker-launch', '--scope', 'user'],
                          preexec_fn=child, pass_fds=(s.fileno(),), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
address = f'unix:path={sock_path}'
conn = None
for _ in range(100):
    try:
        conn = Gio.DBusConnection.new_for_address_sync(
            address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        break
    except GLib.Error:
        time.sleep(0.05)
if conn is None:
    sys.exit('no bus')

XML = '''<node><interface name="org.freedesktop.portal.FileChooser">
<method name="OpenFile"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
<method name="SaveFile"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
</interface></node>'''

def call(c, sender, path, iface, method, params, inv):
    parent, title, opts = params.unpack()
    with open(log_path, 'a') as f:
        f.write(json.dumps({'method': method, 'parent': parent, 'title': title,
                            'options': {k: (list(v) if isinstance(v, (bytes, bytearray)) else v) for k, v in opts.items()}}, default=str) + '\n')
    token = opts.get('handle_token', 'x')
    req = '/org/freedesktop/portal/desktop/request/%s/%s' % (sender[1:].replace('.', '_'), token)
    inv.return_value(GLib.Variant('(o)', (req,)))
    cancel = 'cancel' in title.lower()
    results = {} if cancel else {'uris': GLib.Variant('as', ['file://' + answer.replace(' ', '%20')])}
    def answer_now():
        c.emit_signal(sender, req, 'org.freedesktop.portal.Request', 'Response',
                      GLib.Variant('(ua{sv})', (1 if cancel else 0, results)))
        return False
    GLib.timeout_add(100, answer_now)

node = Gio.DBusNodeInfo.new_for_xml(XML)
conn.register_object(  # (deprecated name, still the simplest call)
    '/org/freedesktop/portal/desktop', node.interfaces[0], call, None, None)
Gio.bus_own_name_on_connection(conn, 'org.freedesktop.portal.Desktop', Gio.BusNameOwnerFlags.NONE, None, None)
import signal
def stop(*_):
    broker.terminate()
    sys.exit(0)
signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)
print('ready', flush=True)
try:
    GLib.MainLoop().run()
finally:
    broker.terminate()
