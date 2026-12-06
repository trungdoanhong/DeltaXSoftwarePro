"""A detector that runs a YOLO model (Ultralytics YOLOv8 / YOLO11), plain boxes or rotated
boxes (OBB). Each class of the model is one detector type: add a part for each class you
want to pick in the Parts step.

    python yolov8_detect.py --model best.pt
    python yolov8_detect.py --model models/parts-obb.pt --conf 0.4 --job "Job 1"

Needs Ultralytics (it brings PyTorch and Pillow):  python -m pip install ultralytics
The model path may also come from the variable DELTAX_MODEL_PATH.
"""

import argparse
import io
import math
import os

import dxv1

try:
    from PIL import Image
    from ultralytics import YOLO
except ImportError:
    raise SystemExit("yolov8_detect.py needs Ultralytics: python -m pip install ultralytics")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    dxv1.add_arguments(parser)
    parser.add_argument("--model", default=os.environ.get("DELTAX_MODEL_PATH", "best.pt"),
                        help="the .pt (or exported) model file")
    parser.add_argument("--conf", type=float, default=0.25,
                        help="leave out objects less sure than this (the app has its own limit too)")
    parser.add_argument("--imgsz", type=int, default=640, help="inference size, pixels")
    parser.add_argument("--device", default=None, help="cpu, 0 (first GPU), mps…")
    args = parser.parse_args()

    dxv1.log("loading %s" % args.model)
    model = YOLO(args.model)
    names = model.names  # {0: "bottle", 1: "can", ...}

    def find(picture):
        image = Image.open(io.BytesIO(picture.jpeg())).convert("RGB")
        result = model.predict(image, conf=args.conf, imgsz=args.imgsz, device=args.device,
                               verbose=False)[0]
        found = []
        if getattr(result, "obb", None) is not None:
            # Rotated boxes: centre, sides, rotation in radians, clockwise on screen.
            for (x, y, w, h, r), cls, conf in zip(result.obb.xywhr.tolist(),
                                                  result.obb.cls.tolist(),
                                                  result.obb.conf.tolist()):
                found.append(dxv1.box(cls, x, y, w, h, math.degrees(r), conf,
                                      names.get(int(cls))))
        elif result.boxes is not None:
            for (x, y, w, h), cls, conf in zip(result.boxes.xywh.tolist(),
                                               result.boxes.cls.tolist(),
                                               result.boxes.conf.tolist()):
                found.append(dxv1.box(cls, x, y, w, h, 0.0, conf, names.get(int(cls))))
        return found

    dxv1.serve(find, args.host, args.port, args.job,
               name="YOLO " + os.path.basename(args.model), classes=names)


if __name__ == "__main__":
    main()
