# A synthetic scanner clip for the IRIS 2.4 mining tracker check
# (signal/track): one signal box, drawn as make_signal_frames.py draws
# them, over a still background in a 1920 x 1080 window. At 60 frames a
# second it is found, drifts as a head turn would move it, and its value
# changes; then it is gone (frames 8 a second, for longer than the
# label's hold) and comes back.
#
#   python3 make_signal_sequence.py OUTDIR SEED
#
# Writes OUTDIR/seq_NNN.png and OUTDIR/sequence.txt: a header line
# "width height frameIntervalMs gameFovDegrees", then "png frameMs" per
# frame (png "-" for a frame with no box).
import os, random, sys

import make_signal_frames as frames

out, seed = sys.argv[1], int(sys.argv[2])
frames.W, frames.H = W, H = 1920, 1080
random.seed(seed)
os.makedirs(out, exist_ok=True)
background = frames.background()
digit = random.uniform(15, 18) * H / 1440
style = random.randrange(1 << 30)


def drawn(text):
    random.seed(style)  # the same font, colours and tilt for each value
    box, corners, _, _ = frames.signal_box(text, digit)
    return frames.perspective(box, corners)[0]


first, second = drawn("3,170"), drawn("6,340")
interval = 1000.0 / 60.0
lines = [f"{W} {H} {interval!r} 80"]
ms = 1000.0
x, y = 905.0, 340.0
for i in range(40):
    if i < 26:
        ms += interval
        x += 2.6
        y += 0.9
        box = first if i < 14 else second
    elif i < 37:
        ms += 125.0  # gone: captured at 8 a second
        box = None
    else:
        ms += interval
        x, y = 920.0, 350.0
        box = first
    if box is None:
        lines.append(f"- {ms!r}")
        continue
    img = background.copy()
    picture = box
    img.paste(picture, (int(round(x)), int(round(y))), picture)
    name = f"seq_{i:03d}.png"
    img.save(os.path.join(out, name))
    lines.append(f"{name} {ms!r}")
background.save(os.path.join(out, "seq_empty.png"))
with open(os.path.join(out, "sequence.txt"), "w") as f:
    f.write("\n".join(lines) + "\n")
