# The IRIS 2.4 mining parity inputs (signal/): from make_signal_frames.py's
# frames and their truth, each box's track window cut out (a 640 x 320
# window at 1440 lines, round a point near the box) and the bench's lists:
#
#   looks.txt  a search of a boundary-sized area round the box, a search of
#              the whole cut as if it were the window (so the search reads
#              three candidates, its picture padded), a tracked look with
#              the box expected where it is, one expected a little off, one
#              without reading, and one expected far away; each box at the
#              game's default field of view or another
#   crops.txt  the number's crop planned from the drawn pin and number end,
#              from a pin and end a little off, from an end far along, and
#              with the cut placed in a corner of the window at a wide field
#              of view, so the crop is straightened
#   ink.txt    a run of looks at the box with jittered corners, as BoxInk
#              sees them while tracking, the value changing part way
#
#   python3 make_signal_fixtures.py FRAMEDIR OUTDIR SEED
import glob, json, os, random, sys
from PIL import Image

src, out, seed = sys.argv[1], sys.argv[2], int(sys.argv[3])
random.seed(seed)
os.makedirs(os.path.join(out, "images"), exist_ok=True)
looks, crops, ink = [], [], []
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
            fov = random.choice(["nan", "nan", "60", "95", "120"])
            # a boundary-sized search round the box, inside the cut
            sw, sh = round(440 * k), round(200 * k)
            sx = max(ox, min(ox + tw - sw, round(cx - sw / 2 + random.uniform(-40, 40) * k)))
            sy = max(oy, min(oy + th - sh, round(cy - sh / 2 + random.uniform(-30, 30) * k)))
            looks.append(f"{rel} {ox} {oy} {sx} {sy} {sw} {sh} {W} {H} {fov} search")
            looks.append(f"{rel} 0 0 0 0 {tw} {th} {tw} {th} {fov} search")
            height = (((c[0][0] - c[3][0]) ** 2 + (c[0][1] - c[3][1]) ** 2) ** 0.5 + ((c[1][0] - c[2][0]) ** 2 + (c[1][1] - c[2][1]) ** 2) ** 0.5) / 2
            digit = height * CAP_SHARE
            reach = 8 * digit + 3 * k * random.uniform(0, 30)
            full = f"{rel} {ox} {oy} {ox} {oy} {tw} {th} {W} {H} {fov}"
            looks.append(f"{full} track {cx!r} {cy!r} {digit!r} {reach!r}")
            looks.append(f"{full} track {cx + random.uniform(-20, 20)!r} {cy + random.uniform(-10, 10)!r} {digit * random.uniform(0.7, 1.4)!r} {reach!r}")
            looks.append(f"{full} find {cx!r} {cy!r} {digit!r} {reach!r}")
            looks.append(f"{full} track {cx + 400 * k!r} {cy!r} {digit!r} {reach!r}")
            # the crops: pin and end in the cut's pixels
            px, py, pw, ph = box["pin"]
            ex, ey = box["end"]
            pin = [px - ox, py - oy, pw, ph]
            end = [ex - ox, ey - oy]
            line = lambda at, f, p, e: f"{rel} {at[0]} {at[1]} {at[0]} {at[1]} {tw} {th} {W} {H} {f} " + " ".join(repr(v) for v in p + e)
            crops.append(line((ox, oy), fov, pin, end))
            s = random.uniform(0.85, 1.15)
            off = [pin[0] + random.uniform(-1.5, 1.5), pin[1] + random.uniform(-1.5, 1.5), pin[2] * s, pin[3] * s]
            crops.append(line((ox, oy), fov, off, [end[0] + random.uniform(-3, 3), end[1] + random.uniform(-1, 1)]))
            crops.append(line((ox, oy), fov, pin, [pin[0] + 7.5 * ph, pin[1]]))
            corner = (random.choice([0, W - tw]), random.choice([0, H - th]))
            crops.append(line(corner, random.choice(["100", "120"]), pin, end))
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
for n, lines in (("looks.txt", looks), ("crops.txt", crops), ("ink.txt", ink)):
    with open(os.path.join(out, n), "w") as f:
        f.write("\n".join(lines) + "\n")
