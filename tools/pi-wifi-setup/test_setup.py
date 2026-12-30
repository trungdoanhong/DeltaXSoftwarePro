"""Offline tests. Never contact NetworkManager or touch the host Wi-Fi."""
import base64
import ctypes
import http.client
from http.server import HTTPServer
import json
import secrets
import sys
from threading import Thread
import time
import types
import unittest
from unittest.mock import Mock, patch

import portal

with patch.dict(sys.modules, dbus=types.SimpleNamespace(DBusException=OSError)):
    import manager


class MonitorTests(unittest.TestCase):
    def run_monitor(self, states):
        radio = Mock()
        radio.state.side_effect = states
        with patch.object(manager, "time") as clock, patch.object(manager, "setup") as offer:
            clock.monotonic.side_effect = lambda: clock.sleep.call_count * 2
            with self.assertRaises(StopIteration):
                manager.monitor(radio)
            return offer.call_count

    def test_no_hotspot_while_connected_blocked_or_temporarily_lost(self):
        self.assertEqual(self.run_monitor([100] * 50 + [20] * 50 + [30] * 15 + [100]), 0)

    def test_once_per_outage(self):
        self.assertEqual(self.run_monitor([30] * 60 + [100] + [30] * 20), 2)

    def test_allow_more_time_for_pending_dhcp(self):
        self.assertEqual(self.run_monitor([70] * 35), 0)
        self.assertEqual(self.run_monitor([70] * 40), 1)

    def test_failure_reopens_then_cleans_up(self):
        radio = Mock()
        radio.state.return_value = 30
        radio.join.side_effect = [RuntimeError(), None]
        attempts = [{"ssid": "example"}, {"ssid": "example"}]
        with patch.object(manager, "portal", side_effect=attempts) as show, \
                patch.object(manager.time, "sleep"):
            manager.setup(radio)
        self.assertEqual(radio.stop_ap.call_count, 2)
        self.assertEqual([a.args[3] for a in show.call_args_list], [False, True])
        self.assertEqual(attempts, [{}, {}])

    def test_cleanup_on_web_failure(self):
        radio = Mock()
        with patch.object(manager, "portal", side_effect=RuntimeError()), self.assertRaises(RuntimeError):
            manager.setup(radio)
        radio.stop_ap.assert_called_once()
        radio.join.assert_not_called()


class PortalTests(unittest.TestCase):
    def setUp(self):
        lib = "/opt/homebrew/lib/libsodium.dylib" if sys.platform == "darwin" else "libsodium.so.23"
        with patch.object(portal.ctypes, "CDLL", return_value=ctypes.CDLL(lib)):
            self.session = portal.Session(dict(networks=[], failed=False, test=False,
                                               deadline=time.monotonic() + 30))
        self.server = HTTPServer(("127.0.0.1", 0), portal.Handler)
        self.server.session = self.session
        worker = Thread(target=self.server.serve_forever, args=(0.03,), daemon=True)
        worker.start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)

    def send(self, path, host=portal.ADDRESS, data=None, origin="http://" + portal.ADDRESS):
        conn = http.client.HTTPConnection(*self.server.server_address, timeout=2)
        headers = {"Host": host, "Origin": origin, "Content-Type": "application/json"}
        conn.request("POST" if data else "GET", path, data, headers)
        res = conn.getresponse()
        result = res.status, res.getheader("Location"), res.read()
        conn.close()
        return result

    def test_captive_probes(self):
        for host, path in [("captive.apple.com", "/hotspot-detect.html"),
                           ("connectivitycheck.gstatic.com", "/generate_204"),
                           ("www.msftconnecttest.com", "/connecttest.txt")]:
            self.assertEqual(self.send(path, host)[:2], (302, "http://192.168.4.1/"))
        self.assertIn(b"join-form", self.send("/", "setup.deltax")[2])

    def test_sealed_request_and_rejections(self):
        config = json.loads(self.send("/api/setup")[2])
        sample = dict(ssid="Test Wi-Fi", password=secrets.token_hex(10))
        msg = json.dumps(sample).encode()
        box = self.session.box
        buf = ctypes.create_string_buffer(len(msg) + box.crypto_box_sealbytes())
        self.assertEqual(box.crypto_box_seal(buf, msg, ctypes.c_ulonglong(len(msg)),
                                             base64.b64decode(config["key"])), 0)
        data = json.dumps(dict(token=config["token"], box=base64.b64encode(buf.raw).decode()))
        self.assertEqual(self.send("/api/join", data=msg)[0], 400)
        self.assertEqual(self.send("/api/join", data=data, origin="http://example.org")[0], 403)
        self.session.config["test"] = True
        self.assertEqual(self.send("/api/join", data=data)[0], 403)
        self.assertIsNone(self.session.result)
        self.session.config["test"] = False
        self.assertEqual(self.send("/api/join", data=data)[0], 202)
        self.assertTrue(self.session.result == sample)


if __name__ == "__main__":
    unittest.main()
