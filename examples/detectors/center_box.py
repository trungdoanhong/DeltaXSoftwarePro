"""The smallest detector: it does not look at the picture, it reports one object of type 0
in its centre. Use it to try the whole way (the detector answering, a part for type 0,
calibration, the robot going to the middle of the picture) before your real detector is
ready.

    python center_box.py                 # answers at http://127.0.0.1:8765
    python center_box.py --port 9000

Only the Python standard library.
"""

import argparse

import deltax_detector as dx


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    dx.add_arguments(parser)
    parser.add_argument("--size", type=float, default=40, help="box side, pixels (default 40)")
    args = parser.parse_args()
    half = args.size / 2

    def find(picture):
        cx, cy = picture.width / 2, picture.height / 2
        return [dx.box(0, cx - half, cy - half, cx + half, cy + half,
                       confidence=1.0, label="centre")]

    dx.serve(find, name="Centre box", classes={0: "centre"}, host=args.host, port=args.port)


if __name__ == "__main__":
    main()
