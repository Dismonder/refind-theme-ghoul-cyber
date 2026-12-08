"""Text, codec and colour-string golden cases for pilkit (called from make_golden.py)."""

from __future__ import annotations

import random
import struct
import zlib

from PIL import Image, ImageColor, ImageDraw, ImageFont

FONT_DIR = "C:/Windows/Fonts/"
FONTS = [  # (file, index): the first two are the ones build_and_deploy_theme.py picks on this PC
    ("CascadiaMono.ttf", 0),
    ("msgothic.ttc", 0),
    ("consola.ttf", 0),
    ("cour.ttf", 0),
    ("lucon.ttf", 0),
    ("YuGothR.ttc", 0),
]
TEXTS = [
    "Hello, World!",
    "AVAWAYToTV",
    "0123456789",
    "fi ffl ft",
    "_SELECT OS    [ \u2191 ][ \u2193 ] NAVIGATE",
    "iiii WWWW",
    "",
    " ",
    "x",
    "0x0000_BOOT // GHOUL",
    "\u00c0\u00c9\u00ce\u00f5\u00fc \u00f1 \u00df",
    "\u795e\u9b54\u8857\u30ed\u30fc\u30c9",
    "v1.0",
    "WAVE To AV.",
]
SIZES = [6, 9, 12, 14, 20, 24, 40, 77, 100]
ANCHORS = [
    "la",
    "lt",
    "lm",
    "ls",
    "lb",
    "ld",
    "ma",
    "mm",
    "ms",
    "mt",
    "ra",
    "rm",
    "rs",
    "rd",
    "rb",
]
_fonts: dict = {}


def font_of(name: str, index: int, size):
    key = (name, index, size)
    if key not in _fonts:
        _fonts[key] = ImageFont.truetype(FONT_DIR + name, size, index=index)
    return _fonts[key]


def _chunk(tag: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + tag
        + data
        + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    )


def write_png(
    path, w, h, color_type, depth, rnd: random.Random, plte=None, trns=None, extra=()
):
    chans = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color_type]
    row_bytes = (w * chans * depth + 7) // 8
    rows = []
    for _ in range(h):
        if color_type == 3:
            n = len(plte) // 3
            vals = [rnd.randrange(n) for _ in range(w)]
            bits = "".join(format(v, f"0{depth}b") for v in vals)
            bits += "0" * (row_bytes * 8 - len(bits))
            rows.append(bytes(int(bits[i : i + 8], 2) for i in range(0, len(bits), 8)))
        else:
            rows.append(rnd.randbytes(row_bytes))
    raw = b"".join(b"\x00" + r for r in rows)
    out = b"\x89PNG\r\n\x1a\n" + _chunk(
        b"IHDR", struct.pack(">IIBBBBB", w, h, depth, color_type, 0, 0, 0)
    )
    for tag, data in extra:
        out += _chunk(tag, data)
    if plte:
        out += _chunk(b"PLTE", plte)
    if trns is not None:
        out += _chunk(b"tRNS", trns)
    out += _chunk(b"IDAT", zlib.compress(raw)) + _chunk(b"IEND", b"")
    path.write_bytes(out)


def fnv1a(data: bytes) -> str:
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def add(g, out, root, img_for, mk) -> None:
    import pathlib

    # ---------------------------------------------------------------- font metrics
    for name, idx in FONTS:
        scratch = Image.new("RGBA", (8, 8))
        dr = ImageDraw.Draw(scratch)
        for size in SIZES + [15.5]:
            f = font_of(name, idx, size)
            for text in TEXTS:
                p = {"font": FONT_DIR + name, "index": idx, "size": size, "text": text}
                g.case(
                    "textlength",
                    f"{name}/{size}/{text!r}",
                    p,
                    [],
                    lambda dr=dr, text=text, f=f: dr.textlength(text, font=f),
                )
                g.case(
                    "fontbbox",
                    f"{name}/{size}/{text!r}",
                    p,
                    [],
                    lambda text=text, f=f: list(f.getbbox(text)),
                )
        for size in (12, 40):
            f = font_of(name, idx, size)
            for text in ("Hello, World!", "0", "\u795e\u9b54", "AVAWAY", ""):
                for anchor in ANCHORS:
                    for sw in (0, 2):
                        for xy in ((10.5, 20.25),):
                            p = {
                                "font": FONT_DIR + name,
                                "index": idx,
                                "size": size,
                                "text": text,
                                "anchor": anchor,
                                "stroke_width": sw,
                                "xy": list(xy),
                            }
                            g.case(
                                "textbbox",
                                f"{name}/{size}/{text!r}/{anchor}/{sw}/{xy}",
                                p,
                                [],
                                lambda dr=dr, f=f, text=text, anchor=anchor, sw=sw, xy=xy: (
                                    list(
                                        dr.textbbox(
                                            xy,
                                            text,
                                            font=f,
                                            anchor=anchor,
                                            stroke_width=sw,
                                        )
                                    )
                                ),
                            )
        p = {
            "font": FONT_DIR + name,
            "index": idx,
            "size": 20,
            "text": "abc",
            "anchor": "xx",
            "stroke_width": 0,
            "xy": [0, 0],
        }
        f = font_of(name, idx, 20)
        g.case(
            "textbbox",
            f"{name}/bad_anchor",
            p,
            [],
            lambda dr=dr, f=f: list(dr.textbbox((0, 0), "abc", font=f, anchor="xx")),
        )

    # ---------------------------------------------------------------- text rendering (glyph pixels)
    r = random.Random(77)
    sizes = [9, 12, 14, 20, 24]
    for mode, count in (("L", 50), ("RGBA", 24), ("RGB", 14)):
        w, h = 110, 30
        base = img_for(mode, w, h, 5000 + len(mode))
        for i in range(count):
            name, idx = r.choice(FONTS[:4])
            size = r.choice(sizes)
            text = r.choice([t for t in TEXTS if t and t.strip()][:9])
            anchor = r.choice([None, "la", "mm", "lm", "ra", "ma", "rm", "ls", "lt"])
            xy = (
                round(r.uniform(-4, 60), 2) if r.random() < 0.5 else r.randint(-4, 60),
                round(r.uniform(-4, 30), 2) if r.random() < 0.5 else r.randint(0, 30),
            )
            sw = r.choice([0, 0, 0, 1, 2, 3])
            if mode == "L":
                fill, sfill = r.randrange(256), r.choice([None, r.randrange(256)])
            else:
                fill = tuple(r.randrange(256) for _ in range(3)) + (
                    (255,) if mode == "RGBA" else ()
                )
                sfill = r.choice([None, tuple(r.randrange(256) for _ in range(3))])
            if sw and r.random() < 0.5:
                sfill = fill[:3] if mode != "L" else fill
            f = font_of(name, idx, size)
            p = {
                "font": FONT_DIR + name,
                "index": idx,
                "size": size,
                "text": text,
                "anchor": anchor,
                "stroke_width": sw,
                "xy": list(xy),
                "fill": [fill] if mode == "L" else list(fill),
                "stroke_fill": None
                if sfill is None
                else ([sfill] if mode == "L" else list(sfill)),
            }

            def run(
                base=base,
                f=f,
                xy=xy,
                text=text,
                fill=fill,
                anchor=anchor,
                sw=sw,
                sfill=sfill,
            ):
                o = base.copy()
                ImageDraw.Draw(o).text(
                    xy,
                    text,
                    font=f,
                    fill=fill,
                    anchor=anchor,
                    stroke_width=sw,
                    stroke_fill=sfill,
                )
                return o

            g.case("text", f"{mode}/{name}/{size}/{i}", p, [base], run)
    # larger / smaller sizes on all fonts (hinting differs a lot between ppem values)
    r2 = random.Random(91)
    for i in range(26):
        name, idx = r2.choice(FONTS)
        size = r2.choice([6, 7, 8, 10, 11, 16, 28, 40, 77, 100])
        text = r2.choice(
            [
                "Hello, World!",
                "0123456789",
                "AVAWAYToTV",
                "x",
                "神魔街",
                "v1.0 [ ↑ ]",
                "Wg|",
            ]
        )
        w, h = min(380, 30 + size * len(text) * 3 // 4), int(size * 1.9) + 12
        base = img_for("L", w, h, 7000 + i)
        xy = (r2.randint(0, 12), r2.randint(0, 6) + 0.37 * (i % 2))
        sw = r2.choice([0, 0, 1, 2]) if size < 50 else 0
        fill = r2.randrange(256)
        f = font_of(name, idx, size)
        anchor = r2.choice([None, "la", "ls", "lm"])
        p = {
            "font": FONT_DIR + name,
            "index": idx,
            "size": size,
            "text": text,
            "anchor": anchor,
            "stroke_width": sw,
            "xy": list(xy),
            "fill": [fill],
            "stroke_fill": [fill] if sw else None,
        }

        def run_big(base=base, f=f, xy=xy, text=text, fill=fill, anchor=anchor, sw=sw):
            o = base.copy()
            ImageDraw.Draw(o).text(
                xy,
                text,
                font=f,
                fill=fill,
                anchor=anchor,
                stroke_width=sw,
                stroke_fill=fill if sw else None,
            )
            return o

        g.case("text", f"L/sizes/{name}/{size}/{i}", p, [base], run_big)
    # builder-shaped calls: hex colour strings, tracked single characters, the CJK glyph
    base = img_for("RGBA", 110, 30, 5100)
    for hexcol in ("#E4E4E4", "#EFEFEF", "#FF003C"):
        f = font_of("CascadiaMono.ttf", 0, 20)
        p = {
            "font": FONT_DIR + "CascadiaMono.ttf",
            "index": 0,
            "size": 20,
            "text": "root@host:~$",
            "anchor": None,
            "stroke_width": 0,
            "xy": [4, 3],
            "fill_hex": hexcol,
            "stroke_fill": None,
        }

        def run_hex(hexcol=hexcol, f=f):
            o = base.copy()
            ImageDraw.Draw(o).text((4, 3), "root@host:~$", font=f, fill=hexcol)
            return o

        g.case("text", f"RGBA/hex/{hexcol}", p, [base], run_hex)
    for hexcol, mode in (
        ("#E4E4E4", "RGBA"),
        ("#E4E4E4", "RGB"),
        ("#12ab9F", "L"),
        ("#fff", "RGBA"),
    ):
        g.case(
            "hex_color",
            f"{mode}/{hexcol}",
            {"hex": hexcol, "mode": mode},
            [],
            lambda hexcol=hexcol, mode=mode: (
                list(ImageColor.getcolor(hexcol, mode))
                if isinstance(ImageColor.getcolor(hexcol, mode), tuple)
                else [ImageColor.getcolor(hexcol, mode)]
            ),
        )

    # ---------------------------------------------------------------- PNG decode
    pngdir = out / "png"
    pngdir.mkdir(exist_ok=True)
    rnd = random.Random(4242)
    pal16 = rnd.randbytes(16 * 3)
    specs = [
        ("gray8", 0, 8, {}),
        ("gray16", 0, 16, {}),
        ("gray1", 0, 1, {}),
        ("gray2", 0, 2, {}),
        ("gray4", 0, 4, {}),
        ("gray8_trns", 0, 8, {"trns": struct.pack(">H", 77)}),
        ("graya8", 4, 8, {}),
        ("graya16", 4, 16, {}),
        ("rgb8", 2, 8, {}),
        ("rgb16", 2, 16, {}),
        ("rgb8_trns", 2, 8, {"trns": struct.pack(">HHH", 10, 20, 30)}),
        (
            "rgb8_gamma",
            2,
            8,
            {"extra": [(b"gAMA", struct.pack(">I", 45455)), (b"sRGB", b"\x00")]},
        ),
        ("rgba8", 6, 8, {}),
        ("rgba16", 6, 16, {}),
        ("pal8", 3, 8, {"plte": pal16}),
        ("pal8_trns", 3, 8, {"plte": pal16, "trns": bytes([0, 40, 128, 255, 7])}),
        ("pal4", 3, 4, {"plte": pal16}),
        ("pal2", 3, 2, {"plte": pal16[:12]}),
        ("pal1", 3, 1, {"plte": pal16[:6]}),
        ("pal4_trns", 3, 4, {"plte": pal16, "trns": bytes([0, 255, 3])}),
    ]
    for name, ct, depth, kw in specs:
        path = pngdir / f"{name}.png"
        write_png(
            path,
            13,
            7,
            ct,
            depth,
            rnd,
            kw.get("plte"),
            kw.get("trns"),
            kw.get("extra", ()),
        )

        def dec(path=path):
            with Image.open(path) as im:
                return im.convert("RGBA")

        g.case(
            "decode_png",
            name,
            {"file": f"png/{name}.png", "pillow_mode": Image.open(path).mode},
            [],
            dec,
        )
    # PNGs written by Pillow itself (what the builder's own save would produce)
    for mode in ("L", "LA", "RGB", "RGBA", "P"):
        im = Image.new(mode, (9, 5))
        im.putdata(
            [
                tuple(rnd.randrange(256) for _ in range(len(mode)))
                if mode not in ("L", "P")
                else rnd.randrange(16)
                for _ in range(45)
            ]
        )
        if mode == "P":
            im.putpalette(pal16)
        path = pngdir / f"pillow_{mode}.png"
        im.save(path, format="PNG", compress_level=6)
        g.case(
            "decode_png",
            f"pillow_{mode}",
            {"file": f"png/pillow_{mode}.png", "pillow_mode": mode},
            [],
            lambda path=path: Image.open(path).convert("RGBA"),
        )

    # ---------------------------------------------------------------- real PNG files of the repo (hash only)
    repo = pathlib.Path(root).parent.parent
    for sub in ("ai_icons", "themes"):
        for p in sorted((repo / sub).rglob("*.png")):
            with Image.open(p) as raw:
                im = ImageOps_exif(raw).convert("RGBA")
            rel = p.relative_to(repo).as_posix()
            g.cases.append(
                {
                    "op": "real_png",
                    "id": f"real_png/{rel}",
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

    # ---------------------------------------------------------------- pipelines on real files (hash only)
    from PIL import ImageEnhance, ImageFilter, ImageOps

    FILT = {
        "LANCZOS": Image.Resampling.LANCZOS,
        "BILINEAR": Image.Resampling.BILINEAR,
        "BICUBIC": Image.Resampling.BICUBIC,
        "BOX": Image.Resampling.BOX,
    }
    pipelines = [
        ["resize 256 256 LANCZOS", "brightness 1.8", "color 2.0"],
        ["fit 640 360 LANCZOS", "blur 9.35", "convert L", "resize 100 100 BOX"],
        ["resize 48 48 LANCZOS", "resize 512 512 BICUBIC", "blur 3"],
        [
            "fit 300 700 LANCZOS",
            "color 2.0",
            "brightness 3.5",
            "convert RGB",
            "resize 77 91 BILINEAR",
        ],
        ["crop 100 80 900 700", "blur 26", "resize 333 333 LANCZOS"],
    ]
    real = [
        "ai_icons/bootorder.png",
        "ai_icons/install.png",
        "ai_icons/os_debian.png",
        "themes/chainsaw-devil/card_linux.png",
        "themes/dragon-ki/selection_item_linux.png",
    ]
    real = [r for r in real if (repo / r).exists()]
    if not real:
        real = [
            p.relative_to(repo).as_posix()
            for p in sorted((repo / "ai_icons").glob("*.png"))[:4]
        ]
    for rel in real:
        for pi, steps in enumerate(pipelines):
            with Image.open(repo / rel) as raw:
                im = ImageOps.exif_transpose(raw).convert("RGBA")
            for st in steps:
                a = st.split()
                if a[0] == "resize":
                    im = im.resize((int(a[1]), int(a[2])), FILT[a[3]])
                elif a[0] == "fit":
                    im = ImageOps.fit(im, (int(a[1]), int(a[2])), FILT[a[3]])
                elif a[0] == "brightness":
                    im = ImageEnhance.Brightness(im).enhance(float(a[1]))
                elif a[0] == "color":
                    im = ImageEnhance.Color(im).enhance(float(a[1]))
                elif a[0] == "blur":
                    im = im.filter(ImageFilter.GaussianBlur(float(a[1])))
                elif a[0] == "convert":
                    im = im.convert(a[1])
                elif a[0] == "crop":
                    im = im.crop(tuple(int(v) for v in a[1:5]))
            g.cases.append(
                {
                    "op": "pipeline",
                    "id": f"pipeline/{rel}/{pi}",
                    "params": {"file": rel, "steps": steps},
                    "inputs": [],
                    "expected": {
                        "value": {
                            "mode": im.mode,
                            "w": im.size[0],
                            "h": im.size[1],
                            "fnv": fnv1a(im.tobytes()),
                        }
                    },
                }
            )

    # ---------------------------------------------------------------- synthetic JPEGs (decoder difference is measured, not exact)
    jdir = out / "jpeg"
    jdir.mkdir(exist_ok=True)
    for k, (w, h, q, sub, kind) in enumerate(
        [
            (96, 64, 90, 2, "smooth"),
            (96, 64, 75, 2, "noise"),
            (80, 48, 95, 0, "smooth"),
            (64, 64, 85, 1, "smooth"),
            (131, 77, 90, 2, "smooth"),
            (48, 48, 60, 2, "noise"),
        ]
    ):
        im = mk("RGB", w, h, 6000 + k, kind)
        path = jdir / f"j{k}.jpg"
        im.save(path, format="JPEG", quality=q, subsampling=sub)
        g.case(
            "decode_jpeg",
            f"j{k}",
            {"file": f"jpeg/j{k}.jpg", "quality": q, "subsampling": sub},
            [],
            lambda path=path: Image.open(path).convert("RGBA"),
        )


def ImageOps_exif(im):
    from PIL import ImageOps

    return ImageOps.exif_transpose(im)
