"""A detector that runs a YOLO model (Ultralytics YOLOv8 / YOLO11), plain boxes or rotated
boxes (OBB). Each class of the model is one detector type: add a part for each class you
want to pick in the Parts step.

    python yolov8_detect.py --model best.pt
    python yolov8_detect.py --model models/parts-obb.pt --conf 0.4 --device mps

Needs Ultralytics (it brings PyTorch and Pillow):  python -m pip install ultralytics
The model path may also come from the variable DELTAX_MODEL_PATH.
"""

import argparse
import math
import os

from ultralytics import YOLO

import deltax_detector as dx


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    dx.add_arguments(parser)
    parser.add_argument("--model", default=os.environ.get("DELTAX_MODEL_PATH", "best.pt"),
                        help="the .pt (or exported) model file")
    parser.add_argument("--conf", type=float, default=0.25,
                        help="leave out objects less sure than this (the app has its own limit too)")
    parser.add_argument("--imgsz", type=int, default=640, help="inference size, pixels")
    parser.add_argument("--device", default=None, help="cpu, 0 (first GPU), mps…")
    args = parser.parse_args()

    dx.log("loading %s" % args.model)
    model = YOLO(args.model)
    names = model.names  # {0: "bottle", 1: "can", ...}

    def find(picture):
        result = model.predict(picture.image(), conf=args.conf, imgsz=args.imgsz,
                               device=args.device, verbose=False)[0]
        found = []
        if getattr(result, "obb", None) is not None:
            # Turned boxes: centre, sides, turn in radians, clockwise on screen.
            for (x, y, w, h, r), cls, conf in zip(result.obb.xywhr.tolist(),
                                                  result.obb.cls.tolist(),
                                                  result.obb.conf.tolist()):
                found.append(dx.rbox(cls, x, y, w, h, math.degrees(r), conf,
                                     names.get(int(cls))))
        elif result.boxes is not None:
            for (x1, y1, x2, y2), cls, conf in zip(result.boxes.xyxy.tolist(),
                                                   result.boxes.cls.tolist(),
                                                   result.boxes.conf.tolist()):
                found.append(dx.box(cls, x1, y1, x2, y2, conf, names.get(int(cls))))
        return found

    dx.serve(find, name="YOLO " + os.path.basename(args.model), classes=names,
             host=args.host, port=args.port)


if __name__ == "__main__":
    main()
