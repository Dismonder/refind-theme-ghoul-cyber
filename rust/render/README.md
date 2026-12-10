# render

Rust port of the image rendering half of `build_and_deploy_theme.py` (backgrounds, selection frames, OS cards,
tool/volume icons, accent recolour, `theme.conf` + `install-state.json`, validation and publication), on top of
`../pilkit` (Pillow 12.1.1 operations) and `../builder-core` (option/theme.conf logic of builder-rs without PyO3, called through its JSON adapters).

```
build_theme(source_dir, output_dir, resolution, hardware, font, skin, options) -> Result<ThemeBuild, ThemeError>
```

`options` is the dictionary of builder-rs (`default_options()` / `validate_options()`; tuples are `{"$tuple": [...]}`).

```
set CARGO_TARGET_DIR=<target-dir>     # run cargo from this folder (../.cargo/config.toml, the workspace's, sets CFLAGS for pilkit)
python -X utf8 tools/make_reference.py matrix              # the Python builds -> reference/<case>/ (git-ignored, ~1-2 min each)
python -X utf8 tools/make_reference.py functions           # single-function images -> reference/functions/
python -X utf8 tools/make_reference.py dump NAME '{"args": [...]}' out.png   # one function ad hoc
cargo test --release                                       # pixel comparison with the references
RENDER_OUT=<scratch-dir> cargo test --release --test reference    # keep the Rust output of each case
cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

Tests: `tests/pyrandom.rs` (Mersenne Twister against CPython values), `tests/functions.rs` (each renderer against the
image Python returned), `tests/reference.rs` (whole builds: same files, `theme.conf` byte for byte, every PNG pixel by
pixel), `tests/errors.rs` (error texts). Every PNG must be exact, JPEG-derived ones included
(pilkit's JPEG decoder is a bit-exact port of Pillow's libjpeg-turbo).
`install-state.json` is compared without the PNG SHA-256 values (the PNG bytes are not Pillow's zlib stream; the
hashes are checked against the written files by `validate_theme`).

### Pixel proof without `reference/` (clean checkout, CI)

`tests/data/reference-hashes.json` is committed: for every reference file its name, and for PNGs width, height and the
SHA-256 of the decoded RGBA8 pixels (same pilkit decoder as the tests); for `theme.conf` the SHA-256 of the bytes, for
`install-state.json` of the text without its PNG-hash lines. `reference.rs` / `functions.rs` then work in two modes:

- `reference/` present: the full comparison as before (first differing pixel on failure) and the manifest must agree
  with the reference (a stale manifest fails: "stale manifest").
- `reference/` absent: the Rust output is compared with the manifest (file set, size, pixel hash, text hash), exact.

The text is drawn with the fonts found on the machine, so the manifest records the font files of the reference build
(`fonts`: role, file name, SHA-256: the first candidate of `font_candidates`/`cjk_font_candidates`, plus `consola.ttf`
and `lucon.ttf` that `functions.rs` names). Where those files are missing or differ, the tests print
`SKIPPED: fonts differ (...)` and return; fonts are not bundled.

```
GHOUL_RENDER_NO_REFERENCE=1 cargo test --release -p render   # behave as if reference/ were absent (tests the manifest path)
GHOUL_RENDER_MANIFEST=<file> cargo test ...                  # use another manifest (e.g. a corrupted copy: must fail)
cargo test --release -p render --test make_hashes -- --ignored   # regenerate the manifest from reference/ (after make_reference.py)
```
Run the tests with `-- --nocapture` to see the SKIPPED lines.

Differences from the original (all deliberate):
- `build_theme` sets the preferred font (`PREFERRED_FONT`) from its `font` argument for the duration of the build
  (the CLI sets both from `--font`); `ai_icons/` is read from `source_dir/ai_icons` (the script folder in the CLI).
- `render_theme_conf` is builder-rs's, with its two stock icon-size lines replaced by this build's geometry
  (builder-rs cannot see the module globals `configure_geometry` sets).
- `ellipsize` is local (builder-rs's takes a Pillow `ImageDraw` object); `parse_hex_color` is local too.
- Image-open errors carry the pilkit decoder's text after `cannot open image <path>:`, not Pillow's.
- `render_preview` (`src/preview.rs`, Theme Studio's quick approximation of the rEFInd screen) is ported; `_cached_asset` and the module-level `_PREVIEW_CACHE` are not (one call renders one image). Its cases are `tests/data/preview-cases.json` (`make_reference.py functions` renders them with `detect_systems` fixed to `win_dev`; `functions.rs` compares pixel-exact). The CLI reaches it through the hidden `--_preview` (ADR-037).
