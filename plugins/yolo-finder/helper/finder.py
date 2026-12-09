"""The helper program of Delta X YOLO Finder: a Delta X detector (the API Vision speaks) that
runs a YOLO model, and takes a new model from the plugin's page.

The app starts it with --port and the variables DELTAX_PLUGIN and DELTAX_PLUGIN_DATA (a folder
kept when the plugin is updated, where the model is kept as model.pt).

    GET  /info               the name and the classes, for Vision
    POST /detect             one picture (JPEG), as Vision sends it
    GET  /state              the model in use
    POST /model?name=N       a new model (.pt): it is checked by loading it, then kept

Needs Ultralytics. When this Python has none, it runs itself again with the Python of
DELTAX_YOLO_PYTHON, or of ~/.deltax/yolo (python3 -m venv ~/.deltax/yolo, then
~/.deltax/yolo/bin/pip install ultralytics).
"""

import argparse
import json
import os
import shutil
import sys
import threading
import time
import traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse


def python_with_ultralytics():
    try:
        import ultralytics  # noqa: F401
        return
    except ImportError:
        pass
    if os.environ.get("DELTAX_YOLO_AGAIN"):
        raise SystemExit("this Python has no Ultralytics either: " + sys.executable)
    home = os.path.expanduser("~")
    for candidate in (os.environ.get("DELTAX_YOLO_PYTHON"),
                      os.path.join(home, ".deltax", "yolo", "bin", "python"),
                      os.path.join(home, ".deltax", "yolo", "Scripts", "python.exe")):
        if candidate and os.path.exists(candidate):
            os.environ["DELTAX_YOLO_AGAIN"] = "1"
            os.execv(candidate, [candidate] + sys.argv)
    raise SystemExit("Ultralytics is missing. Install it once: python3 -m venv ~/.deltax/yolo && "
                     "~/.deltax/yolo/bin/pip install ultralytics (or set DELTAX_YOLO_PYTHON).")


python_with_ultralytics()

import deltax_detector as dx  # noqa: E402
from ultralytics import YOLO  # noqa: E402

MAX_MODEL = 512 * 1024 * 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    dx.add_arguments(parser)
    parser.add_argument("--conf", type=float, default=0.25)
    parser.add_argument("--imgsz", type=int, default=640)
    parser.add_argument("--device", default=None, help="cpu, 0 (first GPU), mps…")
    args = parser.parse_args()
    data = os.environ.get("DELTAX_PLUGIN_DATA") or os.getcwd()
    os.makedirs(data, exist_ok=True)
    path = os.path.join(data, "model.pt")
    about_path = os.path.join(data, "model.json")
    lock = threading.Lock()
    state = {"model": None, "about": {}}

    def load(file):
        model = YOLO(file)
        return model, {str(k): str(v) for k, v in model.names.items()}

    if os.path.exists(path):
        try:
            model, classes = load(path)
            about = json.load(open(about_path)) if os.path.exists(about_path) else {}
            state.update(model=model, about=dict(about, classes=classes))
            dx.log("model %s, classes %s" % (about.get("name", "model.pt"), ", ".join(classes.values())))
        except Exception as e:
            dx.log("the kept model does not load: %s" % e)
    else:
        dx.log("no model yet: load one in the plugin's page")

    def find(picture):
        with lock:
            model = state["model"]
        if model is None:
            raise RuntimeError("no model yet: load one in the Delta X YOLO Finder page")
        result = model.predict(picture.image(), conf=args.conf, imgsz=args.imgsz, device=args.device,
                               verbose=False)[0]
        found = []
        if getattr(result, "obb", None) is not None:
            for (cx, cy, w, h, r), c, s in zip(result.obb.xywhr.tolist(), result.obb.cls.tolist(),
                                               result.obb.conf.tolist()):
                found.append(dx.rbox(int(c), cx, cy, w, h, r * 57.29577951308232, confidence=s))
        else:
            for (x1, y1, x2, y2), c, s in zip(result.boxes.xyxy.tolist(), result.boxes.cls.tolist(),
                                              result.boxes.conf.tolist()):
                found.append(dx.box(int(c), x1, y1, x2, y2, confidence=s))
        return found

    class Handler(BaseHTTPRequestHandler):
        server_version = "DeltaXYoloFinder/1"

        def _answer(self, code, value):
            body = json.dumps(value).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def _state(self):
            with lock:
                about = dict(state["about"])
            return {"model": about.get("name"), "classes": about.get("classes", {}), "at": about.get("at")}

        def do_GET(self):
            route = urlparse(self.path).path.rstrip("/")
            if route in ("", "/info"):
                s = self._state()
                self._answer(200, {"name": "YOLO " + (s["model"] or "(no model)"), "classes": s["classes"]})
            elif route == "/state":
                self._answer(200, self._state())
            else:
                self._answer(404, {"error": "unknown path " + route})

        def do_POST(self):
            url = urlparse(self.path)
            route = url.path.rstrip("/")
            query = parse_qs(url.query)
            size = int(self.headers.get("Content-Length") or 0)
            if route == "/detect":
                picture = dx.Picture(self.rfile.read(size), query.get("job", [""])[0],
                                     int(query.get("width", ["0"])[0]), int(query.get("height", ["0"])[0]))
                try:
                    self._answer(200, {"objects": find(picture)})
                except Exception as e:  # shown in the app; the next picture is tried again
                    self._answer(500, {"error": "%s: %s" % (type(e).__name__, e)})
            elif route == "/model":
                if size <= 0 or size > MAX_MODEL:
                    self._answer(400, {"error": "send the .pt file as the body (at most 512 MB)"})
                    return
                name = os.path.basename(query.get("name", ["model.pt"])[0]) or "model.pt"
                fresh = os.path.join(data, "model.new.pt")
                with open(fresh, "wb") as f:
                    f.write(self.rfile.read(size))
                try:
                    model, classes = load(fresh)
                except Exception as e:
                    os.remove(fresh)
                    traceback.print_exc()
                    self._answer(400, {"error": "this is not a YOLO model Ultralytics can load: %s" % e})
                    return
                shutil.move(fresh, path)
                about = {"name": name, "at": int(time.time() * 1000)}
                with open(about_path, "w") as f:
                    json.dump(about, f)
                with lock:
                    state.update(model=model, about=dict(about, classes=classes))
                dx.log("new model %s, classes %s" % (name, ", ".join(classes.values())))
                self._answer(200, self._state())
            else:
                self._answer(404, {"error": "unknown path " + route})

        def log_message(self, format, *args):
            pass

    host, port = args.host, args.port
    for attempt in range(10):
        try:
            server = ThreadingHTTPServer((host, port), Handler)
            break
        except OSError as e:
            if attempt == 9:
                raise SystemExit("cannot answer at %s:%d: %s" % (host, port, e))
            time.sleep(1)
    dx.log("YOLO finder answers at http://%s:%d" % (host, port))
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
