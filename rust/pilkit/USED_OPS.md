# Pillow operations used by `build_and_deploy_theme.py` and their pilkit port

Source: grep of `build_and_deploy_theme.py` (rendering code is lines ~1416-3580; file I/O at 4273, 4338, 4575).
Pillow 12.1.1 (no Raqm, so the *basic* text layout), FreeType 2.14.1 in Pillow, 2.13.3 in `freetype-rs`.
Golden status = `cargo test` result (see `tests/golden_*.rs`).

| Operation (Pillow) | Variants used (modes / arguments) | Line examples | pilkit | Golden |
|---|---|---|---|---|
| `Image.open(p)` + `ImageOps.exif_transpose` + `.convert("RGBA")` | PNG (RGBA, RGB), JPEG (RGB, 4:2:0); no EXIF orientation in the repo files | 1450, 2567, 2884, 2911, 2965 | `codec::open_rgba` + `ops::exif_transpose` | PNG exact (all colour types incl. palette/16-bit), JPEG exact (`src/jpeg.rs`) |
| `Image.save(p, "PNG", compress_level=6)` | RGBA | 4338 | `codec::save_png` / `encode_png` | decoded pixels equal (round trip) |
| `Image.new` | `RGBA` with 4-tuple, `L` with int, `RGB` with 3-tuple | 1552, 1770, 2722, 3288 | `Image::new` | exact |
| `Image.frombytes("L")`, `tobytes`, `.size`, `.mode`, `.copy` | noise layers, row/column probes | 1655, 1677, 2468 | `Image::from_raw`, `.data`, `Clone` | exact |
| `.load()` pixel access, `getpixel`, `putpixel` | edge flood fill (RGBA), `(0,0,0,255)` | 1419, 2584, 2904 | `getpixel`, `putpixel`, `.data` | trivial |
| `.crop(box)` | int boxes, may leave the image | 1496, 2501, 2649, 3251 | `Image::crop` | exact (negative / outside / empty / inverted) |
| `.resize(size, filter)` | `LANCZOS` (almost all), `BILINEAR`, `BICUBIC`, `BOX`; modes RGBA, RGB, L | 1501, 1656, 2468, 2727, 3082, 3092 | `Image::resize` (RGBA via premultiplied RGBa) | exact |
| `ImageOps.fit(img, size, LANCZOS)` | RGBA, default bleed/centering | 2885, 2912, 2966 | `ops::fit` | exact |
| `ImageOps.grayscale` | RGBA | 1458 | `ops::grayscale` | exact |
| `.convert(mode)` | RGBA<->L, RGB<->L, RGB<->RGBA, RGBA->RGB, RGB->HSV, HSV->RGB | 1451, 2663-2680, 3240, 3269 | `Image::convert` | exact (colour sweeps + noise) |
| `.getchannel("A")`, `.split()`, `Image.merge("RGB"/"RGBA"/"HSV")` | RGBA, RGB, HSV | 1455, 1838, 2666-2674, 2973-2976 | `getchannel`, `split`, `Image::merge` | exact |
| `.putalpha(L)` | RGBA, RGB (becomes RGBA) | 1462, 1846, 2680, 3300 | `Image::putalpha` | exact |
| `.point(lambda)` | `L` only, 256-entry table | 1459, 2465, 2668, 2975, 3081 | `Image::point(&[u8])` | exact |
| `.getbbox()` | `L` and `RGBA` (alpha only) | 2474, 2642 | `Image::getbbox` | exact |
| `.getextrema()` | `L` (alpha band) | 1455, 1457 | `Image::getextrema` | exact |
| `.paste(color, box, mask)` | colour tuple + `L` mask, 2-tuple (size from mask) or 4-box, RGBA and RGB targets | 1788, 3267 | `Image::paste_color` | exact (incl. the RGBA alpha-aware branch) |
| `.paste(image, (0,0), mask)` | RGBA onto RGBA through an `L` mask | 2546 | `Image::paste_image` | exact |
| `Image.composite(a, b, L)` | RGB | 2679 | `composite` | exact |
| `Image.alpha_composite(a, b)` and `a.alpha_composite(b)` | RGBA, same size, no offsets | 1566, 1615, 1847, 1937, 2505, 2904-2976 | `alpha_composite`, `Image::alpha_composite` | exact |
| `a.alpha_composite(b, dest)` | `dest` offset inside / partly outside `a`, `source` (0, 0) | 2709, 2710 | `Image::alpha_composite_at` | exact (60 cases) |
| `ImageChops.multiply / subtract / lighter / screen` | L, RGB; default scale/offset | 1785, 1843, 2467, 2670, 2729, 3253, 3298 | `chops::*` | exact |
| `ImageEnhance.Brightness / Color` `.enhance(f)` | RGBA, f = 1.8, 2.0, 3.5, skin values | 1573, 1574, 2898, 2972 | `enhance::brightness`, `enhance::color` | exact |
| `ImageFilter.GaussianBlur(r)` | int and float radius; RGBA, RGB, L | 1561, 1608, 2442, 2727, 2776, 3297 | `filter::gaussian_blur` | exact |
| `ImageFilter.MinFilter(size)` | `L` | 1786 | `filter::min_filter` | exact |
| `ImageDraw.Draw(im)` on RGBA / RGB / L (no blend mode) | | everywhere | `draw::Draw` | |
| `.line(xy, fill, width)` | flat or pair lists, float coordinates, width 0..~12, no `joint` | 1597, 1883, 2788, 2985 | `Draw::line` | exact (random sweeps) |
| `.line(xy, fill, width, joint="curve")` | width 5..14, 3-5 vertices (arrow chevrons, prompt glyph) | 1805, 2279 | `Draw::line_curve` | exact (123 cases) |
| `.rectangle(xy, fill/outline, width)` | pairs / flat, float coordinates | 1665, 1706, 2516, 2952 | `Draw::rectangle` | exact |
| `.ellipse(xy, fill/outline, width)` | float coordinates | 1772, 1891, 1987 | `Draw::ellipse` | exact |
| `.arc(xy, start, end, fill, width)` | square and non-square boxes | 1559, 2171, 2235, 2366 | `Draw::arc` | exact |
| `.polygon(pts, fill / outline, width)` | float vertices, outline width > 1 uses the fill mask | 1560, 1739, 1774, 2063 | `Draw::polygon` | exact |
| `.rounded_rectangle(xy, radius, fill=255)` | `L`, fill only; outline implemented too | 2542 | `Draw::rounded_rectangle` | exact (incl. Pillow's `ValueError` on unordered parts) |
| `.pieslice` | only inside `rounded_rectangle` (filled) | - | `Draw::pieslice` (filled) | exact |
| `ImageFont.truetype(path, size)` | int size, face 0; CascadiaMono.ttf (first candidate on this PC), msgothic.ttc for CJK | 1519, 1527, 1644 | `font::Font::truetype` | |
| `draw.text(xy, text, fill, font, anchor)` | anchors `la`(default) `lm` `mm` `ra` `rm` `ma`, float xy, fill tuple or `#rrggbb`, `stroke_width` + `stroke_fill` | 1697, 1929, 2327, 2784, 2820, 3289, 3302 | `Draw::text` | glyph pixels identical on all 117 renders |
| `draw.textlength(text, font)`, `font.getlength`, `font.getbbox(text)` | single line | 1689, 2448, 2767, 3014, 3274, 3278 | `Draw::textlength`, `Font::getlength`, `Font::getbbox`, `Draw::textbbox` | exact |
| `ImageColor` via `fill="#E4E4E4"` | `#rrggbb` strings | 2933, 2948, 3023 | `draw::hex_color` | exact |

## Not ported (not used by the builder)
- `Image.alpha_composite` `source` offsets (`dest` is ported); `resize` with `NEAREST` / `HAMMING` / `reducing_gap`; `rotate`, `transform`, `thumbnail`.
- Palette / `1` / `I` / `F` / `LA` / `CMYK` / `YCbCr` images as working modes (palette, 16-bit and gray PNGs are converted to RGBA when decoding).
- `paste` with masks other than `L`, or with a source in another mode; `ImageDraw` `chord`, `point`, `bitmap`, `shape`, outline `pieslice`, `ImageDraw.Draw(rgb, "RGBA")` blend mode.
- Multi-line text, `direction`, `features`, `language` (Pillow needs Raqm for them), `embedded_color`, variable fonts, mono (`"1"`) glyph rendering.
- Named colours in `ImageColor` (only `#rgb` / `#rrggbb`).
- JPEG: CMYK/YCCK, arithmetic-coded, 12-bit and truncated files, and progressive files that would need libjpeg's block smoothing (all errors in `src/jpeg.rs`).
