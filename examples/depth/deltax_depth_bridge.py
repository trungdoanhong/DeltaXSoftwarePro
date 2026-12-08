"""A 3D camera for Delta X Software Pro: answers the Delta X 3D API with the depth pictures of
a RealSense camera, an Orbbec camera, or depth picture files.

    python deltax_depth_bridge.py --file bin.png --fx 580 --fy 580 --cx 320 --cy 240 --mm-per-unit 0.1
    python deltax_depth_bridge.py --folder pictures/        the newest depth PNG of the folder
    python deltax_depth_bridge.py --realsense               needs: pip install pyrealsense2
    python deltax_depth_bridge.py --orbbec                  needs: pip install pyorbbecsdk

It answers at http://127.0.0.1:8850 (--host, --port): in the app, choose the camera
"A 3D camera (Delta X 3D API)..." of a Vision job and give that address. Open the address in a
browser to see what it serves; `--try` prints one picture's size, lens and depths and ends.

A depth picture file is a 16-bit grey PNG, each pixel the distance from the camera in depth
units, 0 where nothing was measured. Its lens comes from the options or from a JSON file of the
same name next to it (bin.json for bin.png): {"fx": 580, "fy": 580, "cx": 320, "cy": 240,
"mmPerUnit": 0.1}.

The protocol (any language can speak it):
    GET /depth -> {"width": w, "height": h, "fx": .., "fy": .., "cx": .., "cy": ..,
                   "mmPerUnit": .., "depth": base64 of the 16-bit little-endian depths,
                   row by row from the top}
    GET /info  -> {"name": "...", "source": "..."}

Only Python's standard library for files; the camera makers' own libraries for cameras.
"""

import argparse
import base64
import json
import os
import struct
import sys
import threading
import zlib
from http.server import BaseHTTPRequestHandler, HTTPServer
from socketserver import ThreadingMixIn

DEFAULT_HOST = "127.0.0.1"
DEFAULT_PORT = 8850
LENS_KEYS = ("fx", "fy", "cx", "cy")


def log(*parts):
    print(*parts, file=sys.stderr, flush=True)


class Depth:
    """One depth picture: its size, its lens and its depths (16-bit little-endian bytes)."""

    def __init__(self, width, height, lens, mm_per_unit, data):
        self.width = width
        self.height = height
        self.lens = lens
        self.mm_per_unit = mm_per_unit
        self.data = data

    def answer(self):
        return {
            "width": self.width,
            "height": self.height,
            "fx": self.lens["fx"],
            "fy": self.lens["fy"],
            "cx": self.lens["cx"],
            "cy": self.lens["cy"],
            "mmPerUnit": self.mm_per_unit,
            "depth": base64.b64encode(self.data).decode("ascii"),
        }

    def summary(self):
        values = struct.unpack("<%dH" % (self.width * self.height), self.data)
        seen = [v for v in values if v]
        line = "%d x %d, fx %.1f fy %.1f cx %.1f cy %.1f, %.3g mm a unit" % (
            self.width, self.height, self.lens["fx"], self.lens["fy"], self.lens["cx"],
            self.lens["cy"], self.mm_per_unit)
        if not seen:
            return line + ", nothing measured"
        return line + ", %d%% measured, from %.1f to %.1f mm" % (
            100 * len(seen) // len(values), min(seen) * self.mm_per_unit,
            max(seen) * self.mm_per_unit)


# ───────────────────────────── depth picture files ─────────────────────────────

def read_png16(path):
    """Width, height and the 16-bit little-endian depths of a 16-bit grey PNG."""
    with open(path, "rb") as f:
        raw = f.read()
    if raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("%s is not a PNG" % path)
    at, idat, head = 8, [], None
    while at < len(raw):
        length, kind = struct.unpack(">I4s", raw[at:at + 8])
        body = raw[at + 8:at + 8 + length]
        at += 12 + length
        if kind == b"IHDR":
            head = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat.append(body)
        elif kind == b"IEND":
            break
    if head is None:
        raise ValueError("%s has no PNG header" % path)
    width, height, bits, colour, _, _, interlace = head
    if bits != 16 or colour != 0:
        raise ValueError("%s is not a 16-bit grey PNG (a depth picture): %d bits, colour type %d"
                         % (path, bits, colour))
    if interlace:
        raise ValueError("%s is interlaced: save it without interlacing" % path)
    rows = zlib.decompress(b"".join(idat))
    stride = width * 2
    out = bytearray(stride * height)
    prior = bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind = rows[start]
        line = bytearray(rows[start + 1:start + 1 + stride])
        if kind == 1:
            for i in range(2, stride):
                line[i] = (line[i] + line[i - 2]) & 0xFF
        elif kind == 2:
            for i in range(stride):
                line[i] = (line[i] + prior[i]) & 0xFF
        elif kind == 3:
            for i in range(stride):
                left = line[i - 2] if i >= 2 else 0
                line[i] = (line[i] + ((left + prior[i]) >> 1)) & 0xFF
        elif kind == 4:
            for i in range(stride):
                a = line[i - 2] if i >= 2 else 0
                b = prior[i]
                c = prior[i - 2] if i >= 2 else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                near = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[i] = (line[i] + near) & 0xFF
        elif kind != 0:
            raise ValueError("%s: unknown PNG filter %d" % (path, kind))
        # PNG keeps the high byte first; the Delta X 3D API wants the low byte first.
        swapped = bytearray(stride)
        swapped[0::2] = line[1::2]
        swapped[1::2] = line[0::2]
        out[y * stride:(y + 1) * stride] = swapped
        prior = line
    return width, height, bytes(out)


class Files:
    """A depth picture file, or the newest one of a folder, read again when it changes."""

    def __init__(self, file, folder, lens, mm_per_unit):
        self.file = file
        self.folder = folder
        self.lens = lens
        self.mm_per_unit = mm_per_unit
        self.kept = None
        self.lock = threading.Lock()

    def name(self):
        return "Depth picture files"

    def source(self):
        return self.file or self.folder

    def path(self):
        if self.file:
            return self.file
        pictures = [os.path.join(self.folder, n) for n in os.listdir(self.folder)
                    if n.lower().endswith(".png")]
        if not pictures:
            raise ValueError("no depth PNG in %s yet" % self.folder)
        return max(pictures, key=os.path.getmtime)

    def lens_of(self, path):
        lens = dict(self.lens)
        mm = self.mm_per_unit
        side = os.path.splitext(path)[0] + ".json"
        if os.path.exists(side):
            with open(side) as f:
                given = json.load(f)
            for key in LENS_KEYS:
                if key in given:
                    lens[key] = float(given[key])
            mm = float(given.get("mmPerUnit", mm if mm is not None else 1.0))
        missing = [k for k in LENS_KEYS if lens.get(k) is None]
        if missing:
            raise ValueError("the lens of %s is not known: give %s (options, or %s)"
                             % (path, ", ".join("--" + k for k in missing), side))
        return lens, (mm if mm is not None else 1.0)

    def take(self):
        with self.lock:
            path = self.path()
            stamp = (path, os.path.getmtime(path))
            if self.kept is None or self.kept[0] != stamp:
                width, height, data = read_png16(path)
                lens, mm = self.lens_of(path)
                self.kept = (stamp, Depth(width, height, lens, mm, data))
            return self.kept[1]


# ───────────────────────────── cameras ─────────────────────────────

class RealSense:
    """An Intel RealSense depth camera (pyrealsense2)."""

    def __init__(self, width, height):
        import pyrealsense2 as rs
        self.rs = rs
        self.pipe = rs.pipeline()
        config = rs.config()
        config.enable_stream(rs.stream.depth, width or 640, height or 480, rs.format.z16, 30)
        profile = self.pipe.start(config)
        scale = profile.get_device().first_depth_sensor().get_depth_scale()
        self.mm_per_unit = scale * 1000.0
        self.lock = threading.Lock()

    def name(self):
        return "RealSense"

    def source(self):
        return "Intel RealSense"

    def take(self):
        with self.lock:
            frame = self.pipe.wait_for_frames().get_depth_frame()
            i = frame.profile.as_video_stream_profile().intrinsics
            lens = {"fx": i.fx, "fy": i.fy, "cx": i.ppx, "cy": i.ppy}
            data = bytes(frame.get_data())
            if sys.byteorder == "big":
                data = swap16(data)
            return Depth(frame.get_width(), frame.get_height(), lens, self.mm_per_unit, data)


class Orbbec:
    """An Orbbec depth camera (pyorbbecsdk)."""

    def __init__(self):
        import pyorbbecsdk as ob
        self.ob = ob
        self.pipe = ob.Pipeline()
        config = ob.Config()
        profiles = self.pipe.get_stream_profile_list(ob.OBSensorType.DEPTH_SENSOR)
        config.enable_stream(profiles.get_default_video_stream_profile())
        self.pipe.start(config)
        self.lock = threading.Lock()

    def name(self):
        return "Orbbec"

    def source(self):
        return "Orbbec"

    def take(self):
        with self.lock:
            frames = None
            while frames is None or frames.get_depth_frame() is None:
                frames = self.pipe.wait_for_frames(1000)
            frame = frames.get_depth_frame()
            i = self.pipe.get_camera_param().depth_intrinsic
            lens = {"fx": i.fx, "fy": i.fy, "cx": i.cx, "cy": i.cy}
            data = bytes(frame.get_data())
            if sys.byteorder == "big":
                data = swap16(data)
            return Depth(frame.get_width(), frame.get_height(), lens, frame.get_depth_scale(), data)


def swap16(data):
    out = bytearray(len(data))
    out[0::2] = data[1::2]
    out[1::2] = data[0::2]
    return bytes(out)


# ───────────────────────────── answering the app ─────────────────────────────

class Server(ThreadingMixIn, HTTPServer):
    daemon_threads = True


def serve(camera, host, port):
    class Answer(BaseHTTPRequestHandler):
        def do_GET(self):
            path = self.path.split("?")[0]
            try:
                if path == "/depth":
                    self.reply(200, camera.take().answer())
                elif path in ("/info", "/"):
                    self.reply(200, {"name": camera.name(), "source": camera.source()})
                else:
                    self.reply(404, {"error": "ask GET /depth"})
            except Exception as e:  # what went wrong goes to the app, which shows it
                log("depth picture failed:", e)
                self.reply(503, {"error": str(e)})

        def reply(self, status, value):
            body = json.dumps(value).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = Server((host, port), Answer)
    log("%s answers the Delta X 3D API at http://%s:%d" % (camera.name(), host, server.server_port))
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    where = parser.add_mutually_exclusive_group(required=True)
    where.add_argument("--file", help="a depth picture (16-bit grey PNG)")
    where.add_argument("--folder", help="a folder of depth pictures: the newest is served")
    where.add_argument("--realsense", action="store_true", help="an Intel RealSense camera")
    where.add_argument("--orbbec", action="store_true", help="an Orbbec camera")
    for key in LENS_KEYS:
        parser.add_argument("--" + key, type=float, help="lens of the files, pixels")
    parser.add_argument("--mm-per-unit", type=float, help="mm in one depth unit of the files (1)")
    parser.add_argument("--width", type=int, help="RealSense picture width")
    parser.add_argument("--height", type=int, help="RealSense picture height")
    parser.add_argument("--host", default=os.environ.get("DELTAX_DEPTH_HOST", DEFAULT_HOST))
    parser.add_argument("--port", type=int,
                        default=int(os.environ.get("DELTAX_DEPTH_PORT", DEFAULT_PORT)))
    parser.add_argument("--try", dest="try_once", action="store_true",
                        help="print one picture's size, lens and depths, and end")
    args = parser.parse_args(argv)
    try:
        if args.file or args.folder:
            lens = {k: getattr(args, k) for k in LENS_KEYS}
            camera = Files(args.file, args.folder, lens, args.mm_per_unit)
        elif args.realsense:
            camera = RealSense(args.width, args.height)
        else:
            camera = Orbbec()
        if args.try_once:
            print(camera.take().summary())
            return 0
    except ImportError as e:
        log("the camera's library is missing (%s): install it with pip, see the top of this file" % e)
        return 1
    except (OSError, ValueError) as e:
        log(e)
        return 1
    serve(camera, args.host, args.port)
    return 0


if __name__ == "__main__":
    sys.exit(main())
