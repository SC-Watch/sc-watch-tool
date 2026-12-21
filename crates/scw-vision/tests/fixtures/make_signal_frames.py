# Synthetic scanner frames for the IRIS 2.4 mining parity check (signal/):
# a signal box - a map pin, then a number such as 12,345 - drawn flat, then
# tilted and placed on a varied background, with the box's true corners,
# the pin's centre and size and the number's end written beside each frame.
# Not game frames - drawn from shapes and stock fonts, only to give IRIS's
# own finder and reader, and the port, the same pixels (2.4's finder looks
# for a pin left of the number, so the icon is one).
#
#   python3 make_signal_frames.py OUTDIR COUNT SEED WIDTH HEIGHT
#
# signal/ was cut (make_signal_fixtures.py, seed 11) from seeds 3-5 at
# 2560x1440 (8 frames each) and 7 at 1920x1080 (6 frames), made with
# Pillow 13 and Ubuntu 24.04's fonts.
import json, math, os, random, sys
from PIL import Image, ImageDraw, ImageFilter, ImageFont

W, H = 2560, 1440  # set by main, or by make_signal_sequence.py
fonts = ["/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
         "/usr/share/fonts/opentype/inter/Inter-Bold.otf", "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf",
         "/usr/share/fonts/opentype/inter/Inter-Medium.otf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]
fonts = [f for f in fonts if os.path.exists(f)]
CAP_SHARE, CAP_TOP, INK_LEFT = 0.518, 0.300, 1.574


def number():
    v = random.choice([random.randint(1000, 99999), random.randint(100, 999), random.randint(100000, 999999), random.randint(1, 99)])
    return f"{v:,}"


def background():
    img = Image.new("RGB", (W, H))
    d = ImageDraw.Draw(img)
    a = [random.randint(0, 60) for _ in range(3)]
    b = [random.randint(0, 140) for _ in range(3)]
    for y in range(0, H, 4):
        t = y / H
        d.rectangle([0, y, W, y + 4], fill=tuple(int(a[k] + (b[k] - a[k]) * t) for k in range(3)))
    for _ in range(random.randint(10, 40)):
        x, y = random.randrange(W), random.randrange(H)
        r = random.randint(20, 400)
        c = tuple(random.randint(0, 200) for _ in range(3))
        d.ellipse([x - r, y - r, x + r, y + r], fill=c)
    img = img.filter(ImageFilter.GaussianBlur(random.uniform(2, 12)))
    d = ImageDraw.Draw(img)
    for _ in range(random.randint(0, 12)):  # HUD clutter: lines and words
        c = tuple(random.randint(120, 255) for _ in range(3))
        x, y = random.randrange(W), random.randrange(H)
        if random.random() < 0.5:
            d.line([x, y, x + random.randint(-300, 300), y + random.randint(-40, 40)], fill=c, width=random.randint(1, 3))
        else:
            f = ImageFont.truetype(random.choice(fonts), random.randint(12, 30))
            d.text((x, y), random.choice(["MASS", "INSTABILITY", "RESISTANCE", "2.4 km", "SCAN", "QUANTANIUM 12%"]), font=f, fill=c)
    return img


def signal_box(text, digit):
    """The box drawn flat at a digit height of `digit` px: its picture, its
    corners, and the pin (centre, width, height) and the number's end."""
    bh = digit / CAP_SHARE
    f = ImageFont.truetype(random.choice(fonts), 10)
    # a font size whose capitals are `digit` tall
    size = 10
    for size in range(6, 400):
        f = ImageFont.truetype(f.path, size)
        top, bottom = f.getbbox("8")[1], f.getbbox("8")[3]
        if bottom - top >= digit:
            break
    tw = f.getlength(text)
    bl = INK_LEFT * bh + tw + 0.224 * bh + random.uniform(0, 0.4) * bh
    pad = int(bh)
    w, h = int(math.ceil(bl)) + 2 * pad, int(math.ceil(bh)) + 2 * pad
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    hue = random.choice([(150, 140, 230), (120, 160, 230), (170, 130, 220), (90, 200, 220), (200, 200, 220)])
    text_c = tuple(min(255, 215 + random.randint(0, 40) + (c - 200) // 6) for c in hue) + (255,)
    back_c = tuple(int(c * random.uniform(0.45, 0.8)) for c in hue) + (random.randint(150, 235),)
    d.rounded_rectangle([pad, pad, pad + bl, pad + bh], radius=max(1, int(bh / 6)), fill=back_c)
    # the icon: a map pin (a round head with a hole, its point, and the
    # ground under it) in the left part
    ih = bh * random.uniform(0.86, 0.96)
    cx, top = pad + random.uniform(0.78, 0.9) * bh, pad + (bh - ih) / 2
    r = 0.23 * ih
    hy = top + r + 0.02 * ih
    d.ellipse([cx - r, hy - r, cx + r, hy + r], fill=text_c)
    d.polygon([(cx - 0.86 * r, hy + 0.5 * r), (cx + 0.86 * r, hy + 0.5 * r), (cx, top + 0.74 * ih)], fill=text_c)
    hole = 0.42 * r
    d.ellipse([cx - hole, hy - hole, cx + hole, hy + hole], fill=back_c[:3] + (255,))
    gw, gh = 0.4 * ih, 0.07 * ih
    gy = top + 0.86 * ih
    d.ellipse([cx - gw, gy - gh, cx + gw, gy + gh], fill=text_c)
    top = f.getbbox("8")[1]
    d.text((pad + INK_LEFT * bh, pad + CAP_TOP * bh - top), text, font=f, fill=text_c)
    corners = [(pad, pad), (pad + bl, pad), (pad + bl, pad + bh), (pad, pad + bh)]
    pin = (cx, pad + bh / 2, 2 * gw, ih)
    end = (pad + INK_LEFT * bh + tw, pad + CAP_TOP * bh + digit / 2)
    return img, corners, pin, end


def perspective(img, corners, points=()):
    """A gentle random tilt: the picture and where its corners (and the
    other points) went."""
    w, h = img.size
    j = lambda: random.uniform(-0.06, 0.06)
    dst = [(0 + j() * w, 0 + j() * h), (w + j() * w, 0 + j() * h), (w + j() * w, h + j() * h), (0 + j() * w, h + j() * h)]
    src = [(0, 0), (w, 0), (w, h), (0, h)]
    # solve the homography dst -> src for PIL (it maps output to input)
    import numpy as np
    A, B = [], []
    for (x, y), (u, v) in zip(dst, src):
        A.append([x, y, 1, 0, 0, 0, -u * x, -u * y]); B.append(u)
        A.append([0, 0, 0, x, y, 1, -v * x, -v * y]); B.append(v)
    coef = np.linalg.solve(np.array(A, float), np.array(B, float))
    minx, miny = min(p[0] for p in dst), min(p[1] for p in dst)
    maxx, maxy = max(p[0] for p in dst), max(p[1] for p in dst)
    ow, oh = int(math.ceil(maxx - minx)) + 2, int(math.ceil(maxy - miny)) + 2
    # shift so the output starts at (minx, miny)
    T = np.array([[1, 0, minx], [0, 1, miny], [0, 0, 1]], float)
    Hm = np.append(coef, 1).reshape(3, 3) @ T
    Hm = Hm / Hm[2, 2]
    tilted = img.transform((ow, oh), Image.PERSPECTIVE, tuple(Hm.flatten()[:8]), Image.BICUBIC)
    inv = np.linalg.inv(Hm)
    moved = []
    for (x, y) in list(corners) + list(points):
        p = inv @ np.array([x, y, 1.0])
        moved.append((float(p[0] / p[2]), float(p[1] / p[2])))
    return tilted, moved[:len(corners)], moved[len(corners):]


def main():
    global W, H
    out = sys.argv[1]; n = int(sys.argv[2]); seed = int(sys.argv[3])
    W, H = int(sys.argv[4]), int(sys.argv[5])
    random.seed(seed)
    os.makedirs(out, exist_ok=True)
    truth = {}
    for i in range(n):
        img = background()
        boxes = []
        for _ in range(random.choice([1, 1, 1, 2])):
            digit = random.uniform(8, 22) * H / 1440
            text = number()
            box, corners, pin, end = signal_box(text, digit)
            points = [pin[:2], end]
            if random.random() < 0.7:
                box, corners, points = perspective(box, corners, points)
            x = random.randint(int(W * 0.25), int(W * 0.7))
            y = random.randint(int(H * 0.2), int(H * 0.7))
            img.paste(box, (x, y), box)
            # points as pixel centres (PIL draws a corner at the pixel's edge)
            at = lambda p: [x + p[0] - 0.5, y + p[1] - 0.5]
            boxes.append({"text": text, "corners": [at(p) for p in corners], "pin": at(points[0]) + [pin[2], pin[3]], "end": at(points[1])})
        if random.random() < 0.3:
            img = img.filter(ImageFilter.GaussianBlur(random.uniform(0.3, 0.9)))
        name = f"s{seed}_{i:03d}.png"
        img.save(os.path.join(out, name))
        truth[name] = boxes
    with open(os.path.join(out, f"truth_s{seed}.json"), "w") as f:
        json.dump(truth, f, indent=1)


if __name__ == "__main__":
    main()
