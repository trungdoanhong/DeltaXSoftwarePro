"""Fallback AP for a single Raspberry Pi Wi-Fi radio managed by NetworkManager."""
import contextlib
import json
from pathlib import Path
import select
import signal
import subprocess
import sys
import time
import uuid

import dbus

BASE = Path(__file__).resolve().parent
IFACE = "wlan0"
AP_ID = "DeltaX-Setup"
AP_UUID = "b67ec32b-a96f-4005-99ef-7c3894d102f5"
ADDRESS = "192.168.4.1"
DELAY = 30
WINDOW = 300
NM = "org.freedesktop.NetworkManager"
DEVICE = NM + ".Device"
WIRELESS = DEVICE + ".Wireless"
ACTIVE = NM + ".Connection.Active"
CONNECTION = NM + ".Settings.Connection"


def run(*args, **kwargs):
    return subprocess.run(args, timeout=15, **kwargs)


def remove_guards():
    if run("nft", "list", "table", "inet", "dx_setup",
           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
        run("nft", "delete", "table", "inet", "dx_setup", check=True)


def guard():
    run("nft", "-f", str(BASE / "guard.nft"), check=True)


class Wifi:
    def __init__(self):
        self.bus = dbus.SystemBus()
        self.nm = self.interface("/org/freedesktop/NetworkManager", NM)
        self.settings = self.interface("/org/freedesktop/NetworkManager/Settings", NM + ".Settings")
        self.dev = self.nm.GetDeviceByIpIface(IFACE)

    def interface(self, path, name):
        return dbus.Interface(self.bus.get_object(NM, path), name)

    def prop(self, path, interface, name):
        return self.interface(path, dbus.PROPERTIES_IFACE).Get(interface, name)

    def active(self):
        path = self.prop(self.dev, DEVICE, "ActiveConnection")
        return None if path == "/" else str(self.prop(path, ACTIVE, "Uuid"))

    def state(self):
        return int(self.prop(self.dev, DEVICE, "State"))

    def stop_ap(self):
        for path in self.settings.ListConnections():
            profile = self.interface(path, CONNECTION)
            if profile.GetSettings()["connection"]["uuid"] == AP_UUID:
                profile.Delete()
                break
        for _ in range(24):
            # NM can report the profile gone before the driver leaves AP mode.
            if self.active() != AP_UUID and int(self.prop(self.dev, WIRELESS, "Mode")) != 3:
                remove_guards()
                return
            time.sleep(0.25)
        raise RuntimeError("Setup hotspot still active")

    def scan(self):
        with contextlib.suppress(dbus.DBusException):
            self.interface(self.dev, WIRELESS).RequestScan(dbus.Dictionary(signature="sv"))

    def networks(self):
        result = {}
        for ap in self.prop(self.dev, WIRELESS, "AccessPoints"):
            try:
                props = self.interface(ap, dbus.PROPERTIES_IFACE).GetAll(NM + ".AccessPoint")
                name = bytes(props["Ssid"]).decode()
                flags = int(props["RsnFlags"])
                if not name or name == AP_ID or not flags & (0x100 | 0x400):
                    continue
                security = "WPA2" if flags & 0x100 else "WPA3"
                signal_level = int(props["Strength"])
                if name not in result or signal_level > result[name]["signal"]:
                    result[name] = dict(ssid=name, signal=signal_level, security=security)
            except (dbus.DBusException, UnicodeError):
                continue
        return sorted(result.values(), key=lambda n: -n["signal"])[:48]

    def activate(self, profile, timeout):
        path = self.settings.AddConnectionUnsaved(dbus.Dictionary(profile, signature="sa{sv}"))
        connection = self.interface(path, CONNECTION)
        try:
            active = self.nm.ActivateConnection(path, self.dev, "/")
            end = time.monotonic() + timeout
            while time.monotonic() < end:
                state = int(self.prop(active, ACTIVE, "State"))
                if state == 2:
                    return connection
                if state > 2:
                    break
                time.sleep(0.5)
            raise RuntimeError("Network activation failed")
        except BaseException:
            with contextlib.suppress(dbus.DBusException):
                connection.Delete()
            raise

    def start_ap(self):
        guard()
        self.activate({
            "connection": {"id": AP_ID, "uuid": AP_UUID, "type": "802-11-wireless",
                           "interface-name": IFACE, "autoconnect": False},
            "802-11-wireless": {"ssid": dbus.ByteArray(AP_ID.encode()), "mode": "ap",
                                "band": "bg", "channel": dbus.UInt32(6)},
            "ipv4": {"method": "manual", "never-default": True,
                     "address-data": dbus.Array([dbus.Dictionary(
                         {"address": ADDRESS, "prefix": dbus.UInt32(24)}, signature="sv"
                     )], signature="a{sv}")},
            "ipv6": {"method": "disabled"},
        }, 15)

    def join(self, request, networks):
        name = request["ssid"]
        sae = any(n["ssid"] == name and n["security"] == "WPA3" for n in networks)
        uid = str(uuid.uuid4())
        profile = {
            "connection": {"id": "Wi-Fi " + name + " " + uid[:6], "uuid": uid,
                           "type": "802-11-wireless", "autoconnect": False},
            "802-11-wireless": {"ssid": dbus.ByteArray(name.encode()), "mode": "infrastructure",
                                "hidden": not any(n["ssid"] == name for n in networks),
                                "security": "802-11-wireless-security"},
            "802-11-wireless-security": {"key-mgmt": "sae" if sae else "wpa-psk",
                                         "psk": request["password"], "psk-flags": dbus.UInt32(0)},
            "ipv4": {"method": "auto", "may-fail": False},
            "ipv6": {"method": "auto"},
        }
        trial = self.activate(profile, 42)
        try:
            profile["connection"]["autoconnect"] = True
            trial.Update(dbus.Dictionary(profile, signature="sa{sv}"))
        except BaseException:
            trial.Delete()
            raise


@contextlib.contextmanager
def child(*cmd, **kwargs):
    with subprocess.Popen(cmd, **kwargs) as proc:
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(4)
                except subprocess.TimeoutExpired:
                    proc.kill()


def portal(wifi, networks, deadline, failed, test):
    options = dict(networks=networks, deadline=deadline, failed=failed, test=test)
    with child("dnsmasq", "--keep-in-foreground", "--conf-file=" + str(BASE / "dnsmasq.conf")) as dns, \
            child("/usr/bin/python3", "-I", str(BASE / "portal.py"),
                  stdin=subprocess.PIPE, stdout=subprocess.PIPE) as web:
        web.stdin.write((json.dumps(options) + "\n").encode())
        web.stdin.close()
        if not select.select([web.stdout], [], [], 5)[0] or web.stdout.readline() != b"ready\n":
            raise RuntimeError("Portal did not start")
        print("Setup hotspot ready", flush=True)
        while time.monotonic() < deadline and wifi.active() == AP_UUID:
            if dns.poll() is not None:
                raise RuntimeError("Setup DNS stopped")
            if select.select([web.stdout], [], [], 1)[0]:
                line = web.stdout.readline()
                if line:
                    time.sleep(1.5)
                    return json.loads(line)
                if time.monotonic() < deadline:
                    raise RuntimeError("Portal stopped")
                break
    return None


def setup(wifi, test=False):
    deadline = time.monotonic() + (28 if test else WINDOW)
    failed = False
    while time.monotonic() < deadline:
        if not test and wifi.state() == 100:
            return
        networks = wifi.networks()
        try:
            wifi.start_ap()
            request = portal(wifi, networks, deadline, failed, test)
        finally:
            wifi.stop_ap()
        if test or not request:
            return
        try:
            wifi.join(request, networks)
            print("Joined Wi-Fi and saved the profile", flush=True)
            return
        except (dbus.DBusException, RuntimeError):
            failed = True
            print("Could not join Wi-Fi, returning to setup", flush=True)
        finally:
            request.clear()
        wifi.scan()
        time.sleep(3)


def monitor(wifi):
    start = None
    offered = False
    while True:
        state = wifi.state()
        if state == 100:
            start = None
            offered = False
        elif state < 30:
            # Respect a disabled, unmanaged or blocked radio.
            start = None
        elif not offered:
            if start is None:
                start = time.monotonic()
                wifi.scan()
            elapsed = time.monotonic() - start
            if elapsed >= DELAY and (state == 30 or elapsed >= DELAY + 45):
                setup(wifi)
                # Bound the open window even if no saved networks are in range.
                # Re-arm after a successful connection, service restart or reboot.
                offered = True
        time.sleep(2)


if __name__ == "__main__":
    def terminate(*_):
        raise SystemExit(0)

    signal.signal(signal.SIGTERM, terminate)
    try:
        radio = Wifi()
        if "--cleanup" in sys.argv:
            radio.stop_ap()
        elif "--test-ap" in sys.argv:
            if radio.state() != 100:
                raise RuntimeError("Test requires an active station")
            setup(radio, test=True)
        else:
            radio.stop_ap()
            monitor(radio)
    except Exception as error:
        # D-Bus errors can include configuration data. Keep them out of logs.
        print("Wi-Fi setup stopped:", type(error).__name__, file=sys.stderr)
        sys.exit(1)
