"""The helper program of Delta X Learn: it trains a YOLO model on the pictures the plugin's
page labelled, proposes boxes with it, and finds the parts for Vision (the Delta X Detector
API) with the model in use.

The app starts it with --port and the variables DELTAX_PLUGIN and DELTAX_PLUGIN_DATA (a
folder kept when the plugin is updated). Everything it keeps is there: the model in use
(active.pt), the model last trained or being tried (candidate.pt), the starting models
(base/), the training runs (runs/) and the pictures Vision was not sure about (review/).

    GET  /info, POST /detect       the Delta X Detector API, with the model in use
    GET  /state                    Python, Ultralytics, the device, the models, the training
    POST /setup/install            install Ultralytics in ~/.deltax/yolo (the user agreed)
    POST /dataset/reset            forget the dataset received
    PUT  /dataset/file?path=P      one file of the dataset (data.yaml, images/…, labels/…)
    POST /train                    {"epochs", "imgsz", "size": "n|s", "kind": "box|rotated", "device"}
    POST /train/stop               stop after the epoch running
    GET  /train/model              the model trained last (candidate.pt)
    POST /model?slot=S&version=V   a model (.pt) for slot active or candidate
    POST /predict?slot=S&conf=C    one picture (JPEG): what the model finds, with corners
    GET  /review                   the pictures kept for a person to check
    GET  /review/file?name=N, POST /review/delete?name=N, POST /review/clear

Needs Ultralytics (it brings PyTorch). When this Python has none, it runs itself again with
the Python of DELTAX_YOLO_PYTHON or of ~/.deltax/yolo; when there is none either, it still
answers, so the page can say what is missing and install it when the user agrees.
"""

import argparse
import glob
import io
import json
import os
import shutil
import subprocess
import sys
import threading
import time
import traceback
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

# Ultralytics never installs packages by itself from here.
os.environ.setdefault("YOLO_AUTOINSTALL", "false")

HOME = os.path.expanduser("~")
VENV = os.path.join(HOME, ".deltax", "yolo")
VENV_PYTHON = (os.path.join(VENV, "Scripts", "python.exe") if os.name == "nt"
               else os.path.join(VENV, "bin", "python"))


def has_ultralytics():
    try:
        import ultralytics  # noqa: F401
        return True
    except ImportError:
        return False


def python_with_ultralytics():
    """Run again with a Python that has Ultralytics, if there is one and this one has none."""
    if has_ultralytics() or os.environ.get("DELTAX_YOLO_AGAIN"):
        return
    for candidate in (os.environ.get("DELTAX_YOLO_PYTHON"), VENV_PYTHON):
        if candidate and os.path.exists(candidate) and os.path.abspath(candidate) != os.path.abspath(sys.executable):
            os.environ["DELTAX_YOLO_AGAIN"] = "1"
            os.execv(candidate, [candidate] + sys.argv)


python_with_ultralytics()

import deltax_detector as dx  # noqa: E402

MAX_MODEL = 512 * 1024 * 1024
MAX_FILE = 32 * 1024 * 1024
MAX_REVIEW = 300
# Confidences Vision was not sure about: these pictures are kept for a person to check.
UNSURE = (0.15, 0.5)
# Vision gets every object from this confidence on and keeps those above the job's own.
LEAST = 0.05
REVIEW_GAP = 3.0
BASES = {
    ("box", "n"): "yolo26n.pt",
    ("box", "s"): "yolo26s.pt",
    ("rotated", "n"): "yolo26n-obb.pt",
    ("rotated", "s"): "yolo26s-obb.pt",
}


def now_ms():
    return int(time.time() * 1000)


class Learn:
    def __init__(self, data):
        self.data = data
        self.lock = threading.Lock()
        # Ultralytics' predict is not made for several threads at once.
        self.run_lock = threading.Lock()
        self.slots = {"active": None, "candidate": None}
        self.training = {"state": "idle"}
        self.stop_training = False
        self.setup = {"state": "idle", "log": []}
        self.last_review = 0.0
        for sub in ("base", "dataset", "review", "runs"):
            os.makedirs(os.path.join(data, sub), exist_ok=True)
        if has_ultralytics():
            for slot in self.slots:
                path = self.slot_path(slot)
                if os.path.exists(path):
                    try:
                        self.slots[slot] = self.load(path, self.read_about(slot))
                    except Exception as e:  # shown in the page as no model
                        dx.log("the kept %s model does not load: %s" % (slot, e))

    # ── models ──

    def slot_path(self, slot):
        return os.path.join(self.data, slot + ".pt")

    def read_about(self, slot):
        path = os.path.join(self.data, slot + ".json")
        try:
            return json.load(open(path, encoding="utf-8"))
        except (OSError, ValueError):
            return {}

    def load(self, path, about):
        from ultralytics import YOLO

        model = YOLO(path)
        classes = [str(model.names[k]) for k in sorted(model.names)]
        kind = "rotated" if getattr(model, "task", "detect") == "obb" else "box"
        return {"model": model, "about": dict(about, classes=classes, kind=kind)}

    def set_model(self, slot, body, about):
        fresh = os.path.join(self.data, slot + ".new.pt")
        with open(fresh, "wb") as f:
            f.write(body)
        try:
            loaded = self.load(fresh, about)
        except Exception as e:
            os.remove(fresh)
            raise ValueError("this is not a YOLO model Ultralytics can load: %s" % e)
        os.replace(fresh, self.slot_path(slot))
        with open(os.path.join(self.data, slot + ".json"), "w", encoding="utf-8") as f:
            json.dump(about, f)
        with self.lock:
            self.slots[slot] = loaded
        dx.log("%s model %s: %s" % (slot, about.get("version") or about.get("name") or "?",
                                    ", ".join(loaded["about"]["classes"])))
        return loaded["about"]

    def about(self, slot):
        with self.lock:
            loaded = self.slots[slot]
        return dict(loaded["about"]) if loaded else None

    # ── finding ──

    def predict(self, slot, jpeg, conf, device):
        with self.lock:
            loaded = self.slots[slot]
        if loaded is None:
            raise LookupError("no %s model yet: train one or choose a version in Delta X Learn" % slot)
        picture = dx.Picture(jpeg, "", 0, 0)
        began = time.time()
        with self.run_lock:
            result = loaded["model"].predict(picture.image(), conf=conf, device=device, verbose=False)[0]
        ms = (time.time() - began) * 1000
        found = []
        if getattr(result, "obb", None) is not None:
            for corners, (cx, cy, w, h, r), c, s in zip(result.obb.xyxyxyxy.tolist(), result.obb.xywhr.tolist(),
                                                        result.obb.cls.tolist(), result.obb.conf.tolist()):
                found.append({"class": int(c), "confidence": float(s),
                              "corners": [[float(x), float(y)] for x, y in corners],
                              "rbox": {"cx": cx, "cy": cy, "w": w, "h": h, "angle": r * 57.29577951308232}})
        else:
            for (x1, y1, x2, y2), c, s in zip(result.boxes.xyxy.tolist(), result.boxes.cls.tolist(),
                                              result.boxes.conf.tolist()):
                found.append({"class": int(c), "confidence": float(s), "box": [x1, y1, x2, y2]})
        return found, ms

    def detect(self, picture, device):
        """For Vision: the objects in the Detector API's words; unsure pictures are kept."""
        found, _ = self.predict("active", picture.jpeg, LEAST, device)
        out = []
        for o in found:
            if "rbox" in o:
                r = o["rbox"]
                out.append(dx.rbox(o["class"], r["cx"], r["cy"], r["w"], r["h"], r["angle"], confidence=o["confidence"]))
            else:
                out.append(dx.box(o["class"], *o["box"], confidence=o["confidence"]))
        if any(UNSURE[0] <= o["confidence"] < UNSURE[1] for o in found):
            self.keep_for_review(picture.jpeg, found)
        return out

    def keep_for_review(self, jpeg, found):
        if time.time() - self.last_review < REVIEW_GAP:
            return
        self.last_review = time.time()
        folder = os.path.join(self.data, "review")
        name = "%d" % now_ms()
        with open(os.path.join(folder, name + ".jpg"), "wb") as f:
            f.write(jpeg)
        with open(os.path.join(folder, name + ".json"), "w", encoding="utf-8") as f:
            json.dump({"at": int(name), "objects": found}, f)
        kept = sorted(glob.glob(os.path.join(folder, "*.jpg")))
        for old in kept[:-MAX_REVIEW]:
            for path in (old, old[:-4] + ".json"):
                if os.path.exists(path):
                    os.remove(path)

    def review(self):
        out = []
        for path in sorted(glob.glob(os.path.join(self.data, "review", "*.json")), reverse=True):
            try:
                out.append(dict(json.load(open(path, encoding="utf-8")), name=os.path.basename(path)[:-5]))
            except (OSError, ValueError):
                pass
        return out

    def review_path(self, name, ext):
        if not name.isdigit():
            raise ValueError("no such picture: " + name)
        return os.path.join(self.data, "review", name + ext)

    # ── training ──

    def dataset_path(self, path):
        root = os.path.join(self.data, "dataset")
        target = os.path.abspath(os.path.join(root, path))
        if not target.startswith(root + os.sep) or ".." in path.replace("\\", "/").split("/"):
            raise ValueError("a path inside the dataset, please: " + path)
        return target

    def best_confidence(self, model, yaml, imgsz, device):
        """The confidence with the best balance of found and right (F1) on the pictures kept
        apart. mAP counts every confidence; a young model is right well below 0.5, so a job
        that kept the usual 0.5 would leave its parts out."""
        try:
            from ultralytics import YOLO

            result = YOLO(model).val(data=yaml, imgsz=imgsz, device=device, plots=False, verbose=False,
                                     project=os.path.join(self.data, "runs"), name="check", exist_ok=True)
            mean = result.box.f1_curve.mean(0)
            best = int(mean.argmax())
            return round(min(0.9, max(0.05, float(result.box.px[best]))), 2)
        except Exception:  # the page then lets the person choose in Test
            traceback.print_exc()
            return None

    def set_training(self, **value):
        with self.lock:
            self.training = value

    def base_model(self, kind, size):
        name = BASES[(kind, size)]
        override = os.environ.get("DELTAX_YOLO_BASE_OBB" if kind == "rotated" else "DELTAX_YOLO_BASE")
        if override:
            return override, False
        kept = os.path.join(self.data, "base", name)
        # Ultralytics downloads a missing starting model into the folder it runs in: base/.
        return kept, not os.path.exists(kept)

    def train(self, options, device):
        try:
            from ultralytics import YOLO

            root = os.path.join(self.data, "dataset")
            yaml = os.path.join(root, "data.yaml")
            if not os.path.exists(yaml):
                raise ValueError("no dataset: the page sends data.yaml and the pictures first")
            lines = [line for line in open(yaml, encoding="utf-8").read().splitlines() if not line.startswith("path:")]
            with open(yaml, "w", encoding="utf-8") as f:
                f.write("path: %s\n" % json.dumps(root) + "\n".join(lines) + "\n")
            kind, size = options["kind"], options["size"]
            base, download = self.base_model(kind, size)
            epochs = options["epochs"]
            self.set_training(state="starting", epoch=0, epochs=epochs, download=download, base=os.path.basename(base))
            model = YOLO(base)
            began = time.time()
            history = []
            seen = []

            def on_epoch(trainer):
                if self.stop_training:
                    trainer.stop = True
                done = trainer.epoch + 1
                # Ultralytics calls this once more after it checks the best model: not a new round.
                if seen and seen[-1] >= done:
                    return
                seen.append(done)
                metrics = getattr(trainer, "metrics", None) or {}
                map50 = next((float(v) for k, v in metrics.items() if "mAP50(" in k), None)
                if map50 is not None:
                    history.append(round(map50, 4))
                spent = time.time() - began
                self.set_training(state="training", epoch=done, epochs=epochs, seconds=round(spent, 1),
                                  left=round(spent / done * (epochs - done), 1), map50=history[-1] if history else None,
                                  history=list(history), base=os.path.basename(base))

            def on_batch(trainer):
                if self.stop_training:
                    trainer.stop = True

            model.add_callback("on_fit_epoch_end", on_epoch)
            model.add_callback("on_train_batch_end", on_batch)
            self.set_training(state="training", epoch=0, epochs=epochs, seconds=0, history=[], base=os.path.basename(base))
            result = model.train(data=yaml, epochs=epochs, imgsz=options["imgsz"], device=device,
                                 project=os.path.join(self.data, "runs"), name="learn", exist_ok=True,
                                 verbose=False, plots=False, workers=0, patience=max(20, epochs // 3))
            best = os.path.join(str(model.trainer.save_dir), "weights", "best.pt")
            if not os.path.exists(best):
                raise RuntimeError("the training left no model")
            metrics = getattr(result, "results_dict", None) or {}
            pick = lambda word: next((round(float(v), 4) for k, v in metrics.items() if word in k), None)  # noqa: E731
            about = {"name": "best.pt", "at": now_ms(), "epochs": len(seen) or epochs, "imgsz": options["imgsz"],
                     "threshold": self.best_confidence(best, yaml, options["imgsz"], device),
                     "base": os.path.basename(base), "map50": pick("mAP50("), "map": pick("mAP50-95"),
                     "precision": pick("precision"), "recall": pick("recall"),
                     "seconds": round(time.time() - began, 1), "stopped": self.stop_training,
                     "fingerprint": options.get("fingerprint")}
            self.set_model("candidate", open(best, "rb").read(), about)
            self.set_training(state="done", epoch=len(seen), epochs=epochs, history=history, result=self.about("candidate"))
        except Exception as e:  # shown in the page
            traceback.print_exc()
            self.set_training(state="failed", message="%s: %s" % (type(e).__name__, e))
        finally:
            self.stop_training = False

    # ── setup ──

    def install(self):
        def say(line):
            with self.lock:
                self.setup["log"] = (self.setup["log"] + [line.rstrip()])[-60:]

        def run(command):
            say("$ " + " ".join(command))
            process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            for line in process.stdout:
                say(line)
            if process.wait() != 0:
                raise RuntimeError("%s ended with %d" % (command[0], process.returncode))

        try:
            with self.lock:
                self.setup = {"state": "installing", "log": [], "at": now_ms()}
            if not os.path.exists(VENV_PYTHON):
                run([sys.executable, "-m", "venv", VENV])
            run([VENV_PYTHON, "-m", "pip", "install", "--disable-pip-version-check", "ultralytics"])
            with self.lock:
                self.setup["state"] = "done"
            say("Ultralytics is installed: the helper starts again with it.")
            # Run again with the Python that has it, at the same port.
            time.sleep(1.0)
            os.environ["DELTAX_YOLO_AGAIN"] = "1"
            os.execv(VENV_PYTHON, [VENV_PYTHON] + sys.argv)
        except Exception as e:
            traceback.print_exc()
            with self.lock:
                self.setup["state"] = "failed"
                self.setup["message"] = "%s: %s" % (type(e).__name__, e)

    def state(self, device):
        out = {"python": sys.executable, "pythonVersion": sys.version.split()[0], "venv": VENV,
               "ultralytics": None, "torch": None, "device": None, "gpu": None}
        try:
            import ultralytics
            import torch

            out["ultralytics"] = ultralytics.__version__
            out["torch"] = torch.__version__
            out["device"] = device
            if torch.cuda.is_available():
                out["gpu"] = torch.cuda.get_device_name(0)
            elif getattr(torch.backends, "mps", None) is not None and torch.backends.mps.is_available():
                out["gpu"] = "Apple GPU (MPS)"
        except ImportError:
            pass
        with self.lock:
            out["training"] = dict(self.training)
            out["setup"] = {"state": self.setup["state"], "log": self.setup["log"][-20:],
                            "message": self.setup.get("message")}
        out["active"] = self.about("active")
        out["candidate"] = self.about("candidate")
        out["review"] = len(glob.glob(os.path.join(self.data, "review", "*.jpg")))
        out["bases"] = {name: not self.base_model(*key)[1] for key, name in BASES.items()}
        return out


def best_device(wanted):
    if wanted and wanted != "auto":
        return wanted
    try:
        import torch

        if torch.cuda.is_available():
            return "0"
        if getattr(torch.backends, "mps", None) is not None and torch.backends.mps.is_available():
            return "mps"
    except ImportError:
        pass
    return "cpu"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    dx.add_arguments(parser)
    parser.add_argument("--device", default="auto", help="auto, cpu, 0 (first GPU), mps")
    parser.add_argument("--dev-origin", default=None,
                        help="let this web page call it (the plugin kit's stand-in app, for trying the page)")
    args = parser.parse_args()
    data = os.environ.get("DELTAX_PLUGIN_DATA") or os.path.join(os.getcwd(), "learn-data")
    os.makedirs(data, exist_ok=True)
    learn = Learn(data)
    # Starting models Ultralytics downloads land in the folder it runs in: base/.
    os.chdir(os.path.join(data, "base"))
    device = best_device(args.device)

    class Handler(BaseHTTPRequestHandler):
        server_version = "DeltaXLearn/1"

        def _answer(self, code, value, kind="application/json"):
            body = value if isinstance(value, bytes) else json.dumps(value).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            if args.dev_origin:
                self.send_header("Access-Control-Allow-Origin", args.dev_origin)
            self.end_headers()
            self.wfile.write(body)

        def _body(self, limit):
            size = int(self.headers.get("Content-Length") or 0)
            if size > limit:
                raise ValueError("at most %d MB" % (limit // (1024 * 1024)))
            return self.rfile.read(size)

        def _route(self):
            url = urlparse(self.path)
            return url.path.rstrip("/"), {k: v[0] for k, v in parse_qs(url.query).items()}

        def do_OPTIONS(self):
            self.send_response(204)
            if args.dev_origin:
                self.send_header("Access-Control-Allow-Origin", args.dev_origin)
                self.send_header("Access-Control-Allow-Methods", "GET, POST, PUT")
                self.send_header("Access-Control-Allow-Headers", "Content-Type")
            self.end_headers()

        def do_GET(self):
            route, query = self._route()
            try:
                if route in ("", "/info"):
                    about = learn.about("active") or {}
                    name = "Delta X Learn " + (about.get("version") or "(no model yet)")
                    self._answer(200, {"name": name, "classes": {str(i): c for i, c in enumerate(about.get("classes", []))}})
                elif route == "/state":
                    self._answer(200, learn.state(device))
                elif route == "/train/model":
                    path = learn.slot_path("candidate")
                    if not os.path.exists(path):
                        self._answer(404, {"error": "no model trained yet"})
                    else:
                        self._answer(200, open(path, "rb").read(), "application/octet-stream")
                elif route == "/review":
                    self._answer(200, {"pictures": learn.review()})
                elif route == "/review/file":
                    self._answer(200, open(learn.review_path(query.get("name", ""), ".jpg"), "rb").read(), "image/jpeg")
                else:
                    self._answer(404, {"error": "unknown path " + route})
            except (OSError, ValueError) as e:
                self._answer(400, {"error": str(e)})

        def do_PUT(self):
            route, query = self._route()
            if route != "/dataset/file":
                self._answer(404, {"error": "unknown path " + route})
                return
            try:
                target = learn.dataset_path(query.get("path", ""))
                body = self._body(MAX_FILE)
                os.makedirs(os.path.dirname(target), exist_ok=True)
                with open(target, "wb") as f:
                    f.write(body)
                self._answer(200, {"size": len(body)})
            except ValueError as e:
                self._answer(400, {"error": str(e)})

        def do_POST(self):
            route, query = self._route()
            try:
                if route == "/detect":
                    picture = dx.Picture(self._body(MAX_FILE), query.get("job", ""),
                                         int(query.get("width", "0")), int(query.get("height", "0")))
                    self._answer(200, {"objects": learn.detect(picture, device)})
                elif route == "/predict":
                    slot = query.get("slot", "candidate")
                    if slot not in learn.slots:
                        raise ValueError("slot is active or candidate")
                    conf = min(0.95, max(0.01, float(query.get("conf", "0.05"))))
                    found, ms = learn.predict(slot, self._body(MAX_FILE), conf, device)
                    self._answer(200, {"objects": found, "ms": round(ms, 1)})
                elif route == "/model":
                    slot = query.get("slot", "active")
                    if slot not in learn.slots:
                        raise ValueError("slot is active or candidate")
                    body = self._body(MAX_MODEL)
                    if not body:
                        raise ValueError("send the .pt file as the body")
                    about = {"version": query.get("version"), "name": query.get("name"), "at": now_ms()}
                    self._answer(200, learn.set_model(slot, body, about))
                elif route == "/pack/model":
                    # A .dxmodel: the model and what the page knows about it, in a stored zip,
                    # to carry to the computer that uses it (the page reads at most 12 MB).
                    about = json.loads(query.get("about") or "null")
                    if not isinstance(about, dict) or about.get("format") != "deltax-learn-model/1":
                        raise ValueError("about must be a deltax-learn-model/1 description")
                    body = self._body(MAX_MODEL)
                    if not body:
                        raise ValueError("send the .pt file as the body")
                    out = io.BytesIO()
                    with zipfile.ZipFile(out, "w", zipfile.ZIP_STORED) as z:
                        z.writestr("model.json", json.dumps(about, ensure_ascii=False, indent=1))
                        z.writestr("model.pt", body)
                    self._answer(200, out.getvalue(), "application/zip")
                elif route == "/dataset/reset":
                    shutil.rmtree(os.path.join(learn.data, "dataset"), ignore_errors=True)
                    os.makedirs(os.path.join(learn.data, "dataset"), exist_ok=True)
                    self._answer(200, {})
                elif route == "/train":
                    if not has_ultralytics():
                        raise ValueError("Ultralytics is not installed")
                    with learn.lock:
                        busy = learn.training.get("state") in ("starting", "training")
                    if busy:
                        self._answer(409, {"error": "already training"})
                        return
                    options = json.loads(self._body(1024 * 1024) or b"{}")
                    options = {
                        "epochs": max(1, min(1000, int(options.get("epochs", 60)))),
                        "imgsz": max(160, min(1280, int(options.get("imgsz", 640)) // 32 * 32)),
                        "size": "s" if options.get("size") == "s" else "n",
                        "kind": "rotated" if options.get("kind") == "rotated" else "box",
                        # The mark of the labels it learns from, kept with the model it makes.
                        "fingerprint": str(options.get("fingerprint") or "")[:32] or None,
                    }
                    learn.set_training(state="starting", epoch=0, epochs=options["epochs"])
                    threading.Thread(target=learn.train, args=(options, best_device(query.get("device", device))),
                                     daemon=True).start()
                    self._answer(200, options)
                elif route == "/train/stop":
                    learn.stop_training = True
                    self._answer(200, {})
                elif route == "/setup/install":
                    if has_ultralytics():
                        raise ValueError("Ultralytics is installed already")
                    with learn.lock:
                        busy = learn.setup["state"] == "installing"
                    if not busy:
                        threading.Thread(target=learn.install, daemon=True).start()
                    self._answer(200, {})
                elif route == "/review/delete":
                    for ext in (".jpg", ".json"):
                        path = learn.review_path(query.get("name", ""), ext)
                        if os.path.exists(path):
                            os.remove(path)
                    self._answer(200, {})
                elif route == "/review/clear":
                    for path in glob.glob(os.path.join(learn.data, "review", "*")):
                        os.remove(path)
                    self._answer(200, {})
                else:
                    self._answer(404, {"error": "unknown path " + route})
            except LookupError as e:
                self._answer(409, {"error": str(e)})
            except ValueError as e:
                self._answer(400, {"error": str(e)})
            except Exception as e:  # shown in the app; the next call is tried again
                traceback.print_exc()
                self._answer(500, {"error": "%s: %s" % (type(e).__name__, e)})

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
    dx.log("Delta X Learn answers at http://%s:%d (%s, %s)" % (
        host, port, "Ultralytics " + (learn.state(device)["ultralytics"] or "missing"), device))
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
