"""DXV1: how an external detector talks to Delta X Software Pro (and Delta X Software).

The app listens on 127.0.0.1:8844. A detector connects, greets, then answers every picture
the app sends with the objects it sees on it, in pixels of that picture. The app does the
rest: camera calibration to robot millimetres, pick order, conveyors.

    app  -> "deltax\\n"
    det  -> "ExternalVision DXV1 job=<job name>\\n"     (or without " job=...": every job)
    det  -> {"type": "hello", "name": ..., "classes": {"0": "bottle", ...}}   (optional)
    app  -> {"type": "image", "frameId", "requestId", "trackingId", "width", "height",
             "encoding": "jpg", "payload": <base64 JPEG>, "job", "region", "scale"}
    det  -> {"type": "objects", "frameId", "requestId", "trackingId",
             "coordinateSpace": "image",
             "list": [{"type": 0, "x", "y", "w", "h", "angle", "confidence", "label"}]}

Every message is "DXV1 <number of bytes>\\n" followed by that many bytes of UTF-8 JSON.
Answer every picture exactly once, with its frameId, requestId and trackingId, even when
nothing is seen (an empty list). x, y: centre; w: the side along `angle`; h: the other side;
angle: degrees, clockwise on screen (y down), like OpenCV's RotatedRect. A box from YOLO
has angle 0 and w across.

Only the Python standard library. Python 3.8 or newer.
"""

import base64
import json
import os
import socket
import sys
import time

PROTOCOL = "DXV1"
DEFAULT_HOST = "127.0.0.1"
DEFAULT_PORT = 8844


def add_arguments(parser):
    """--host, --port and --job, defaulting to what the app gives a detector it starts."""
    parser.add_argument("--host", default=os.environ.get("DELTAX_DETECTOR_HOST", DEFAULT_HOST))
    parser.add_argument(
        "--port", type=int, default=int(os.environ.get("DELTAX_DETECTOR_PORT", DEFAULT_PORT))
    )
    parser.add_argument(
        "--job",
        default=os.environ.get("DELTAX_JOB", ""),
        help="serve only this vision job (empty: every job that has no detector of its own)",
    )


class Picture:
    """One picture the app sent."""

    def __init__(self, message):
        self.message = message
        self.width = int(message["width"])
        self.height = int(message["height"])
        self.job = message.get("job")
        # For a program (-3) or for the panel's preview (-1).
        self.for_program = message.get("trackingId") == -3

    def jpeg(self):
        return base64.b64decode(self.message["payload"])


def box(type_, x, y, w, h, angle=0.0, confidence=None, label=None):
    """One object for the answer, in pixels of the picture."""
    item = {"type": int(type_), "x": float(x), "y": float(y), "w": float(w), "h": float(h),
            "angle": float(angle)}
    if confidence is not None:
        item["confidence"] = max(0.0, min(1.0, float(confidence)))
    if label:
        item["label"] = str(label)
    return item


class Connection:
    def __init__(self, sock):
        self.sock = sock
        self.file = sock.makefile("rb")

    def send(self, message):
        payload = json.dumps(message, separators=(",", ":")).encode("utf-8")
        self.sock.sendall(("%s %d\n" % (PROTOCOL, len(payload))).encode("ascii") + payload)

    def receive(self):
        header = self.file.readline()
        if not header:
            return None
        parts = header.decode("ascii", "replace").split()
        if len(parts) != 2 or parts[0] != PROTOCOL:
            raise ValueError("unexpected header %r" % header)
        payload = self.file.read(int(parts[1]))
        return json.loads(payload.decode("utf-8"))


def connect(host, port, job="", name=None, classes=None):
    """Connect, greet, say hello. Raises OSError when the app is not listening."""
    sock = socket.create_connection((host, port), timeout=10)
    sock.settimeout(None)
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    conn = Connection(sock)
    greeting = conn.file.readline()
    if greeting.strip() != b"deltax":
        raise ValueError("this is not Delta X Software: it said %r" % greeting)
    hello = "ExternalVision %s" % PROTOCOL
    if job:
        hello += " job=%s" % job
    sock.sendall((hello + "\n").encode("utf-8"))
    if name or classes:
        message = {"type": "hello"}
        if name:
            message["name"] = name
        if classes:
            message["classes"] = {str(k): str(v) for k, v in classes.items()}
        conn.send(message)
    return conn


def serve(find, host=DEFAULT_HOST, port=DEFAULT_PORT, job="", name=None, classes=None,
          retry=True):
    """Answer every picture with find(picture) -> list of box(...). Connects again when the
    app goes away (it restarts, or the project changes) while `retry` is on."""
    while True:
        try:
            conn = connect(host, port, job, name, classes)
        except (OSError, ValueError) as e:
            if not retry:
                raise
            log("cannot connect to %s:%d (%s); trying again" % (host, port, e))
            time.sleep(2)
            continue
        log("connected to %s:%d%s" % (host, port, " for job " + job if job else ""))
        try:
            while True:
                message = conn.receive()
                if message is None:
                    break
                kind = message.get("type")
                if kind == "error":
                    # Turned away (another detector serves this job…): say why and stop.
                    log("the app says: %s" % message.get("message"))
                    return
                if kind != "image":
                    continue
                started = time.time()
                try:
                    found = find(Picture(message))
                except Exception as e:  # never leave the app waiting for an answer
                    log("finding failed: %s" % e)
                    found = []
                conn.send({
                    "type": "objects",
                    "protocol": PROTOCOL,
                    "schemaVersion": 1,
                    "frameId": message.get("frameId"),
                    "requestId": message.get("requestId"),
                    "trackingId": message.get("trackingId"),
                    "coordinateSpace": "image",
                    "list": found,
                })
                if message.get("trackingId") == -3:
                    log("%d objects in %.0f ms" % (len(found), (time.time() - started) * 1000))
        except (OSError, ValueError) as e:
            log("connection lost: %s" % e)
        if not retry:
            return
        log("the app went away; connecting again")
        time.sleep(1)


def log(text):
    print(text, flush=True)
    sys.stdout.flush()
