"""Make a detector for Delta X Software Pro in a few lines: write a function that gets the
picture and returns boxes, then call serve().

    import deltax_detector as dx

    def find(picture):
        image = picture.image()            # a Pillow image (or picture.bgr() for OpenCV)
        # ... find the objects ...
        return [dx.box(0, 120, 80, 200, 140, confidence=0.9, label="bottle")]

    dx.serve(find, name="My detector", classes={0: "bottle"})

Only Python's standard library: copy this one file next to your script. Pillow is needed for
picture.image(), OpenCV and NumPy for picture.bgr().

The app starts your script with the address to answer at (--host, --port, or the variables
DELTAX_DETECTOR_HOST and DELTAX_DETECTOR_PORT). Started by hand it answers at
http://127.0.0.1:8765: give the job that address.

Try find() on pictures without the app (the app saves them with "Save a sample picture"):

    python detector.py --try                 every picture in samples/ next to the script
    python detector.py --try part.jpg more/  these pictures, and those in these folders

It prints what find() returned, checks it as the app would, and draws the boxes into tried/
(with Pillow). It ends with status 1 when find() failed or returned something the app refuses.

The protocol (any language can speak it, see README.md):
    GET  /info    -> {"name": "...", "classes": {"0": "bottle"}}
    POST /detect?job=<job>&width=<w>&height=<h>, a JPEG
                  -> {"objects": [{"class": 0, "box": [x1, y1, x2, y2], "confidence": 0.9}]}
"""

import io
import json
import os
import socketserver
import sys
import time
import traceback
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlparse

__all__ = ["Picture", "box", "rbox", "serve", "try_pictures", "add_arguments", "log"]

DEFAULT_HOST = "127.0.0.1"
DEFAULT_PORT = 8765


def log(*parts):
    """Print a line the app shows under the detector (Output)."""
    print(*parts, file=sys.stderr, flush=True)


class Picture:
    """The picture of the job's search area, as the app sent it (a JPEG).

    Boxes are in pixels of this picture: origin top left, x to the right, y down.
    """

    def __init__(self, jpeg, job, width, height):
        self.jpeg = jpeg
        self.job = job
        self.width = width
        self.height = height

    def image(self):
        """The picture as a Pillow image, RGB."""
        from PIL import Image

        return Image.open(io.BytesIO(self.jpeg)).convert("RGB")

    def bgr(self):
        """The picture as an OpenCV (NumPy) array, BGR."""
        import cv2
        import numpy as np

        return cv2.imdecode(np.frombuffer(self.jpeg, dtype=np.uint8), cv2.IMREAD_COLOR)


def _extra(found, confidence, label):
    if confidence is not None:
        found["confidence"] = max(0.0, min(1.0, float(confidence)))
    if label is not None:
        found["label"] = str(label)
    return found


def box(cls, x1, y1, x2, y2, confidence=None, label=None):
    """An object in a box with straight sides (what YOLO gives): its corners, pixels."""
    x1, x2 = sorted((float(x1), float(x2)))
    y1, y2 = sorted((float(y1), float(y2)))
    return _extra({"class": int(cls), "box": [x1, y1, x2, y2]}, confidence, label)


def rbox(cls, cx, cy, w, h, angle, confidence=None, label=None):
    """An object in a turned box: its centre, side w (along angle), side h, and angle in
    degrees, clockwise on screen (OpenCV's RotatedRect; YOLO OBB in degrees)."""
    return _extra(
        {"class": int(cls),
         "rbox": {"cx": float(cx), "cy": float(cy), "w": abs(float(w)), "h": abs(float(h)),
                  "angle": float(angle)}},
        confidence, label)


def add_arguments(parser):
    """Add --host and --port (the app passes them) to an argparse parser."""
    parser.add_argument("--host", default=os.environ.get("DELTAX_DETECTOR_HOST", DEFAULT_HOST),
                        help="address to answer at (default %(default)s)")
    parser.add_argument("--port", type=int,
                        default=int(os.environ.get("DELTAX_DETECTOR_PORT", DEFAULT_PORT)),
                        help="port to answer at (default %(default)s)")


def _address(host, port):
    if host is None or port is None:
        # Arguments the script did not read itself: --host H --port P anywhere in argv.
        argv = sys.argv[1:]
        for i, arg in enumerate(argv[:-1]):
            if arg == "--host" and host is None:
                host = argv[i + 1]
            if arg == "--port" and port is None:
                port = argv[i + 1]
    host = host or os.environ.get("DELTAX_DETECTOR_HOST", DEFAULT_HOST)
    port = int(port or os.environ.get("DELTAX_DETECTOR_PORT", DEFAULT_PORT))
    return host, port


def _classes(classes):
    if classes is None:
        return {}
    if isinstance(classes, (list, tuple)):
        return {str(i): str(label) for i, label in enumerate(classes)}
    return {str(int(k)): str(v) for k, v in dict(classes).items()}


class _Server(HTTPServer):
    """HTTPServer without its name lookup: socket.getfqdn() can take many seconds (a slow or
    missing DNS), and the app waits for the detector meanwhile."""

    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


def serve(find, name=None, classes=None, host=None, port=None):
    """Answer the app's pictures with find(picture) until the app stops the script.

    find gets a Picture and returns a list of box()/rbox() (an empty list when it sees
    nothing). name and classes (dict number -> label, or a list) show in the app, where each
    class can become a part. An exception in find is shown in the app, and the next picture
    is tried again.

    With --try on the command line it answers no one: it runs find on pictures instead (see
    try_pictures) and ends.
    """
    info = {"name": name or os.path.basename(sys.argv[0]), "classes": _classes(classes)}
    if "--try" in sys.argv[1:]:
        raise SystemExit(try_pictures(find, _try_paths(), info["classes"], _argument("--job")))
    host, port = _address(host, port)

    class Handler(BaseHTTPRequestHandler):
        server_version = "DeltaXDetector/1"

        def _answer(self, status, value):
            body = json.dumps(value).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = urlparse(self.path).path.rstrip("/")
            if path in ("/info", ""):
                self._answer(200, info)
            else:
                self._answer(404, {"error": "unknown path " + path})

        def do_POST(self):
            url = urlparse(self.path)
            if url.path.rstrip("/") != "/detect":
                self._answer(404, {"error": "unknown path " + url.path})
                return
            query = parse_qs(url.query)
            jpeg = self.rfile.read(int(self.headers.get("Content-Length") or 0))
            picture = Picture(
                jpeg,
                query.get("job", [""])[0],
                int(query.get("width", ["0"])[0]),
                int(query.get("height", ["0"])[0]),
            )
            try:
                found = find(picture)
                objects = list(found or [])
                json.dumps(objects)
            except (TypeError, ValueError) as e:
                if "JSON serializable" not in str(e):
                    traceback.print_exc()
                    self._answer(500, {"error": "%s: %s" % (type(e).__name__, e)})
                    return
                log("find() returned something that is not plain numbers:", e)
                self._answer(500, {"error": "find() returned %s: use plain numbers, e.g. "
                                            "float(x)" % e})
                return
            except Exception as e:  # shown in the app; the detector keeps answering
                traceback.print_exc()
                self._answer(500, {"error": "%s: %s" % (type(e).__name__, e)})
                return
            self._answer(200, {"objects": objects})

        def log_message(self, format, *args):
            # One line per picture would bury what matters: only errors are printed.
            pass

        def log_error(self, format, *args):
            log("detector:", format % args)

    for attempt in range(10):
        try:
            server = _Server((host, port), Handler)
            break
        except OSError as e:
            # The app's previous run may hold the port for a moment.
            if attempt == 9:
                raise SystemExit("cannot answer at %s:%d: %s" % (host, port, e))
            log("cannot answer at %s:%d yet (%s); trying again" % (host, port, e))
            time.sleep(1)
    log("%s answers at http://%s:%d" % (info["name"], host, port))
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


# --- Trying find() without the app -------------------------------------------------------

_PICTURE_FILES = (".jpg", ".jpeg", ".png", ".bmp")
_MAX_OBJECTS = 10000
_MAX_TEXT = 256


def _argument(flag):
    argv = sys.argv[1:]
    for i, arg in enumerate(argv[:-1]):
        if arg == flag:
            return argv[i + 1]
    return None


def _try_paths():
    """The pictures and folders after --try (up to the next --option); samples/ by default."""
    argv = sys.argv[1:]
    paths = []
    for arg in argv[argv.index("--try") + 1:]:
        if arg.startswith("--"):
            break
        paths.append(arg)
    if not paths:
        here = os.path.dirname(os.path.abspath(sys.argv[0]))
        paths = [os.path.join(here, "samples")]
    return paths


def _pictures(paths):
    found = []
    for path in paths:
        if os.path.isdir(path):
            for name in sorted(os.listdir(path)):
                if name.lower().endswith(_PICTURE_FILES):
                    found.append(os.path.join(path, name))
        else:
            found.append(path)
    return found


def _size(data):
    """Width and height of a JPEG or PNG, from its header (no Pillow needed)."""
    if data[:8] == b"\x89PNG\r\n\x1a\n" and len(data) >= 24:
        return int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big")
    if data[:2] == b"\xff\xd8":
        i = 2
        while i + 9 < len(data):
            if data[i] != 0xFF:
                i += 1
                continue
            marker = data[i + 1]
            if marker == 0xFF:
                i += 1
                continue
            if marker == 0x01 or 0xD0 <= marker <= 0xD9:
                i += 2
                continue
            if 0xC0 <= marker <= 0xCF and marker not in (0xC4, 0xC8, 0xCC):
                height = int.from_bytes(data[i + 5:i + 7], "big")
                width = int.from_bytes(data[i + 7:i + 9], "big")
                return width, height
            i += 2 + int.from_bytes(data[i + 2:i + 4], "big")
    try:
        from PIL import Image

        return Image.open(io.BytesIO(data)).size
    except Exception:
        return None


def _as_jpeg(data):
    """The picture as the app sends it, a JPEG (other files are converted with Pillow)."""
    if data[:2] == b"\xff\xd8":
        return data
    try:
        from PIL import Image

        out = io.BytesIO()
        Image.open(io.BytesIO(data)).convert("RGB").save(out, "JPEG", quality=90)
        return out.getvalue()
    except Exception:
        return data


def _number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and value == value \
        and value not in (float("inf"), float("-inf"))


def check_object(item):
    """Why the app would refuse this object, or None. Same rules as the app."""
    if not isinstance(item, dict):
        return "an object must be a dict, made with dx.box() or dx.rbox()"
    cls = item.get("class")
    if not _number(cls) or float(cls) != int(cls):
        return '"class" must be a whole number'
    confidence = item.get("confidence")
    if confidence is not None and (not _number(confidence) or not 0 <= confidence <= 1):
        return '"confidence" must be between 0 and 1'
    label = item.get("label")
    if label is not None and (not isinstance(label, str) or len(label.encode("utf-8")) > _MAX_TEXT):
        return '"label" must be a short text'
    has_box, has_rbox = "box" in item, "rbox" in item
    if has_box and has_rbox:
        return 'give "box" or "rbox", not both'
    if has_box:
        b = item["box"]
        if not isinstance(b, (list, tuple)) or len(b) != 4 or not all(_number(v) for v in b):
            return '"box" must be 4 numbers'
        if b[2] < b[0] or b[3] < b[1]:
            return '"box" is [x1, y1, x2, y2] with x2 >= x1 and y2 >= y1'
        return None
    if has_rbox:
        r = item["rbox"]
        if isinstance(r, dict):
            for key in ("cx", "cy", "w", "h", "angle"):
                if not _number(r.get(key)):
                    return '"rbox.%s" must be a number' % key
            sides = (r["w"], r["h"])
        elif isinstance(r, (list, tuple)) and len(r) == 5 and all(_number(v) for v in r):
            sides = (r[2], r[3])
        else:
            return '"rbox" must be {"cx", "cy", "w", "h", "angle"} or 5 numbers'
        if sides[0] < 0 or sides[1] < 0:
            return 'the sides of "rbox" cannot be negative'
        return None
    return 'give its "box" [x1, y1, x2, y2] or its "rbox"'


def _corners(item):
    """The 4 corners of an object's box, pixels (y down, angle clockwise on screen)."""
    import math

    if "box" in item:
        x1, y1, x2, y2 = item["box"]
        return [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
    r = item["rbox"]
    cx, cy, w, h, angle = (r["cx"], r["cy"], r["w"], r["h"], r["angle"]) if isinstance(r, dict) else r
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    corners = []
    for dx_, dy_ in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
        u, v = dx_ * w / 2, dy_ * h / 2
        corners.append((cx + u * c - v * s, cy + u * s + v * c))
    return corners


def _centre(item):
    points = _corners(item)
    return sum(p[0] for p in points) / 4, sum(p[1] for p in points) / 4


def _draw(jpeg, objects, classes, out):
    """The picture with the boxes drawn, into out. False without Pillow."""
    try:
        from PIL import Image, ImageDraw
    except ImportError:
        return False
    image = Image.open(io.BytesIO(jpeg)).convert("RGB")
    pen = ImageDraw.Draw(image)
    colours = [(34, 197, 94), (59, 130, 246), (245, 158, 11), (236, 72, 153), (20, 184, 166),
               (168, 85, 247)]
    width = max(2, image.width // 300)
    for item in objects:
        colour = colours[int(item["class"]) % len(colours)]
        points = _corners(item)
        pen.line(points + points[:1], fill=colour, width=width)
        x, y = _centre(item)
        pen.line([(x - 6, y), (x + 6, y)], fill=colour, width=width)
        pen.line([(x, y - 6), (x, y + 6)], fill=colour, width=width)
        name = item.get("label") or classes.get(str(int(item["class"]))) or str(item["class"])
        if item.get("confidence") is not None:
            name += " %.0f%%" % (100 * item["confidence"])
        top = min(p[1] for p in points)
        left = min(p[0] for p in points)
        pen.text((left + 2, max(0, top - 12)), name, fill=colour)
    image.save(out, "JPEG", quality=90)
    return True


def try_pictures(find, paths, classes=None, job=None):
    """Run find on each picture in paths (files or folders) the way the app would, print what
    it returned and what the app would refuse, draw the boxes into tried/. Returns 0 when
    every picture went through, 1 otherwise."""
    classes = _classes(classes)
    pictures = _pictures(paths)
    if not pictures:
        print("No pictures in %s. Save some in the app (Vision, step Parts, Save a sample "
              "picture) or give their paths: --try part.jpg" % ", ".join(paths))
        return 1
    tried = os.path.join(os.path.dirname(os.path.abspath(sys.argv[0])), "tried")
    failed = 0
    drawn = None
    for path in pictures:
        try:
            with open(path, "rb") as f:
                data = f.read()
        except OSError as e:
            print("%s: cannot read it (%s)" % (path, e))
            failed += 1
            continue
        size = _size(data)
        if size is None:
            print("%s: not a picture this can read (JPEG or PNG)" % path)
            failed += 1
            continue
        jpeg = _as_jpeg(data)
        picture = Picture(jpeg, job or "try", size[0], size[1])
        started = time.time()
        try:
            objects = list(find(picture) or [])
        except Exception:
            print("%s: find() failed, the app would count this picture as failed:" % path)
            traceback.print_exc(file=sys.stdout)
            failed += 1
            continue
        ms = 1000 * (time.time() - started)
        problems = []
        if len(objects) > _MAX_OBJECTS:
            problems.append("more than %d objects" % _MAX_OBJECTS)
        for i, item in enumerate(objects):
            why = check_object(item)
            if why:
                problems.append("object %d: %s" % (i, why))
        try:
            json.dumps({"objects": objects})
        except (TypeError, ValueError) as e:
            problems.append("the answer is not JSON (%s): use plain numbers, e.g. float(x)" % e)
        print("%s: %dx%d, %d object(s), %.0f ms" % (path, size[0], size[1], len(objects), ms))
        if problems:
            failed += 1
            for why in problems:
                print("  REFUSED by the app: " + why)
            continue
        for item in objects:
            x, y = _centre(item)
            name = item.get("label") or classes.get(str(int(item["class"]))) or ""
            edge = any(px < 1 or py < 1 or px > size[0] - 1 or py > size[1] - 1
                       for px, py in _corners(item))
            print("  class %s%s at (%.0f, %.0f), confidence %s%s  %s" % (
                item["class"], " (%s)" % name if name else "", x, y,
                "%.2f" % item["confidence"] if item.get("confidence") is not None else "1",
                ", touches the edge: the app marks it unclear" if edge else "",
                json.dumps({k: v for k, v in item.items() if k in ("box", "rbox")})))
        if drawn is not False:
            os.makedirs(tried, exist_ok=True)
            out = os.path.join(tried, os.path.splitext(os.path.basename(path))[0] + ".jpg")
            drawn = _draw(jpeg, objects, classes, out)
            if drawn:
                print("  drawn: " + out)
    if drawn is False:
        print("(python -m pip install pillow to see the boxes drawn into tried/)")
    print("%d picture(s), %d failed" % (len(pictures), failed))
    return 1 if failed else 0
