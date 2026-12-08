# The IRIS 2.3 mining parity inputs (signal/): from make_signal_frames.py's
# frames and their truth, each box's track window cut out (a 640 x 320
# window at 1440 lines, round a point near the box) and the bench's lists:
#
#   looks.txt  a search of a boundary-sized area round the box, a tracked
#              look with the box expected where it is, one expected a little
#              off, one without reading, and one expected far away
#   boxes.txt  the box read from its true corners, and from corners moved
#              by up to a pixel and a half
#   ink.txt    a run of looks at the box with jittered corners, as BoxInk
#              sees them while tracking, the value changing part way
#
#   python3 make_signal_fixtures.py FRAMEDIR OUTDIR SEED
import glob, json, os, random, sys
from PIL import Image

src, out, seed = sys.argv[1], sys.argv[2], int(sys.argv[3])
random.seed(seed)
os.makedirs(os.path.join(out, "images"), exist_ok=True)
looks, boxes, ink = [], [], []
CAP_SHARE = 0.518
for tf in sorted(glob.glob(os.path.join(src, "truth_s*.json"))):
    truth = json.load(open(tf))
    for name in sorted(truth):
        img = Image.open(os.path.join(src, name)).convert("RGB")
        W, H = img.size
        k = H / 1440
        for b, box in enumerate(truth[name]):
            c = box["corners"]
            cx = sum(p[0] for p in c) / 4
            cy = sum(p[1] for p in c) / 4
            tw, th = min(W, round(640 * k)), min(H, round(320 * k))
            ox = max(0, min(W - tw, round(cx + random.uniform(-60, 60) * k - tw / 2)))
            oy = max(0, min(H - th, round(cy + random.uniform(-40, 40) * k - th / 2)))
            png = f"{name[:-4]}_{b}.png"
            img.crop((ox, oy, ox + tw, oy + th)).save(os.path.join(out, "images", png))
            rel = f"images/{png}"
            # a boundary-sized search round the box, inside the cut
            sw, sh = round(300 * k), round(200 * k)
            sx = max(ox, min(ox + tw - sw, round(cx - sw / 2 + random.uniform(-40, 40) * k)))
            sy = max(oy, min(oy + th - sh, round(cy - sh / 2 + random.uniform(-30, 30) * k)))
            looks.append(f"{rel} {ox} {oy} {sx} {sy} {sw} {sh} {H} search")
            height = (((c[0][0] - c[3][0]) ** 2 + (c[0][1] - c[3][1]) ** 2) ** 0.5 + ((c[1][0] - c[2][0]) ** 2 + (c[1][1] - c[2][1]) ** 2) ** 0.5) / 2
            digit = height * CAP_SHARE
            reach = 8 * digit + 3 * k * random.uniform(0, 30)
            full = f"{rel} {ox} {oy} {ox} {oy} {tw} {th} {H}"
            looks.append(f"{full} track {cx!r} {cy!r} {digit!r} {reach!r}")
            looks.append(f"{full} track {cx + random.uniform(-20, 20)!r} {cy + random.uniform(-10, 10)!r} {digit * random.uniform(0.7, 1.4)!r} {reach!r}")
            looks.append(f"{full} find {cx!r} {cy!r} {digit!r} {reach!r}")
            looks.append(f"{full} track {cx + 400 * k!r} {cy!r} {digit!r} {reach!r}")
            local = [[p[0] - ox, p[1] - oy] for p in c]
            boxes.append(f"{rel} " + " ".join(repr(v) for p in local for v in p))
            for _ in range(2):
                moved = [[p[0] + random.uniform(-1.5, 1.5), p[1] + random.uniform(-1.5, 1.5)] for p in local]
                boxes.append(f"{rel} " + " ".join(repr(v) for p in moved for v in p))
            digits = "".join(ch for ch in box["text"] if ch.isdigit())
            value = int(digits) if random.random() < 0.8 else -1
            # BoxInk learns from its first ten looks, so a run of 28: ten
            # learnt, refinements, one look well off (past the shift limit),
            # the value changing at 16 (learnt again) and two more refined
            ink.append("reset")
            for i in range(28):
                d = random.uniform(-0.8, 0.8), random.uniform(-0.8, 0.8)
                if i == 13:
                    d = (7 * k, 0.0)
                moved = [[p[0] + d[0] + random.uniform(-0.3, 0.3), p[1] + d[1] + random.uniform(-0.3, 0.3)] for p in c]
                v = value if i < 16 or value < 0 else value + 1
                ink.append(f"{rel} {ox} {oy} {ox} {oy} {tw} {th} {v} " + " ".join(repr(x) for p in moved for x in p))
for n, lines in (("looks.txt", looks), ("boxes.txt", boxes), ("ink.txt", ink)):
    with open(os.path.join(out, n), "w") as f:
        f.write("\n".join(lines) + "\n")
