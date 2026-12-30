"""Small, unprivileged captive portal. Only its parent can change network settings."""
import base64
import ctypes
import json
import os
from pathlib import Path
import secrets
import socket
from socketserver import TCPServer
import sys
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

ROOT = Path(__file__).resolve().parent
ADDRESS = "192.168.4.1"
HOST = "setup.deltax"
ALLOWED = {ADDRESS, HOST, ADDRESS + ":80", HOST + ":80"}
TYPES = {"html": "text/html; charset=utf-8", "css": "text/css", "js": "text/javascript"}
ASSETS = {"/": "index.html", "/portal.css": "portal.css", "/portal.js": "portal.js",
          "/sodium.js": "sodium.js", "/sodium-wrappers.js": "sodium-wrappers.js"}


class Session:
    def __init__(self, config):
        self.config = config
        self.token = secrets.token_hex(24)
        self.box = ctypes.CDLL("libsodium.so.23")
        if self.box.sodium_init() < 0:
            raise RuntimeError("Wi-Fi encryption unavailable")
        self.public = ctypes.create_string_buffer(self.box.crypto_box_publickeybytes())
        self.private = ctypes.create_string_buffer(self.box.crypto_box_secretkeybytes())
        if self.box.crypto_box_keypair(self.public, self.private) != 0:
            raise RuntimeError("Session key unavailable")
        self.box.crypto_box_seal_open.argtypes = [
            ctypes.c_void_p, ctypes.c_void_p, ctypes.c_ulonglong,
            ctypes.c_void_p, ctypes.c_void_p]
        self.result = None

    def info(self):
        return dict(networks=self.config["networks"], failed=self.config["failed"],
                    key=base64.b64encode(self.public.raw).decode(), token=self.token,
                    remaining=max(0, int(self.config["deadline"] - time.monotonic())))

    def receive(self, body):
        packet = json.loads(body)
        if not isinstance(packet, dict) or packet.get("token") != self.token:
            raise ValueError()
        data = base64.b64decode(packet["box"], validate=True)
        length = len(data) - self.box.crypto_box_sealbytes()
        if length <= 0 or length > 1024:
            raise ValueError()
        message = ctypes.create_string_buffer(length)
        if self.box.crypto_box_seal_open(message, data, len(data), self.public, self.private):
            raise ValueError()
        obj = json.loads(message.raw)
        if not isinstance(obj, dict):
            raise ValueError()
        ssid, password = obj["ssid"], obj["password"]
        if not isinstance(ssid, str) or not isinstance(password, str):
            raise ValueError()
        if not 1 <= len(ssid.encode()) <= 32 or not 8 <= len(password.encode()) <= 63:
            raise ValueError()
        if not ssid.strip() or ssid == "DeltaX-Setup" or any(ord(c) < 32 for c in ssid + password):
            raise ValueError()
        self.result = {"ssid": ssid, "password": password}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def setup(self):
        self.request.settimeout(3)
        super().setup()

    def answer(self, status, payload=b"", mime="application/json", location=None):
        self.send_response(status)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Connection", "close")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Content-Security-Policy",
                         "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; "
                         "base-uri 'none'; frame-ancestors 'none'; form-action 'none'")
        if location:
            self.send_header("Location", location)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(payload)

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if self.headers.get("Host", "").lower() in ALLOWED:
            if path == "/api/setup":
                return self.answer(200, json.dumps(self.server.session.info()).encode())
            if path in ASSETS:
                name = ASSETS[path]
                return self.answer(200, (ROOT / name).read_bytes(), TYPES[name.split(".")[-1]])
        # Android, iOS and Windows check different HTTP URLs before opening the UI.
        self.answer(302, location="http://" + ADDRESS + "/")

    do_HEAD = do_GET

    def do_POST(self):
        host = self.headers.get("Host", "").lower()
        if (host not in ALLOWED or self.path != "/api/join"
                or self.headers.get("Origin") != "http://" + host
                or self.headers.get_content_type() != "application/json"
                or self.headers.get("Transfer-Encoding")
                or self.server.session.config["test"]):
            return self.answer(403, b'{"ok":false}')
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 2048:
                raise ValueError()
            self.server.session.receive(self.rfile.read(size))
        except (ValueError, TypeError, KeyError, RecursionError):
            return self.answer(400, b'{"ok":false}')
        self.answer(202, b'{"ok":true}')


class Portal(HTTPServer):
    def server_bind(self):
        self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, b"wlan0\0")
        # Avoid a reverse-DNS lookup while starting the captive DNS service.
        TCPServer.server_bind(self)

    def handle_error(self, request, client_address):
        pass


def serve():
    config = json.loads(sys.stdin.readline())
    with Portal((ADDRESS, 80), Handler) as server:
        # Never process untrusted requests with the privileges used for binding.
        os.setgroups([])
        os.setgid(65534)
        os.setuid(65534)
        server.session = Session(config)
        server.timeout = 0.5
        print("ready", flush=True)
        while time.monotonic() < config["deadline"]:
            server.handle_request()
            if server.session.result:
                # stdout is an anonymous pipe read only by the parent, never the journal.
                print(json.dumps(server.session.result), flush=True)
                return


if __name__ == "__main__":
    serve()
