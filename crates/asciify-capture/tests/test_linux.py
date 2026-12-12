"""Exercise the helper without a desktop, D-Bus session, camera or real frames."""
import io
import os
from pathlib import Path
import runpy
import struct
import sys
import unittest
from unittest.mock import MagicMock, patch

HELPER = Path(__file__).parents[1] / "native" / "linux.py"


class LinuxTest(unittest.TestCase):
    def setUp(self):
        with patch.dict(sys.modules, {"gi": MagicMock(), "gi.repository": MagicMock()}):
            self.helper = runpy.run_path(str(HELPER))["run"].__globals__

    def test_x11_window_request_never_falls_back_to_root(self):
        with patch.dict(os.environ, {"DISPLAY": ":0"}, clear=True), patch.object(sys, "argv", ["-", "screen"]):
            portal = MagicMock()
            portal.open.side_effect = SystemExit(4)
            self.helper.update(Portal=lambda: portal, pick=lambda *_: "window")
            with self.assertRaises(SystemExit) as error:
                self.helper["run"]()
            self.assertEqual(error.exception.code, 4)
            portal.open.assert_called_once_with(2)
            portal.close.assert_called_once()
            self.helper["Gst"].parse_launch.assert_not_called()

    def test_monitor_response_rejected_for_window_only_request(self):
        cls = self.helper["Portal"]
        portal = cls.__new__(cls)
        portal.obj = MagicMock()
        portal.obj.Get.return_value = 3
        portal.bus = MagicMock()
        portal.service = "org.freedesktop.portal.Desktop"
        portal.cast = MagicMock()
        portal.ask = MagicMock(side_effect=[
            {"session_handle": "/stub"}, {}, {"streams": [(1, {"source_type": 1})]}
        ])
        with patch.dict(sys.modules, {"dbus": MagicMock()}), self.assertRaises(SystemExit) as error:
            portal.open(2)
        self.assertEqual(error.exception.code, 4)
        portal.cast.OpenPipeWireRemote.assert_not_called()

    def test_padded_video_meta_is_packed_without_padding(self):
        helper = self.helper
        output = io.BytesIO()
        pipeline = MagicMock()
        pipeline.get_bus.return_value.pop_filtered.side_effect = [None, True]
        helper["GLib"].MainContext.default.return_value.pending.return_value = False
        info = helper["GstVideo"].VideoInfo.new_from_caps.return_value
        info.width, info.height = 1, 2
        layout = helper["GstVideo"].buffer_get_video_meta.return_value
        layout.offset, layout.stride = [1], [6]
        data = pipeline.get_by_name.return_value.try_pull_sample.return_value.get_buffer.return_value
        pixels = b"xABCDxxEFGH"
        data.get_size.return_value = len(pixels)
        data.extract_dup.side_effect = lambda start, length: pixels[start:start+length]
        with patch.object(sys, "stdout", MagicMock(buffer=output)):
            self.assertEqual(helper["stream"](pipeline), 6)
        self.assertEqual(output.getvalue(), struct.pack("<II", 1, 2) + b"ABCDEFGH")


if __name__ == "__main__":
    unittest.main()
