"""Dump Pillow's decode of every repo JPEG (open + exif_transpose + convert RGBA) for the ignored
`real_jpeg_vs_pillow` test. Output: rust/pilkit/reference/jpeg_ref/ (git-ignored)."""

import json
import pathlib

from PIL import Image, ImageOps

ROOT = pathlib.Path(__file__).resolve().parent.parent
REPO = ROOT.parent.parent
OUT = ROOT / "reference" / "jpeg_ref"
OUT.mkdir(parents=True, exist_ok=True)
index = []
for sub in ("ai_icons", "themes"):
    for p in sorted((REPO / sub).rglob("*")):
        if p.suffix.lower() in (".jpg", ".jpeg"):
            with Image.open(p) as raw:
                im = ImageOps.exif_transpose(raw).convert("RGBA")
            name = f"{len(index):03d}.rgba"
            (OUT / name).write_bytes(im.tobytes())
            index.append(
                {
                    "file": p.relative_to(REPO).as_posix(),
                    "raw": name,
                    "w": im.size[0],
                    "h": im.size[1],
                }
            )
(OUT / "index.json").write_text(json.dumps(index), encoding="utf-8")
print(len(index), "files")
