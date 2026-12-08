# app

The command-line program: `build_and_deploy_theme.py` in Rust. It does every mode of the original
itself (listing, `--check-config`, building, Linux deployment, Windows install and removal, the
elevated children) on the ported crates:

| Crate | Used for |
|---|---|
| `../builder-core` | options, `theme.conf`, parsers, `FileTransaction`, plan JSON: the code of `../builder-rs/src/port.rs` without PyO3 |
| `../render` | `build_theme` (backgrounds, cards, icons, validation, publication), skins, fonts |
| `../deploy` | hardware, screen and input detection, Linux deploy, Windows install/remove, elevation, plan JSON |
| `../pilkit` | the image checks of the generated files (`ImageVerifier`) |

`src/units/builder.rs` is the entry (argparse, then `flow::run`); `src/main.rs` only calls it. There is no
fallback to the Python original: the program never looks for `python` or the script (the front door that
`rust-anything app wire` generated, `original.rs`, its kill switch and its fallback journal were removed).
`rust-anything.json` and the case trees stay so `rust-anything app replay` keeps working as a regression
test (`Fallback rate: not reported by this build` in its report is expected now).

```
cd rust                            # one cargo workspace: app, builder-core, deploy, render, release, pilkit
cargo build --release -p build_and_deploy_theme   # rust/.cargo/config.toml sets CFLAGS for the bundled FreeType
cargo test --workspace --exclude render && cargo test --release -p render
cargo clippy --all-targets -- -D warnings && cargo fmt --check
rust-anything app replay . --build <release binary>    # from the repository root
```

## The program folder ("script directory")

The Python script used the folder it lives in for the default `--source-dir` (the stock PNG assets),
the default output `dist/ghoul-cyber`, `boot-config.json` and `themes/`. The binary uses:

1. the folder named by the environment variable `GHOUL_CYBER_HOME`, if set and not empty;
2. else the nearest ancestor of the executable that contains a `themes/` folder;
3. else the current directory.

Replay with a binary that is not under the repository (for example with
`CARGO_TARGET_DIR=<dir>`) needs `GHOUL_CYBER_HOME=<repo root>`.

## Modes and where they are checked

| Mode | Code | Checked by |
|---|---|---|
| `--help`, usage errors | `units/builder/argparse.rs` | replay (395 cases), unit test |
| `--list-themes`, `--check-config` | `flow.rs` | replay |
| build (`--build-only`, a skin, a config) | `flow.rs` + `render` | replay (messages, exit code), `../render/tests/reference.rs` (pixels) |
| Linux deploy (no `--build-only` on Linux) | `deploy::linux::run_linux_deploy` | unit tests on fakes |
| `--boot-manager native` | `deploy::native`, `deploy::windows::install_native_windows`, `flow.rs` | unit tests on fakes, QEMU (`../bootmgr`) |
| Windows `--install`, `--remove-refind`, `--remove-native` | `deploy::windows::run_windows_install` / `run_windows_remove` / `run_windows_remove_native` | unit tests on fakes |
| `--_windows-install`, `--_windows-remove`, `--_log` | `flow::child` | unit tests on fakes |
| `--_apply-plan` | `flow::apply_plan` | unit tests on fakes and temp folders (success and error paths) |

The deploy and install modes were never run for real: they change an EFI System Partition, ask
for sudo/UAC and pause BitLocker. Only fakes of `System`, `Runner` and `Downloader` (see
`src/units/builder/tests.rs`) exercise them.

## The native boot manager (`--boot-manager native`)

`--boot-manager refind|native` (or `"boot_manager"` in `boot-config.json`; the command line wins, the default is
`refind`) chooses what a run installs: rEFInd as always, or this project's own UEFI boot manager (`../bootmgr`,
experimental: only proven in QEMU, not on real hardware and not with Secure Boot, which it refuses). `--refind-zip`,
`--install-refind` and `--remove-refind` keep their rEFInd meaning and do nothing for `native`; `--remove-native` (Windows only,
ADR-036) removes the native install: the `Ghoul Cyber` firmware entry and `EFI/ghoul`, only when that folder holds the loader,
`theme.conf` and the theme's `install-state.json` and is not a link; a folder that is already gone does not stop the entry
from being removed. With `--remove-refind` as well both run, native first, in one UAC prompt; on Linux `--refind-dir /boot/efi/EFI/refind` only names the ESP (`/boot/efi`).

Layout on the EFI System Partition (nothing outside `EFI/ghoul` is written, `EFI/BOOT/BOOTX64.EFI` and
`EFI/refind` stay as they are):

```
EFI/ghoul/ghoulx64.efi                  the boot manager, embedded in this program
EFI/ghoul/theme.conf                    the built theme.conf (menuentry icons moved to /EFI/ghoul/...) + one
                                        menuentry per boot target (Linux: the roles win_dev, win_game, cachyos)
EFI/ghoul/themes/ghoul-cyber/...        the owned theme files: images, install-state.json
```

`--build-only --boot-manager native --output-dir <dir>` writes the same tree to `<dir>/esp/EFI/ghoul/` (everything
the ESP folder needs but the firmware entry, no boot targets, so the menu holds the `entries` of the configuration
and what the boot manager finds on the disks): copy `<dir>/esp/EFI` to an ESP, or boot it in QEMU (`cargo xtask proof
builder-noconfig builder-default builder-keys` in `../bootmgr` does that with a UEFI shell script in place of the
firmware entry). Without `--build-only` the same files go through `FileTransaction` and a firmware entry
"Ghoul Cyber" is created (Linux: `efibootmgr --create`, first in the boot order; Windows: `bcdedit`, before Windows
Boot Manager, BitLocker paused first), the entry last, so a failure puts every file back.

The image is not built here. `build.rs` embeds `../bootmgr/target/ghoulx64.efi` (or the file named by
`GHOUL_BOOTMGR_EFI`) when it exists; without it everything builds and only `--boot-manager native` fails, saying so.
Build order: `cd ../bootmgr && cargo xtask build` (needs `rustup target add x86_64-unknown-uefi`), then `cargo build --release` here;
`../../packaging/package.py check-native --binary <program>` proves the image is embedded. The release and CI workflows do both steps.

## What replay proves for builds

`app replay` compares, per case: standard output, standard error, the exit code and every file the
run wrote under its working folder. Written PNG files are compared byte for byte, and the PNG
stream of Pillow (zlib) is not the one of `pilkit`, so a build that writes into the working folder
can never match. The three real builds (`build-ghoul`, `build-skin`, `build-config`) therefore write
to `../../ghoul-app-case-<name>`, outside the compared tree, and replay proves their messages
(`[n/5]` lines, `using customisation`, `ghoul-cyber ready: <dir>`) and exit code, not their files.
The error cases (unknown theme, missing asset, bad `--font`) are compared completely.

Pixel equality of the written images, `theme.conf` and `install-state.json` is proven by
`../render/tests/reference.rs`, against builds made by the Python original.

The build cases live in their own case tree, `../build-cases/rust/app-cases` (a one-folder
"repository" whose original is `python ../../build_and_deploy_theme.py`). Why: `app record --inputs`
replaces the recorded set, and the recorder derives its "trap" cases by mutating the flags of every
input; with real builds among the inputs that is hundreds of two-minute builds. Without traps in the
main tree the 300 existing trap cases would be lost.

```
rust-anything app record rust/build-cases --inputs rust/app-inputs-build.jsonl --no-traps --timeout 600 -- python ../../build_and_deploy_theme.py
rust-anything app replay rust/build-cases --build <binary> --timeout 600     # with GHOUL_CYBER_HOME set if needed
rust-anything app replay . --build <binary>                                  # the main tree: help, checks, traps
```

## Differences from the original

- No Pillow and no Python: `_ensure_graphics_dependencies` only keeps its font checks (`--font`
  must be a loadable font; a monospace font must exist, else the Linux package is installed or the
  error is raised), `_python_version_problem` and `PillowRerun` are gone.
- `--help` and usage errors are laid out for 80 columns whatever the terminal width.
- An argument that `argparse` would classify with Unicode tables (a non-ASCII digit after `-`) is
  reported as "unrecognized arguments".
- A file that is not a font gives the wording of Pillow's FreeType (`broken file`, `unknown file format`,
  `locations (loca) table missing`, ...): `pilkit` names the error by `freetype-rs`'s text and loads from memory, so
  `units/builder/font_text.rs` maps the text. For a file too short for any header FreeType 2.13 (here) and 2.14
  (Pillow's wheel) answer differently and by content; the map says `broken file` for plain text of 17 bytes or more
  and `unknown file format` otherwise, which fits the recorded case and most files but not every short text file.
- Not in the original, on purpose (ADR-035): `--remove-native`; refusing a `refind.conf` with an unpaired
  `# BEGIN/# END ghoul-cyber managed theme` line (`deploy::adapt::check_managed_markers`, called before the first file is
  written; `update_managed_config` itself is unchanged); refusing an `--output-dir` that is the source folder;
  refusing an argument that is not UTF-8.
- The elevated children re-run this executable (`std::env::current_exe`), not `python script.py`;
  their log is written with `\n` newlines and shown with the console's.
- `OSError` texts other than "no such file / permission denied" are Rust's, not Python's `[Errno]` ones.
- Configuration JSON (`units/builder/pyjson.rs`) is read like Python 3.12.10's `json.loads`: nesting up to
  2997 levels, then "is nested too deeply". A lone surrogate (`"\ud800"`) becomes DEL in the `String`, which
  the text rules refuse just as they refuse the surrogate; only a message that prints such a value differs.
  An object that looks like the port's own markers (`{"$int": "12"}`, `{"$tuple": [..]}`) as a user key is
  answered "invalid JSON".

## Cases and inputs

`../app-inputs.jsonl` is the whole input set of the main tree (`app record --inputs` replaces the recorded
set, so it always holds the earlier lines too): every line runs the original in `--check-config`,
`--list-themes`, usage-error mode or `--build-only` failing before any image is made, never `--install`,
`--remove-refind`, `--remove-native`, `--install-refind` or a hidden `--_` flag. Before a re-record, check the arguments
that the 300 trap cases will carry (the recorder only changes values, never adds flags: verify with
`-- python <a script that logs sys.argv>` into a scratch copy of the repository).

## User-visible strings added in the Rust program

Every sentence the Rust program prints that the Python original does not, one list for the owner (`{...}`
is filled in at run time). The original's own texts are not here.

**`--boot-manager native` (approved, ADR-035)**

1. `--help`: `--boot-manager {refind,native}` / `boot manager to install: refind (default) or native (this project's own, experimental: not tested on real hardware or with Secure Boot)`; the usage line `[--boot-manager {refind,native}]`.
2. `boot_manager: must be one of refind, native` (configuration key).
3. `the native boot manager image is not part of this build of the program (build rust/bootmgr with `cargo xtask build`, then rebuild this program)`
4. `the native boot manager is built for x64 PCs only. Nothing was changed`
5. Linux, Secure Boot on: `Secure Boot is ON, so the native boot manager (not signed) would not start. Nothing was changed. Turn Secure Boot off in the firmware settings and run this again`
6. Linux, state unknown: `could not read the Secure Boot state; if the PC still starts the old boot loader after the restart, turn Secure Boot off in the firmware settings`
7. Linux dry run: `  native boot manager: {EFI/ghoul folder}`
8. `no mounted EFI System Partition was found; mount it or pass --refind-dir`
9. `cannot tell which partition is mounted at {mount point}`
10. `no EFI folder in {mount point}`
11. `invalid privileged deployment plan: an entry is not valid` / `... the EFI partition is not valid` / `... {key} is missing` (the privileged child, native plan)
12. Windows: `this PC starts in legacy BIOS mode; the native boot manager works only with UEFI. Nothing was changed`
13. Windows, Secure Boot on: `Secure Boot is ON, so the native boot manager (not signed by Microsoft) would not start. Nothing on the EFI partition was changed. {BitLocker and Secure Boot hint of the rEFInd install}`
14. Windows dry run: `dry run: would copy the native boot manager and the theme to {dir}, pause BitLocker and put a 'Ghoul Cyber' boot entry before Windows Boot Manager`
15. Windows: `the EFI partition has {n} MB free, the native boot manager and the theme need {n} MB - pick a lower resolution and try again. Nothing was changed`
16. Windows: `installing the native boot manager to {dir}`
17. Windows: `native boot manager is the first boot entry`
18. Windows: `native boot manager added to the boot menu before Windows Boot Manager`

The firmware entry is named `Ghoul Cyber`.

**First review round (2026-12-08)**

19. `ghoul-cyber: argument {n} is not valid UTF-8: {the argument}` (exit 2: a command-line word that is not UTF-8 is refused instead of being rewritten to U+FFFD).
20. `invalid privileged deployment plan: boot_manager is not valid` (a plan file whose `boot_manager` is not `"native"`).

**Second round (2026-12-08, ADR-035 and ADR-036)**

21. `--help`: `--remove-native` / `Windows: remove the native boot manager this program installed (boot entry and EFI/ghoul)`; the usage line `[--remove-native]`.
22. `--remove-native` on Linux: `--remove-native is for Windows; on Linux delete EFI/ghoul on the EFI partition and the Ghoul Cyber boot entry (efibootmgr -B -b <number>) yourself`
23. `no native boot manager installed by this program was found; nothing was changed`
24. `{dir} was not installed by this program; nothing was changed` (a folder `EFI/ghoul` that lacks the loader, `theme.conf` or the theme's `install-state.json`, or is a link)
25. `dry run: would remove the 'Ghoul Cyber' boot entry and {dir}` (either part is left out when it does not exist)
26. `native boot manager removed from {dir}; the PC starts Windows directly again`
27. `the 'Ghoul Cyber' boot entry was removed (its folder was already gone); the PC starts Windows directly again`
28. `refind.conf has an unpaired ghoul-cyber marker line (BEGIN without END, or the reverse); fix or remove the marker lines and run this again. Nothing was changed`
29. `--output-dir is the source folder; choose another folder so the source images are not overwritten`

Sentences reused from the original or from the rEFInd install, so not new: `{path} is a link, refusing to write through it` (Windows log and `EFI/ghoul` checks), the `--font` message with Pillow's wording of FreeType's error (`broken file`, `unknown file format`, `locations (loca) table missing`, ...).
