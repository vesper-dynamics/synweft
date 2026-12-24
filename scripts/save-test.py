"""Respond to a synthetic save request on an isolated bus and verify the resulting bytes."""
import os
from pathlib import Path
import subprocess
import sys

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

if (os.environ.get("SYNWEFT_PRIVATE_X11") != str(Path.cwd())
        or os.environ.get("XAUTHORITY") != str(Path.cwd() / "auth")
        or len(sys.argv) != 2):
    raise SystemExit("Run window-test.py --portal on a private display")

DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
loop = GLib.MainLoop()
output = Path.cwd() / "result.txt"


class Picker(dbus.service.Object):
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        return dbus.UInt32(4)

    @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}",
                         out_signature="o", sender_keyword="sender")
    def SaveFile(self, parent, title, options, sender=None):
        ident = sender[1:].replace(".", "_")
        path = f"/org/freedesktop/portal/desktop/request/{ident}/{options['handle_token']}"

        def respond():
            signal = dbus.lowlevel.SignalMessage(path, "org.freedesktop.portal.Request", "Response")
            signal.append(0, {"uris": dbus.Array([output.as_uri()], signature="s")}, signature="ua{sv}")
            bus.send_message(signal)

        GLib.timeout_add(60, respond)
        return dbus.ObjectPath(path)


name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus, do_not_queue=True)
picker = Picker(name, "/org/freedesktop/portal/desktop")
source = Path("input.txt")
original = "🐉\r\ne\u0301\r\n".encode()
with source.open("xb") as stream:
    stream.write(original)
app = subprocess.Popen([sys.argv[1], "--file", source])


def drive():
    subprocess.run(["xdotool", "windowfocus", window, "key", "Delete", "key", "ctrl+q",
                    "sleep", "0.25", "key", "Escape", "sleep", "0.25", "key", "ctrl+s"],
                   check=True, timeout=3)
    GLib.timeout_add(100, check_output)


def check_output():
    if not output.exists():
        return True
    loop.quit()
    return False


try:
    window = subprocess.check_output(["xdotool", "search", "--sync", "--onlyvisible",
                                      "--name", "Synweft"], timeout=5).decode().splitlines()[0]
    GLib.timeout_add(600, drive)
    GLib.timeout_add_seconds(6, loop.quit)
    loop.run()
    if source.read_bytes() != original or output.read_bytes() != original[4:]:
        raise RuntimeError("Unexpected original or copy bytes")
    subprocess.run(["xdotool", "key", "ctrl+q"], check=True)
    if app.wait(timeout=3):
        raise RuntimeError("Save window failed to close")
    print("PASS   Synthetic portal, relative file, Unicode deletion and CRLF copy")
finally:
    if app.poll() is None:
        app.kill()
    app.wait()
