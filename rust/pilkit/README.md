# pilkit

Bit-exact Rust port of the Pillow 12.1.1 operations used by `build_and_deploy_theme.py` (see `USED_OPS.md`).
Everything is proven against golden data produced by the real Pillow: `cargo test` must stay green.

```
set CARGO_TARGET_DIR=<target-dir>
cargo test                       # golden tests, all exact (JPEG decode included: src/jpeg.rs ports libjpeg-turbo 3.1.3)
cargo clippy --all-targets -- -D warnings && cargo fmt --check
python -X utf8 tools/make_golden.py          # regenerate tests/golden (needs Pillow 12.1.1 and the Windows fonts)
PILKIT_STRESS=12 PILKIT_GOLDEN_OUT=<scratch-dir> python -X utf8 tools/make_golden.py
PILKIT_GOLDEN_DIR=<scratch-dir> cargo test --release   # bigger random sweeps (not committed)
python -X utf8 tools/dump_jpeg_ref.py && cargo test --release -- --ignored real_jpeg_vs_pillow --nocapture   # all 56 repo JPEGs byte-exact vs Pillow
```

- `.cargo/config.toml` sets `CFLAGS` because `freetype-sys 0.23.0` (`bundled`) compiles libpng with `-I libz-sys/src/zlib`, a
  directory that is not in the crates.io package; without it `cl.exe` fails on `zlib.h`. Run cargo from this folder.
- `reference/` holds the Pillow 12.1.1 C sources the port was written from (git-ignored, re-download from the `12.1.1` tag).
- Never regenerate a golden to make a mismatch pass: a mismatch means the port is wrong.
- `reference/libjpeg-turbo/` and `reference/JpegDecode.c` hold the libjpeg-turbo 3.1.3 sources (tag `3.1.3`, the version of Pillow
  12.1.1's Windows wheel, built `WITH_JPEG8`) that `src/jpeg.rs` was ported from; Pillow keeps libjpeg's defaults (ISLOW IDCT, fancy
  upsampling, no scaling or draft). Valid files decode bit-exactly; coefficients far outside what an encoder can produce differ
  because libjpeg-turbo's SIMD IDCT saturates 16-bit lanes where its C code wraps (never seen in real files).
