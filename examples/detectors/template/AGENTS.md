# Detector for Delta X Software Pro: notes for AI coding assistants

This folder holds an **external detector**: a small Python program that Delta X Software Pro
runs to find parts on camera pictures. The app sends it each picture, the detector answers
with the objects it sees, and the app turns them into robot positions to pick. You are asked
to change *how it finds the objects*; everything else is already done.

## Files

| File | What it is |
|---|---|
| `detector.py` | **The file to edit.** `find(picture)` returns the objects; `CLASSES` names their types. |
| `deltax_detector.py` | The helper: answers the app, checks and draws results. **Do not edit it.** |
| `samples/` | Pictures saved from the app (Vision, step Parts, *Save a sample picture*): exactly what the app sends. Test on them. |
| `tried/` | Written by `--try`: the samples with the boxes drawn. Look at these to check your work. |

## What `find(picture)` gets and returns

```python
import deltax_detector as dx

CLASSES = {0: "bottle", 1: "cap"}

def find(picture):
    image = picture.image()      # Pillow, RGB         (python3 -m pip install pillow)
    # or picture.bgr()           # OpenCV/NumPy, BGR   (python3 -m pip install opencv-python)
    return [
        dx.box(0, x1, y1, x2, y2, confidence=0.9, label="bottle"),     # straight box: corners
        dx.rbox(1, cx, cy, w, h, angle, confidence=0.8, label="cap"),  # turned box
    ]

if __name__ == "__main__":
    dx.serve(find, name="My detector", classes=CLASSES)
```

- `picture.jpeg` (JPEG bytes), `picture.width`, `picture.height`, `picture.job` (the vision job's name).
- Coordinates are **pixels of this picture**: origin top left, x to the right, y down. Never
  millimetres: the app converts with its camera calibration.
- `dx.rbox`: centre `cx, cy`; side `w` along `angle`, side `h`; `angle` in degrees,
  **clockwise on screen** (OpenCV `RotatedRect` convention; YOLO OBB angles converted to degrees).
  Use it when the robot must turn the gripper to the part; `dx.box` when the angle does not matter.
- The class is a whole number, stable over time: in the app each class becomes a part. Do not
  renumber classes the user already uses; tell them if a change is needed.
- `confidence` is 0 to 1 (the app ignores objects under the job's minimum, 50 % by default).
- Return an empty list when nothing is found. Return plain Python numbers (`float(x)`), not NumPy types.
- A box touching the picture's edge is marked "unclear" by the app (the part may be cut off).

## Test without the app

```bash
python3 detector.py --try                      # every picture in samples/
python3 detector.py --try samples/one.jpg      # one picture (files or folders)
```

It prints each object (class, centre, box), says what the app would refuse, writes the
drawn pictures into `tried/` and exits with status 1 if `find()` failed or returned something
the app refuses. **Run it after every change and open the pictures in `tried/` to check the
boxes sit on the parts.** If `samples/` is empty, ask the user to save a few pictures in the app
(Vision, step Parts, *Save a sample picture*) with parts in view.

## Rules

- Keep the `if __name__ == "__main__": dx.serve(...)` ending: the app starts the script with
  `python3 detector.py` (`python detector.py` on Windows) from this folder and gives it the
  address to answer at (variables `DELTAX_DETECTOR_HOST` / `DELTAX_DETECTOR_PORT`); `serve`
  reads them. Do not open other ports, do not parse `sys.argv` yourself (use
  `dx.add_arguments(parser)` with argparse if you add options).
- Load models and other slow things **once, at the top of the file**, never inside `find()`.
  `find()` must answer within the job's *Wait for an answer at most* (2000 ms by default).
- The app runs the computer's `python3` (whichever is first on PATH). New packages must be
  installed for that Python: give the user the exact `python3 -m pip install …` command,
  and list them in `requirements.txt` next to `detector.py`. If you use a virtual
  environment, tell the user to change the command in the app (Vision, step Parts) to that
  environment's Python.
- Model files (`.pt`, `.onnx`…) go in this folder; refer to them relative to the script:
  `os.path.join(os.path.dirname(os.path.abspath(__file__)), "best.pt")`.
- `print` and `dx.log(...)` show in the app under the detector (Output). Keep it quiet per
  picture; print what helps when something goes wrong.
- This program only looks at pictures. It never talks to the robot, the conveyor or the app
  in other ways.

After a change, the app picks it up when the detector restarts: in the app, Vision, step
Parts, stop and start the detector (or the user can press **Take a picture and detect** to see
the result live).

The full protocol, for detectors in other languages: `GET /info` and
`POST /detect?job=&width=&height=` with a JPEG body, answered with
`{"objects": [{"class": 0, "box": [x1, y1, x2, y2], "confidence": 0.9}]}`.
