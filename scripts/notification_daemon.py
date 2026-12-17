"""Receive the real notify-send request and invoke Open on a private test bus."""
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

interface = "org.freedesktop.Notifications"


class Notifications(dbus.service.Object):
    @dbus.service.method(interface, out_signature="as")
    def GetCapabilities(self):
        return ["actions", "body"]

    @dbus.service.method(interface, out_signature="ssss")
    def GetServerInformation(self):
        return ("Test", "Test", "1", "1.2")

    @dbus.service.signal(interface, signature="us")
    def ActionInvoked(self, number, action):
        pass

    @dbus.service.signal(interface, signature="uu")
    def NotificationClosed(self, number, reason):
        pass

    @dbus.service.method(interface, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, replace, icon, summary, body, actions, hints, timeout):
        def respond():
            if (app == summary == "Agent Graph" and body == "Run #188 · Questions"
                    and actions == ["default", "Open"]):
                self.ActionInvoked(1, "default")
            self.NotificationClosed(1, 2)
            return False
        GLib.idle_add(respond)
        return 1


DBusGMainLoop(set_as_default=True)
name = dbus.service.BusName(interface, dbus.SessionBus(), do_not_queue=True)
daemon = Notifications(name, "/org/freedesktop/Notifications")
print("Ready", flush=True)
GLib.MainLoop().run()
