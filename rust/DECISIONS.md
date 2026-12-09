# Decisions (ADR)

## ADR-001: Rust for both the builder and the boot manager
Status: accepted (2026-12-07)
Context: owner asked for the most reliable long-term path, Rust or Zig, own choice. rust-anything ports to Rust; the `uefi` crate is mature; one language lets the builder and the boot manager share the theme code.
Decision: builder = Rust CLI ported from build_and_deploy_theme.py; boot manager = new Rust `no_std` UEFI app (phase 2, after the builder lift).
Consequences: no Zig. The boot manager is new code, not a port of rEFInd.

## ADR-002: Port from the working tree of 2026-12-07
Status: accepted (2026-12-07)
Context: 20 uncommitted files on fix/install-robustness-bluetooth; owner says they are the current state.
Decision: branch `rust-port` carries them; cases record this behavior.

## ADR-003: Image equivalence is a pixel tolerance, text is byte for byte
Status: superseded by ADR-006
Context: Pillow's font rasteriser and resampling cannot be matched byte for byte by the `image` crate.
Decision: PNGs: same file set, same dimensions, per-pixel difference within a threshold checked against golden images built by the original (threshold set with the first image group, owner approves). theme.conf, refind.conf, stdout, stderr, exit codes: byte for byte.
Consequences: `app replay` covers text modes only; builds are proven by a golden-image test.

## ADR-004: Promo scripts stay in Python
Status: accepted (2026-12-07)
Decision: render_*.py are out of scope. In scope: build_and_deploy_theme.py, tools/make_release.py.

## ADR-005: Compatibility and safety defaults (chosen by the agent, owner delegated)
Status: accepted (2026-12-07)
Decision: CLI flags, boot-config.json format, themes/ layout, output layout and messages stay the same. Targets: Windows x64, Linux x64. Nothing is recorded, replayed or tested against a real EFI System Partition; deploy/install paths are proven on fake trees as the Python tests do. The boot manager runs only in QEMU/OVMF until the owner says otherwise. The Python original stays as reference until the owner retires it.

## ADR-006: Images are pixel-exact
Status: accepted (2026-12-07)
Context: rust/pilkit reproduces Pillow 12.1.1 exactly (raster ops, FreeType text, and after the owner chose it, a pure-Rust port of libjpeg-turbo's decode path). rust/render matches the Python build on 43/43 PNGs in 6 reference cases.
Decision: every PNG must decode to the same pixels as the original's; no tolerance. PNG file bytes may differ (different zlib stream), so SHA-256 values in install-state.json differ from the Python build's.
Consequences: a pixel difference is a bug. Golden data is tied to Pillow 12.1.1 and the fonts of the machine that made it.

## ADR-007: `tools/make_release.py` is a second program, `rust/release`
Status: accepted (2026-12-08; chosen by the agent, owner delegated)
Context: the original is its own entry point with its own flags (`--version --out --themes --resolutions --jobs --no-prebuilt`) and output (zips, `SHA256SUMS.txt`); `app front-door`/`app wire` take one command table for one `run`, so the tool has no way to model a second entry point.
Decision: a separate crate `rust/release` with the binary `make_release` (not a subcommand of the builder, so both CLI contracts stay as they are). Packages are built in process by `render::build_theme_with_progress` on threads (the original starts a worker process per package that imports the Python builder; the Rust builder keeps no global state but a thread-local font choice). `git` stays a child process, as in the original. The program folder is found like the builder's (`GHOUL_CYBER_HOME`, else the nearest ancestor of the executable holding `themes/`, else the current directory).
Consequences: no recorded cases for it in the ledger (its 6 flags stay open obligations of the Python file, see `obligations-review.md`); proof is `rust/release/tests/compare_python.rs` (`#[ignore]`, needs Python and minutes) plus fast tests. Differences, all in text that is not part of the contract: a failing pool size (`--jobs 0`) prints `ValueError: max_workers must be greater than 0` where Python prints a traceback ending with that line; a Python worker's `[n/5]` progress lines are printed while the work happens (Python's parent buffers its own output, so redirected output shows the workers' lines first); `git` or file-system failures print one line instead of a traceback; the `.zip` bytes differ (PNG streams, ADR-006) and `install-state.json` has other SHA-256 values.

## ADR-008: Waive 85 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 85 obligations: `export:build_and_deploy_theme.py#AI_ICON_DIR`, `export:build_and_deploy_theme.py#ARCH_EFI_FALLBACK`, `export:build_and_deploy_theme.py#ARCH_PACKAGE_API`, `export:build_and_deploy_theme.py#ARCH_PACKAGE_URL`, `export:build_and_deploy_theme.py#ASSET_STEMS`, `export:build_and_deploy_theme.py#BADGE_ICON_NAMES`, `export:build_and_deploy_theme.py#BADGE_ICON_SIZE`, `export:build_and_deploy_theme.py#BCD_GUID`, `export:build_and_deploy_theme.py#BIG_ICON_SIZE`, `export:build_and_deploy_theme.py#BITLOCKER_PAUSE_REBOOTS` and 75 more, listed in rust/obligations-decisions.toml
Decision: waived, because the ledger lists every public name of the Python module. These are data and types, not something a user can run; their Rust counterparts exist and are used by the cases that do run (theme.conf text, option checks, builds). Module constants: values the Rust code carries as const or tables (rust/builder-rs, rust/render/src/types.rs, rust/deploy); no behaviour of their own.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-009: Waive 78 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 78 obligations: `export:build_and_deploy_theme.py#BootEntry`, `export:build_and_deploy_theme.py#BootEntry.bootnum`, `export:build_and_deploy_theme.py#BootEntry.device`, `export:build_and_deploy_theme.py#BootEntry.fs_label`, `export:build_and_deploy_theme.py#BootEntry.label`, `export:build_and_deploy_theme.py#BootEntry.loader_path`, `export:build_and_deploy_theme.py#BootEntry.mount_points`, `export:build_and_deploy_theme.py#BootEntry.part_label`, `export:build_and_deploy_theme.py#BootEntry.partuuid`, `export:build_and_deploy_theme.py#BootEntry.size` and 68 more, listed in rust/obligations-decisions.toml
Decision: waived, because the ledger lists every public name of the Python module. These are data and types, not something a user can run; their Rust counterparts exist and are used by the cases that do run (theme.conf text, option checks, builds). Dataclass types: the Rust structs of rust/deploy, rust/render/src/types.rs and rust/builder-rs replace them; their fields are exercised by the builds and unit tests, not by a CLI argument.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-010: Waive 7 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 7 obligations: `export:build_and_deploy_theme.py#Image`, `export:build_and_deploy_theme.py#ImageChops`, `export:build_and_deploy_theme.py#ImageDraw`, `export:build_and_deploy_theme.py#ImageEnhance`, `export:build_and_deploy_theme.py#ImageFilter`, `export:build_and_deploy_theme.py#ImageFont`, `export:build_and_deploy_theme.py#ImageOps`
Decision: waived, because the ledger lists every public name of the Python module. These are data and types, not something a user can run; their Rust counterparts exist and are used by the cases that do run (theme.conf text, option checks, builds). Pillow module names: the original's `from PIL import ...` names, which rust/pilkit replaces; no behaviour of their own.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-011: Waive 3 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 3 obligations: `export:build_and_deploy_theme.py#PillowRerun`, `export:build_and_deploy_theme.py#RefindUnreadableError`, `export:build_and_deploy_theme.py#ThemeError`
Decision: waived, because the ledger lists every public name of the Python module. These are data and types, not something a user can run; their Rust counterparts exist and are used by the cases that do run (theme.conf text, option checks, builds). Exception types: ThemeError and friends are the error values of the Rust crates (render::ThemeError, deploy errors); the messages are what the cases and tests compare.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-012: Waive 7 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 7 obligations: `flag:build_and_deploy_theme.py#--_apply-plan`, `flag:build_and_deploy_theme.py#--_log`, `flag:build_and_deploy_theme.py#--_windows-install`, `flag:build_and_deploy_theme.py#--_windows-remove`, `flag:build_and_deploy_theme.py#--install`, `flag:build_and_deploy_theme.py#--install-refind`, `flag:build_and_deploy_theme.py#--remove-refind`
Decision: waived, because they change an EFI System Partition, ask for sudo/UAC, pause BitLocker, mount volumes or download files. Nothing of this was run. The tests below use fakes of `System`, `Runner` and `Downloader` (rust/deploy `testkit.rs`, rust/app `units/builder/tests.rs`); a test is named only when its body calls the function or contains the message text, which is a name match and not a review of what the test asserts. Flags that start those paths; the Rust tests named in obligations-review.md section b1 cover each.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-013: Waive 74 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 74 obligations: `export:build_and_deploy_theme.py#apply_card_number`, `export:build_and_deploy_theme.py#apply_deployment`, `export:build_and_deploy_theme.py#assign_boot_roles`, `export:build_and_deploy_theme.py#bootstrap_linux_dependencies`, `export:build_and_deploy_theme.py#build_theme`, `export:build_and_deploy_theme.py#card_number_for`, `export:build_and_deploy_theme.py#card_numbers`, `export:build_and_deploy_theme.py#collect_linux_files`, `export:build_and_deploy_theme.py#collect_linux_outputs`, `export:build_and_deploy_theme.py#configure_geometry` and 64 more, listed in rust/obligations-decisions.toml
Decision: waived, because they change an EFI System Partition, ask for sudo/UAC, pause BitLocker, mount volumes or download files. Nothing of this was run. The tests below use fakes of `System`, `Runner` and `Downloader` (rust/deploy `testkit.rs`, rust/app `units/builder/tests.rs`); a test is named only when its body calls the function or contains the message text, which is a name match and not a review of what the test asserts. Functions of the original that touch the machine or take images; the Rust counterparts and tests named in obligations-review.md section b2.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-014: Waive 4 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 4 obligations: `export:build_and_deploy_theme.py#FileTransaction.commit`, `export:build_and_deploy_theme.py#FileTransaction.copy_file`, `export:build_and_deploy_theme.py#FileTransaction.rollback`, `export:build_and_deploy_theme.py#FileTransaction.write_bytes`
Decision: waived, because they change an EFI System Partition, ask for sudo/UAC, pause BitLocker, mount volumes or download files. Nothing of this was run. The tests below use fakes of `System`, `Runner` and `Downloader` (rust/deploy `testkit.rs`, rust/app `units/builder/tests.rs`); a test is named only when its body calls the function or contains the message text, which is a name match and not a review of what the test asserts. Methods of FileTransaction, the all-or-nothing file copy of a deployment: deploy/src/files.rs FileTransaction, driven by the deployment tests on temp folders.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-015: Waive 130 obligations
Status: accepted (2026-12-08)
Context: no recorded case exercises 130 obligations: `error:build_and_deploy_theme.py#(module):raise SystemExit(main())`, `error:build_and_deploy_theme.py#FileTransaction._capture:raise ThemeError(f"deployment target is not a file: {target}`, `error:build_and_deploy_theme.py#FileTransaction.copy_file:raise ThemeError(f"deployment source is not a file: {source}`, `error:build_and_deploy_theme.py#FileTransaction.rollback:raise ThemeError("rollback was incomplete: " + "; ".join(err`, `error:build_and_deploy_theme.py#_bcdedit:raise ThemeError(f"bcdedit {' '.join(args)} failed: {detail `, `error:build_and_deploy_theme.py#_bcdedit:raise ThemeError(f"cannot run bcdedit: {exc}") from exc`, `error:build_and_deploy_theme.py#_check_extra_tool:raise ThemeError( f"extra tool must be an .efi file from a s`, `error:build_and_deploy_theme.py#_check_extra_tool:raise ThemeError(f"unsafe extra tool in plan: {source!r} -> `, `error:build_and_deploy_theme.py#_choose_dev_interactively:raise ThemeError("interactive DEV selection needs a terminal`, `error:build_and_deploy_theme.py#_draw_card_glyph:raise ThemeError(f"unknown card glyph: {glyph}")` and 120 more, listed in rust/obligations-decisions.toml
Decision: waived, because they change an EFI System Partition, ask for sudo/UAC, pause BitLocker, mount volumes or download files. Nothing of this was run. The tests below use fakes of `System`, `Runner` and `Downloader` (rust/deploy `testkit.rs`, rust/app `units/builder/tests.rs`); a test is named only when its body calls the function or contains the message text, which is a name match and not a review of what the test asserts. Error paths in deployment, install, elevation and download code: no recorded case can reach them; the Rust site and test named in obligations-review.md section b3 where there is one.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-016: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `env:GHOUL_LANG`
Decision: waived, because read only by the language of interactive prompts (Windows DEV choice, Linux install question), not by any safe mode. A case that merely sets it would exercise nothing, so none was recorded. Rust: `deploy::sys::SystemExt::polish`; test `app/src/units/builder/tests.rs::ghoul_lang_decides_the_prompt_language_before_the_locale_variables` (added now).
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-017: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `env:PATH`
Decision: waived, because read by `shutil.which` and every child process the deployment starts; on Windows `powershell` is found without it (checked: screen detection works with `PATH=C:/nonexistent`). No safe mode changes its output. No test sets it.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-018: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `env:PATHEXT`
Decision: waived, because read on Windows by the executable lookup of the downloader/`which` (`deploy/src/sys.rs:457`). No safe mode reaches it. No test sets it.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-019: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `env:SUDO_ASKPASS`
Decision: waived, because read only to choose `sudo -A` for the Linux deployment. Rust: `deploy::sys::SystemExt::sudo_prefix`; test `app/src/units/builder/tests.rs::sudo_asks_graphically_only_when_a_launcher_provides_a_prompt` (added now).
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-020: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `env:TEMP`
Decision: waived, because read by `tempfile` while a real build stages its files (1.5-5 minutes per run of the original); only the 7 cases of `rust/build-cases` build. No test sets it.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-021: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `env:TMP`
Decision: waived, because same as TEMP.
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-022: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `env:TMPDIR`
Decision: waived, because same as TEMP (the POSIX spelling).
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-023: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `export:tools/make_release.py#INSTALL_TXT`
Decision: waived, because a constant: release::INSTALL_TXT, checked by release_tests::names_follow_the_original (obligations-review.md section e).
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-024: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `export:tools/make_release.py#REPO`
Decision: waived, because a constant: real::repo_dir follows the same rule as the builder's script_directory_rule; no test of its own (obligations-review.md section e).
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-025: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `export:tools/make_release.py#RESOLUTIONS`
Decision: waived, because a constant: release::RESOLUTIONS, used by every build test of compare_python.rs::the_same_release_as_the_python_original (obligations-review.md section e).
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-026: Waive 1 obligation
Status: accepted (2026-12-08)
Context: no recorded case exercises 1 obligation: `export:tools/make_release.py#load_builder`
Decision: waived, because no Rust counterpart: it imports the Python builder; the Rust program calls render directly (obligations-review.md section e).
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-027: Attest 1 family: command
Status: accepted (2026-12-08)
Context: the ledger cannot prove these families complete (`command`: unknown, 0 listed, 1 not listed)
Decision: attested by a person, because The program has no subcommands: every behaviour is selected by flags (argparse declares no command). The family is unknown only because of the sys.argv reads of obligations-review.md section 1.
Consequences: `app lift` accepts the family as it is listed today; the attestation stops holding as soon as the ledger of the family changes, and a new one is then needed

## ADR-028: Attest 1 family: flag
Status: accepted (2026-12-08)
Context: the ledger cannot prove these families complete (`flag`: partial, 34 listed, 1 not listed)
Decision: attested by a person, because The 34 flags of create_parser (lines 1290-1380, all add_argument) are all the options build_and_deploy_theme.py accepts, and the 6 of make_release.py are all of that program's; the detector lists what argparse declares, sys.argv is only forwarded to the Pillow re-run.
Consequences: `app lift` accepts the family as it is listed today; the attestation stops holding as soon as the ledger of the family changes, and a new one is then needed

## ADR-029: Attest 1 family: route
Status: accepted (2026-12-08)
Context: the ledger cannot prove these families complete (`route`: none-found, 0 listed, 0 not listed)
Decision: attested by a person, because There is no server: the program is a command-line tool (shape cli, no listener anywhere).
Consequences: `app lift` accepts the family as it is listed today; the attestation stops holding as soon as the ledger of the family changes, and a new one is then needed

## ADR-030: Attest 1 family: env
Status: accepted (2026-12-08)
Context: the ledger cannot prove these families complete (`env`: partial, 9 listed, 13 not listed)
Decision: attested by a person, because The 9 listed variables are all the environment the program reads. The 13 sites the ledger could not enumerate (expanduser reads HOME/USERPROFILE; run_command copies the whole environment into children; _polish reads LC_ALL, LC_MESSAGES, LANG, LANGUAGE, PROCESSOR_ARCHITECTURE, PROCESSOR_ARCHITEW6432 through a loop or a mapping parameter) are covered by the rust/deploy tests.
Consequences: `app lift` accepts the family as it is listed today; the attestation stops holding as soon as the ledger of the family changes, and a new one is then needed

## ADR-031: Attest 1 family: error-path
Status: accepted (2026-12-08)
Context: the ledger cannot prove these families complete (`error-path`: partial, 148 listed, 0 not listed)
Decision: attested by a person, because The raise statements are the program's only deliberate failures: errors raised by called code (OSError, KeyboardInterrupt, subprocess failures) are not listed and are mapped to 'ghoul-cyber: <message>', exit 2, by main's except (OSError, ThemeError, ValueError), which the cases missing-config, cfg-is-directory and bad-json exercise.
Consequences: `app lift` accepts the family as it is listed today; the attestation stops holding as soon as the ledger of the family changes, and a new one is then needed

## ADR-032: The boot manager is an option, rEFInd stays the default
Status: accepted (2026-12-08, owner)
Context: rust/bootmgr is proven only in QEMU: no real hardware, no enforcing Secure Boot.
Decision: a new flag and a boot-config key select the boot loader (rEFInd or the Rust boot manager); the default stays rEFInd. The first release keeps the boot manager's built-in on-screen texts as they are.
Consequences: flag name, key name and every user-facing sentence about it need the owner's wording or approval before release.

## ADR-033: From here on the case trees describe the Rust program
Status: accepted (2026-12-08; the owner approved the divergence of the CLI text)
Context: `--boot-manager {refind,native}` (ADR-032) is a new option of the Rust program that the Python original does not have. It adds one line to the usage block that every argparse error prints and five lines to `--help`.
Decision: `rust/app-cases` was re-recorded with `rust-anything app record . --inputs rust/app-inputs.jsonl -- rust/target/release/build_and_deploy_theme.exe`, so its `run` is now the Rust binary (built with `cargo build --release -p build_and_deploy_theme` from `rust/` and copied there; `app replay --build` still names the binary under test) and its expectations come from the Rust program. The tool can only re-record the whole set, so the proof is the diff of the tree against the previous recording: the 395 cases and their arguments (`*.toml`) are identical; 248 expectation files changed, every one by pure addition of the new flag's text and by nothing else: 247 `stderr` files gain the usage line `[--boot-manager {refind,native}]` (the 235 `trap-*` cases that end in an argparse error and `ambiguous-abbreviation`, `bad-resolution`, `bad-resolution-text`, `bluetooth-bad`, `missing-value`, `positional-argument`, `res-aspect`, `res-leading-zero`, `res-too-big`, `res-too-small`, `secure-boot-bad`, `unknown-flag`) and `help.stdout` gains that line and the four lines of the flag's help. Besides: `files/boot-config.example.json` (the example gets `"boot_manager": "refind"`), the digests of those 248 cases in `rust-anything.cases.json` and its `original.runtime`, `replay-report.md`. Replay: 395/395 and `rust/build-cases` 7/7 against the new binary.
Second re-record (2026-12-08, `--remove-native`, ADR-036): same procedure and command (the stored `run` is the relative `rust/target/release/build_and_deploy_theme.exe`, a gitignored copy of the release build; no machine path is stored). 395 cases, 248 expectation files changed (247 `stderr`, `help.stdout`), checked against a copy of the previous tree by a script: every difference is an added line (`[--remove-native]` in the usage block, 250 lines in all: 247 usage lines and the three lines of the flag in `help.stdout`) and nothing else; the 248 digests in `rust-anything.cases.json` changed, nothing else in the tree. Replay 395/395, `rust/build-cases` 7/7.
Consequences: the cases no longer say what the Python original prints; the original stays in the repository as the reference of the ported functions (`rust-anything diff rust/builder-rs`: 6980/6980, `port.rs` untouched by this change) and `rust/build-cases` is still recorded from it. Another option of the program changes the usage line of these cases again: re-record the same way and check the diff by hand.

## ADR-034: Installing the native boot manager (`--boot-manager native`)
Status: accepted (2026-12-08; wording of the new messages is not approved yet, see the report of the change)
Context: ADR-032. `rust/bootmgr` reads `theme.conf` (rEFInd syntax, `menuentry` blocks) and resolves every path relative to the folder it was started from.
Decision:
- Layout: `EFI/ghoul/ghoulx64.efi`, `EFI/ghoul/theme.conf` (the built one, its `menuentry` icons moved from `/EFI/refind/...` to `/EFI/ghoul/...`, then one block per boot target) and the owned theme files in `EFI/ghoul/themes/ghoul-cyber/`. `EFI/BOOT/BOOTX64.EFI` and `EFI/refind` are never written. Linux targets are the roles `assign_boot_roles` gives (`win_dev`, `win_game`, `cachyos`; label of the firmware entry, icon `os_<role>.png`, loader, PARTUUID); Windows has no roles (rEFInd scans there too), the manual `entries` of the configuration and the boot manager's own scan fill the menu.
- Firmware entry: Linux `efibootmgr --create` (first in the boot order, as the command does), Windows `bcdedit /copy {bootmgr}` + `displayorder /addfirst` (the steps of the rEFInd entry, now `put_boot_entry_first`). Files go through `FileTransaction` first, the entry is last, any failure rolls the files back and removes a folder the run created.
- Secure Boot ON refuses before anything changes (the image is not signed); unknown warns, as the rEFInd path does. x64 only.
- The image is embedded: `rust/app/build.rs` includes `rust/bootmgr/target/ghoulx64.efi` (or `GHOUL_BOOTMGR_EFI`) when it exists and is a PE file, else the program builds without it and `native` says so. Build order: `cd rust/bootmgr && cargo xtask build`, then `cd rust && cargo build --release`. 230 KB, so one executable stays self-contained. CI does the two steps in that order on a Windows runner (the xtask needs the `x86_64-unknown-uefi` target) or builds the image once and passes it as an artifact.
- `--build-only --boot-manager native` writes the ESP content to `<output-dir>/esp/EFI/ghoul/`; nothing else is touched.
- The configuration key `"boot_manager"` is not in the ported option table: that would change `default_options`, `nest_options` and `validate_options`, which the recorded cases verify. `flow.rs` takes the key out before `validate_options` and checks it itself (`boot_manager: must be one of refind, native`); the command line beats the configuration, like `--theme`.
- Open: removal. `--remove-refind` keeps removing rEFInd only; removing `EFI/ghoul` and its firmware entry needs its own flag or name, which the owner has to choose. Proof: unit tests on fakes (`deploy/src/tests/native.rs`, `app/src/units/builder/tests.rs`) and QEMU scenarios `builder-noconfig`, `builder-default`, `builder-keys` (`cargo xtask proof`), which boot an ESP folder the Rust builder made.
Consequences: the unsigned manager is for Secure Boot off only; real hardware, `efibootmgr --create` and `bcdedit` on a real PC are untested by design.

## ADR-035: Owner decisions for the first Rust release (2026-12-08)
Status: accepted (owner)
- Version: v3.0.0 (the never-tagged v2.1.0 notes are folded into it).
- Removing the native boot manager gets its own flag `--remove-native` (removes only `EFI/ghoul` and the firmware entry `Ghoul Cyber`); `--remove-refind` keeps removing rEFInd only.
- The user-visible strings added with `--boot-manager native` (listed in ADR-034 and the app README) are accepted as they are.
- Two defects that the Python original also has are fixed in the Rust program, which stops being identical to the original there: (1) an unpaired `# BEGIN ghoul-cyber managed theme` marker in refind.conf ends in an error instead of deleting the user's lines between the markers on a later run; (2) an `--output-dir` equal to the source directory is refused instead of overwriting source art. The ported function `update_managed_config` in port.rs stays byte-compatible with the recording; the guard lives in the caller.
- Pre-release review (workflow, 2026-12-08): 17 confirmed findings, none critical; fixes tracked in MAP.md.

## ADR-036: `--remove-native`, and three guards the original lacks (2026-12-08)
Status: accepted (implements ADR-035)
Decision:
- `--remove-native` removes the `Ghoul Cyber` firmware entry (found by its loader path `\EFI\ghoul\ghoulx64.efi`) and `EFI/ghoul`. Windows only: Linux has no removal in the original (`--remove-refind` says to remove the package), and removing a native install there needs the ESP scan, `efibootmgr` and a privileged child with its own plan, which is not small; `--remove-native` on Linux says so (exit 2) and names the two things to delete. It reuses the hidden `--_windows-remove` child, told by `--remove-native` (and `--remove-refind` when both are given: the original lets the first-checked action win silently, here both removals run, native first, one UAC prompt, the first error stops the rest).
- Ownership of `EFI/ghoul` = the folder, `ghoulx64.efi`, `theme.conf` and `themes/ghoul-cyber/install-state.json` (format 1) exist as regular files and none of them, nor the folder or `EFI`, is a link or reparse point. Anything else is refused untouched. A folder that is already gone still lets the entry be removed; BitLocker is paused when the entry is first in the display order, as in the rEFInd removal. `--dry-run` prints what would go.
- `refind.conf` with an unpaired marker line (not exactly none, or one BEGIN followed by one END, by the line rule of the regex of `update_managed_config`) stops the Linux deployment and the Windows install before anything is written; `update_managed_config` in `port.rs` is unchanged (recorded cases).
- `--output-dir` equal to the source folder (real folder when both exist, else the resolved name, case-insensitive on Windows) is refused before rendering. `rust/release` renders into a fresh temporary folder, so it cannot meet this case.
- `--font`: the FreeType errors of `pilkit` are mapped to Pillow's wording by a table generated from `freetype-rs` and `fterrdef.h`; for a file shorter than any header the two FreeType versions disagree by content and the rule is an approximation (see `app/README.md`).
Consequences: new user-visible sentences are listed in `app/README.md`, "User-visible strings added in the Rust program".

## ADR-037: Hidden `--_preview PNG` and `--_preview-width N` (Theme Studio's preview, 2026-12-09)
Status: accepted
Context: Theme Studio draws its preview with the Python `render_preview` (0.6-6 s per image, pixel loops in pure Python). `render::render_preview` is its pixel-exact port (`render/src/preview.rs`, eight cases in `render/tests/functions.rs`, compared with images the Python returned).
Decision: two hidden options, registered like `--_apply-plan` and `--_log` (not in `--help`, not in the usage line): `--_preview PNG` writes the preview of the theme (`--theme`, else `"theme"` of the configuration, with the precedence of the builds; `--config`/`--source-dir` as for a build) and exits 0 without printing; `--_preview-width N` (default 1280, 160 to 7680) sets its width. The branch in `flow.rs` comes right after `--remove-native`, `--remove-refind` and `--list-themes` and before `ensure_graphics` and `resolve_build_settings`, so it never probes the screen, the hardware or the boot entries: the HUD shows `Your CPU` / `32 GB` / `Your GPU` / `2 TB`, the resolution comes from `layout.resolution`. Errors (unknown theme, bad configuration, bad width, unwritable file) print `ghoul-cyber: <message>` on stderr and exit 1 (the visible options exit 2).
Consequences: no recorded case changes. An argument that starts with `--_p` is now ambiguous between the two options (argparse's "could match"); none of the 395 `app-cases` has one, so `rust/app-cases` is not re-recorded. The PNG is not a recorded expectation (it depends on the machine's fonts); `render/tests/functions.rs` and `app/src/units/builder/tests.rs` (`hidden_preview_*`) are its proof. The Python program has neither option: ADR-033 applies.
