"""Packs the glass pieces for Android at half resolution (256 → 128 texels per map).

    python3 halve_pieces.py ../assets assets
"""
import json
import sys

import numpy as np

src, dst = sys.argv[1], sys.argv[2]
meta = json.load(open(src + "/pieces.json"))
S = meta["size"]
OUT = S // 2
n = S * S
data = open(src + "/pieces.bin", "rb").read()
down = lambda x: x.reshape(OUT, 2, OUT, 2, -1).mean(axis=(1, 3))
pieces = []
with open(dst + "/pieces.bin", "wb") as out:
    for p in meta["pieces"]:
        o = p["offset"]
        a = np.frombuffer(data[o:o + n * 8], np.float16).reshape(S, S, 4).astype(np.float32)
        b = np.frombuffer(data[o + n * 8:o + n * 16], np.float16).reshape(S, S, 4).astype(np.float32)
        c = np.frombuffer(data[o + n * 16:o + n * 18], np.uint8).reshape(S, S, 2).astype(np.float32)
        q = dict(p)
        q["offset"] = out.tell()
        out.write(down(a).astype(np.float16).tobytes())
        out.write(down(b).astype(np.float16).tobytes())
        out.write(np.round(down(c)).astype(np.uint8).tobytes())
        pieces.append(q)
json.dump({"size": OUT, "pieces": pieces}, open(dst + "/pieces.json", "w"))
print(len(pieces), "Teile,", OUT, "Texel")
