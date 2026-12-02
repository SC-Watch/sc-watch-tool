# Synthetic HUD-like frames for the IRIS 2.2 parity check (pixel/): name
# rows over a distance line, on varied backgrounds, in fonts a Linux box
# has. Not game frames, and not meant to read well - only to give IRIS's own
# finder and reader, and the port, the same pixels to work on.
#
#   python3 make_pixel_frames.py OUTDIR COUNT SEED WIDTH HEIGHT
#
# pixel/frames/ came from seeds 2-9 at 2560x1440 and 21 at 1920x1080 (8
# frames each, 6 for seed 21), with Pillow 13 and Ubuntu 24.04's fonts.
import random, sys, os
from PIL import Image, ImageDraw, ImageFont, ImageFilter
out = sys.argv[1]; n = int(sys.argv[2]); seed = int(sys.argv[3])
W, H = int(sys.argv[4]), int(sys.argv[5])
random.seed(seed)
os.makedirs(out, exist_ok=True)
fonts = ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
         "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf", "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
         "/usr/share/fonts/opentype/inter/Inter-Bold.otf", "/usr/share/fonts/truetype/freefont/FreeSans.ttf"]
fonts = [f for f in fonts if os.path.exists(f)] + ["/usr/share/fonts/opentype/inter/Inter-Regular.otf", "/usr/share/fonts/opentype/inter/Inter-Medium.otf"] * 3
A = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
def handle():
    k = random.random()
    if k < 0.08:
        return random.choice(["John Smith", "Kel Varrow", "Ana Ortiz"])
    if k < 0.12:
        return "".join(random.choice(A) for _ in range(random.randint(3, 6))) + random.choice(".,'") + "".join(random.choice(A) for _ in range(3))
    if k < 0.15:
        return "".join(random.choice("ABCDEFGHIJKLMNOPQRSTUVWXYZ") for _ in range(2)) + "-" + "".join(random.choice("0123456789") for _ in range(4)) + "-" + "".join(random.choice("ABCDEFGHIJKLMNOPQRSTUVWXYZ") for _ in range(2))
    s = "".join(random.choice(A) for _ in range(random.randint(4, 16)))
    if random.random() < 0.3:
        i = random.randint(1, len(s) - 1); s = s[:i] + random.choice("_-") + s[i:]
    return s
def dist():
    if random.random() < 0.5:
        v = f"{random.uniform(0.1, 99.9):.1f}km"
    else:
        v = f"{random.uniform(1, 999.9):.1f}m"
    if random.random() < 0.3:
        v += f" [{random.randint(-300, 300)}m/s]"
    return v
for k in range(n):
    kind = k % 4
    if kind == 0:
        img = Image.new("RGB", (W, H), (random.randint(0, 20), random.randint(0, 20), random.randint(5, 30)))
        d = ImageDraw.Draw(img)
        for _ in range(W * H // 4000):
            x, y = random.randrange(W), random.randrange(H); b = random.randint(80, 255); d.point((x, y), (b, b, b))
    elif kind == 1:
        img = Image.new("RGB", (W, H))
        d = ImageDraw.Draw(img)
        top = [random.randint(150, 230) for _ in range(3)]; bot = [random.randint(60, 160) for _ in range(3)]
        for y in range(H):
            t = y / H; d.line([(0, y), (W, y)], tuple(int(top[i] * (1 - t) + bot[i] * t) for i in range(3)))
    elif kind == 2:
        img = Image.effect_noise((W, H), random.randint(20, 60)).convert("RGB")
        img = Image.blend(img, Image.new("RGB", (W, H), (random.randint(20, 120),) * 3), 0.5)
    else:
        img = Image.new("RGB", (W, H), (30, 34, 40))
        d = ImageDraw.Draw(img)
        for _ in range(40):
            x, y = random.randrange(W), random.randrange(H)
            c = tuple(random.randint(0, 255) for _ in range(3))
            d.rectangle([x, y, x + random.randint(20, 400), y + random.randint(20, 300)], fill=c)
        img = img.filter(ImageFilter.GaussianBlur(3))
    d = ImageDraw.Draw(img)
    scale = H / 1440.0
    for p in range(random.randint(4, 10)):
        font = random.choice(fonts)
        size = int(round(random.uniform(14, 18) * scale))
        fn = ImageFont.truetype(font, size); fd = ImageFont.truetype(font, max(8, size - 2))
        colour = random.choice([(235, 235, 235), (240, 240, 240), (90, 230, 120), (240, 70, 60), (120, 210, 255), (255, 255, 255)])
        rows = 1 if random.random() < 0.5 else (2 if random.random() < 0.85 else 3)
        names = [handle() for _ in range(rows)]
        dtext = dist()
        x = random.randint(int(0.12 * W), int(0.8 * W)); y = random.randint(int(0.12 * H), int(0.75 * H))
        pitch = int(round(random.choice([17, 18, 19, 20]) * scale))
        # the rows centred over the distance line, the lowest just above it
        dw = d.textlength(dtext, font=fd)
        for r, nm in enumerate(names):
            tw = d.textlength(nm, font=fn)
            d.text((x + dw / 2 - tw / 2, y - (rows - r) * pitch), nm, font=fn, fill=colour)
        d.text((x, y), dtext, font=fd, fill=colour)
    img.save(os.path.join(out, f"f{seed}_{k:03d}.png"))
