#!/usr/bin/env python3
"""Fake xdg-desktop-portal for headless GPUI checks: color-scheme setting, file chooser and
"show in folder", which is only logged.
Env: PORTAL_SCHEME=1 (dark) | 2 (light); PORTAL_FILES=/a:/b (what "Open" returns: one
entry per dialog in turn, /a,/b for several files at once);
PORTAL_SAVE=/a (what "Save" returns).
SIGUSR1 flips the scheme and emits SettingChanged."""
import os, signal, dbus, dbus.service, dbus.mainloop.glib
from gi.repository import GLib
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
NS, KEY = "org.freedesktop.appearance", "color-scheme"
SET, FC, REQ, URI = ("org.freedesktop.portal." + n for n in ("Settings", "FileChooser", "Request", "OpenURI"))
scheme = int(os.environ.get("PORTAL_SCHEME", "1"))
val = lambda: dbus.UInt32(scheme, variant_level=1)

class Request(dbus.service.Object):
    @dbus.service.signal(REQ, signature="ua{sv}")
    def Response(self, code, results): pass

class Portal(dbus.service.Object):
    @dbus.service.method(SET, in_signature="ss", out_signature="v")
    def ReadOne(self, ns, key):
        if (ns, key) != (NS, KEY): raise dbus.DBusException("nf", name="org.freedesktop.portal.Error.NotFound")
        return val()
    @dbus.service.method(SET, in_signature="ss", out_signature="v")
    def Read(self, ns, key): return self.ReadOne(ns, key)
    @dbus.service.method(SET, in_signature="as", out_signature="a{sa{sv}}")
    def ReadAll(self, _): return {NS: {KEY: val()}}
    @dbus.service.signal(SET, signature="ssv")
    def SettingChanged(self, ns, key, value): pass
    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, iface, prop): return dbus.UInt32(3 if iface in (FC, URI) else 2, variant_level=1)
    def choose(self, variable, options, sender):
        entries = [e for e in os.environ.get(variable, "").split(":") if e]
        if variable == "PORTAL_FILES" and entries:
            global opened_dialogs
            entries = [entries[opened_dialogs % len(entries)]]
            opened_dialogs += 1
        uris = dbus.Array(["file://" + p for e in entries for p in e.split(",") if p], signature="s")
        return self.answer({"uris": uris}, options, sender)
    def answer(self, results, options, sender):
        path = "/org/freedesktop/portal/desktop/request/%s/%s" % (sender[1:].replace(".", "_"), options["handle_token"])
        req = Request(bus, path)
        def respond():
            req.Response(0, dbus.Dictionary(results, signature="sv")); req.remove_from_connection()
        GLib.timeout_add(300, respond)
        return dbus.ObjectPath(path)
    @dbus.service.method(URI, in_signature="sha{sv}", out_signature="o", sender_keyword="sender")
    def OpenDirectory(self, parent, fd, options, sender=None):
        opened = fd.take()
        print("portal: OpenDirectory", os.readlink("/proc/self/fd/%d" % opened), flush=True)
        os.close(opened)
        return self.answer({}, options, sender)
    @dbus.service.method(FC, in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def OpenFile(self, parent, title, options, sender=None):
        print("portal: OpenFile", title, flush=True)
        return self.choose("PORTAL_FILES", options, sender)
    @dbus.service.method(FC, in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def SaveFile(self, parent, title, options, sender=None):
        print("portal: SaveFile", title, flush=True)
        return self.choose("PORTAL_SAVE", options, sender)

opened_dialogs = 0
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus)
portal = Portal(bus, "/org/freedesktop/portal/desktop")
def flip():
    global scheme; scheme = 3 - scheme; portal.SettingChanged(NS, KEY, val()); return True
GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, flip)
print("portal: ready", flush=True)
GLib.MainLoop().run()
