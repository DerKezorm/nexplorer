#!/usr/bin/env python3
"""Prüft Schlafsperre und Mitteilung (wach.rs) an einem eigenen Sitzungsbus mit nachgestellten Diensten, ohne den
echten Desktop zu berühren.

    python3 werkzeuge/wach-probe.py <Testprogramm aus target/release/deps/nexplorer-…>
"""
import os, subprocess, sys, tempfile, threading

if "NEX_WACH_PROBE" not in os.environ:
    heim = tempfile.mkdtemp(prefix="wach-probe-")
    umgebung = dict(os.environ, NEX_WACH_PROBE="1", HOME=heim, XDG_DATA_HOME=heim, XDG_STATE_HOME=heim,
                    XDG_CONFIG_HOME=heim, XDG_CACHE_HOME=heim)
    sys.exit(subprocess.call(["dbus-run-session", "--", sys.executable, *sys.argv], env=umgebung))

import dbus, dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
bus, schleife, gesehen = dbus.SessionBus(), GLib.MainLoop(), []


class Energie(dbus.service.Object):
    I = "org.freedesktop.PowerManagement.Inhibit"

    @dbus.service.method(I, in_signature="ss", out_signature="u")
    def Inhibit(self, wer, warum):
        gesehen.append(("sperre", str(wer)))
        return dbus.UInt32(42)

    @dbus.service.method(I, in_signature="u")
    def UnInhibit(self, marke):
        gesehen.append(("frei", int(marke)))


class Mitteilungen(dbus.service.Object):
    @dbus.service.method("org.freedesktop.Notifications", in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, wer, ersetzt, zeichen, kopf, text, taten, hinweise, dauer):
        gesehen.append(("mitteilung", str(kopf), str(text), str(hinweise["desktop-entry"])))
        return dbus.UInt32(1)


namen = [dbus.service.BusName(n, bus) for n in ("org.freedesktop.PowerManagement.Inhibit", "org.freedesktop.Notifications")]
dienste = [Energie(bus, "/org/freedesktop/PowerManagement/Inhibit"), Mitteilungen(bus, "/org/freedesktop/Notifications")]
code = []


def probe():
    code.append(subprocess.call([sys.argv[1], "--ignored", "--exact", "auftraege::tests::wach_bleiben_und_bescheid_am_bus"]))
    GLib.idle_add(schleife.quit)


threading.Thread(target=probe).start()
schleife.run()
soll = [("sperre", "nexplorer"),
        ("mitteilung", "Fertig", "„lang &lt;b&gt;&amp;“ zu „lang &lt;b&gt;&amp;.tar.xz“ komprimieren", "dev.nexapps.nexplorer"),
        ("frei", 42)]
print(*gesehen, sep="\n")
gut = code == [0] and gesehen == soll
print("in Ordnung" if gut else f"FALSCH, erwartet: {soll}")
sys.exit(0 if gut else 1)
