"""JPEG golden cases for pilkit (called last from make_golden.py, so older cases keep their offsets).

* ``decode_jpeg``: small synthetic files, expected = ``Image.open(path).convert("RGBA")`` from the real Pillow.
  - written by Pillow itself: odd sizes, 4:4:4 / 4:2:2 / 4:2:0, quality 30/75/95, progressive, restart
    intervals, optimised tables, grayscale;
  - hand-made baseline files from the tiny encoder below (random coefficients, no forward DCT) for what
    Pillow cannot write: 4:4:0, 4:1:1, 3:1, 4x4 chroma, mixed factors, tables with 9/10 bit codes, Adobe /
    component-id colour space guesses, restart markers, extreme coefficients that hit the range limiter.
* ``real_jpeg``: a few real files of the repo, compared by FNV-1a of the RGBA bytes (like ``real_png``).
"""

from __future__ import annotations

import pathlib
import random

from PIL import Image, ImageOps

ZIGZAG = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61,
    54, 47, 55, 62, 63,
]  # fmt: skip

REAL = [
    "ai_icons/shell.jpg",
    "ai_icons/legacy/part.jpg",
    "ai_icons/about.jpg",
    "themes/demon-blade/preview.jpg",
]


def fnv1a(data: bytes) -> str:
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


# ---------------------------------------------------------------- tiny baseline encoder (random coefficients)
class Bits:
    def __init__(self) -> None:
        self.out = bytearray()
        self.acc = 0
        self.n = 0

    def put(self, code: int, length: int) -> None:
        self.acc = (self.acc << length) | code
        self.n += length
        while self.n >= 8:
            self.n -= 8
            b = (self.acc >> self.n) & 0xFF
            self.out.append(b)
            if b == 0xFF:
                self.out.append(0)
        self.acc &= (1 << self.n) - 1

    def pad(self) -> None:
        if self.n:
            self.put((1 << (8 - self.n)) - 1, 8 - self.n)


def ac_code(sym: int) -> tuple[int, int]:
    """AC table: 200 symbols with 9-bit codes, the remaining 56 with 10-bit codes (needs the slow path)."""
    return (sym, 9) if sym < 200 else (400 + sym - 200, 10)


def seg(marker: int, payload: bytes) -> bytes:
    return bytes([0xFF, marker]) + (len(payload) + 2).to_bytes(2, "big") + payload


def category(v: int) -> int:
    return abs(v).bit_length()


def random_block(rng: random.Random, q: list[int], extreme: bool) -> list[int]:
    """Random quantised coefficients whose dequantised size stays inside what a real encoder can produce
    (|DC| <= ~1000, |AC| <= ~400): beyond that libjpeg-turbo's SIMD IDCT saturates 16-bit lanes where its C
    code wraps, which no real file exercises."""
    blk = [0] * 64
    for i in range(64):
        pos = ZIGZAG[i]
        p = 1.0 if i == 0 else (0.45 if i < 10 else (0.12 if i < 30 else 0.03))
        top = (
            950 if i == 0 else 400 if i < 10 else 150 if (extreme or i < 30) else 60
        ) // q[pos]
        if rng.random() < p and top:
            blk[pos] = (
                rng.randint(-top, top)
                if extreme or i == 0
                else rng.randint(-top, top) // 3
            )
    return blk


def make_jpeg(
    w: int,
    h: int,
    samp: list[tuple[int, int]],
    seed: int,
    *,
    ids=(1, 2, 3),
    jfif: bool = True,
    adobe: int | None = None,
    ri: int = 0,
    extreme: bool = False,
) -> bytes:
    rng = random.Random(seed)
    n = len(samp)
    mh, mv = max(s[0] for s in samp), max(s[1] for s in samp)
    qt = [[rng.randint(1, 24) for _ in range(64)] for _ in range(2)]  # natural order
    out = bytearray(b"\xff\xd8")
    if jfif:
        out += seg(0xE0, b"JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00")
    if adobe is not None:
        out += seg(0xEE, b"Adobe\x00\x64\x00\x00\x00\x00" + bytes([adobe]))
    for t in range(2):
        out += seg(0xDB, bytes([t]) + bytes(qt[t][ZIGZAG[i]] for i in range(64)))
    out += seg(0xC0, bytes([8]) + h.to_bytes(2, "big") + w.to_bytes(2, "big") + bytes([n]) + b"".join(
        bytes([ids[i], samp[i][0] << 4 | samp[i][1], 0 if i == 0 else 1]) for i in range(n)))  # fmt: skip
    dc_bits = [0] * 16
    dc_bits[3] = 12
    ac_bits = [0] * 16
    ac_bits[8], ac_bits[9] = 200, 56
    out += seg(0xC4, bytes([0x00]) + bytes(dc_bits) + bytes(range(12)))
    out += seg(0xC4, bytes([0x10]) + bytes(ac_bits) + bytes(range(256)))
    if ri:
        out += seg(0xDD, ri.to_bytes(2, "big"))
    out += seg(
        0xDA,
        bytes([n]) + b"".join(bytes([ids[i], 0]) for i in range(n)) + bytes([0, 63, 0]),
    )
    bw = Bits()
    pred = [0] * n
    one = n == 1
    # a single component is coded block by block (non-interleaved); otherwise whole MCUs
    if one:
        mcus_x, mcus_y = -(-w // 8), -(-h // 8)
    else:
        mcus_x, mcus_y = -(-w // (8 * mh)), -(-h // (8 * mv))
    count, rst = 0, 0
    for _ in range(mcus_y):
        for _ in range(mcus_x):
            if ri and count and count % ri == 0:
                bw.pad()
                bw.out += bytes([0xFF, 0xD0 + rst])
                rst = (rst + 1) & 7
                pred = [0] * n
            count += 1
            for c in range(n):
                nb = 1 if one else samp[c][0] * samp[c][1]
                for _ in range(nb):
                    blk = random_block(rng, qt[0 if c == 0 else 1], extreme)
                    diff = blk[0] - pred[c]
                    pred[c] = blk[0]
                    s = category(diff)
                    bw.put(s, 4)
                    if s:
                        bw.put(diff if diff > 0 else diff + (1 << s) - 1, s)
                    zz = [blk[ZIGZAG[i]] for i in range(64)]
                    last = max([i for i in range(1, 64) if zz[i]] or [0])
                    run = 0
                    for i in range(1, last + 1):
                        if zz[i] == 0:
                            run += 1
                            continue
                        while run > 15:
                            bw.put(*ac_code(0xF0))
                            run -= 16
                        s = category(zz[i])
                        bw.put(*ac_code(run << 4 | s))
                        bw.put(zz[i] if zz[i] > 0 else zz[i] + (1 << s) - 1, s)
                        run = 0
                    if last < 63:
                        bw.put(*ac_code(0x00))
    bw.pad()
    return bytes(out + bw.out + b"\xff\xd9")


# ---------------------------------------------------------------- the cases
def add(g, out: pathlib.Path, root, mk) -> None:
    jdir = out / "jpeg"
    jdir.mkdir(exist_ok=True)

    def decode_case(name: str, path: pathlib.Path, params: dict) -> None:
        g.case(
            "decode_jpeg",
            name,
            {"file": f"jpeg/{path.name}", **params},
            [],
            lambda path=path: Image.open(path).convert("RGBA"),
        )

    # --- written by Pillow
    k = 0
    for sub in (0, 1, 2):
        for w, h in [
            (1, 1),
            (2, 2),
            (3, 5),
            (9, 7),
            (17, 33),
            (31, 16),
            (64, 48),
            (65, 47),
        ]:
            im = mk("RGB", w, h, 8000 + k, "noise" if k % 3 == 0 else "smooth")
            path = jdir / f"pil{k:02d}.jpg"
            im.save(path, format="JPEG", quality=(30, 75, 95)[k % 3], subsampling=sub)
            decode_case(
                f"pil{k:02d}",
                path,
                {"kind": "pillow", "subsampling": sub, "size": [w, h]},
            )
            k += 1
    for q in (30, 75, 95):
        for kind in ("smooth", "noise"):
            im = mk("RGB", 96, 64, 8100 + q, kind)
            path = jdir / f"pil{k:02d}.jpg"
            im.save(path, format="JPEG", quality=q, subsampling=2)
            decode_case(
                f"pil{k:02d}", path, {"kind": "pillow", "quality": q, "content": kind}
            )
            k += 1
    variants = [
        ("RGB", 97, 61, {"subsampling": 0, "progressive": True}),
        ("RGB", 97, 61, {"subsampling": 1, "progressive": True}),
        ("RGB", 97, 61, {"subsampling": 2, "progressive": True}),
        ("RGB", 130, 77, {"subsampling": 2, "progressive": True, "quality": 95}),
        ("RGB", 53, 41, {"subsampling": 2, "restart_marker_blocks": 1}),
        ("RGB", 53, 41, {"subsampling": 2, "restart_marker_blocks": 3}),
        ("RGB", 53, 41, {"subsampling": 0, "restart_marker_rows": 1}),
        ("RGB", 53, 41, {"subsampling": 1, "restart_marker_rows": 2}),
        ("RGB", 70, 44, {"subsampling": 2, "optimize": True}),
        (
            "RGB",
            70,
            44,
            {"subsampling": 2, "progressive": True, "restart_marker_blocks": 2},
        ),
        ("RGB", 131, 77, {"subsampling": 2, "quality": 90}),
        ("L", 1, 1, {}),
        ("L", 13, 9, {"quality": 30}),
        ("L", 64, 64, {"quality": 95}),
        ("L", 70, 41, {"progressive": True}),
        ("L", 70, 41, {"restart_marker_blocks": 5}),
        ("L", 33, 17, {"optimize": True, "quality": 75}),
    ]
    for mode, w, h, kw in variants:
        im = mk(mode, w, h, 8200 + k, "smooth" if k % 2 else "noise")
        path = jdir / f"pil{k:02d}.jpg"
        im.save(path, format="JPEG", **{"quality": 80, **kw})
        decode_case(
            f"pil{k:02d}",
            path,
            {"kind": "pillow", "mode": mode, "options": kw, "size": [w, h]},
        )
        k += 1

    # --- hand-made files (4:4:0, 4:1:1, ... and colour-space guesses)
    std = [(2, 2), (1, 1), (1, 1)]
    layouts = {
        "444": [(1, 1)] * 3,
        "422": [(2, 1), (1, 1), (1, 1)],
        "420": std,
        "440": [(1, 2), (1, 1), (1, 1)],
        "411": [(4, 1), (1, 1), (1, 1)],
        "31": [(3, 1), (1, 1), (1, 1)],
        "42": [(4, 2), (1, 1), (1, 1)],
        "42_h": [(4, 1), (2, 1), (2, 1)],
        "mixed": [(2, 2), (2, 1), (1, 2)],
        "luma_small": [(1, 1), (2, 2), (2, 2)],
        "21_tall": [(2, 2), (1, 2), (1, 2)],
        "gray_2x2": [(2, 2)],
        "gray": [(1, 1)],
    }
    sizes = [(1, 1), (3, 2), (5, 9), (18, 11), (37, 29), (64, 33)]
    k = 0
    for name, samp in layouts.items():
        for w, h in sizes:
            path = jdir / f"hand{k:02d}.jpg"
            path.write_bytes(
                make_jpeg(
                    w,
                    h,
                    samp,
                    9000 + k,
                    extreme=k % 4 == 0,
                    ri=(3 if k % 5 == 0 else 0),
                )
            )
            decode_case(
                f"hand{k:02d}",
                path,
                {"kind": "handmade", "layout": name, "size": [w, h]},
            )
            k += 1
    spaces = {
        "adobe0_rgb": dict(jfif=False, adobe=0),
        "adobe1_ycc": dict(jfif=False, adobe=1),
        "adobe2_ycc": dict(jfif=False, adobe=2),
        "ids123_nomarker": dict(jfif=False),
        "ids_RGB": dict(jfif=False, ids=(82, 71, 66)),
        "ids_RGB_jfif": dict(jfif=True, ids=(82, 71, 66)),
        "ids_789": dict(jfif=False, ids=(7, 8, 9)),
        "adobe0_with_jfif": dict(jfif=True, adobe=0),
    }
    for name, kw in spaces.items():
        for sname, samp in (("444", layouts["444"]), ("420", std)):
            path = jdir / f"hand{k:02d}.jpg"
            path.write_bytes(make_jpeg(41, 27, samp, 9500 + k, extreme=True, **kw))
            decode_case(
                f"hand{k:02d}",
                path,
                {"kind": "handmade", "layout": sname, "space": name},
            )
            k += 1

    # --- real files of the repo (hash only)
    repo = pathlib.Path(root).parent.parent
    for rel in REAL:
        with Image.open(repo / rel) as raw:
            im = ImageOps.exif_transpose(raw).convert("RGBA")
        g.cases.append(
            {
                "op": "real_jpeg",
                "id": f"real_jpeg/{rel}",
                "params": {"file": rel},
                "inputs": [],
                "expected": {
                    "value": {
                        "w": im.size[0],
                        "h": im.size[1],
                        "fnv": fnv1a(im.tobytes()),
                    }
                },
            }
        )
