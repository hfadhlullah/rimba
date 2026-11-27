#!/usr/bin/python3
"""Fake org.freedesktop.portal.Settings on the private bus: color-scheme 1 (dark), like a Plasma
session with a dark colour scheme. `portal.py light` answers 2 (light)."""
import sys, dbus, dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
scheme = dbus.UInt32(2 if len(sys.argv) > 1 and sys.argv[1] == 'light' else 1)
IF = 'org.freedesktop.portal.Settings'
class Portal(dbus.service.Object):
    def val(self, ns, key):
        if ns == 'org.freedesktop.appearance' and key == 'color-scheme':
            return scheme
        raise dbus.exceptions.DBusException('not found', name='org.freedesktop.portal.Error.NotFound')
    @dbus.service.method(IF, in_signature='ss', out_signature='v')
    def Read(self, ns, key):
        return dbus.UInt32(self.val(ns, key), variant_level=2)
    @dbus.service.method(IF, in_signature='ss', out_signature='v')
    def ReadOne(self, ns, key):
        return self.val(ns, key)
    @dbus.service.method(IF, in_signature='as', out_signature='a{sa{sv}}')
    def ReadAll(self, nss):
        return {'org.freedesktop.appearance': {'color-scheme': scheme}}
    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='ss', out_signature='v')
    def Get(self, iface, prop):
        return dbus.UInt32(2)
    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='s', out_signature='a{sv}')
    def GetAll(self, iface):
        return {'version': dbus.UInt32(2)}
    @dbus.service.signal(IF, signature='ssv')
    def SettingChanged(self, ns, key, value):
        pass
name = dbus.service.BusName('org.freedesktop.portal.Desktop', bus)
Portal(bus, '/org/freedesktop/portal/desktop')
GLib.MainLoop().run()
