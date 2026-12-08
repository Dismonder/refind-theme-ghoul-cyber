# release

`tools/make_release.py` in Rust: the release assets of Ghoul Cyber, built by the Rust builder
(`../render`). Decision: ADR-007 in `../DECISIONS.md`.

```
cd rust/release
cargo build --release              # ../.cargo/config.toml (the workspace's) sets CFLAGS for the bundled FreeType
make_release --version v2.0.0      # release/<version>/: source archive, one zip per theme and resolution, SHA256SUMS.txt
make_release --version v2.0.0 --themes ghoul-cyber night-city --resolutions 1080p --jobs 2
make_release --help                # the help text of the original, byte for byte
```

Flags, defaults, file names, archive layout and messages are the original's. The program folder
(`themes/`, `LICENSE`, the git repository whose `HEAD` is archived) is found like the builder's:
`GHOUL_CYBER_HOME`, else the nearest ancestor of the executable that holds `themes/`, else the current
directory (a binary built into another target folder needs `GHOUL_CYBER_HOME=<repo root>`).

## Tests

```
cargo test                         # parser (argparse rules), names, order, sums, failures, on a fake host
cargo test --release -- --ignored # runs tools/make_release.py and the binary with the same arguments
```

The ignored tests need Python 3.12 with Pillow 12.1.1 and `git`, and take about 7 minutes. They compare
the files of the two output folders, the member names of every archive, the text members byte for byte
(`install-state.json` without its `sha256` table), the PNG members pixel by pixel, the layout of
`SHA256SUMS.txt`, standard output and error (without timing, paths and random folder names) and the
exit codes; plus `--help` and eleven usage errors.

## Differences from the original

- `--jobs 0` (and above 61 on Windows) prints `ValueError: max_workers must be greater than 0` and
  exits 1, where Python prints a traceback that ends with that line.
- Python's parent process buffers its own output when it is redirected, so the `[n/5]` lines of the
  workers come first in a capture; here every line is printed when it happens.
- A `git` or file-system failure prints one line and exits 1 instead of a traceback.
- Integer `--jobs` values beyond 64 bits saturate; digits other than ASCII are refused.
- Zip bytes differ (deflate and PNG streams); `install-state.json` carries the SHA-256 values of this
  builder's PNG files (ADR-006).
