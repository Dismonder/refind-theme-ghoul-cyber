"""Reference data for the Rust renderer, produced by the original build_and_deploy_theme.py.

    python -X utf8 tools/make_reference.py matrix [--jobs 3] [--only CASE ...]   # whole theme builds
    python -X utf8 tools/make_reference.py functions [--only ID ...]             # single-function images
    python -X utf8 tools/make_reference.py dump NAME 'JSON-ARGS' out.png          # one function, ad hoc

`matrix` runs the original CLI (one build is about 2.5 minutes) into reference/<case>/.
`functions` imports the module, calls configure_geometry like build_theme does and saves the image each
function returns (lossless PNG of the RGBA pixels) into reference/functions/<id>.png, so a pixel
difference of a whole build can be traced to the function that draws it.
Never re-run a reference to make a test pass: a mismatch means the Rust port is wrong.
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent  # rust/render
REPO = HERE.parent.parent
SCRIPT = REPO / "build_and_deploy_theme.py"
REF = HERE / "reference"

HARDWARE = [
    "--build-only",
    "--bluetooth",
    "off",
    "--cpu",
    "CPU X",
    "--ram",
    "32 GB",
    "--gpu",
    "GPU Y",
    "--nvme",
    "1 TB",
    "--secure-boot",
    "off",
]

# case id -> (extra CLI args). tests/reference.rs mirrors this table.
CASES = {
    "ghoul-1080": ["--no-config", "--theme", "ghoul-cyber", "--resolution", "1920x1080"],
    "ghoul-1440": ["--no-config", "--theme", "ghoul-cyber", "--resolution", "2560x1440"],
    "ghoul-2160": ["--no-config", "--theme", "ghoul-cyber", "--resolution", "3840x2160"],
    "night-city-1080": ["--no-config", "--theme", "night-city", "--resolution", "1920x1080"],
    "sakura-storm-1080": ["--no-config", "--theme", "sakura-storm", "--resolution", "1920x1080"],
    "config-1080": [
        "--config",
        str(HERE / "tests" / "data" / "config-1080.json"),
        "--theme",
        "ghoul-cyber",
        "--resolution",
        "1920x1080",
    ],
}


def run_case(case: str) -> tuple[str, int, float]:
    out = REF / case
    out.mkdir(parents=True, exist_ok=True)
    command = [
        sys.executable,
        "-X",
        "utf8",
        str(SCRIPT),
        *CASES[case],
        *HARDWARE,
        "--output-dir",
        str(out),
    ]
    started = time.time()
    with (REF / f"{case}.log").open("w", encoding="utf-8") as log:
        code = subprocess.call(command, stdout=log, stderr=subprocess.STDOUT, cwd=REPO)
    return case, code, time.time() - started


def matrix(args) -> int:
    REF.mkdir(parents=True, exist_ok=True)
    cases = args.only or list(CASES)
    failed = 0
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for case, code, seconds in pool.map(run_case, cases):
            print(f"{case}: exit {code} in {seconds:.1f}s", flush=True)
            failed += code != 0
    return 1 if failed else 0


def load_module():
    spec = importlib.util.spec_from_file_location("bdt", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    sys.modules["bdt"] = module
    spec.loader.exec_module(module)
    return module


def setup(module, width: int = 1920, height: int = 1080, options=None):
    """What build_theme does first: geometry from the options and the resolution."""
    options = dict(options) if options is not None else module.default_options()
    resolution = module.Resolution(width, height)
    module.configure_geometry(
        *module.icon_geometry(options, resolution), options["layout.selection_scale"]
    )
    return options, resolution


def asset(name: str) -> Path:
    return REPO / name


def function_cases(module):
    """id -> zero-argument callable returning a PIL image. Mirrors tests/functions.rs."""
    m = module
    cases = {}

    def add(case_id, fn):
        cases[case_id] = fn

    # geometry 1080p: big 384, small 120 (what the ghoul-1080 build uses)
    cards = [
        ("win", "WINDOWS // 11", "WIN_OS", "02", "ウィン"),
        ("arch", "ARCH // LINUX", "ARCH_OS", "04", "アーチ"),
        ("penguin", "GNU // LINUX", "LINUX", "05", "リナクス"),
        ("prompt", "TEST // SHELL", "SHELL", "", ""),
    ]
    for glyph, title, label, index, kana in cards:
        for size in (384, 768):
            add(
                f"card-{glyph}-{size}",
                lambda s=size, g=glyph, t=title, lb=label, i=index, k=kana: m.render_cyber_card(
                    s, glyph=g, title=t, label=lb, index=i, katakana=k
                ),
            )
    icon_types = [
        "shell", "about", "exit", "memtest", "mok", "netboot", "part", "rescue", "fwupdate",
        "hidden", "bootorder", "csr_rotate", "mouse", "arrow_left", "arrow_right",
        "os_unknown", "os_ubuntu", "vol_internal", "vol_external", "vol_optical", "vol_net",
        "vol_efi",
    ]  # fmt: skip
    for kind in icon_types:
        size = 96 if kind.startswith("vol_") else 120
        add(f"icon-{kind}-{size}", lambda s=size, k=kind: m.render_cyber_icon(s, k))
    add("icon-shell-240", lambda: m.render_cyber_icon(240, "shell"))
    add("icon-arrow_right-240", lambda: m.render_cyber_icon(240, "arrow_right"))
    add("icon-vol_external-192", lambda: m.render_cyber_icon(192, "vol_external"))
    add("reboot-120", lambda: m.render_reboot_icon(120))
    add("reboot-240", lambda: m.render_reboot_icon(240))
    box = asset("selection_box.png")
    add("frame-432", lambda: m.render_cyber_selection_frame(box, 432))
    add("frame-135", lambda: m.render_cyber_selection_frame(box, 135, is_big=False))
    add("frame-864", lambda: m.render_cyber_selection_frame(box, 864))
    add("toolcard-bios-120", lambda: m.tool_card(m.open_rgba(asset("bios.png")), 120))
    add("toolcard-power-240", lambda: m.tool_card(m.open_rgba(asset("power.png")), 240))
    add("open-selection_box", lambda: m.open_rgba(box, selection_frame=True))
    add("resize-windev-384", lambda: m.resize_asset(asset("selection_item_windev.png"), 384))
    add("resize-linux-768", lambda: m.resize_asset(asset("selection_item_linux.png"), 768))
    add("resize-card_linux-384", lambda: m.resize_asset(asset("card_linux.png"), 384))
    for stem, size in (("windev", 384), ("linux", 768)):
        path = asset(f"selection_item_{stem}.png")

        def numbered(p=path, s=size, number=3):
            info = m.card_number_for(p)
            return m.apply_card_number(m.resize_asset(p, s), info, number)

        add(f"number-{stem}-{size}-3", numbered)
        add(
            f"number-{stem}-{size}-none",
            lambda p=path, s=size: m.apply_card_number(
                m.resize_asset(p, s), m.card_number_for(p), None
            ),
        )
    for name in ("about", "reboot", "shell", "bootorder", "install", "os_debian", "os_win"):
        size = 384 if name.startswith("os_") else 120
        add(f"ai-{name}-{size}", lambda n=name, s=size: m.load_ai_icon(n, s))
    add(
        "recolor-windev-384",
        lambda: m.recolor_accent(
            m.resize_asset(asset("selection_item_windev.png"), 384), (0, 200, 255)
        ),
    )
    art = REPO / "themes" / "night-city" / "art.jpg"

    def fitted():
        from PIL import Image, ImageOps

        with Image.open(art) as image:
            return ImageOps.fit(
                ImageOps.exif_transpose(image).convert("RGBA"), (1920, 1080), m.RESAMPLE_LANCZOS
            )

    add("skin-fit", fitted)
    add("skin-pinned", lambda: m._pin_art_to_corners(fitted()))
    add("skin-dark", lambda: m._darken_ui_zones(m._pin_art_to_corners(fitted())))
    ghoul_options = None
    hardware = m.HardwareInfo(cpu="CPU X", ram="32 GB", gpu="GPU Y", nvme="1 TB", secure_boot="OFF")
    night = m.load_skin("night-city")
    for sid, kwargs, size in (
        ("bg-ghoul-640", {}, (1280, 720)),
        ("bg-night-640", {"skin": night}, (1280, 720)),
    ):
        add(
            sid,
            lambda kw=kwargs, sz=size: m.render_background(
                night.art if "skin" in kw else asset("background.png"),
                m.Resolution(*sz),
                hardware,
                overlay_path=None if "skin" in kw else asset("background_overlay.png"),
                effect_path=asset("background_effect.png"),
                options=ghoul_options,
                **kw,
            ),
        )
    # --font override: an explicit font for the HUD, and PREFERRED_FONT for the fallback cards
    font = Path(r"C:\Windows\Fonts\consola.ttf")
    add(
        "bg-font-640",
        lambda: m.render_background(
            asset("background.png"),
            m.Resolution(1280, 720),
            hardware,
            font,
            overlay_path=asset("background_overlay.png"),
            effect_path=asset("background_effect.png"),
        ),
    )

    def preferred_card():
        m.PREFERRED_FONT = Path(r"C:\Windows\Fonts\lucon.ttf")
        try:
            return m.render_cyber_card(
                384, glyph="win", title="WINDOWS // 11", label="WIN_OS", index="02", katakana="ウィン"
            )
        finally:
            m.PREFERRED_FONT = None

    add("card-win-preferred-font-384", preferred_card)

    # render_preview (Theme Studio); the detected systems are fixed so the card numbers do not depend on the PC
    def preview(spec):
        options, errors, _ = m.validate_options(spec["raw"])
        assert not errors, errors
        m._PREVIEW_CACHE["systems"] = ("win_dev",)
        return m.render_preview(spec["theme"], options, width=spec["width"])

    preview_cases = json.loads(
        (HERE / "tests" / "data" / "preview-cases.json").read_text(encoding="utf-8")
    )
    for case_id, spec in preview_cases.items():
        add(case_id, lambda s=spec: preview(s))
    return cases


def save(image, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    image.convert("RGBA").save(path, format="PNG")


def functions(args) -> int:
    module = load_module()
    setup(module, 1920, 1080)
    cases = function_cases(module)
    ids = args.only or list(cases)
    for case_id in ids:
        started = time.time()
        save(cases[case_id](), REF / "functions" / f"{case_id}.png")
        print(f"{case_id}: {time.time() - started:.1f}s", flush=True)
    return 0


def dump(args) -> int:
    """dump NAME JSON OUT: call any module function with JSON arguments (Paths via {"path": ...})."""
    module = load_module()
    setup(module, 1920, 1080)
    call = json.loads(args.args)

    def convert(value):
        if isinstance(value, dict) and set(value) == {"path"}:
            return Path(value["path"])
        if isinstance(value, list):
            return tuple(convert(v) for v in value)
        return value

    result = getattr(module, args.name)(
        *[convert(v) for v in call.get("args", [])],
        **{k: convert(v) for k, v in call.get("kwargs", {}).items()},
    )
    save(result, Path(args.out))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("matrix")
    p.add_argument("--jobs", type=int, default=3)
    p.add_argument("--only", nargs="*")
    p.set_defaults(run=matrix)
    p = sub.add_parser("functions")
    p.add_argument("--only", nargs="*")
    p.set_defaults(run=functions)
    p = sub.add_parser("dump")
    p.add_argument("name")
    p.add_argument("args")
    p.add_argument("out")
    p.set_defaults(run=dump)
    args = parser.parse_args()
    return args.run(args)


if __name__ == "__main__":
    raise SystemExit(main())
