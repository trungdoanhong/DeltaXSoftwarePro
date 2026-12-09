"""The training computer of Delta X Label: it receives a YOLO dataset from the plugin,
trains a model with Ultralytics, and gives the model back.

    python trainer.py                       answers at http://127.0.0.1:8855
    python trainer.py --model yolov8n.pt --device mps --work ~/label-runs

Needs Ultralytics (it brings PyTorch):  python -m pip install ultralytics
The plugin reaches it only at the address its plugin.json names (http://127.0.0.1:8855): on
another computer, forward that port to it (ssh -L 8855:127.0.0.1:8855 trainer-host), or build
the plugin with that computer's address.

    GET  /status             {"state": "idle|training|done|failed", "epoch", "epochs", "message"}
    POST /reset              forget the dataset received so far
    PUT  /files?path=P       one file of the dataset (data.yaml, images/train/…, labels/train/…)
    POST /train?epochs=N     train on it, in the background
    GET  /model              the trained model (best.pt)
"""

import argparse
import json
import os
import shutil
import sys
import threading
import traceback
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlparse

MAX_FILE = 64 * 1024 * 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8855)
    parser.add_argument("--model", default="yolov8n.pt", help="the model to start from")
    parser.add_argument("--device", default=None, help="cpu, 0 (first GPU), mps…")
    parser.add_argument("--imgsz", type=int, default=640)
    parser.add_argument("--work", default=os.path.join(os.getcwd(), "label-runs"),
                        help="where the dataset and the runs are kept")
    args = parser.parse_args()
    work = os.path.abspath(os.path.expanduser(args.work))
    data = os.path.join(work, "dataset")
    os.makedirs(data, exist_ok=True)
    status = {"state": "idle"}
    lock = threading.Lock()

    def set_status(**value):
        with lock:
            status.clear()
            status.update(value)

    def inside(path):
        target = os.path.abspath(os.path.join(data, path))
        if not target.startswith(data + os.sep) or ".." in path.split("/"):
            raise ValueError("a path inside the dataset, please: " + path)
        return target

    def train(epochs):
        try:
            from ultralytics import YOLO  # loaded only when training: the server starts fast

            # data.yaml says "path: ." (the folder it is in); Ultralytics reads that from where
            # this runs, so name the folder.
            yaml = os.path.join(data, "data.yaml")
            lines = [l for l in open(yaml, encoding="utf-8").read().splitlines() if not l.startswith("path:")]
            with open(yaml, "w", encoding="utf-8") as f:
                f.write("path: %s\n" % json.dumps(data) + "\n".join(lines) + "\n")
            model = YOLO(args.model)

            def on_epoch(trainer):
                set_status(state="training", epoch=trainer.epoch + 1, epochs=epochs)

            model.add_callback("on_train_epoch_end", on_epoch)
            set_status(state="training", epoch=0, epochs=epochs)
            result = model.train(data=os.path.join(data, "data.yaml"), epochs=epochs, imgsz=args.imgsz,
                                 device=args.device, project=os.path.join(work, "runs"), name="label",
                                 exist_ok=True, verbose=False, plots=False)
            best = os.path.join(str(result.save_dir), "weights", "best.pt")
            shutil.copyfile(best, os.path.join(work, "best.pt"))
            set_status(state="done", epochs=epochs, message="saved " + os.path.join(work, "best.pt"))
        except Exception as e:  # shown in the plugin
            traceback.print_exc()
            set_status(state="failed", message="%s: %s" % (type(e).__name__, e))

    class Handler(BaseHTTPRequestHandler):
        server_version = "DeltaXLabelTrainer/1"

        def _answer(self, code, value, kind="application/json"):
            body = value if isinstance(value, bytes) else json.dumps(value).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = urlparse(self.path).path.rstrip("/")
            if path == "/status":
                with lock:
                    self._answer(200, dict(status))
            elif path == "/model":
                best = os.path.join(work, "best.pt")
                if not os.path.exists(best):
                    self._answer(404, {"error": "no model trained yet"})
                    return
                with open(best, "rb") as f:
                    self._answer(200, f.read(), "application/octet-stream")
            else:
                self._answer(404, {"error": "unknown path " + path})

        def do_PUT(self):
            url = urlparse(self.path)
            if url.path.rstrip("/") != "/files":
                self._answer(404, {"error": "unknown path " + url.path})
                return
            size = int(self.headers.get("Content-Length") or 0)
            if size > MAX_FILE:
                self._answer(413, {"error": "a file is at most 64 MB"})
                return
            try:
                target = inside(parse_qs(url.query).get("path", [""])[0])
            except ValueError as e:
                self._answer(400, {"error": str(e)})
                return
            os.makedirs(os.path.dirname(target), exist_ok=True)
            with open(target, "wb") as f:
                f.write(self.rfile.read(size))
            self._answer(200, {"size": size})

        def do_POST(self):
            url = urlparse(self.path)
            path = url.path.rstrip("/")
            if path == "/reset":
                with lock:
                    if status.get("state") == "training":
                        self._answer(409, {"error": "training: wait until it ends"})
                        return
                shutil.rmtree(data, ignore_errors=True)
                os.makedirs(data, exist_ok=True)
                set_status(state="idle")
                self._answer(200, {})
            elif path == "/train":
                with lock:
                    if status.get("state") == "training":
                        self._answer(409, {"error": "already training"})
                        return
                if not os.path.exists(os.path.join(data, "data.yaml")):
                    self._answer(400, {"error": "no dataset: send data.yaml and the pictures first"})
                    return
                epochs = max(1, min(1000, int(parse_qs(url.query).get("epochs", ["50"])[0])))
                set_status(state="training", epoch=0, epochs=epochs)
                threading.Thread(target=train, args=(epochs,), daemon=True).start()
                self._answer(200, {"epochs": epochs})
            else:
                self._answer(404, {"error": "unknown path " + path})

        def log_message(self, format, *args):
            pass

    server = HTTPServer((args.host, args.port), Handler)
    print("Delta X Label trainer answers at http://%s:%d (work folder %s)" % (args.host, args.port, work),
          file=sys.stderr, flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
