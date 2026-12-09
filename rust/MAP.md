# Port map

Goal: Ghoul Cyber builder as a standalone Rust CLI, then an own Rust UEFI boot manager drawing the same theme. Decisions: DECISIONS.md (ADR-001..005). Terms: GLOSSARY.md.

## Units
| Unit | LOC | State |
|---|---|---|
| tools/ (make_release.py) | 164 | done 2026-12-08: `rust/release`, ADR-007; `cargo test -- --ignored` compares it with the original (2 themes, 3 error/usage groups) |
| build_and_deploy_theme.py | 6535 | open |

build_and_deploy_theme.py is one unit for rust-anything; its function groups are ported in this order:
1. options + theme.conf (default_options .. render_theme_conf, parse_resolution, CLI): text, covered by app-cases
2. parsers (windows cim, linux telemetry, efibootmgr, lsblk, input devices, bcdedit): pure text
3. deployment plan, FileTransaction, managed config
4. image pipeline (assets, cards, icons, background, card numbers, preview): ADR-003
5. Linux deploy, Windows install/remove, elevation, dependency bootstrap

## Phase 2
Rust UEFI boot manager (`rust/bootmgr`, `uefi` 0.42), QEMU/OVMF only.
State 2026-12-08: v1, `cargo xtask proof` in rust/bootmgr (`CARGO_TARGET_DIR=<target-dir>`): 14 QEMU scenarios pass (timeout default, keys, load-failure screen, countdown and cancel, shutdown, reboot, firmware setup via OsIndications, last-booted `+` across boots, timeout -1, broken theme, GPT disk with two volumes and volume match by GUID/label, zero entries, small screen, secure firmware); 37 core tests pass. Start to menu 3.5 s under QEMU TCG (was about 15 s).
Not verified: real hardware, enforcing Secure Boot (QEMU firmware here has no keys enrolled; refusal message covered by a unit test only), mouse (left out). Known deviations from rEFInd: no time-of-day ranges in default_selection, first entry is the default when none is set, `showtools` order not read, last-boot variable written before the launch.
Open for the owner: on-screen texts the boot manager introduced (failure messages such as "Missing: loader file not found", "Secure Boot refused this loader", "No boot entries found", countdown) and their plain 8x8 font: wording and style need the owner's approval.

## Support crate
`rust/pilkit`: pixel-exact port of the Pillow 12.1.1 operations the builder uses, proven on goldens from the real Pillow (research/pillow.md). Group 4 is translated onto it.

## State 2026-12-07 (measured)
- `rust/builder-rs`: 27 pure functions, diff 6980/6980, `Gate passed.` with `--accept-smaller-recording` (owner approved 2026-12-07: 200 `FileTransaction` scenarios were removed from the recording because they wrote the shared file `C:/tmp/report.tar.gz` and made held-out flaky; that class is tested in rust/deploy on temp dirs). The class was taken out of the bindings by copying `classes`/`js_only` from a fresh `bridge --keep FileTransaction` scaffold into rust-anything.json.
- `rust/app`: argparse behavior, `--list-themes`, `--check-config` answered in Rust; every mode of the original is in Rust; replay 395/395, fallback 0.0% (2026-12-08; 95 inputs + 300 traps, see `app-inputs.jsonl`), plus `build-cases` (7 real builds). `obligations --check`: 451 blockers on 2026-12-08 morning; after the owner's approval of the proposals in `obligations-review.md` (2026-12-08) 12 are left, see "Lift" below.
- `rust/pilkit`: 14 golden tests pass, non-text ops and text exact; own JPEG decoder (port of libjpeg-turbo 3.1.3 ISLOW + fancy upsampling) exact on all 56 real JPEGs; unsupported: CMYK, arithmetic coding, 12-bit, truncated files. Debt: `.cargo/config.toml` has a CFLAGS path specific to this PC (bundled FreeType needs zlib headers); make it portable before Linux/CI.
- `rust/deploy`: group 5 on injectable traits, 220 tests pass (186 of 277 Python tests in scope ported, see TEST_MAP.md). Debts before release: Windows `native_machine` and `volume_device` always return None (the stale-boot-entry check never fires on a real PC), OEM decoding knows only cp852 and UTF-8, the `cfg(unix)` code was only type-checked for android, never run; `builder-rs` links pyo3 (`extension-module`): a Linux binary is unchecked until the lift removes the bindings. Real PowerShell/bcdedit/BitLocker/mount behaviour is untested by design.
- `rust/render`: `build_theme` on pilkit; 6 reference cases vs the Python build: 43/43 PNGs pixel-exact in every case, theme.conf byte for byte (ADR-006). Rust build about 10 s vs Python 54-98 s at 1080p. `render_preview` (Theme Studio) is ported too, pixel-exact against the Python (ADR-037).

## Lift (state 2026-12-08: NOT lifted, repo is pre-lift and working)
- Owner approved the proposals of `obligations-review.md`; applied: 399 waived (ADR-008..), 35 bound (`obligations-bindings.toml`), 5 families attested (ADR-027..031). Details and skipped items: `HANDOFF.md`.
- Open: 12 obligations of `tools/make_release.py` (4 exports, 6 flags, 2 error paths): the file proposes "bind or attest by the tests named", which no command can do (a binding needs a case, an attestation covers a family). Owner decides: waive them with the tests as the reason, or record cases.
- A lift rehearsal on a scratch copy (those 12 waived there only) shows what else stops `app lift`: see `HANDOFF.md`. Replay 395/395 and build-cases 7/7 stay green.
- Fixed on the way: a configuration nested 2997 levels deep overflowed the 1 MB main-thread stack of debug builds (the lift replays the debug binary); `units/builder.rs` now runs on a 64 MB thread, and the `pyjson` test helper too.

## State 2026-12-08, before the first Rust release (measured by the host)
- Workspace: fmt and clippy clean; 373 tests pass (5 ignored), render 18 pass (pixel proof also runs from the committed hash manifest); `rust-anything diff rust/builder-rs` 6980/6980; replay 395/395 (the case tree now describes the Rust program, ADR-033).
- `--boot-manager refind|native` (default refind), `--remove-native` (Windows only), embedded `ghoulx64.efi`; boot manager: 41 core tests, 21 QEMU scenarios incl. three from a builder-made ESP folder.
- Pre-release review: 17 confirmed findings fixed or decided (ADR-035); two Python-inherited defects fixed in Rust only.
- Packaging: Windows zip, Linux tar.gz and .deb, templates for Scoop/winget/AUR; CI and release workflows written, never run.
- Still unverified: Linux build and tests (first run will be CI), every install/remove mode on a real PC, enforcing Secure Boot, real hardware for the boot manager.

## Phase 3: installers and release (owner, 2026-12-07)
- Windows: several install variants (existing install-windows.cmd flow, plus a standalone .exe; candidates: zip, winget/scoop manifest).
- Linux: several variants (existing install-linux.sh flow, static musl binary tarball; candidates: .deb, .rpm, AUR PKGBUILD).
- GitHub release of `Dismonder/refind-theme-ghoul-cyber`: owner asked for it; before publishing scan for personal data and secrets, publish from a clean copy, only after the lift and replay pass.

## Open questions
- Machine-dependent paths (screen, Bluetooth and hardware auto-detection) have no app-case; the owner attests them or supplies recorded command outputs.

## Out of scope
render_*.py, Theme Studio (other repo).
