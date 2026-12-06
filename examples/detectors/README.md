# Sample external detectors

Programs that find parts for a Vision job of Delta X Software Pro, outside the app. How to
use them in the app: [user guide, *Parts found by an external detector*](../../docs/user-guide.md#parts-found-by-an-external-detector-yolo).

| File | What it does | Needs |
|---|---|---|
| `dxv1.py` | The protocol: connect, greet, answer pictures, connect again when the app restarts. The other files use it. | Python 3.8+ |
| `center_box.py` | Reports one object (type 0) in the middle of every picture. Tries the whole way before your detector is ready. | Python |
| `color_detect.py` | Finds coloured patches: `--find 0=red --find 1=blue`. Plain Python, a starting point for your own. | Pillow |
| `yolov8_detect.py` | Runs a YOLO model (Ultralytics YOLOv8 / YOLO11), plain or rotated (OBB) boxes. | Ultralytics |

`center_box.py` and `color_detect.py` are tested against the app on every change (the
practice camera's parts must be found where they are). `yolov8_detect.py` is not: it needs a
model and PyTorch.

## Run one

Start the app, open a project with a job whose step **Parts** uses **External detector**,
then:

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

Every script takes `--host` and `--port` (default `127.0.0.1` and `8844`) and `--job` (serve
only that job). When the app starts the detector itself, it also passes them as the
variables `DELTAX_DETECTOR_HOST`, `DELTAX_DETECTOR_PORT` and `DELTAX_JOB`, which these
scripts read; in the app's command, `{host}` and `{port}` in the arguments are replaced too.

## Write your own

In Python, the shortest way is `dxv1.serve` with a function that gets the picture and
returns boxes:

```python
import io
import dxv1
from PIL import Image

def find(picture):
    image = Image.open(io.BytesIO(picture.jpeg()))
    # ... find the objects ...
    return [dxv1.box(0, x=120, y=80, w=40, h=20, angle=30, confidence=0.9, label="bottle")]

dxv1.serve(find, job="Job 1", name="My detector", classes={0: "bottle"})
```

In any other language, speak the protocol below over TCP.

### The protocol (DXV1)

The protocol of Delta X Software's *External Vision*; detectors written for it work
unchanged. The app is the server and listens on `127.0.0.1` only.

Every message is a header line `DXV1 <number of bytes>\n` followed by that many bytes of
UTF-8 JSON (one object).

1. The detector connects. The app sends the line `deltax\n`.
2. The detector answers with the line `ExternalVision DXV1\n` (serves every job that has no
   detector of its own; only one such detector at a time) or
   `ExternalVision DXV1 job=<job name>\n` (serves that job only).
3. Optional: the detector sends
   `{"type": "hello", "name": "YOLO bottles", "classes": {"0": "bottle", "2": "can"}}`.
   The app shows the name and offers a part for each class.
4. For every picture the app sends:

   ```json
   {"type": "image", "protocol": "DXV1", "schemaVersion": 1,
    "frameId": "17", "requestId": "4", "trackingId": -3,
    "encoding": "jpg", "width": 640, "height": 480, "channels": 3,
    "payload": "<base64 JPEG>",
    "job": "Job 1", "capturedMs": 1765000000000,
    "region": {"x": 120, "y": 60, "width": 600, "height": 480}, "scale": 1.067}
   ```

   The picture is the job's search area, scaled down to the job's **Send pictures at most**
   if it is wider. `trackingId` is `-3` for a program's picture and `-1` for the panel's
   preview. `job`, `capturedMs`, `region` (search area in the camera picture) and `scale`
   are for logs; you do not need them.

5. The detector answers that picture **exactly once**, even when it sees nothing:

   ```json
   {"type": "objects", "protocol": "DXV1", "schemaVersion": 1,
    "frameId": "17", "requestId": "4", "trackingId": -3,
    "coordinateSpace": "image",
    "list": [
      {"type": 0, "x": 312.5, "y": 201.0, "w": 80, "h": 34, "angle": 30,
       "confidence": 0.93, "label": "bottle"}
    ]}
   ```

   - `frameId`, `requestId`, `trackingId`: copied from the picture. An answer for another
     picture, or later than the job's **Wait for an answer at most**, is dropped.
   - `type`: a whole number, stable for your model (a YOLO class).
   - `x`, `y`: centre, pixels of the picture sent (origin top left, y down).
   - `w`: the side along `angle`; `h`: the other side; pixels.
   - `angle`: degrees, **clockwise on screen**, like OpenCV's `RotatedRect`. A plain YOLO box
     has `angle` 0 and `w` across.
   - `confidence` (0–1, default 1) and `label`: optional.
   - `coordinateSpace` must be `"image"` (or left out). The app turns pixels into robot
     millimetres with the camera's calibration; coordinates a detector converts itself are
     refused, because the app could not check them.

6. The next picture comes only after the answer to the last one.

If the app turns a detector away (another one already serves that job, a wrong greeting), it
sends `{"type": "error", "message": "..."}` and closes the connection.
