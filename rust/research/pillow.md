# Reproducing Pillow in Rust (web research, 2026-12-07)

Sources: python-pillow/Pillow `main` (`src/libImaging/*.c`, `src/PIL/*.py`, `src/_imagingft.c`), docs.rs, crate repos. Citations are `main`, not the installed release: pin the installed Pillow version and re-read its tag before porting a routine. "nv" = not verified from a primary source.

## Decision this supports
Hand-port Pillow's own small integer routines; crates do not match them. Text: real FreeType (`freetype-rs`, feature `bundled`) plus a port of Pillow's basic layout. Compare decoded pixels, never PNG bytes.

## Integer helpers (ImagingUtils.h)
- `SHIFTFORDIV255(a) = ((a>>8)+a)>>8`; `MULDIV255(a,b) = SHIFTFORDIV255(a*b+128)`; `BLEND(mask,in1,in2) = DIV255(in1*(255-mask)+in2*mask)`; `DIV255` nv (believed `SHIFTFORDIV255(a+128)`).

## Resize (Resample.c, ~300 lines)
- `scale=(in1-in0)/outSize`, `filterscale=max(scale,1)`, `support=filter.support*filterscale`, `ksize=ceil(support)*2+1`, centre `in0+(xx+0.5)*scale`, weight at `(x+xmin-center+0.5)/filterscale`, normalised, window clipped (no edge replication).
- Kernels: Lanczos `sinc(x)*sinc(x/3)` support 3; bilinear support 1; bicubic Keys a=-0.5 support 2; box 0.5.
- 8-bit path: coefficients `round(w*2^22)`, accumulator starts at `1<<21`, result `clip8(ss>>22)`. Separable, horizontal first (unless height shrinks much more), 8-bit intermediate.
- RGBA is resized as premultiplied `RGBa` (MULDIV255 premultiply, divide and clip back) unless NEAREST. Default filter BICUBIC. `ImageOps.fit` = float crop box then `resize(size, method, box=crop)`.

## GaussianBlur (BoxBlur.c)
- Repeated box blur, `passes` believed 3 (nv: read `ImagingGaussianBlur`). `sigma2=r²/passes; L=sqrt(12*sigma2+1); l=floor((L-1)/2); a=(2l+1)(l(l+1)-3*sigma2)/(6(sigma2-(l+1)²))`; box radius `l+a` (float).
- Window uses int radius; weight `ww=2^24/(2*floatRadius+1)`, two outer taps `fw=(2^24-(2*radius+1)*ww)/2`; output `(sum+2^23)>>24`; edges clamped; all horizontal passes, transpose, passes again, transpose back.

## MinFilter
- `RankFilter(size, 0)` after `image.expand(size//2)`; single band only. Margin fill of `expand` nv: test it.

## Compositing
- `alpha_composite` (AlphaComposite.c), straight alpha: if `src.a==0` keep dst; else `blend=dst.a*(255-src.a); outa255=src.a*255+blend; coef1=src.a*255*255*128/outa255; coef2=255*128-coef1; ch=SHIFTFORDIV255(src*coef1+dst*coef2+(0x80<<7))>>7; a=SHIFTFORDIV255(outa255+0x80)`.
- `paste` with L mask (Paste.c): `BLEND(mask,out,in)` on every byte, alpha included (not an over operator). `Image.composite` = paste with mask (nv).
- `Image.blend`: `roundf(in1+alpha*(in2-in1))` in float.
- `ImageEnhance.Brightness(f)` = blend(black with original alpha, img, f); `Color(f)` = blend(grayscale converted back, img, f).
- `ImageChops` (Chops.c), all bands incl. alpha, int math clipped: `multiply=a*b/255` (truncating), `screen=255-(255-a)*(255-b)/255`, `lighter=max`, `subtract=(a-b)/scale+offset` truncated.
- `convert("L")`: `(r*19595+g*38470+b*7471+0x8000)>>16`. `getbbox` trims on alpha when there is one.

## ImageDraw (Draw.c)
- No anti-aliasing. Drawing on an RGBA image overwrites pixels (no blend); fully transparent ink is skipped.
- `line`: Bresenham; width>1 = quadrilateral filled by `polygon_generic`. `rectangle`: inclusive of both corners, width goes inward.
- `ellipse`: since 8.0 `ellipseNew` (quarter_init/quarter_next spans), width inward; inclusive box nv.
- `polygon`: even-odd scanline, span start ROUND_UP, end ROUND_DOWN. `arc/pieslice`: `clipEllipseNew`, degrees clockwise from 3 o'clock.
- `rounded_rectangle` is composed in Python (`ImageDraw.py`): `d=min(w,h,2*radius)`, pieslice/arc corners plus rectangles.

## Text (_imagingft.c)
- `FT_Request_Size` nominal, size*64, 0 DPI (size = pixels per em). `FT_LOAD_DEFAULT` + render, normal 8-bit grayscale, native hinting.
- Layout: Raqm if the wheel has it, else basic. Check `PIL.features.check("raqm")` on this PC first. Basic: per-char `horiAdvance` + `FT_Get_Kerning(DEFAULT)`; positions rounded with `PIXEL(x)=((x+32)&-64)>>6`.
- `textlength` = sum of advances/64. `textbbox` = glyph cboxes unioned with the pen line, shifted by anchor; default anchor `la` (y is the ascender line). `ImageDraw.text` truncates x,y to int.
- Glyph mask composited as `src+MULDIV255(dst,255-src)`, then drawn with the ink through the mask.

## Crates (crates.io, 2026-12-07)
- `image` 0.25.10: resize math like Pillow but f32 intermediate, no premultiply: off-by-one differences.
- `fast_image_resize` 6.2.0: based on Pillow-SIMD, but coefficients are i16 with up to 15 bits: not bit-exact.
- `freetype-rs` 0.38.0 (`bundled`: FreeType 2.13.3, needs a C compiler); FreeType version inside the Pillow wheel nv.
- `ab_glyph`, `fontdue`, `swash`, `cosmic-text`: different or no hinting: glyphs differ.
- `libblur` 0.24.1 `gaussian_box_blur`: not Pillow's radius formula.
- `imageproc` 0.27.0, `tiny-skia` 0.12.0: not Pillow's aliased rasteriser (nv).
- `png` 0.18.1: encoder output differs from Pillow's zlib stream; write no gamma/sRGB chunks.
