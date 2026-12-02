# IRIS 2.2's own answers on pixel/frames/, for tests/pixel_golden.rs: the
# reference bench (iris22_bench, IRIS's classes unchanged) run over the
# synthetic frames. Raw tensors are kept as SHA-1 hashes.
#
#   python3 make_pixel_fixtures.py dotnet /path/to/IrisBench.dll
#
# Writes pixel/out/ (each frame read, whole screen and IRIS's scan area),
# pixel/finder.json (the finder at a low tau on a.png, for many candidates),
# pixel/rows.txt + rows.jsonl (rows read by the reader) and pixel/tints.txt +
# tints.jsonl (RowColour on boxes).
import hashlib, json, os, random, struct, subprocess, sys, tempfile

here = os.path.dirname(os.path.abspath(__file__))
frames = os.path.join(here, "pixel", "frames")
bench = sys.argv[1:]
tmp = tempfile.mkdtemp()


def run(*args):
    subprocess.run(bench + [str(a) for a in args], cwd=frames, check=True, stdout=subprocess.DEVNULL)


def size(png):
    w, h = struct.unpack(">II", open(os.path.join(frames, png), "rb").read(24)[16:24])
    return w, h


def sha1(path):
    return hashlib.sha1(open(path, "rb").read()).hexdigest()


run("frames", "frames.txt", os.path.join(here, "pixel", "out"))

w, h = size("a.png")
run("finder", "a.png", h, 0.05, os.path.join(tmp, "fd"))
doc = json.load(open(os.path.join(tmp, "fd.json")))
json.dump({"png": "a.png", "window_height": h, "tau": 0.05, "head_sha1": sha1(os.path.join(tmp, "fd.head.bin")), "finder": doc},
          open(os.path.join(here, "pixel", "finder.json"), "w"))

random.seed(22)
rows, tints = [], []
for png in ("a.png", "c.png"):
    w, h = size(png)
    unit = 12.0 * h / 1440.0
    run("finder", png, h, 0.05, os.path.join(tmp, "c"))
    for c in json.load(open(os.path.join(tmp, "c.json")))["cands"][:30]:
        rows.append(f"{png} {c['x']!r} {c['x'] + c['w'] - 1!r} {c['y']!r} {unit!r}")
        for e in c["edges"] or []:
            if e["cap"] is not None:
                rows.append(f"{png} {e['l']!r} {e['r']!r} {e['cap']!r} {unit!r}")
                tints.append(f"{png} {round(e['l'])} {round(e['cap'])} {round(e['r'] - e['l'] + 1)} {max(1, round(unit))} {c['h']!r}")
    for _ in range(10):
        x, y = random.uniform(-40, w), random.uniform(-20, h)
        rows.append(f"{png} {x!r} {x + random.uniform(-5, 300)!r} {y!r} {random.choice([unit, 9.0, 18.0])!r}")
        tints.append(f"{png} {random.randint(-20, w)} {random.randint(-20, h)} {random.randint(-3, 300)} {random.randint(-3, 40)} {random.uniform(5, 30)!r}")
open(os.path.join(here, "pixel", "rows.txt"), "w").write("\n".join(rows) + "\n")
open(os.path.join(here, "pixel", "tints.txt"), "w").write("\n".join(tints) + "\n")
run("readerlist", os.path.join(here, "pixel", "rows.txt"), os.path.join(tmp, "r"))
out = []
for line in open(os.path.join(tmp, "r.jsonl")):
    if not line.strip():
        continue
    r = json.loads(line)
    k = r["k"]
    for part in ("base", "lp"):
        p = os.path.join(tmp, f"r.{k}.{part}.bin")
        r[part + "_sha1"] = sha1(p) if os.path.exists(p) else None
    out.append(json.dumps(r))
open(os.path.join(here, "pixel", "rows.jsonl"), "w").write("\n".join(out) + "\n")
run("tintlist", os.path.join(here, "pixel", "tints.txt"), os.path.join(here, "pixel", "tints.jsonl"))
print(len(rows), "rows,", len(tints), "boxes")
