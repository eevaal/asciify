"""Local GTK/portal picker and bounded GStreamer reader. No media files."""
import glob
import os
import re
import struct
import sys
import threading

try:
    import gi
    gi.require_version("Gst", "1.0")
    gi.require_version("GstVideo", "1.0")
    gi.require_version("GstApp", "1.0")
    from gi.repository import GLib, Gst, GstVideo, GstApp
except (ImportError, ValueError):
    sys.exit(4)


def pick(title, choices):
    if not choices:
        sys.exit(6)
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk
    dialog = Gtk.Dialog(title=title)
    dialog.add_button("Cancel", Gtk.ResponseType.CANCEL)
    dialog.add_button("Start", Gtk.ResponseType.OK)
    menu = Gtk.ComboBoxText()
    for name, _ in choices:
        menu.append_text(name)
    menu.set_active(0)
    dialog.get_content_area().add(menu)
    dialog.show_all()
    result = dialog.run()
    index = menu.get_active()
    dialog.destroy()
    if result != Gtk.ResponseType.OK or index < 0:
        sys.exit(2)
    return choices[index][1]


class Portal:
    def __init__(self):
        import dbus
        from dbus.mainloop.glib import DBusGMainLoop
        DBusGMainLoop(set_as_default=True)
        self.bus = dbus.SessionBus()
        self.service = "org.freedesktop.portal.Desktop"
        self.obj = self.bus.get_object(self.service, "/org/freedesktop/portal/desktop")
        self.cast = dbus.Interface(self.obj, "org.freedesktop.portal.ScreenCast")
        self.session = None
        self.fd = None
        self.request = None

    def ask(self, method, *args, **options):
        import dbus
        token = "asciify" + os.urandom(8).hex()
        sender = self.bus.get_unique_name()[1:].replace(".", "_")
        path = f"/org/freedesktop/portal/desktop/request/{sender}/{token}"
        loop = GLib.MainLoop()
        answer = []

        def response(code, values):
            answer.extend([code, values])
            loop.quit()

        match = self.bus.add_signal_receiver(response, "Response",
            "org.freedesktop.portal.Request", bus_name=self.service, path=path)
        try:
            self.request = method(*args, dbus.Dictionary(dict(options, handle_token=token), signature="sv"))
            if self.request != path:
                sys.exit(4)
            if not answer:
                loop.run()
            if stopping.is_set():
                sys.exit(0)
            self.request = None
            if answer[0]:
                sys.exit(2 if answer[0] == 1 else 3)
            return answer[1]
        finally:
            match.remove()

    def open(self, requested):
        import dbus
        kinds = int(self.obj.Get("org.freedesktop.portal.ScreenCast", "AvailableSourceTypes",
                                dbus_interface="org.freedesktop.DBus.Properties")) & requested
        if not kinds:
            sys.exit(4)
        handle = self.ask(self.cast.CreateSession, session_handle_token="session" + os.urandom(8).hex())
        self.session = dbus.ObjectPath(handle["session_handle"])
        self.bus.add_signal_receiver(lambda *_: os._exit(3), "Closed",
            "org.freedesktop.portal.Session", bus_name=self.service, path=self.session)
        self.ask(self.cast.SelectSources, self.session, types=dbus.UInt32(kinds), multiple=False)
        streams = self.ask(self.cast.Start, self.session, "")["streams"]
        if len(streams) != 1:
            sys.exit(6)
        # Some portals omit source_type. Refuse a contradictory response.
        reported = streams[0][1].get("source_type")
        if reported is not None and (int(reported) not in (1, 2) or not int(reported) & kinds):
            sys.exit(4)
        self.fd = self.cast.OpenPipeWireRemote(self.session, dbus.Dictionary(signature="sv")).take()
        return f"pipewiresrc fd={self.fd} path={int(streams[0][0])} always-copy=true"

    def close(self):
        for path, kind in [(self.request, "Request"), (self.session, "Session")]:
            if path:
                self.bus.get_object(self.service, path).Close(
                    dbus_interface="org.freedesktop.portal." + kind, reply_handler=lambda: None,
                    error_handler=lambda _: None)
        self.bus.flush()


def stream(pipeline):
    sink = pipeline.get_by_name("frames")
    bus = pipeline.get_bus()
    context = GLib.MainContext.default()
    if pipeline.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
        return 6
    while not stopping.is_set():
        while context.pending():
            context.iteration(False)
        if bus.pop_filtered(Gst.MessageType.ERROR | Gst.MessageType.EOS):
            return 6
        sample = sink.try_pull_sample(50 * Gst.MSECOND)
        if not sample:
            continue
        info = GstVideo.VideoInfo.new_from_caps(sample.get_caps())
        w, h = info.width, info.height
        data = sample.get_buffer()
        layout = GstVideo.buffer_get_video_meta(data) or info
        stride, offset = layout.stride[0], layout.offset[0]
        if not (0 < w <= 8192 and 0 < h <= 8192 and w*h <= 16777216):
            return 5
        if stride < w*4 or offset + (h-1)*stride + w*4 > data.get_size():
            return 5
        sys.stdout.buffer.write(struct.pack("<II", w, h))
        if stride == w*4:
            sys.stdout.buffer.write(data.extract_dup(offset, w*h*4))
        else:
            for y in range(h):
                sys.stdout.buffer.write(data.extract_dup(offset + y*stride, w*4))
        sys.stdout.buffer.flush()
    return 0


def run():
    Gst.init(None)
    portal = pipeline = None
    try:
        if sys.argv[1] == "camera":
            devices = sorted(p for p in glob.glob("/dev/video*") if re.fullmatch(r"/dev/video[0-9]+", p))
            device = pick("Select a V4L2 camera", [(path, path) for path in devices])
            if not os.access(device, os.R_OK | os.W_OK):
                return 3
            source = "v4l2src device=" + device + " ! decodebin"
        elif os.getenv("WAYLAND_DISPLAY") or os.getenv("XDG_SESSION_TYPE") == "wayland":
            portal = Portal()
            source = portal.open(3)
        elif os.getenv("DISPLAY"):
            mode = pick("Share on X11", [("Window via desktop portal", "window"),
                                         ("Entire X11 desktop", "desktop")])
            if mode == "window":
                # ximagesrc falls back to the root window for a vanished XID.
                # Never grant desktop access as a fallback for a window request.
                portal = Portal()
                source = portal.open(2)
            else:
                source = "ximagesrc use-damage=false ! video/x-raw,framerate=30/1"
        else:
            return 4
        pipeline = Gst.parse_launch(source + " ! videoconvert ! video/x-raw,format=BGRA"
            " ! appsink name=frames max-buffers=1 drop=true sync=false wait-on-eos=false")
        return stream(pipeline)
    finally:
        if pipeline is not None:
            pipeline.set_state(Gst.State.NULL)
        if portal:
            portal.close()


stopping = threading.Event()


def watch_parent():
    os.read(0, 1)
    stopping.set()
    # Ensure exit even inside a modal desktop picker if Studio disappeared.
    threading.Event().wait(0.5)
    os._exit(0)


if __name__ == "__main__":
    threading.Thread(target=watch_parent, daemon=True).start()
    try:
        sys.exit(run())
    except (ImportError, ValueError, GLib.Error):
        sys.exit(4)
    except PermissionError:
        sys.exit(3)
