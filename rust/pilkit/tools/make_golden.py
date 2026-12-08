"""Generate golden data for pilkit with the real Pillow (12.1.1).

Writes tests/golden/manifest.json + tests/golden/blob.bin. Everything is seeded and deterministic.
Run: python -X utf8 rust/pilkit/tools/make_golden.py
"""

from __future__ import annotations

import hashlib
import json
import math
import pathlib
import random
import sys

import PIL
from PIL import Image, ImageChops, ImageDraw, ImageEnhance, ImageFilter, ImageOps

assert PIL.__version__ == "12.1.1", PIL.__version__

ROOT = pathlib.Path(__file__).resolve().parent.parent
import os

OUT = pathlib.Path(os.environ.get("PILKIT_GOLDEN_OUT", ROOT / "tests" / "golden"))
STRESS = int(
    os.environ.get("PILKIT_STRESS", "1")
)  # multiplies the random ImageDraw sweeps (not committed)
OUT.mkdir(parents=True, exist_ok=True)

BANDS = {"L": 1, "RGB": 3, "RGBA": 4, "HSV": 3}
FILTERS = {
    "BOX": Image.Resampling.BOX,
    "BILINEAR": Image.Resampling.BILINEAR,
    "BICUBIC": Image.Resampling.BICUBIC,
    "LANCZOS": Image.Resampling.LANCZOS,
}


class Gold:
    def __init__(self) -> None:
        self.blob = bytearray()
        self.seen: dict[str, dict] = {}
        self.cases: list[dict] = []

    def img(self, im: Image.Image) -> dict:
        data = im.tobytes()
        key = f"{im.mode}{im.size}{hashlib.sha1(data).hexdigest()}"
        if key not in self.seen:
            self.seen[key] = {
                "mode": im.mode,
                "w": im.size[0],
                "h": im.size[1],
                "off": len(self.blob),
                "len": len(data),
            }
            self.blob += data
        return self.seen[key]

    def case(self, op: str, name: str, params: dict, inputs: list, fn) -> None:
        """Run ``fn()`` (the real Pillow call) and record its image / value / error."""
        try:
            res = fn()
        except Exception as exc:  # noqa: BLE001 - the error kind is part of the contract
            expected = {"error": type(exc).__name__}
        else:
            if isinstance(res, Image.Image):
                expected = {"image": self.img(res)}
            else:
                expected = {"value": res}
        self.cases.append(
            {
                "op": op,
                "id": f"{op}/{name}",
                "params": params,
                "inputs": [self.img(i) for i in inputs],
                "expected": expected,
            }
        )


def rnd(mode: str, w: int, h: int, seed: int, kind: str = "noise") -> Image.Image:
    r = random.Random(seed)
    b = BANDS[mode]
    if kind == "noise" or mode != "RGBA" and kind == "alpha":
        return Image.frombytes(mode, (w, h), r.randbytes(w * h * b))
    if kind == "smooth":
        data = bytearray()
        for y in range(h):
            for x in range(w):
                for c in range(b):
                    data.append(
                        int(
                            (
                                x * 7
                                + y * 5
                                + c * 40
                                + 30 * math.sin((x + c) / 3.0)
                                + r.randrange(6)
                            )
                            % 256
                        )
                    )
        return Image.frombytes(mode, (w, h), bytes(data))
    if kind == "alpha":
        data = bytearray()
        for y in range(h):
            for x in range(w):
                rgb = r.randbytes(3)
                if x < w // 3 and y < h // 3:
                    a = 0
                elif x >= 2 * w // 3 and y >= 2 * h // 3:
                    a = 255
                else:
                    a = r.choice([0, 255, 255, r.randrange(256), r.randrange(256)])
                data += rgb + bytes([a])
        return Image.frombytes(mode, (w, h), bytes(data))
    raise ValueError(kind)


def img_for(mode: str, w: int, h: int, seed: int) -> Image.Image:
    return rnd(mode, w, h, seed, "alpha" if mode == "RGBA" else "noise")


g = Gold()

# ------------------------------------------------------------------ resize
sizes = [
    ((17, 13), (8, 6)),
    ((17, 13), (40, 31)),
    ((16, 16), (16, 32)),
    ((33, 20), (33, 20)),
    ((50, 40), (7, 5)),
    ((9, 9), (1, 1)),
    ((30, 10), (5, 30)),
    ((8, 8), (9, 9)),
    ((64, 64), (23, 41)),
    ((1, 5), (4, 9)),
]
for mode in ("L", "RGB", "RGBA"):
    for fname, f in FILTERS.items():
        for i, ((w, h), (nw, nh)) in enumerate(sizes):
            im = img_for(mode, w, h, 100 + i)
            g.case(
                "resize",
                f"{mode}/{fname}/{w}x{h}-{nw}x{nh}",
                {"w": nw, "h": nh, "filter": fname, "box": None},
                [im],
                lambda im=im, nw=nw, nh=nh, f=f: im.resize((nw, nh), f),
            )
        im = img_for(mode, 40, 30, 7)
        for k, (box, size) in enumerate(
            [
                ((2.5, 1.25, 20.75, 14.5), (10, 7)),
                ((3, 2, 11, 8), (8, 6)),
                ((0, 0, 40, 30), (40, 30)),
                ((0.0, 0.0, 33.3, 30.0), (12, 12)),
                ((5, 5, 5.5, 5.5), (3, 3)),
                ((1, 1, 40, 29), (20, 40)),
            ]
        ):
            g.case(
                "resize",
                f"{mode}/{fname}/box{k}",
                {"w": size[0], "h": size[1], "filter": fname, "box": list(box)},
                [im],
                lambda im=im, box=box, size=size, f=f: im.resize(size, f, box),
            )
for mode, fname, (w, h), (nw, nh), kind in [
    ("RGBA", "LANCZOS", (120, 72), (40, 40), "smooth"),
    ("RGBA", "LANCZOS", (40, 40), (110, 110), "smooth"),
    ("RGB", "BICUBIC", (100, 56), (50, 28), "smooth"),
    ("L", "BILINEAR", (64, 64), (150, 150), "smooth"),
]:
    im = rnd(mode, w, h, 5, kind)
    g.case(
        "resize",
        f"big/{mode}/{fname}/{w}x{h}-{nw}x{nh}",
        {"w": nw, "h": nh, "filter": fname, "box": None},
        [im],
        lambda im=im, nw=nw, nh=nh, fname=fname: im.resize((nw, nh), FILTERS[fname]),
    )

# random sweeps (more with PILKIT_STRESS)
rs = random.Random(1234 + 31 * STRESS)
for i in range(12 * STRESS):
    mode = rs.choice(["L", "RGB", "RGBA"])
    fname = rs.choice(list(FILTERS))
    w, h = rs.randint(1, 48), rs.randint(1, 48)
    nw, nh = rs.randint(1, 60), rs.randint(1, 60)
    box = None
    if rs.random() < 0.4:
        x0, y0 = round(rs.uniform(0, w - 0.5), 2), round(rs.uniform(0, h - 0.5), 2)
        box = [
            x0,
            y0,
            round(rs.uniform(x0 + 0.3, w), 2),
            round(rs.uniform(y0 + 0.3, h), 2),
        ]
    im = img_for(mode, w, h, 9000 + i)
    g.case(
        "resize",
        f"rand/{i}/{mode}/{fname}",
        {"w": nw, "h": nh, "filter": fname, "box": box},
        [im],
        lambda im=im, nw=nw, nh=nh, f=FILTERS[fname], box=box: im.resize(
            (nw, nh), f, tuple(box) if box else None
        ),
    )
for i in range(10 * STRESS):
    mode = rs.choice(["L", "RGB", "RGBA"])
    w, h = rs.randint(1, 40), rs.randint(1, 40)
    rad = round(rs.uniform(0, 25), 3) if rs.random() < 0.8 else rs.randint(0, 12)
    im = img_for(mode, w, h, 9500 + i)
    g.case(
        "gaussian_blur",
        f"rand/{i}/{mode}/{w}x{h}/r{rad}",
        {"radius": rad},
        [im],
        lambda im=im, rad=rad: im.filter(ImageFilter.GaussianBlur(rad)),
    )
for i in range(6 * STRESS):
    w, h = rs.randint(1, 40), rs.randint(1, 40)
    a, b = img_for("RGBA", w, h, 9700 + i), img_for("RGBA", w, h, 9800 + i)
    g.case(
        "alpha_composite",
        f"rand/{i}",
        {},
        [a, b],
        lambda a=a, b=b: Image.alpha_composite(a, b),
    )

# ------------------------------------------------------------------ ImageOps.fit
for k, ((w, h), (nw, nh)) in enumerate(
    [
        ((31, 17), (20, 20)),
        ((17, 31), (20, 20)),
        ((40, 20), (40, 20)),
        ((64, 48), (96, 54)),
        ((10, 10), (3, 7)),
        ((100, 60), (16, 9)),
    ]
):
    for fname in ("LANCZOS", "BICUBIC"):
        im = img_for("RGBA", w, h, 200 + k)
        g.case(
            "fit",
            f"{fname}/{w}x{h}-{nw}x{nh}",
            {"w": nw, "h": nh, "filter": fname},
            [im],
            lambda im=im, nw=nw, nh=nh, fname=fname: ImageOps.fit(
                im, (nw, nh), FILTERS[fname]
            ),
        )

# ------------------------------------------------------------------ gaussian blur
for mode in ("L", "RGB", "RGBA"):
    for w, h in [(23, 17), (5, 5), (1, 9), (9, 1), (64, 40)]:
        im = img_for(mode, w, h, w * 31 + h)
        for rad in (0, 0.4, 1, 2, 3.7, 6, 14.1, 26):
            g.case(
                "gaussian_blur",
                f"{mode}/{w}x{h}/r{rad}",
                {"radius": rad},
                [im],
                lambda im=im, rad=rad: im.filter(ImageFilter.GaussianBlur(rad)),
            )
for mode in ("L", "RGBA"):
    im = rnd(mode, 64, 40, 3, "smooth")
    for rad in (1, 2.7, 9.35, 21.0):
        g.case(
            "gaussian_blur",
            f"big/{mode}/r{rad}",
            {"radius": rad},
            [im],
            lambda im=im, rad=rad: im.filter(ImageFilter.GaussianBlur(rad)),
        )

# ------------------------------------------------------------------ min filter
for w, h in [(19, 13), (4, 4), (1, 8), (30, 30)]:
    im = rnd("L", w, h, w + h)
    for size in (1, 3, 5, 7, 9):
        g.case(
            "min_filter",
            f"{w}x{h}/s{size}",
            {"size": size},
            [im],
            lambda im=im, size=size: im.filter(ImageFilter.MinFilter(size)),
        )
g.case(
    "min_filter",
    "even",
    {"size": 4},
    [rnd("L", 5, 5, 1)],
    lambda: rnd("L", 5, 5, 1).filter(ImageFilter.MinFilter(4)),
)

# ------------------------------------------------------------------ alpha_composite / blend / enhance
for k, (w, h) in enumerate([(16, 9), (33, 21), (1, 1), (64, 64), (7, 31)]):
    a, b = img_for("RGBA", w, h, 300 + k), img_for("RGBA", w, h, 400 + k)
    g.case(
        "alpha_composite",
        f"{w}x{h}",
        {},
        [a, b],
        lambda a=a, b=b: Image.alpha_composite(a, b),
    )
# exhaustive-ish alpha pairs on a single row
av = [0, 1, 2, 7, 64, 127, 128, 200, 254, 255]
da = Image.frombytes(
    "RGBA",
    (len(av) ** 2, 1),
    bytes(x for d in av for s in av for x in (200, 17, 90, d)),
)
sa = Image.frombytes(
    "RGBA",
    (len(av) ** 2, 1),
    bytes(x for d in av for s in av for x in (31, 240, 130, s)),
)
g.case(
    "alpha_composite", "alpha_grid", {}, [da, sa], lambda: Image.alpha_composite(da, sa)
)
for mode in ("RGBA", "RGB", "L"):
    for k, (w, h) in enumerate([(12, 7), (40, 30)]):
        im = img_for(mode, w, h, 500 + k)
        for fac in (0, 0.3, 0.5, 1.0, 1.8, 2.0, 3.5, -0.5, 0.0001):
            g.case(
                "brightness",
                f"{mode}/{w}x{h}/f{fac}",
                {"factor": fac},
                [im],
                lambda im=im, fac=fac: ImageEnhance.Brightness(im).enhance(fac),
            )
            g.case(
                "color",
                f"{mode}/{w}x{h}/f{fac}",
                {"factor": fac},
                [im],
                lambda im=im, fac=fac: ImageEnhance.Color(im).enhance(fac),
            )
for mode in ("RGBA", "L"):
    a, b = img_for(mode, 20, 11, 601), img_for(mode, 20, 11, 602)
    for al in (0.25, 0.7, 1.3):
        g.case(
            "blend",
            f"{mode}/a{al}",
            {"alpha": al},
            [a, b],
            lambda a=a, b=b, al=al: Image.blend(a, b, al),
        )

# ------------------------------------------------------------------ chops
for mode in ("L", "RGB", "RGBA"):
    a, b = img_for(mode, 29, 11, 701), img_for(mode, 29, 11, 702)
    for name, fn in (
        ("multiply", ImageChops.multiply),
        ("screen", ImageChops.screen),
        ("lighter", ImageChops.lighter),
        ("subtract", ImageChops.subtract),
    ):
        g.case(
            "chops",
            f"{name}/{mode}",
            {"name": name, "scale": 1.0, "offset": 0},
            [a, b],
            lambda a=a, b=b, fn=fn: fn(a, b),
        )
    g.case(
        "chops",
        f"subtract/{mode}/scale2",
        {"name": "subtract", "scale": 2.0, "offset": 10},
        [a, b],
        lambda a=a, b=b: ImageChops.subtract(a, b, 2.0, 10),
    )
full = Image.frombytes("L", (256, 1), bytes(range(256)))
rev = Image.frombytes("L", (256, 1), bytes(range(255, -1, -1)))
for name, fn in (("multiply", ImageChops.multiply), ("screen", ImageChops.screen)):
    g.case(
        "chops",
        f"{name}/ramp",
        {"name": name, "scale": 1.0, "offset": 0},
        [full, rev],
        lambda fn=fn: fn(full, rev),
    )

# ------------------------------------------------------------------ convert
conv_pairs = [
    ("L", "RGB"),
    ("L", "RGBA"),
    ("RGB", "L"),
    ("RGBA", "L"),
    ("RGB", "RGBA"),
    ("RGBA", "RGB"),
    ("RGB", "HSV"),
    ("HSV", "RGB"),
    ("RGBA", "HSV"),
    ("L", "L"),
]
for src, dst in conv_pairs:
    im = img_for(src, 37, 23, 800)
    g.case(
        "convert",
        f"{src}-{dst}/noise",
        {"to": dst},
        [im],
        lambda im=im, dst=dst: im.convert(dst),
    )
steps = list(range(0, 256, 15)) + [255]
sweep = Image.frombytes(
    "RGB",
    (len(steps) ** 2, len(steps)),
    bytes(v for r in steps for gg in steps for b in steps for v in (r, gg, b)),
)
g.case("convert", "RGB-HSV/sweep", {"to": "HSV"}, [sweep], lambda: sweep.convert("HSV"))
g.case("convert", "RGB-L/sweep", {"to": "L"}, [sweep], lambda: sweep.convert("L"))
hs = Image.frombytes(
    "HSV",
    (len(steps) ** 2, len(steps)),
    bytes(v for h_ in steps for s_ in steps for v_ in steps for v in (h_, s_, v_)),
)
g.case("convert", "HSV-RGB/sweep", {"to": "RGB"}, [hs], lambda: hs.convert("RGB"))
rr = random.Random(9)
dense = Image.frombytes("RGB", (200, 100), rr.randbytes(200 * 100 * 3))
g.case("convert", "RGB-HSV/dense", {"to": "HSV"}, [dense], lambda: dense.convert("HSV"))
dense_h = Image.frombytes("HSV", (200, 100), rr.randbytes(200 * 100 * 3))
g.case(
    "convert", "HSV-RGB/dense", {"to": "RGB"}, [dense_h], lambda: dense_h.convert("RGB")
)


# ------------------------------------------------------------------ paste / composite / bands / misc
def _paste_c(dst, ink, box, mask):
    o = dst.copy()
    o.paste(ink, tuple(box), mask)
    return o


def _paste_i(dst, src, box, mask):
    o = dst.copy()
    o.paste(src, (box[0], box[1]), mask)
    return o


for mode in ("RGBA", "RGB", "L"):
    dst = img_for(mode, 24, 16, 900)
    ncol = {"L": [200], "RGB": [10, 200, 130], "RGBA": [10, 200, 130, 77]}[mode]
    ink4 = {"L": 200, "RGB": (10, 200, 130), "RGBA": (10, 200, 130, 77)}[mode]
    for k, (box, msize) in enumerate(
        [
            ((0, 0, 24, 16), (24, 16)),
            ((3, 2, 15, 9), (12, 7)),
            ((-4, -3, 8, 5), (12, 8)),
            ((18, 10, 30, 22), (12, 12)),
            ((30, 30, 40, 40), (10, 10)),
            ((5, 5, 5, 9), (0, 4)),
        ]
    ):
        mask = rnd("L", msize[0], msize[1], 910 + k)
        g.case(
            "paste_color",
            f"{mode}/mask{k}",
            {"color": ncol, "box": list(box)},
            [dst, mask],
            lambda dst=dst, ink4=ink4, box=box, mask=mask: _paste_c(
                dst, ink4, box, mask
            ),
        )
        g.case(
            "paste_color",
            f"{mode}/nomask{k}",
            {"color": ncol, "box": list(box)},
            [dst],
            lambda dst=dst, ink4=ink4, box=box: _paste_c(dst, ink4, box, None),
        )
        src = img_for(mode, msize[0], msize[1], 930 + k)
        g.case(
            "paste_image",
            f"{mode}/mask{k}",
            {"pos": [box[0], box[1]]},
            [dst, src, mask],
            lambda dst=dst, src=src, box=box, mask=mask: _paste_i(dst, src, box, mask),
        )
        g.case(
            "paste_image",
            f"{mode}/nomask{k}",
            {"pos": [box[0], box[1]]},
            [dst, src],
            lambda dst=dst, src=src, box=box: _paste_i(dst, src, box, None),
        )


# the alpha-aware fill_mask_L branch: transparent / semi / opaque destination pixels
trans = Image.frombytes(
    "RGBA",
    (9, 1),
    bytes(x for a in (0, 0, 0, 30, 128, 254, 255, 255, 1) for x in (50, 60, 70, a)),
)
maskr = Image.frombytes("L", (9, 1), bytes([0, 1, 128, 128, 128, 128, 128, 255, 40]))
g.case(
    "paste_color",
    "RGBA/alpha_trick",
    {"color": [200, 100, 50, 255], "box": [0, 0, 9, 1]},
    [trans, maskr],
    lambda: _paste_c(trans, (200, 100, 50, 255), [0, 0, 9, 1], maskr),
)
for k in range(3):
    a, b = img_for("RGB", 21, 14, 950 + k), img_for("RGB", 21, 14, 960 + k)
    m = rnd("L", 21, 14, 970 + k)
    g.case(
        "composite",
        f"RGB/{k}",
        {},
        [a, b, m],
        lambda a=a, b=b, m=m: Image.composite(a, b, m),
    )
for mode in ("RGBA", "RGB", "L"):
    im = img_for(mode, 19, 12, 980)
    for ch in range(BANDS[mode]):
        g.case(
            "getchannel",
            f"{mode}/{ch}",
            {"band": ch},
            [im],
            lambda im=im, ch=ch: im.getchannel(ch),
        )
    bands = im.split()
    g.case(
        "merge",
        f"{mode}",
        {"mode": mode},
        list(bands),
        lambda mode=mode, bands=bands: Image.merge(mode, bands),
    )
for mode in ("RGBA", "RGB"):
    im = img_for(mode, 19, 12, 981)
    al = rnd("L", 19, 12, 982)

    def _pa(im=im, al=al):
        o = im.copy()
        o.putalpha(al)
        return o

    g.case("putalpha", f"{mode}", {}, [im, al], _pa)
tables = {
    "thr90": [255 if v > 90 else 0 for v in range(256)],
    "frame": [0 if v <= 8 else min(255, (v - 8) * 9) for v in range(256)],
    "x045": [min(255, int(v * 0.45)) for v in range(256)],
    "rev": [255 - v for v in range(256)],
}
for name, t in tables.items():
    im = rnd("L", 31, 9, 990)
    g.case(
        "point", name, {"table": t}, [im], lambda im=im, t=t: im.point(lambda v: t[v])
    )
for mode in ("L", "RGBA", "RGB"):
    for k, (w, h) in enumerate([(10, 8), (1, 1), (7, 3)]):
        im = Image.new(mode, (w, h), 0)
        if k == 0:
            im.paste(255 if mode == "L" else (255,) * len(mode), (3, 2, 6, 5))
        if k == 2:
            im.paste(
                {"L": 1, "RGB": (0, 1, 0), "RGBA": (0, 0, 0, 255)}[mode], (6, 2, 7, 3)
            )
        g.case(
            "getbbox",
            f"{mode}/{k}",
            {},
            [im],
            lambda im=im: list(im.getbbox()) if im.getbbox() else None,
        )
al_only = Image.frombytes(
    "RGBA",
    (6, 4),
    bytes(x for i in range(24) for x in (200, 100, 50, 0 if i not in (8, 15) else 7)),
)
g.case("getbbox", "RGBA/alpha_only", {}, [al_only], lambda: list(al_only.getbbox()))
for k in range(3):
    im = rnd("L", 17, 9, 1000 + k)
    g.case("getextrema", f"{k}", {}, [im], lambda im=im: list(im.getextrema()))
for mode in ("L", "RGB", "RGBA"):
    im = img_for(mode, 13, 9, 1010)
    for k, box in enumerate(
        [
            (2, 1, 9, 7),
            (-3, -2, 5, 4),
            (8, 5, 20, 15),
            (0, 0, 13, 9),
            (4, 4, 4, 4),
            (-5, -5, 30, 20),
            (20, 20, 25, 25),
            (5, 3, 2, 8),
        ]
    ):
        g.case(
            "crop",
            f"{mode}/{k}",
            {"box": list(box)},
            [im],
            lambda im=im, box=box: im.crop(box),
        )
    for m, name in enumerate(
        [
            "FLIP_LEFT_RIGHT",
            "FLIP_TOP_BOTTOM",
            "ROTATE_90",
            "ROTATE_180",
            "ROTATE_270",
            "TRANSPOSE",
            "TRANSVERSE",
        ]
    ):
        g.case(
            "transpose",
            f"{mode}/{name}",
            {"method": m},
            [im],
            lambda im=im, m=m: im.transpose(Image.Transpose(m)),
        )
for orient in range(10):
    im = img_for("RGBA", 11, 7, 1020)

    def _ex(im=im, orient=orient):
        i2 = im.copy()
        if orient:
            ex = i2.getexif()
            ex[0x0112] = orient
        return ImageOps.exif_transpose(i2)

    g.case("exif_transpose", f"o{orient}", {"orientation": orient or None}, [im], _ex)
for mode in ("L", "RGB", "RGBA"):
    ink = {"L": 77, "RGB": (1, 2, 3), "RGBA": (4, 5, 6, 7)}[mode]
    g.case(
        "new",
        f"{mode}",
        {"mode": mode, "w": 5, "h": 4, "color": [ink] if mode == "L" else list(ink)},
        [],
        lambda mode=mode, ink=ink: Image.new(mode, (5, 4), ink),
    )
g.case(
    "new",
    "RGBA/rgb_only",
    {"mode": "RGBA", "w": 3, "h": 2, "color": [9, 8, 7]},
    [],
    lambda: Image.new("RGBA", (3, 2), (9, 8, 7)),
)
g.case(
    "new",
    "L/clip",
    {"mode": "L", "w": 3, "h": 2, "color": [300]},
    [],
    lambda: Image.new("L", (3, 2), 300),
)


# ------------------------------------------------------------------ ImageDraw
def bg(mode: str, w: int, h: int, seed: int) -> Image.Image:
    return img_for(mode, w, h, seed)


def ink_for(mode: str, r: random.Random):
    if mode == "L":
        return r.randrange(256)
    if mode == "RGB":
        return tuple(r.randrange(256) for _ in range(3))
    return tuple(r.randrange(256) for _ in range(3)) + (
        r.choice([0, 255, r.randrange(256)]),
    )


def ink_json(ink):
    return [ink] if isinstance(ink, int) else list(ink)


def flat(r: random.Random, n: int, w: int, h: int, floaty: bool) -> list:
    out = []
    for _ in range(n):
        out += [
            round(r.uniform(-8, w + 8), 3) if floaty else r.randint(-8, w + 8),
            round(r.uniform(-8, h + 8), 3) if floaty else r.randint(-8, h + 8),
        ]
    return out


def ordered_box(r, w, h, floaty):
    a = flat(r, 2, w, h, floaty)
    x0, x1 = sorted((a[0], a[2]))
    y0, y1 = sorted((a[1], a[3]))
    return [x0, y0, x1, y1]


def run_draw(base, fn):
    o = base.copy()
    fn(ImageDraw.Draw(o))
    return o


W, H = 40, 30
for mode in ("L", "RGBA", "RGB"):
    base = bg(mode, W, H, 2000)
    r = random.Random(3000 + len(mode) + 7919 * (STRESS - 1))
    n_each = {"L": 70, "RGBA": 14, "RGB": 8}[mode] * STRESS
    for i in range(n_each):
        floaty = r.random() < 0.5
        ink = ink_for(mode, r)
        # line
        npts = r.choice([2, 2, 2, 3, 4])
        xy = flat(r, npts, W, H, floaty)
        width = r.choice([0, 1, 1, 2, 3, 4, 5, 9])
        g.case(
            "draw",
            f"{mode}/line/{i}",
            {"shape": "line", "xy": xy, "fill": ink_json(ink), "width": width},
            [base],
            lambda base=base, xy=xy, ink=ink, width=width: run_draw(
                base, lambda d: d.line(xy, fill=ink, width=width)
            ),
        )
        # rectangle
        box = ordered_box(r, W, H, floaty)
        kind = r.choice(["fill", "outline", "both"])
        ow = r.choice([1, 1, 2, 3, 7, 0])
        ink2 = ink_for(mode, r)
        fill = ink if kind in ("fill", "both") else None
        outl = (
            (ink2 if kind == "both" else ink) if kind in ("outline", "both") else None
        )
        g.case(
            "draw",
            f"{mode}/rectangle/{i}",
            {
                "shape": "rectangle",
                "xy": box,
                "fill": ink_json(fill) if fill is not None else None,
                "outline": ink_json(outl) if outl is not None else None,
                "width": ow,
            },
            [base],
            lambda base=base, box=box, fill=fill, outl=outl, ow=ow: run_draw(
                base, lambda d: d.rectangle(box, fill=fill, outline=outl, width=ow)
            ),
        )
        # ellipse
        box = ordered_box(r, W, H, floaty)
        kind = r.choice(["fill", "outline", "both"])
        ow = r.choice([1, 1, 2, 3, 5, 12])
        fill = ink if kind in ("fill", "both") else None
        outl = (
            (ink2 if kind == "both" else ink) if kind in ("outline", "both") else None
        )
        g.case(
            "draw",
            f"{mode}/ellipse/{i}",
            {
                "shape": "ellipse",
                "xy": box,
                "fill": ink_json(fill) if fill is not None else None,
                "outline": ink_json(outl) if outl is not None else None,
                "width": ow,
            },
            [base],
            lambda base=base, box=box, fill=fill, outl=outl, ow=ow: run_draw(
                base, lambda d: d.ellipse(box, fill=fill, outline=outl, width=ow)
            ),
        )
        # arc / pieslice
        box = ordered_box(r, W, H, floaty)
        a0 = r.choice(
            [
                0,
                35,
                90,
                180,
                270,
                -30,
                400,
                round(r.uniform(-100, 500), 2),
                round(r.uniform(0, 360), 1),
            ]
        )
        a1 = r.choice(
            [
                90,
                325,
                360,
                180,
                270,
                10,
                720,
                round(r.uniform(-100, 500), 2),
                a0,
                a0 + 360,
            ]
        )
        aw = r.choice([1, 1, 2, 3, 6, 9, 24])
        g.case(
            "draw",
            f"{mode}/arc/{i}",
            {
                "shape": "arc",
                "xy": box,
                "start": a0,
                "end": a1,
                "fill": ink_json(ink),
                "width": aw,
            },
            [base],
            lambda base=base, box=box, a0=a0, a1=a1, ink=ink, aw=aw: run_draw(
                base, lambda d: d.arc(box, a0, a1, fill=ink, width=aw)
            ),
        )
        g.case(
            "draw",
            f"{mode}/pieslice/{i}",
            {
                "shape": "pieslice",
                "xy": box,
                "start": a0,
                "end": a1,
                "fill": ink_json(ink),
            },
            [base],
            lambda base=base, box=box, a0=a0, a1=a1, ink=ink: run_draw(
                base, lambda d: d.pieslice(box, a0, a1, fill=ink)
            ),
        )
        # polygon
        npts = r.choice([3, 3, 4, 5, 6, 8])
        xy = flat(r, npts, W, H, floaty)
        if r.random() < 0.25:  # axis-aligned runs exercise the horizontal-edge merging
            xy = [
                r.randint(0, W) if k % 2 == 0 else r.choice([5, 5, 12, 20])
                for k in range(npts * 2)
            ]
        kind = r.choice(["fill", "outline", "both"])
        ow = r.choice([1, 1, 2, 3, 5])
        fill = ink if kind in ("fill", "both") else None
        outl = (
            (ink2 if kind == "both" else ink) if kind in ("outline", "both") else None
        )
        g.case(
            "draw",
            f"{mode}/polygon/{i}",
            {
                "shape": "polygon",
                "xy": xy,
                "fill": ink_json(fill) if fill is not None else None,
                "outline": ink_json(outl) if outl is not None else None,
                "width": ow,
            },
            [base],
            lambda base=base, xy=xy, fill=fill, outl=outl, ow=ow: run_draw(
                base, lambda d: d.polygon(xy, fill=fill, outline=outl, width=ow)
            ),
        )
        # rounded rectangle
        box = ordered_box(r, W, H, floaty)
        rad = r.choice([0, 1, 2.5, 3, 6, 10, 100])
        kind = r.choice(["fill", "outline", "both"])
        ow = r.choice([1, 1, 2, 3, 5])
        fill = ink if kind in ("fill", "both") else None
        outl = (
            (ink2 if kind == "both" else ink) if kind in ("outline", "both") else None
        )
        g.case(
            "draw",
            f"{mode}/rounded_rectangle/{i}",
            {
                "shape": "rounded_rectangle",
                "xy": box,
                "radius": rad,
                "fill": ink_json(fill) if fill is not None else None,
                "outline": ink_json(outl) if outl is not None else None,
                "width": ow,
            },
            [base],
            lambda base=base, box=box, rad=rad, fill=fill, outl=outl, ow=ow: run_draw(
                base,
                lambda d: d.rounded_rectangle(
                    box, radius=rad, fill=fill, outline=outl, width=ow
                ),
            ),
        )

# builder-shaped calls on bigger canvases (the exact patterns of render_cyber_icon / reboot icon / cards)
big = bg("RGBA", 96, 96, 4000)
lblack = Image.new("RGBA", (96, 96), (0, 0, 0, 0))
dim = 96
unit = dim / 384
box = (88 * unit, 88 * unit, dim - 88 * unit, dim - 88 * unit)
head = ((302 * unit, 55 * unit), (365 * unit, 100 * unit), (287 * unit, 135 * unit))
hflat = [v for p in head for v in p]
g.case(
    "draw",
    "builder/reboot_arc",
    {
        "shape": "arc",
        "xy": list(box),
        "start": 35,
        "end": 325,
        "fill": [245, 245, 245, 255],
        "width": max(1, round(24 * unit)),
    },
    [lblack],
    lambda: run_draw(
        lblack,
        lambda d: d.arc(
            box, 35, 325, fill=(245, 245, 245, 255), width=max(1, round(24 * unit))
        ),
    ),
)
g.case(
    "draw",
    "builder/reboot_head",
    {
        "shape": "polygon",
        "xy": hflat,
        "fill": [245, 245, 245, 255],
        "outline": None,
        "width": 1,
    },
    [lblack],
    lambda: run_draw(lblack, lambda d: d.polygon(head, fill=(245, 245, 245, 255))),
)
for k, w in enumerate([2, 3, 6, 12]):
    pts = [(10, 10), (70, 10)]
    g.case(
        "draw",
        f"builder/bracket_line{k}",
        {
            "shape": "line",
            "xy": [10, 10, 70, 10],
            "fill": [255, 0, 60, 255],
            "width": w,
        },
        [lblack],
        lambda w=w: run_draw(
            lblack, lambda d: d.line(pts, fill=(255, 0, 60, 255), width=w)
        ),
    )
for k, (fx, fy) in enumerate([(0.2, 0.5), (0.44, 0.123), (0.868, 0.905)]):
    g.case(
        "draw",
        f"builder/float_rect{k}",
        {
            "shape": "rectangle",
            "xy": [dim * fx, dim * fy, dim * fx + 9.7, dim * fy + 5.2],
            "fill": [150, 150, 158, 255],
            "outline": None,
            "width": 1,
        },
        [lblack],
        lambda fx=fx, fy=fy: run_draw(
            lblack,
            lambda d: d.rectangle(
                [(dim * fx, dim * fy), (dim * fx + 9.7, dim * fy + 5.2)],
                fill=(150, 150, 158, 255),
            ),
        ),
    )
mask_img = Image.new("L", (96, 96), 0)
g.case(
    "draw",
    "builder/mask_rounded",
    {
        "shape": "rounded_rectangle",
        "xy": [0, 0, 95, 95],
        "radius": 14,
        "fill": [255],
        "outline": None,
        "width": 1,
    },
    [mask_img],
    lambda: run_draw(
        mask_img, lambda d: d.rounded_rectangle((0, 0, 95, 95), radius=14, fill=255)
    ),
)
# errors
rr_base = bg("L", 50, 40, 3)
g.case(
    "draw",
    "error/rounded_rectangle_unordered_part",
    {
        "shape": "rounded_rectangle",
        "xy": [31, 8, 38, 14],
        "radius": 2.5,
        "fill": [101],
        "outline": [248],
        "width": 5,
    },
    [rr_base],
    lambda: run_draw(
        rr_base,
        lambda d: d.rounded_rectangle(
            [31, 8, 38, 14], radius=2.5, fill=101, outline=248, width=5
        ),
    ),
)
for name, fn_args in {
    "rect_x": ([10, 5, 3, 9], "rectangle"),
    "ellipse_y": ([1, 9, 5, 2], "ellipse"),
    "arc_len": ([1, 2, 3], "arc"),
}.items():
    xy, shape = fn_args
    base = bg("L", 20, 20, 1)
    params = {
        "shape": shape,
        "xy": xy,
        "fill": [5],
        "outline": None,
        "width": 1,
        "start": 0,
        "end": 90,
    }
    if shape == "arc":
        g.case(
            "draw",
            f"error/{name}",
            params,
            [base],
            lambda base=base, xy=xy: run_draw(base, lambda d: d.arc(xy, 0, 90, fill=5)),
        )
    elif shape == "rectangle":
        g.case(
            "draw",
            f"error/{name}",
            params,
            [base],
            lambda base=base, xy=xy: run_draw(base, lambda d: d.rectangle(xy, fill=5)),
        )
    else:
        g.case(
            "draw",
            f"error/{name}",
            params,
            [base],
            lambda base=base, xy=xy: run_draw(base, lambda d: d.ellipse(xy, fill=5)),
        )

# ------------------------------------------------------------------ write
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
try:
    import make_golden_text

    make_golden_text.add(g, OUT, ROOT, img_for, rnd)
except ModuleNotFoundError:
    print("note: make_golden_text.py not present yet")


def _acat(dst, src, dest):
    out = dst.copy()
    out.alpha_composite(src, dest)
    return out


# ------------------------------------------------------------------ line(joint="curve"), alpha_composite(dest)
# Appended after everything else so the offsets of the older cases stay as they were.
CW, CH = 64, 52
for mode in ("L", "RGBA", "RGB"):
    base = bg(mode, CW, CH, 5000)
    r = random.Random(6000 + len(mode))
    for i in range({"L": 60, "RGBA": 40, "RGB": 20}[mode]):
        floaty = r.random() < 0.6
        ink = ink_for(mode, r)
        xy = flat(r, r.choice([3, 3, 4, 5]), CW, CH, floaty)
        if i % 9 == 0:  # collinear: no joint
            xy = [10, 10, 20, 20, 30, 30]
        width = r.choice([1, 3, 4, 5, 6, 7, 8, 9, 11, 14])
        g.case(
            "draw",
            f"{mode}/line_curve/{i}",
            {"shape": "line_curve", "xy": xy, "fill": ink_json(ink), "width": width},
            [base],
            lambda base=base, xy=xy, ink=ink, width=width: run_draw(
                base, lambda d: d.line(xy, fill=ink, width=width, joint="curve")
            ),
        )
for name, (
    xy,
    width,
) in {  # the shapes the builder draws: arrow chevrons and the prompt glyph
    "arrow_right": ([29.5, 5.1, 40.2, 26.0, 29.5, 46.9], 12),
    "arrow_left": ([34.5, 5.1, 23.8, 26.0, 34.5, 46.9], 12),
    "prompt": ([6.4, 11.4, 22.0, 26.0, 6.4, 40.6], 9),
}.items():
    base = bg("RGBA", CW, CH, 5001)
    g.case(
        "draw",
        f"RGBA/line_curve/builder_{name}",
        {"shape": "line_curve", "xy": xy, "fill": [245, 245, 245, 255], "width": width},
        [base],
        lambda base=base, xy=xy, width=width: run_draw(
            base,
            lambda d: d.line(xy, fill=(245, 245, 245, 255), width=width, joint="curve"),
        ),
    )
r = random.Random(7000)
for i in range(60):
    dst = img_for("RGBA", 30, 24, 7100 + i % 3)
    src = rnd("RGBA", r.randint(1, 20), r.randint(1, 18), 7200 + i, "alpha")
    x, y = r.randint(-10, 32), r.randint(-8, 26)
    if i < 3:
        x, y = (
            (0, 0)
            if i == 0
            else ((2, 3) if i == 1 else (30 - src.size[0], 24 - src.size[1]))
        )
    g.case(
        "alpha_composite_at",
        f"{i}",
        {"x": x, "y": y},
        [dst, src],
        lambda dst=dst, src=src, x=x, y=y: _acat(dst, src, (x, y)),
    )

# ------------------------------------------------------------------ JPEG decode (appended last, like the block above)
import make_golden_jpeg

make_golden_jpeg.add(g, OUT, ROOT, rnd)

(OUT / "blob.bin").write_bytes(bytes(g.blob))
(OUT / "manifest.json").write_text(
    json.dumps({"pillow": PIL.__version__, "cases": g.cases}, separators=(",", ":")),
    encoding="utf-8",
)
from collections import Counter

print("cases:", len(g.cases), "blob bytes:", len(g.blob))
for op, n in sorted(Counter(c["op"] for c in g.cases).items()):
    print(f"  {op}: {n}")
