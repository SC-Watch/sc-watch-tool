# Exact comparison of the C# and Rust bench outputs (iris22_bench and
# examples/pixel_bench.rs): JSON trees value for value - floats must be
# equal, not close - and raw tensors byte for byte.
#
#   python3 compare_pixel.py json|jsonl|bin CS_FILE RS_FILE
import json, sys, struct
def walk(a, b, path, out):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                out.append(f"{path}.{k}: only in {'cs' if k in a else 'rs'}")
                continue
            walk(a[k], b[k], f"{path}.{k}", out)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append(f"{path}: length {len(a)} vs {len(b)}")
        for i, (x, y) in enumerate(zip(a, b)):
            walk(x, y, f"{path}[{i}]", out)
    else:
        if isinstance(a, bool) or isinstance(b, bool) or not isinstance(a, (int, float)) or not isinstance(b, (int, float)):
            if a != b:
                out.append(f"{path}: {a!r} vs {b!r}")
        elif float(a) != float(b):
            out.append(f"{path}: {a!r} vs {b!r} (diff {float(a) - float(b):.3g})")
def cmp_json(cs, rs, lines=False):
    out = []
    if lines:
        A = [json.loads(l) for l in open(cs) if l.strip()]
        B = [json.loads(l) for l in open(rs) if l.strip()]
        walk(A, B, "", out)
    else:
        walk(json.load(open(cs)), json.load(open(rs)), "", out)
    return out
def cmp_bin(cs, rs):
    a = open(cs, 'rb').read(); b = open(rs, 'rb').read()
    if a == b:
        return []
    if len(a) != len(b):
        return [f"size {len(a)} vs {len(b)}"]
    n = sum(1 for i in range(0, len(a)) if a[i] != b[i])
    first = next(i for i in range(len(a)) if a[i] != b[i])
    return [f"{n} bytes differ, first at {first}"]
kind, cs, rs = sys.argv[1:4]
diffs = cmp_bin(cs, rs) if kind == "bin" else cmp_json(cs, rs, kind == "jsonl")
for d in diffs[:15]:
    print("   ", d)
print(("SAME  " if not diffs else f"DIFF({len(diffs)}) ") + rs)
sys.exit(1 if diffs else 0)
