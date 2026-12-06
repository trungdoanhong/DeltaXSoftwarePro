# Sample external detectors

Programs that find parts for a Vision job of Delta X Software Pro, outside the app. A
detector is a small web server: the app sends it each picture and it answers with the
objects it found. How to use them in the app: [user guide, *Parts found by an external
detector*](../../docs/user-guide.md#parts-found-by-an-external-detector-yolo).

| File | What it does | Needs |
|---|---|---|
| `deltax_detector.py` | The helper the others use: answers the app, decodes the picture, makes boxes. Copy it next to your script. | Python 3.8+ |
| `my_detector.py` | The template the app writes with **Create a detector to start from**: one box in the middle, and what to change. | Python |
| `template/AGENTS.md`, `template/CLAUDE.md` | Written next to it: notes for AI coding assistants (Claude Code, Codex…) on how to change and test the detector. | |
| `center_box.py` | Reports one object (type 0) in the middle of every picture. Tries the whole way before your detector is ready. | Python |
| `color_detect.py` | Finds coloured patches: `--find 0=red --find 1=blue`. Plain Python, a starting point for your own. | Pillow |
| `yolov8_detect.py` | Runs a YOLO model (Ultralytics YOLOv8 / YOLO11), plain or rotated (OBB) boxes. | Ultralytics |

`center_box.py`, `color_detect.py` and `my_detector.py` are tested against the app on every
change (the practice camera's parts must be found where they are). `yolov8_detect.py` is
not: it needs a model and PyTorch.

## Run one

The easiest way: in step **Parts** of the job, choose **Enter its command** and let the app
start it (it picks the port). To start one by hand instead:

```bash
python center_box.py
```

```bash
python color_detect.py --find 0=red --find 1=blue
```

```bash
python -m pip install ultralytics
```

```bash
python yolov8_detect.py --model best.pt
```

Started by hand, a detector answers at `http://127.0.0.1:8765`: give the job that address
with **Enter its address**. Every script takes `--host` and `--port`; to serve another
computer, listen on its network address (`--host 0.0.0.0`) and give the job
`http://<that computer>:8765`.

When the app starts the detector, `{host}` and `{port}` in the arguments become the address
it must answer at, and the detector also gets the variables `DELTAX_DETECTOR_HOST`,
`DELTAX_DETECTOR_PORT` and `DELTAX_JOB` (the job's name). `deltax_detector.py` reads them by
itself, so a script built on it needs no arguments.

## Try one without the app

```bash
python my_detector.py --try part.jpg more-pictures/
```

Every script built on `deltax_detector.py` takes `--try`: it runs `find()` on the pictures
(files or folders; `samples/` next to the script when none are given), prints what it
returned, checks it as the app would (exit status 1 if the app would refuse it, or `find()`
failed) and draws the boxes into `tried/` (with Pillow). The app saves pictures exactly as it
sends them with **Save a sample picture** (Vision, step Parts), into `detectors/samples/` of
the project. `--job NAME` sets `picture.job`.

## Write your own

In Python, write a function that gets the picture and returns boxes, and give it to
`serve`:

```python
import deltax_detector as dx

def find(picture):
    image = picture.image()          # a Pillow image; picture.bgr() for OpenCV
    # ... find the objects ...
    return [
        dx.box(0, 120, 80, 200, 140, confidence=0.9, label="bottle"),
        dx.rbox(1, 300, 200, 80, 30, angle=30, confidence=0.8, label="pen"),
    ]

dx.serve(find, name="My detector", classes={0: "bottle", 1: "pen"})
```

- `picture.jpeg` (bytes), `picture.width`, `picture.height`, `picture.job` (the job's name),
  `picture.image()` (Pillow, RGB), `picture.bgr()` (OpenCV / NumPy, BGR).
- `dx.box(cls, x1, y1, x2, y2)`: a box with straight sides, its corners (what YOLO gives).
- `dx.rbox(cls, cx, cy, w, h, angle)`: a turned box, its centre, side `w` along `angle`,
  side `h`, `angle` in degrees **clockwise on screen** (OpenCV's `RotatedRect`; YOLO OBB in
  degrees).
- An exception in `find` is shown in the app (the picture counts as failed) and the next
  picture is tried again. What you print shows under the detector, in **Output**.

## The Delta X Detector API

Any language that can answer HTTP can be a detector: two requests, JSON answers.

### `GET /info` (optional)

```json
{"name": "YOLO bottles", "classes": {"0": "bottle", "2": "can"}}
```

The app asks it to know the detector is ready (every second until it answers, then every 15
seconds), shows the name, and offers a part for each class. `classes` may also be a list,
`["bottle", "cap", "can"]`, numbered from 0. A detector without `/info` (it answers 404)
still counts as ready.

### `POST /detect?job=<job name>&width=<w>&height=<h>`

The body is the picture, a JPEG (`Content-Type: image/jpeg`): the job's search area, scaled
down to the job's **Send pictures at most** if it is wider. `width` and `height` are its
size in pixels; `job` is the job's name (URL-encoded).

The answer, `200` with `Content-Type: application/json`, even when nothing is found:

```json
{"objects": [
  {"class": 0, "box": [272.5, 184.0, 352.5, 218.0], "confidence": 0.93, "label": "bottle"},
  {"class": 1, "rbox": {"cx": 300, "cy": 200, "w": 80, "h": 30, "angle": 30}}
]}
```

- `class`: a whole number, stable for your model (a YOLO class).
- `box`: `[x1, y1, x2, y2]`, the corners of a box with straight sides.
- `rbox`: a turned box, `{"cx", "cy", "w", "h", "angle"}` or `[cx, cy, w, h, angle]`:
  centre, side `w` along `angle`, side `h`, angle in degrees, clockwise on screen.
- Give `box` or `rbox`, not both. Pixels of the picture sent: origin top left, x to the
  right, y down. The app turns them into robot millimetres with the camera's calibration.
- `confidence` (0–1, default 1) and `label`: optional.

When the detector cannot search the picture, answer another status (`500`, `400`…) with
`{"error": "what went wrong"}`: the app shows it, and the picture counts as failed. An answer
later than the job's **Wait for an answer at most** counts as failed too.

The app sends one picture at a time per job and waits for the answer before the next. Plain
HTTP only (no HTTPS): keep a detector on another computer inside the machine's own network.

### Try it by hand

```bash
curl http://127.0.0.1:8765/info
```

```bash
curl --data-binary @part.jpg -H "Content-Type: image/jpeg" "http://127.0.0.1:8765/detect?job=test&width=640&height=480"
```
