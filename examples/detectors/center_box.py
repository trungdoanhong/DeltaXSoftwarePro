"""The smallest detector: it does not look at the picture, it reports one object of type 0
in its centre. Use it to try the whole way (connection, a part for type 0, calibration,
the robot going to the middle of the picture) before your real detector is ready.

    python center_box.py                      # every job that has no detector of its own
    python center_box.py --job "Job 1"        # only this job

Only the Python standard library.
"""

import argparse

import dxv1


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    dxv1.add_arguments(parser)
    parser.add_argument("--size", type=float, default=40, help="box side, pixels (default 40)")
    args = parser.parse_args()

    def find(picture):
        return [dxv1.box(0, picture.width / 2, picture.height / 2, args.size, args.size,
                         confidence=1.0, label="centre")]

    dxv1.serve(find, args.host, args.port, args.job, name="Centre box",
               classes={0: "centre"})


if __name__ == "__main__":
    main()
