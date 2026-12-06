"""My detector for Delta X Software Pro: write how to find the parts in find() below.

The app starts this script, sends it the picture of the job's search area and picks what it
returns. As it is, it reports one object in the middle of the picture: enough to try the whole
way (a part for type 0, calibration, the robot going there) before you write your own.

Each object is a box in pixels of the picture (origin top left, x to the right, y down):
    dx.box(cls, x1, y1, x2, y2)             straight sides (what YOLO gives)
    dx.rbox(cls, cx, cy, w, h, angle)       turned: centre, sides, degrees clockwise on screen
with confidence= (0 to 1) and label= if you have them. cls is the type of object, a whole
number: in the app each type can become a part.

What you print shows in the app (Vision, step Parts, Output). A module that is missing is
shown there too, with the command that installs it.

Try it without the app on the pictures in samples/ (Vision, step Parts, Save a sample picture):
    python3 detector.py --try
It prints what find() returned and draws the boxes into tried/.
"""

import deltax_detector as dx

# The types of object this detector reports, and their names.
CLASSES = {0: "part"}


def find(picture):
    # picture.jpeg     the picture as JPEG bytes
    # picture.width, picture.height
    # picture.job      the name of the vision job
    # picture.image()  a Pillow image          (python -m pip install pillow)
    # picture.bgr()    an OpenCV / NumPy array (python -m pip install opencv-python)
    #
    # With a YOLO model (python -m pip install ultralytics), load it once, outside find():
    #     from ultralytics import YOLO
    #     model = YOLO("best.pt")
    # then here:
    #     result = model.predict(picture.image(), verbose=False)[0]
    #     return [dx.box(c, *xyxy, confidence=p, label=model.names[int(c)])
    #             for xyxy, c, p in zip(result.boxes.xyxy.tolist(),
    #                                   result.boxes.cls.tolist(),
    #                                   result.boxes.conf.tolist())]
    cx, cy = picture.width / 2, picture.height / 2
    return [dx.box(0, cx - 20, cy - 20, cx + 20, cy + 20, confidence=1.0, label="part")]


if __name__ == "__main__":
    dx.serve(find, name="My detector", classes=CLASSES)
