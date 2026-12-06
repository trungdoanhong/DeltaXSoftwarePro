"""A detector that finds coloured parts, written by hand: a starting point for your own.

Each --find gives a detector type and a colour. Every patch of that colour big enough is
reported with its centre, its long and short side and its direction.

    python color_detect.py --find 0=red --find 1=blue
    python color_detect.py --find 0=red --min-area 150 --job "Job 1"

Colours: red, orange, yellow, green, cyan, blue, purple, white, black.

Needs Pillow:  python -m pip install pillow
Pure Python: fine for a few pictures a second on small pictures. Set "Send pictures at
most" to 640 px in the detector settings of the job, or use OpenCV for more.
"""

import argparse
import io
import math

import dxv1

try:
    from PIL import Image
except ImportError:  # say what to do instead of a stack trace
    raise SystemExit("color_detect.py needs Pillow: python -m pip install pillow")

# Hue in degrees (0–360), saturation and value in 0–255.
COLOURS = {
    "red": {"hue": [(0, 15), (340, 360)], "sat": (90, 255), "val": (70, 255)},
    "orange": {"hue": [(15, 40)], "sat": (90, 255), "val": (70, 255)},
    "yellow": {"hue": [(40, 70)], "sat": (90, 255), "val": (70, 255)},
    "green": {"hue": [(70, 170)], "sat": (70, 255), "val": (50, 255)},
    "cyan": {"hue": [(170, 200)], "sat": (70, 255), "val": (50, 255)},
    "blue": {"hue": [(200, 260)], "sat": (70, 255), "val": (50, 255)},
    "purple": {"hue": [(260, 340)], "sat": (70, 255), "val": (50, 255)},
    "white": {"hue": [(0, 360)], "sat": (0, 50), "val": (180, 255)},
    "black": {"hue": [(0, 360)], "sat": (0, 255), "val": (0, 50)},
}

# Pictures are searched at most this wide (sizes are reported in the picture's pixels).
WORK_WIDTH = 400


def parse_find(text):
    type_, sep, colour = text.partition("=")
    colour = colour.strip().lower()
    if not sep or colour not in COLOURS:
        raise argparse.ArgumentTypeError(
            "write TYPE=COLOUR, for example 0=red; colours: " + ", ".join(COLOURS))
    return int(type_), colour


def mask_of(hsv, colour):
    """1 where the pixel has the colour."""
    rule = COLOURS[colour]
    hues = [(lo * 255 / 360, hi * 255 / 360) for lo, hi in rule["hue"]]
    s_lo, s_hi = rule["sat"]
    v_lo, v_hi = rule["val"]
    return bytearray(
        1 if s_lo <= s <= s_hi and v_lo <= v <= v_hi and any(lo <= h <= hi for lo, hi in hues)
        else 0
        for h, s, v in hsv
    )


def patches(mask, width, height, min_area):
    """The connected patches of the mask (4-neighbours): lists of pixel indices."""
    seen = bytearray(len(mask))
    found = []
    for start in range(len(mask)):
        if not mask[start] or seen[start]:
            continue
        seen[start] = 1
        stack = [start]
        pixels = []
        while stack:
            i = stack.pop()
            pixels.append(i)
            x = i % width
            for j in (i - 1 if x > 0 else -1, i + 1 if x < width - 1 else -1,
                      i - width, i + width):
                if 0 <= j < len(mask) and mask[j] and not seen[j]:
                    seen[j] = 1
                    stack.append(j)
        if len(pixels) >= min_area:
            found.append(pixels)
    return found


def measure(pixels, width):
    """Centre, long side, short side and direction (degrees, clockwise on screen)."""
    n = len(pixels)
    xs = [i % width for i in pixels]
    ys = [i // width for i in pixels]
    cx, cy = sum(xs) / n, sum(ys) / n
    sxx = sum((x - cx) ** 2 for x in xs) / n
    syy = sum((y - cy) ** 2 for y in ys) / n
    sxy = sum((x - cx) * (y - cy) for x, y in zip(xs, ys)) / n
    theta = 0.5 * math.atan2(2 * sxy, sxx - syy)  # y points down: clockwise on screen
    c, s = math.cos(theta), math.sin(theta)
    along = [(x - cx) * c + (y - cy) * s for x, y in zip(xs, ys)]
    across = [-(x - cx) * s + (y - cy) * c for x, y in zip(xs, ys)]
    w = max(along) - min(along) + 1
    h = max(across) - min(across) + 1
    return cx, cy, w, h, math.degrees(theta)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    dxv1.add_arguments(parser)
    parser.add_argument("--find", type=parse_find, action="append", required=True,
                        metavar="TYPE=COLOUR", help="a detector type and its colour (repeat)")
    parser.add_argument("--min-area", type=int, default=60,
                        help="smallest patch reported, pixels of the picture (default 60)")
    args = parser.parse_args()

    def find(picture):
        image = Image.open(io.BytesIO(picture.jpeg())).convert("RGB")
        k = min(1.0, WORK_WIDTH / image.width)
        if k < 1.0:
            image = image.resize((max(1, round(image.width * k)), max(1, round(image.height * k))))
        # Sizes in the picture sent; the work picture may be smaller.
        back = picture.width / image.width
        hsv = list(image.convert("HSV").getdata())
        found = []
        for type_, colour in args.find:
            mask = mask_of(hsv, colour)
            for pixels in patches(mask, image.width, image.height,
                                  max(1, int(args.min_area / (back * back)))):
                cx, cy, w, h, angle = measure(pixels, image.width)
                found.append(dxv1.box(type_, (cx + 0.5) * back, (cy + 0.5) * back,
                                      w * back, h * back, angle, 1.0, colour))
        return found

    classes = {type_: colour for type_, colour in args.find}
    dxv1.serve(find, args.host, args.port, args.job, name="Colour detector", classes=classes)


if __name__ == "__main__":
    main()
