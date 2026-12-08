# Obligations review (a proposal: nothing here is decided)

Written by the porting agent on 2026-12-08 from `rust-anything obligations . --evidence --json`, the recorded cases in `rust/app-cases` and the Rust tests of `rust/{app,deploy,render,pilkit,builder-rs,release}`.
Tests added for this review in `rust/app` (the only crate besides `rust/release` edited): `pyjson.rs` (nesting limit, `$` keys, lone surrogates) and `units/builder/tests.rs` (`GHOUL_LANG`, `SUDO_ASKPASS`).
The owner decides each item: `obligations waive`, `obligations attest` and `rust/obligations-bindings.toml` were not touched, no case was bound, nothing was waived or attested.

## 0. State

Blockers of `rust-anything obligations . --check`: **451** now, 451 before (446 without a case: export 259, flag 34, env 9, error-path 144; plus 5 families not attested). Recording cases did not lower the count: see sections 1 and 3.

| Family | Total | Case-covered before | Open before | Case-covered now | Open now |
| --- | ---: | ---: | ---: | ---: | ---: |
| export | 286 | 27 | 259 | 27 | 259 |
| flag | 34 | 0 | 34 | 0 | 34 |
| env | 9 | 0 | 9 | 0 | 9 |
| error-path | 148 | 4 | 144 | 4 | 144 |

Cases: 319 before (19 inputs + 300 traps), 395 now (95 inputs + 300 traps; the trap set stays at the tool's cap of 300, chosen from the new inputs too).

## 1. Why `flag:...#--check-config` counts as uncovered

The tool links a CLI case to a flag only when it can tell what each argument means, and it cannot: `build_and_deploy_theme.py` reads `sys.argv` directly (lines 7103, 7108 and 7254: `if not sys.argv ...`, `[sys.executable, *sys.argv]` in the Pillow re-run, `sys.argv[1:]` in `main`), so the ledger marks the flag and command families `partial`/`unknown` and gives every flag the note "a flag declaration is not read (`build_and_deploy_theme.py:7103`: sys.argv is read directly): what an argument means on this command line is not known: bind a case".
Two more rules of the same reader, which the cases are written to respect: a case counts only when it exits with 0 and has no help spelling (so usage errors and `--help` never count, and `--version` of make_release is unreadable), and it takes the word after an option as that option's value, because `detail` (the arity) of every flag is empty in the ledger: a flag written right after another flag is swallowed as that flag's value and is not linked. `--check-config --no-config` links only `--check-config`; `--resolution 1920x1080 --no-config --check-config` links `--resolution` and `--no-config`. The `link-*` cases put every flag after a value for that reason.

What I verified: in a scratch copy (`a scratch folder`, the repository itself is untouched) I replaced the three `sys.argv` reads with `getattr(sys, "argv")` and put the recorded cases next to it; the ledger then reports `command: none-found`, `flag: enumerated`, and **21 of the 34 flags are matched by exit-0 recorded cases** (all 21 of the 28 flags of `build_and_deploy_theme.py` that can run safely). The 13 that stay open are the 7 machine-changing flags of section (b1) and the 6 flags of `tools/make_release.py`, which no case of this tree can pass. Replacing only lines 7103 and 7108 is not enough: `main`'s `sys.argv[1:]` (line 7254) is flagged too. The 9 `env` obligations do not move either way, see (b4).
The intended fixes are therefore the owner's: (1) bind the cases listed in (c1) below to the flag ids (`obligations-bindings.toml`, one `[[bind]]` per flag), or (2) change the original so that it does not read `sys.argv` directly (for example pass `argv` through the `main` parameter, read `sys.argv` in the `__main__` block only, and give `_rerun_after_pillow_upgrade` an `argv` parameter), then run `obligations . --check` again. I did not edit the original, and I did not bind or attest.

## 2. What the new cases cover (and what they only touch)

New inputs (`rust/app-inputs.jsonl`, 19 old lines kept verbatim + 76 new lines; every one runs the original in `--check-config`, `--list-themes`, usage-error mode, or `--build-only` with a failure before any image is made; 0 cases passed `--install`, `--remove-refind`, `--install-refind` or a `--_` flag; checked on the recorded argv of all 395 cases):

- resolution forms and limits (`res-*`): 8 cases
- configuration files (`cfg-*`: every option kind valid and invalid, JSON syntax errors, BOM, nesting limits 2997/2998, NaN/Infinity, big ints, unicode and surrogates, `$`-keys, theme key rules, directory as config): 41 cases
- flags accepted in `--check-config` mode (`check-*`): 17 cases
- `--build-only` failures before any image (`build-*`): 7 cases
- usage errors, abbreviations, `--help` and the rest: 22 cases
- environment: `build-no-font-windir` (WINDIR), `build-no-font-systemroot` (WINDIR empty, SystemRoot): the font search of the original reads them.

Port bugs these cases exposed (3), fixed in `rust/app/src/units/builder/pyjson.rs` and `paths.rs` (see the report and `rust/app/README.md`): configuration JSON nested deeper than 50 levels (Python accepts up to 2997 levels and then says "is nested too deeply"), keys starting with `$` and lone `\ud800` surrogates in strings (both answered "invalid JSON" where Python validates or ignores them).

What a case "covers" here: the tool counts an obligation as covered when its listing says so, not what the case proves. `--cpu --ram --gpu --nvme --uefi-version --secure-boot --dry-run --non-interactive --source-dir --output-dir --refind-dir --refind-zip --font --build-only` are accepted in `--check-config` mode (exit 0) but only a build reads them; their behaviour is proven by `rust/build-cases` (7 real-build cases, a separate tree the ledger does not read) and `rust/render/tests/reference.rs` (pixels).

## 3. Proposed decisions

### (a) Exports that are not CLI behaviour: propose to waive

Reason: the ledger lists every public name of the Python module. These are data and types, not something a user can run; their Rust counterparts exist and are used by the cases that do run (theme.conf text, option checks, builds).

**a1. Module constants (85)**: values the Rust code carries as `const` or tables (`rust/builder-rs`, `rust/render/src/types.rs`, `rust/deploy`); no behaviour of their own.

`AI_ICON_DIR`, `ARCH_EFI_FALLBACK`, `ARCH_PACKAGE_API`, `ARCH_PACKAGE_URL`, `ASSET_STEMS`, `BADGE_ICON_NAMES`, `BADGE_ICON_SIZE`, `BCD_GUID`, `BIG_ICON_SIZE`, `BITLOCKER_PAUSE_REBOOTS`, `BLUETOOTH_MODES`, `BLUETOOTH_SAFE_TIMEOUT`, `BOOT_LINE`, `CARD_DIM`, `CARD_LABELS`, `CARD_RED`, `CARD_STEMS`, `CARD_WHITE`, `CJK_FONT_CANDIDATES`, `DEFAULT_ACCENT`, `DEFAULT_CONFIG_NAME`, `EFI_GLOBAL`, `ENTRY_CARDS`, `ESP_GPT_TYPE`, `EXTRA_TOOLS`, `EXTRA_TOOL_ROOTS`, `FONT_CANDIDATES`, `FWBOOTMGR_GUID`, `GHOUL_HUD`, `HARDWARE_LINES`, `IMAGE_SIZES`, `IMAGE_SUFFIXES`, `LINUX_PACKAGE_MANAGERS`, `MANAGED_BEGIN`, `MANAGED_END`, `MANAGED_INCLUDE`, `MAX_CONFIG_BYTES`, `MIN_PILLOW`, `MIN_PYTHON`, `NAV_ENTER`, `NAV_LEFT`, `NAV_RIGHT`, `NUMBERED_CARDS`, `OPTIONAL_ASSET_STEMS`, `OPTION_BY_KEY`, `OPTION_SPECS`, `OS_ICON_NAMES`, `OWNED_RELATIVE_PATHS`, `PACMAN_PACKAGES`, `PILLOW_LOADED_OLD`, `PILLOW_RERUN_ENV`, `PIL_IMPORT_ERROR`, `PREFERRED_FONT`, `PREVIEW_ALWAYS_TOOLS`, `PREVIEW_TOOL_ART`, `PREVIEW_TOOL_ICONS`, `REFIND_DOWNLOAD`, `REFIND_HIDEUI`, `REFIND_MARKER`, `REFIND_SCANFOR`, `REFIND_TOOLS`, `REFIND_VERSION`, `REFIND_ZIP_MAX_BYTES`, `REFIND_ZIP_SHA256`, `REFIND_ZIP_URLS`, `RESAMPLE_BICUBIC`, `RESAMPLE_BILINEAR`, `RESAMPLE_BOX`, `RESAMPLE_LANCZOS`, `SELECTION_BIG_SIZE`, `SELECTION_SCALE`, `SELECTION_SMALL_SIZE`, `SKINS_DIR`, `SKIN_ART_SCALE`, `SMALL_ICON_SIZE`, `THEME_NAME`, `TILE_XSPACING`, `TOOL_CARD_FILL`, `TOOL_FRAME`, `TOOL_FRAME_COLOR`, `TOOL_ICON_NAMES`, `WINDOWS_BITLOCKER_PAUSE`, `WINDOWS_CIM_SCRIPT`, `WINDOWS_ESP_SCRIPT`, `WINDOWS_INPUT_SCRIPT`

**a2. Dataclass types (12 classes, 66 fields)**: the Rust structs of `rust/deploy`, `rust/render/src/types.rs` and `rust/builder-rs` replace them; their fields are exercised by the builds and unit tests, not by a CLI argument.

Classes: `BootEntry`, `BootTarget`, `CardNumber`, `DeploymentPlan`, `HardwareInfo`, `HardwareOverrides`, `InputDevices`, `OptionSpec`, `PackageManager`, `Resolution`, `Skin`, `ThemeBuild`

Fields: `BootEntry.bootnum`, `BootEntry.device`, `BootEntry.fs_label`, `BootEntry.label`, `BootEntry.loader_path`, `BootEntry.mount_points`, `BootEntry.part_label`, `BootEntry.partuuid`, `BootEntry.size`, `BootTarget.device`, `BootTarget.loader_path`, `BootTarget.mount_point`, `BootTarget.partuuid`, `BootTarget.role`, `BootTarget.source_icon`, `CardNumber.background`, `CardNumber.box`, `CardNumber.colour`, `CardNumber.glow`, `CardNumber.ink`, `CardNumber.stroke`, `DeploymentPlan.invoking_gid`, `DeploymentPlan.invoking_uid`, `DeploymentPlan.refind_dir`, `DeploymentPlan.targets`, `DeploymentPlan.theme_source`, `DeploymentPlan.tools`, `HardwareInfo.cpu`, `HardwareInfo.gpu`, `HardwareInfo.nvme`, `HardwareInfo.ram`, `HardwareInfo.secure_boot`, `HardwareInfo.uefi_version`, `HardwareOverrides.cpu`, `HardwareOverrides.gpu`, `HardwareOverrides.nvme`, `HardwareOverrides.ram`, `HardwareOverrides.secure_boot`, `HardwareOverrides.uefi_version`, `InputDevices.bluetooth`, `InputDevices.wired_keyboard`, `OptionSpec.choices`, `OptionSpec.default`, `OptionSpec.group`, `OptionSpec.help`, `OptionSpec.key`, `OptionSpec.kind`, `OptionSpec.label`, `OptionSpec.max_len`, `OptionSpec.maximum`, `OptionSpec.minimum`, `PackageManager.install`, `PackageManager.names`, `PackageManager.refresh`, `Resolution.height`, `Resolution.width`, `Skin.accent`, `Skin.art`, `Skin.art_brightness`, `Skin.kanji`, `Skin.name`, `Skin.tagline`, `Skin.title`, `ThemeBuild.files`, `ThemeBuild.output_dir`, `ThemeBuild.resolution`

**a2b. Pillow module names (7)**: `Image`, `ImageDraw`, ... are the original's `from PIL import ...` names, which `rust/pilkit` replaces; no behaviour of their own.

`Image`, `ImageChops`, `ImageDraw`, `ImageEnhance`, `ImageFilter`, `ImageFont`, `ImageOps`

**a3. Exception types (3)**: `ThemeError` and friends are the error values of the Rust crates (`render::ThemeError`, `deploy` errors); the messages are what the cases and tests compare.

`PillowRerun`, `RefindUnreadableError`, `ThemeError`

### (b) Machine-changing paths that cannot be recorded here, with the Rust test that covers each

Reason: they change an EFI System Partition, ask for sudo/UAC, pause BitLocker, mount volumes or download files. Nothing of this was run. The tests below use fakes of `System`, `Runner` and `Downloader` (rust/deploy `testkit.rs`, rust/app `units/builder/tests.rs`); a test is named only when its body calls the function or contains the message text, which is a name match and not a review of what the test asserts.

**b1. Flags that start those paths (7)**

- `flag:build_and_deploy_theme.py#--install` — `app/src/units/builder/argparse.rs::follows_argparse`, `app/src/units/builder/tests.rs::build_only_builds_and_never_deploys`, `app/src/units/builder/tests.rs::windows_installs_only_with_install`
- `flag:build_and_deploy_theme.py#--install-refind` — `deploy/src/tests/linux.rs::declined_or_non_interactive_does_nothing`
- `flag:build_and_deploy_theme.py#--remove-refind` — `app/src/units/builder/tests.rs::remove_refind_is_for_windows`
- `flag:build_and_deploy_theme.py#--_apply-plan` — `app/src/units/builder/tests.rs::apply_plan_child_reads_the_plan_and_reports_os_errors`, `deploy/src/tests/deploy.rs::existing_refind_is_found_after_sudo_v`
- `flag:build_and_deploy_theme.py#--_log` — `app/src/units/builder/tests.rs::windows_installs_only_with_install`, `app/src/units/builder/tests.rs::child_modes_log_to_the_log_file_and_map_errors`, `deploy/src/tests/misc.rs::elevation_script_survives_typographic_apostrophes`
- `flag:build_and_deploy_theme.py#--_windows-install` — `app/src/units/builder/tests.rs::windows_installs_only_with_install`, `app/src/units/builder/tests.rs::child_modes_log_to_the_log_file_and_map_errors`, `deploy/src/tests/misc.rs::refind_dir_is_passed_to_the_elevated_child`
- `flag:build_and_deploy_theme.py#--_windows-remove` — `app/src/units/builder/tests.rs::remove_refind_is_for_windows`, `app/src/units/builder/tests.rs::child_modes_log_to_the_log_file_and_map_errors`, `deploy/src/tests/misc.rs::log_name_is_created_by_the_parent_and_not_predictable`

**b2. Functions of the original that touch the machine or take images (74)**

- `apply_card_number` — Rust: `render/src/numbers.rs::apply_card_number`; tests: no test
- `apply_deployment` — Rust: `deploy/src/linux.rs::apply_deployment`; tests: `deploy/src/tests/linux.rs::a_volume_that_is_not_mounted_is_mounted_and_unmounted_again`
- `assign_boot_roles` — Rust: `deploy/src/refind.rs::assign_boot_roles`; tests: `deploy/src/tests/refind.rs::the_cachyos_kernel_is_found_when_no_entry_names_it`
- `bootstrap_linux_dependencies` — Rust: `deploy/src/linux.rs::bootstrap_linux_dependencies`; tests: `deploy/src/tests/linux.rs::never_runs_sy_with_packages`, `deploy/src/tests/linux.rs::pacman_never_refreshes_databases_for_a_single_package`, `deploy/src/tests/linux.rs::apt_refreshes_lists_and_keeps_debconf_quiet`
- `build_theme` — Rust: no Rust function of this name; tests: no test
- `card_number_for` — Rust: `render/src/numbers.rs::card_number_for`; tests: no test
- `card_numbers` — Rust: `render/src/numbers.rs::card_numbers`; tests: no test
- `collect_linux_files` — Rust: `deploy/src/detect.rs::collect_linux_files`; tests: `deploy/src/tests/detect.rs::linux_files_read_proc_and_the_first_secure_boot_variable`
- `collect_linux_outputs` — Rust: `deploy/src/detect.rs::collect_linux_outputs`; tests: `deploy/src/tests/detect.rs::linux_commands_are_collected_and_dmidecode_retries_with_sudo`
- `configure_geometry` — Rust: no Rust function of this name; tests: no test
- `copy_owned_theme` — Rust: `deploy/src/files.rs::copy_owned_theme`; tests: no test
- `create_parser` — Rust: no Rust function of this name; tests: no test
- `crop_square` — Rust: `render/src/assets.rs::crop_square`; tests: no test
- `deployment_plan_from_json` — Rust: `deploy/src/plan.rs::deployment_plan_from_json`; tests: `deploy/src/tests/misc.rs::deployment_plan_json_round_trip`, `deploy/src/tests/misc.rs::extra_tools_in_the_privileged_plan_are_checked`, `deploy/src/tests/misc.rs::a_damaged_plan_is_a_theme_error`
- `detect_card_number` — Rust: `render/src/numbers.rs::detect_card_number`; tests: no test
- `detect_hardware` — Rust: `deploy/src/detect.rs::detect_hardware`; tests: no test
- `detect_input_devices` — Rust: `deploy/src/detect.rs::detect_input_devices`; tests: `deploy/src/tests/detect.rs::windows_listing_is_parsed`, `deploy/src/tests/detect.rs::failed_powershell_leaves_the_menu_alone`, `deploy/src/tests/detect.rs::linux_reads_proc_and_survives_errors`
- `detect_screen_resolution` — Rust: `deploy/src/detect.rs::detect_screen_resolution`; tests: `deploy/src/tests/detect.rs::a_small_detected_screen_is_not_thrown_away`, `deploy/src/tests/detect.rs::windows_goes_through_the_win32_probe`, `deploy/src/tests/detect.rs::unknown_system_and_failed_probe_are_none`
- `detect_systems` — Rust: `render/src/numbers.rs::detect_systems`; tests: no test
- `discover_assets` — Rust: `render/src/assets.rs::discover_assets`; tests: `render/tests/errors.rs::messages_match_python`
- `elevation_script` — Rust: `deploy/src/windows.rs::elevation_script`; tests: `deploy/src/tests/misc.rs::elevation_script_survives_typographic_apostrophes`, `deploy/src/tests/misc.rs::command_line_survives_spaces_and_apostrophes`
- `ensure_refind_boot_entry` — Rust: `deploy/src/windows.rs::ensure_refind_boot_entry`; tests: `deploy/src/tests/windows.rs::fresh_install_does_not_read_secure_boot_again`, `deploy/src/tests/windows.rs::rerun_only_puts_refind_first_again`, `deploy/src/tests/windows.rs::damaged_marker_is_reported_and_changes_nothing`
- `ensure_volume_mounted` — Rust: `deploy/src/linux.rs::ensure_volume_mounted`; tests: `deploy/src/tests/linux.rs::ensure_volume_mounted_refuses_unsafe_devices_and_other_systems`
- `entry_on_other_partition` — Rust: `deploy/src/windows.rs::entry_on_other_partition`; tests: no test
- `fetch_refind_zip` — Rust: `deploy/src/windows.rs::fetch_refind_zip`; tests: `deploy/src/tests/windows.rs::rejects_a_zip_that_is_not_the_official_release`, `deploy/src/tests/windows.rs::http_protocol_errors_end_as_theme_error`
- `find_cachyos_kernel` — Rust: `deploy/src/refind.rs::find_cachyos_kernel`; tests: `deploy/src/tests/refind.rs::the_cachyos_kernel_is_found_when_no_entry_names_it`, `deploy/src/tests/refind.rs::a_kernel_link_leaving_the_boot_tree_is_ignored_and_sudo_lists_it`
- `find_cjk_font` — Rust: `render/src/fonts.rs::find_cjk_font`; tests: no test
- `find_font` — Rust: `render/src/fonts.rs::find_font`; tests: `render/tests/errors.rs::messages_match_python`
- `find_refind_dir` — Rust: `deploy/src/refind.rs::find_refind_dir`; tests: `deploy/src/tests/deploy.rs::explicit_directory_on_a_root_only_esp_is_conclusively_absent`, `deploy/src/tests/refind.rs::refind_candidate_requires_config_and_binary`, `deploy/src/tests/refind.rs::explicit_invalid_refind_path_does_not_fall_through`
- `install_packages` — Rust: `deploy/src/linux.rs::install_packages`; tests: no test
- `install_refind` — Rust: `deploy/src/linux.rs::install_refind`; tests: `deploy/src/tests/linux.rs::refuses_with_secure_boot_on`, `deploy/src/tests/linux.rs::declined_or_non_interactive_does_nothing`, `deploy/src/tests/linux.rs::installs_package_then_runs_refind_install`
- `install_refind_windows` — Rust: `deploy/src/windows.rs::install_refind_windows`; tests: no test
- `install_theme_windows` — Rust: `deploy/src/windows.rs::install_theme_windows`; tests: no test
- `is_monospace_font_available` — Rust: `render/src/fonts.rs::is_monospace_font_available`; tests: no test
- `is_uefi_boot` — Rust: no Rust function of this name; tests: no test
- `linux_package_manager` — Rust: `deploy/src/linux.rs::linux_package_manager`; tests: no test
- `list_skins` — Rust: no Rust function of this name; tests: no test
- `list_windows_esps` — Rust: `deploy/src/windows.rs::list_windows_esps`; tests: `deploy/src/tests/misc.rs::system_output_parsers_fail_cleanly`, `deploy/src/tests/windows.rs::esp_list_keeps_the_order_of_the_system_esp_first_script`, `deploy/src/tests/windows.rs::lists_esp_partitions`
- `load_ai_icon` — Rust: `render/src/assets.rs::load_ai_icon`; tests: no test
- `load_options` — Rust: `app/src/units/builder/flow.rs::load_options`; tests: no test
- `load_skin` — Rust: no Rust function of this name; tests: `render/tests/errors.rs::messages_match_python`
- `main` — Rust: `app/src/main.rs::main`, `release/src/main.rs::main`; tests: no test
- `meaningful_bbox` — Rust: `render/src/assets.rs::meaningful_bbox`; tests: no test
- `missing_linux_dependencies` — Rust: `deploy/src/linux.rs::missing_linux_dependencies`; tests: `deploy/src/tests/linux.rs::findmnt_is_not_required`, `deploy/src/tests/linux.rs::missing_dependencies_map_to_cachyos_packages`
- `mounted_windows_esps` — Rust: no Rust function of this name; tests: no test
- `open_rgba` — Rust: `pilkit/src/codec.rs::open_rgba`, `render/src/assets.rs::open_rgba`; tests: `pilkit/tests/golden_codec.rs::png_decode_exact`, `pilkit/tests/golden_codec.rs::real_pngs_exact`, `pilkit/tests/golden_codec.rs::jpeg_synthetic_exact`
- `pause_bitlocker` — Rust: `deploy/src/windows.rs::pause_bitlocker`; tests: `deploy/src/tests/windows.rs::a_paused_bitlocker_is_announced_and_the_script_carries_the_restart_count`
- `plan_extra_tools` — Rust: `deploy/src/linux.rs::plan_extra_tools`; tests: `deploy/src/tests/linux.rs::memtest_found_after_installing_the_arch_package`, `deploy/src/tests/linux.rs::extra_tools_are_installed_from_packages_and_optional`, `deploy/src/tests/linux.rs::extra_tools_skip_a_package_that_is_only_provided`
- `publish_owned_theme` — Rust: `deploy/src/files.rs::publish_owned_theme`; tests: `deploy/src/tests/misc.rs::publishing_copies_only_owned_files_and_refuses_a_missing_one`
- `read_json_file` — Rust: `app/src/units/builder/paths.rs::read_json_file`; tests: no test
- `recolor_accent` — Rust: `render/src/assets.rs::recolor_accent`; tests: no test
- `refind_files_from_zip` — Rust: `deploy/src/windows.rs::refind_files_from_zip`; tests: `deploy/src/tests/windows.rs::takes_only_the_needed_files_from_the_zip`, `deploy/src/tests/windows.rs::a_damaged_archive_is_a_theme_error`
- `remove_refind_windows` — Rust: `deploy/src/windows.rs::remove_refind_windows`; tests: `deploy/src/tests/windows.rs::remove_deletes_only_what_it_installed`, `deploy/src/tests/windows.rs::remove_dry_run_changes_nothing_and_a_first_entry_pauses_bitlocker`
- `render_background` — Rust: `render/src/background.rs::render_background`; tests: no test
- `render_cyber_card` — Rust: `render/src/icons.rs::render_cyber_card`; tests: no test
- `render_cyber_icon` — Rust: `render/src/icons.rs::render_cyber_icon`; tests: no test
- `render_cyber_selection_frame` — Rust: `render/src/icons.rs::render_cyber_selection_frame`; tests: no test
- `render_preview` — Rust: no Rust function of this name; tests: no test
- `render_reboot_icon` — Rust: `render/src/icons.rs::render_reboot_icon`; tests: no test
- `resize_asset` — Rust: `render/src/assets.rs::resize_asset`; tests: no test
- `resolve_build_settings` — Rust: `app/src/units/builder/flow.rs::resolve_build_settings`; tests: no test
- `run_command` — Rust: no Rust function of this name; tests: no test
- `run_linux_deploy` — Rust: `deploy/src/linux.rs::run_linux_deploy`; tests: no test
- `run_windows_install` — Rust: `deploy/src/windows.rs::run_windows_install`; tests: `deploy/src/tests/misc.rs::refind_dir_is_passed_to_the_elevated_child`, `deploy/src/tests/misc.rs::admin_path_forwards_refind_dir`, `deploy/src/tests/misc.rs::administrator_running_directly_validates_pixels_but_the_elevated_child_checks_hashes`
- `run_windows_remove` — Rust: `deploy/src/windows.rs::run_windows_remove`; tests: `deploy/src/tests/windows.rs::run_windows_remove_needs_windows`
- `save_options` — Rust: no Rust function of this name; tests: no test
- `secure_boot_enabled` — Rust: `deploy/src/linux.rs::secure_boot_enabled`; tests: `deploy/src/tests/linux.rs::unreadable_efivars_fall_back_to_mokutil`, `deploy/src/tests/linux.rs::efivar_wins_over_mokutil`
- `sha256_file` — Rust: `deploy/src/util.rs::sha256_file`; tests: no test
- `tool_card` — Rust: `render/src/assets.rs::tool_card`; tests: no test
- `validate_theme` — Rust: `deploy/src/files.rs::validate_theme`; tests: `deploy/src/tests/misc.rs::a_state_for_another_resolution_or_format_is_incompatible`
- `windows_efi_arch` — Rust: `deploy/src/windows.rs::windows_efi_arch`; tests: `deploy/src/tests/windows.rs::native_machine_beats_the_emulated_environment`, `deploy/src/tests/windows.rs::unknown_or_failed_lookup_falls_back_to_the_environment`, `deploy/src/tests/windows.rs::arch_follows_the_os_not_the_python_build`
- `windows_firmware_is_uefi` — Rust: `app/src/units/builder/machine.rs::windows_firmware_is_uefi`, `deploy/src/sys.rs::windows_firmware_is_uefi`; tests: no test
- `windows_native_machine` — Rust: no Rust function of this name; tests: no test
- `windows_secure_boot_enabled` — Rust: `deploy/src/detect.rs::windows_secure_boot_enabled`; tests: `deploy/src/tests/detect.rs::secure_boot_falls_back_to_the_firmware`

**b2b. Methods of `FileTransaction`, the all-or-nothing file copy of a deployment (4)**

- `FileTransaction.commit` — Rust: `deploy/src/files.rs` `FileTransaction`; tests: `deploy/src/tests/*` (the transaction is driven by the deployment tests on temp folders; no test is named after the method)
- `FileTransaction.copy_file` — Rust: `deploy/src/files.rs` `FileTransaction`; tests: `deploy/src/tests/*` (the transaction is driven by the deployment tests on temp folders; no test is named after the method)
- `FileTransaction.rollback` — Rust: `deploy/src/files.rs` `FileTransaction`; tests: `deploy/src/tests/*` (the transaction is driven by the deployment tests on temp folders; no test is named after the method)
- `FileTransaction.write_bytes` — Rust: `deploy/src/files.rs` `FileTransaction`; tests: `deploy/src/tests/*` (the transaction is driven by the deployment tests on temp folders; no test is named after the method)

**b3. Error paths in deployment, install, elevation and download code (130)**: no recorded case can reach them. `test` is the Rust test that contains the message text, `Rust` where the message is produced. "No Rust site found" is a text match on the message: the Pillow, Python-version and re-run messages (`_ensure_graphics_dependencies`, `_require_pillow`, `_rerun_after_pillow_upgrade`, `PillowRerun`) have no counterpart by design (no Python, no Pillow: `rust/app/README.md`, Differences), and a message the Rust text words differently is also reported so.

- `(module):raise SystemExit(main())` — no test; no Rust site found by message text
- `FileTransaction._capture:raise ThemeError(f"deployment target is not a file: {target}` — test `deploy/src/tests/linux.rs::a_failing_step_rolls_every_file_back`; Rust `builder-rs/src/port.rs:3564`
- `FileTransaction.copy_file:raise ThemeError(f"deployment source is not a file: {source}` — no test; Rust `builder-rs/src/port.rs:3591`
- `FileTransaction.rollback:raise ThemeError("rollback was incomplete: " + "; ".join(err` — no test; Rust `builder-rs/src/port.rs:3631`
- `_bcdedit:raise ThemeError(f"bcdedit {' '.join(args)} failed: {detail ` — no test; no Rust site found by message text
- `_bcdedit:raise ThemeError(f"cannot run bcdedit: {exc}") from exc` — no test; Rust `deploy/src/windows.rs:200`
- `_check_extra_tool:raise ThemeError( f"extra tool must be an .efi file from a s` — no test; Rust `deploy/src/linux.rs:453`
- `_check_extra_tool:raise ThemeError(f"unsafe extra tool in plan: {source!r} -> ` — no test; Rust `deploy/src/linux.rs:453`
- `_choose_dev_interactively:raise ThemeError("interactive DEV selection needs a terminal` — test `deploy/src/tests/refind.rs::choosing_dev_interactively_prints_the_menu_and_accepts_a_valid_number`; Rust `deploy/src/refind.rs:308`
- `_draw_card_glyph:raise ThemeError(f"unknown card glyph: {glyph}")` — no test; Rust `render/src/icons.rs:244`
- `_efi_host_path:raise ThemeError(f"EFI path escapes mounted volume: {efi_pat` — no test; Rust `deploy/src/linux.rs:359`
- `_efi_host_path:raise ThemeError(f"unsafe EFI volume path: {efi_path!r}")` — test `deploy/src/tests/linux.rs::efi_paths_never_leave_the_volume`; Rust `deploy/src/linux.rs:359`
- `_ensure_graphics_dependencies:raise ThemeError( "ttf-dejavu was installed but no usable mo` — no test; Rust `app/src/units/builder/flow.rs:347`
- `_ensure_graphics_dependencies:raise ThemeError( f"Pillow is missing or too old ({PIL_IMPOR` — no test; no Rust site found by message text
- `_ensure_graphics_dependencies:raise ThemeError( f"Pillow is still unusable after the autom` — no test; no Rust site found by message text
- `_ensure_graphics_dependencies:raise ThemeError( f"dry run: Pillow is missing or too old ({` — no test; no Rust site found by message text
- `_extract_from_arch:raise ThemeError( f"cannot look up {package} in the Arch rep` — test `deploy/src/tests/linux.rs::extra_tools_skip_a_package_that_is_only_provided`, `deploy/src/tests/linux.rs::arch_fallback_refuses_a_strange_file_name_and_reports_a_failed_lookup`; Rust `deploy/src/linux.rs:523`
- `_extract_from_arch:raise ThemeError(f"cannot download {filename}: {exc}") from ` — test `deploy/src/tests/windows.rs::http_protocol_errors_end_as_theme_error`; Rust `deploy/src/linux.rs:523`
- `_extract_from_arch:raise ThemeError(f"unexpected Arch package file name: {filen` — no test; no Rust site found by message text
- `_load_theme_state:raise ThemeError(f"invalid theme state: {exc}") from exc` — test `app/src/units/builder/tests.rs::child_modes_log_to_the_log_file_and_map_errors`, `deploy/src/tests/misc.rs::a_state_for_another_resolution_or_format_is_incompatible`; Rust `deploy/src/files.rs:220`
- `_open_child_log:raise OSError(f"{path} is a link, refusing to write through ` — no test; Rust `deploy/src/windows.rs:1096`
- `_refind_marker_loader:raise ThemeError( f"unexpected loader in {refind_dir / REFIN` — no test; no Rust site found by message text
- `_refind_marker_loader:raise ThemeError(f"damaged {refind_dir / REFIND_MARKER}: {ex` — no test; no Rust site found by message text
- `_require_pillow:raise ThemeError( f'Pillow is required; install it with: "{s` — no test; no Rust site found by message text
- `_rerun_after_pillow_upgrade:raise PillowRerun(done.returncode)` — no test; no Rust site found by message text
- `_rerun_after_pillow_upgrade:raise ThemeError( f"Pillow was upgraded, but this command co` — no test; no Rust site found by message text
- `_rerun_after_pillow_upgrade:raise ThemeError("Pillow was upgraded; run this command agai` — no test; no Rust site found by message text
- `_run_elevated:raise ThemeError( "administrator rights were not granted (th` — no test; Rust `deploy/src/windows.rs:963`
- `_run_elevated:raise ThemeError( f"the installer stopped with an error (cod` — no test; Rust `deploy/src/windows.rs:963`
- `_run_required:raise ThemeError(f"cannot run {command[0]}: {exc}") from exc` — no test; no Rust site found by message text
- `_run_required:raise ThemeError(f"{command[0]} failed with exit {result.ret` — no test; no Rust site found by message text
- `_safe_child:raise ThemeError(f"path escapes managed root: {relative}") f` — test `deploy/src/tests/misc.rs::publishing_copies_only_owned_files_and_refuses_a_missing_one`; Rust `deploy/src/util.rs:270`
- `_validate_explicit_font:raise ThemeError(f"--font {font}: no such file")` — test `app/src/units/builder/tests.rs::explicit_font_is_validated_before_anything_else_is_printed`, `render/tests/errors.rs::messages_match_python`; Rust `app/src/units/builder/flow.rs:322`
- `_validate_source_icon:raise ThemeError(f"source icon does not exist: {resolved}")` — test `deploy/src/tests/misc.rs::a_validated_plan_checks_roles_devices_icons_and_the_theme`; Rust `deploy/src/linux.rs:389`
- `_validate_source_icon:raise ThemeError(f"source icon escapes theme icons: {source_` — no test; no Rust site found by message text
- `apply_deployment:raise ThemeError( f"deployment failed during {stage}: {exc};` — test `deploy/src/tests/linux.rs::a_missing_loader_stops_before_anything_is_written`, `deploy/src/tests/linux.rs::a_failing_step_rolls_every_file_back`; Rust `deploy/src/linux.rs:849`
- `apply_deployment:raise ThemeError( f"loader for {target.role} does not exist:` — test `deploy/src/tests/linux.rs::a_missing_loader_stops_before_anything_is_written`, `deploy/src/tests/misc.rs::a_validated_plan_checks_roles_devices_icons_and_the_theme`; Rust `deploy/src/linux.rs:389`
- `apply_deployment:raise ThemeError("deployment contains an unknown boot role")` — test `deploy/src/tests/linux.rs::an_unknown_role_is_refused`; Rust `deploy/src/linux.rs:849`
- `apply_deployment:raise ThemeError(f"deployment failed during {stage}: {exc}")` — test `deploy/src/tests/linux.rs::a_missing_loader_stops_before_anything_is_written`, `deploy/src/tests/linux.rs::a_failing_step_rolls_every_file_back`; Rust `deploy/src/linux.rs:849`
- `apply_deployment:raise ThemeError(f"deployment failed during {stage}: {exc}")~2` — test `deploy/src/tests/linux.rs::a_missing_loader_stops_before_anything_is_written`, `deploy/src/tests/linux.rs::a_failing_step_rolls_every_file_back`; Rust `deploy/src/linux.rs:849`
- `assign_boot_roles:raise ThemeError( "ambiguous Windows loaders: label an ESP D` — no test; Rust `deploy/src/refind.rs:150`
- `assign_boot_roles:raise ThemeError("invalid DEV selection")` — test `deploy/src/tests/refind.rs::an_invalid_dev_choice_is_refused`; Rust `deploy/src/refind.rs:150`
- `bootstrap_linux_dependencies:raise ThemeError( "missing: " + ", ".join(missing) + "; no s` — no test; no Rust site found by message text
- `bootstrap_linux_dependencies:raise ThemeError(f"{', '.join(unpackaged)} is not packaged f` — no test; Rust `deploy/src/linux.rs:182`
- `call:raise OSError( detail[-1] if detail else f"{name} exited wit` — no test; no Rust site found by message text
- `call:raise OSError(f"cannot run {name}: {exc}") from exc` — no test; no Rust site found by message text
- `copy_owned_theme:raise ThemeError("theme destination escapes the rEFInd direc` — no test; Rust `deploy/src/files.rs:239`
- `deployment_plan_from_json:raise ThemeError("deployment plan contains an invalid PARTUU` — test `deploy/src/tests/misc.rs::a_validated_plan_checks_roles_devices_icons_and_the_theme`; Rust `deploy/src/plan.rs:162`
- `deployment_plan_from_json:raise ThemeError("deployment plan must contain valid boot ro` — test `deploy/src/tests/misc.rs::a_validated_plan_checks_roles_devices_icons_and_the_theme`; Rust `deploy/src/plan.rs:162`
- `deployment_plan_from_json:raise ThemeError(f"cannot validate deployment theme: {exc}")` — test `deploy/src/tests/misc.rs::a_validated_plan_checks_roles_devices_icons_and_the_theme`; Rust `deploy/src/plan.rs:162`
- `deployment_plan_from_json:raise ThemeError(f"invalid privileged deployment plan: {exc}` — test `deploy/src/tests/misc.rs::a_damaged_plan_is_a_theme_error`; Rust `deploy/src/plan.rs:92`
- `deployment_plan_from_json:raise ThemeError(f"unsafe block device in plan: {target.devi` — no test; no Rust site found by message text
- `discover_assets:raise ThemeError(f"source directory does not exist: {source_` — no test; no Rust site found by message text
- `discover_assets:raise ThemeError(f"{stem}: missing PNG/JPG/JPEG asset in {so` — no test; no Rust site found by message text
- `discover_assets:raise ThemeError(f"{stem}: multiple matching assets: {names}` — test `render/tests/errors.rs::messages_match_python`; Rust `render/src/error.rs:43`
- `ensure_refind_boot_entry:raise` — no test; no Rust site found by message text
- `ensure_refind_boot_entry:raise ThemeError( "Secure Boot is ON, so rEFInd (not signed ` — no test; Rust `deploy/src/windows.rs:563`
- `ensure_refind_boot_entry:raise ThemeError( f"bcdedit did not report the new boot entr` — no test; Rust `deploy/src/windows.rs:563`
- `ensure_volume_mounted:raise ThemeError( f"cannot mount {target.device}: {(result.s` — no test; no Rust site found by message text
- `ensure_volume_mounted:raise ThemeError(f"unsafe block device: {target.device!r}")` — test `deploy/src/tests/linux.rs::ensure_volume_mounted_refuses_unsafe_devices_and_other_systems`; Rust `deploy/src/linux.rs:301`
- `ensure_volume_mounted:raise ThemeError(f"volume for {target.role} is not mounted: ` — test `deploy/src/tests/linux.rs::ensure_volume_mounted_refuses_unsafe_devices_and_other_systems`; Rust `deploy/src/linux.rs:301`
- `fetch_refind_zip:raise ThemeError( "cannot download rEFInd - check the intern` — no test; Rust `deploy/src/windows.rs:394`
- `fetch_refind_zip:raise ThemeError( f"{local} is not the official refind-bin-{` — no test; Rust `deploy/src/windows.rs:394`
- `fetch_refind_zip:raise ThemeError(f"cannot read {local}: {exc}") from exc` — no test; no Rust site found by message text
- `find_font:raise ThemeError( "no Unicode monospace TTF/OTF font found; ` — no test; Rust `render/src/error.rs:43`
- `find_font:raise ThemeError( f"--font {explicit}: not a readable TrueTy` — test `render/tests/errors.rs::messages_match_python`; Rust `render/src/error.rs:43`
- `find_font:raise ThemeError(f"--font {explicit}: no such file")` — test `app/src/units/builder/tests.rs::explicit_font_is_validated_before_anything_else_is_printed`, `render/tests/errors.rs::messages_match_python`; Rust `app/src/units/builder/flow.rs:322`
- `find_refind_dir:raise RefindUnreadableError( "rEFInd installation was not fo` — test `deploy/src/tests/refind.rs::plain_missing_directory_stays_a_plain_error`; Rust `deploy/src/linux.rs:1102`
- `find_refind_dir:raise RefindUnreadableError( f"cannot read {resolved} (root-` — no test; no Rust site found by message text
- `find_refind_dir:raise ThemeError( "rEFInd installation was not found; mount ` — test `deploy/src/tests/refind.rs::plain_missing_directory_stays_a_plain_error`; Rust `deploy/src/refind.rs:481`
- `find_refind_dir:raise ThemeError( f"invalid rEFInd directory: {resolved}; ex` — no test; Rust `deploy/src/refind.rs:481`
- `icon_path_for_loader:raise ThemeError(f"loader path is unsafe: {loader_path!r}")` — test `deploy/src/tests/misc.rs::a_validated_plan_checks_roles_devices_icons_and_the_theme`; Rust `builder-rs/src/port.rs:3277`
- `icon_path_for_loader:raise ThemeError(f"loader path is unsafe: {loader_path!r}")~2` — test `deploy/src/tests/misc.rs::a_validated_plan_checks_roles_devices_icons_and_the_theme`; Rust `builder-rs/src/port.rs:3277`
- `install_packages:raise ThemeError( "dependency installation failed " f"(exit ` — no test; Rust `deploy/src/linux.rs:227`
- `install_packages:raise ThemeError( f"pacman could not install {', '.join(pack` — no test; no Rust site found by message text
- `install_packages:raise ThemeError("no supported package manager found")` — no test; Rust `deploy/src/linux.rs:182`
- `install_refind:raise ThemeError( "rEFInd is not installed and Secure Boot i` — no test; Rust `deploy/src/linux.rs:746`
- `install_refind:raise ThemeError( "rEFInd is required. Run again and answer ` — no test; Rust `deploy/src/linux.rs:746`
- `install_refind:raise ThemeError( f"refind-install failed (exit {result.retu` — no test; no Rust site found by message text
- `install_refind:raise ThemeError(f"cannot run refind-install: {exc}") from e` — no test; Rust `deploy/src/linux.rs:746`
- `install_refind_windows:raise` — no test; no Rust site found by message text
- `install_refind_windows:raise ThemeError( "Secure Boot is ON, so rEFInd (not signed ` — no test; Rust `deploy/src/windows.rs:563`
- `install_refind_windows:raise ThemeError( "this PC starts in legacy BIOS mode; rEFIn` — no test; Rust `deploy/src/windows.rs:686`
- `install_refind_windows:raise ThemeError( f"the EFI partition has {free // 1_000_000` — no test; no Rust site found by message text
- `install_refind_windows:raise ThemeError( f"{target} exists but holds no working rEF` — test `deploy/src/tests/windows.rs::never_overwrites_a_folder_it_does_not_own`; Rust `deploy/src/windows.rs:686`
- `install_refind_windows:raise ThemeError("no EFI system partition was found on this ` — test `deploy/src/tests/windows.rs::no_esp_is_an_error_and_a_dry_run_only_describes`; Rust `deploy/src/windows.rs:686`
- `install_theme_windows:raise` — no test; no Rust site found by message text
- `list_windows_esps:raise ThemeError( f"cannot list EFI partitions: {(result.std` — no test; no Rust site found by message text
- `load_skin:raise ThemeError(f"{config_path}: must be a JSON object")` — no test; Rust `render/src/error.rs:43`
- `load_skin:raise ThemeError(f"{name}: missing art.png/art.jpg in {folde` — no test; no Rust site found by message text
- `meaningful_bbox:raise ThemeError("asset has no visible content after alpha c` — no test; Rust `render/src/error.rs:43`
- `mounted_windows_esps:raise ThemeError("changing the EFI partition needs administr` — test `app/src/units/builder/tests.rs::child_modes_log_to_the_log_file_and_map_errors`, `deploy/src/tests/windows.rs::a_failed_esp_listing_and_a_missing_admin_right_are_reported`; Rust `deploy/src/windows.rs:121`
- `mounted_windows_esps:raise ThemeError("no free drive letter to open the EFI parti` — no test; Rust `deploy/src/windows.rs:121`
- `open_rgba:raise ThemeError(f"cannot open image {path}: {exc}") from ex` — no test; Rust `render/src/error.rs:43`
- `parse_efibootmgr:raise ThemeError( "efibootmgr did not expose any GPT file-lo` — no test; Rust `builder-rs/src/port.rs:3082`
- `parse_lsblk:raise ThemeError(f"invalid lsblk JSON: {exc}") from exc` — no test; Rust `builder-rs/src/port.rs:3119`
- `parse_windows_cim:raise ThemeError(f"invalid Windows hardware JSON: {exc}") fr` — no test; Rust `builder-rs/src/port.rs:2422`
- `pause_bitlocker:raise ThemeError( "could not pause BitLocker, so the boot ch` — no test; Rust `deploy/src/windows.rs:263`
- `publish_owned_theme:raise ThemeError(f"staging file is missing: {source}")` — test `deploy/src/tests/misc.rs::publishing_copies_only_owned_files_and_refuses_a_missing_one`; Rust `deploy/src/files.rs:262`
- `read_json_file:raise ThemeError( f"{what} {path} is larger than {MAX_CONFIG` — no test; no Rust site found by message text
- `read_json_file:raise ThemeError(f"cannot read {what} {path}: {exc}") from e` — no test; no Rust site found by message text
- `read_json_file:raise ThemeError(f"{what} not found: {path}") from exc` — no test; no Rust site found by message text
- `read_json_file:raise ThemeError(f"{what} {path} is not UTF-8 text") from ex` — no test; Rust `app/src/units/builder/paths.rs:127`
- `refind_files_from_zip:raise ThemeError(f"the rEFInd archive has no {binary} or ref` — no test; Rust `deploy/src/windows.rs:456`
- `remove_refind_windows:raise ThemeError( "no rEFInd installed by this program was f` — test `deploy/src/tests/windows.rs::remove_deletes_only_what_it_installed`; Rust `deploy/src/windows.rs:809`
- `render_background:raise ThemeError(f"cannot open background {source}: {exc}") ` — no test; Rust `render/src/error.rs:43`
- `run:raise ThemeError(f"cannot run {command[0]}: {exc}") from exc` — no test; no Rust site found by message text
- `run:raise ThemeError(f"cannot run {command[0]}: {exc}") from exc~2` — no test; no Rust site found by message text
- `run:raise ThemeError(f"{what} failed: {detail[-300:] or 'no outp` — no test; no Rust site found by message text
- `run_command:raise subprocess.CalledProcessError( result.returncode, list` — no test; no Rust site found by message text
- `run_linux_deploy:raise ThemeError( "dry run: " + ", ".join(missing) + " would` — no test; no Rust site found by message text
- `run_linux_deploy:raise ThemeError( "this PC was started in legacy BIOS (CSM) ` — test `app/src/units/builder/tests.rs::linux_deploys_unless_build_only`, `deploy/src/tests/deploy.rs::deployment_needs_linux_and_uefi`; Rust `deploy/src/linux.rs:1102`
- `run_linux_deploy:raise ThemeError( f"lsblk did not map {role} PARTUUID {entry` — no test; Rust `deploy/src/linux.rs:1102`
- `run_linux_deploy:raise ThemeError( f"privileged deployment failed with exit {` — no test; Rust `deploy/src/linux.rs:1102`
- `run_linux_deploy:raise ThemeError("deployment is supported only on Linux")` — test `deploy/src/tests/deploy.rs::deployment_needs_linux_and_uefi`; Rust `deploy/src/linux.rs:1102`
- `run_linux_deploy:raise failure` — no test; no Rust site found by message text
- `run_windows_remove:raise ThemeError( "--remove-refind is for Windows; on Linux ` — test `app/src/units/builder/tests.rs::remove_refind_is_for_windows`, `deploy/src/tests/windows.rs::run_windows_remove_needs_windows`; Rust `deploy/src/windows.rs:1077`
- `update_managed_config:raise ThemeError("refind.conf must be UTF-8") from exc` — test `deploy/src/tests/windows.rs::failure_rolls_everything_back`; Rust `builder-rs/src/port.rs:3302`
- `validate_options:raise ValueError( f"must be a list of distinct items from: {` — no test; Rust `builder-rs/src/port.rs:1865`
- `validate_options:raise ValueError( f"must be a list with items from: {', '.jo` — no test; no Rust site found by message text
- `validate_theme:raise ThemeError( f"generated image has wrong mode: {path}: ` — no test; Rust `app/src/units/builder/verify.rs:39`
- `validate_theme:raise ThemeError( f"generated image has wrong size: {path}: ` — no test; Rust `app/src/units/builder/verify.rs:39`
- `validate_theme:raise ThemeError("generated install-state.json has incompati` — test `deploy/src/tests/misc.rs::a_state_for_another_resolution_or_format_is_incompatible`; Rust `deploy/src/files.rs:145`
- `validate_theme:raise ThemeError(f"generated image has changed since the bui` — no test; Rust `deploy/src/files.rs:145`
- `validate_theme:raise ThemeError(f"generated image is invalid: {path}: {exc}` — test `app/src/units/builder/verify.rs::checks_size_mode_and_decoding`; Rust `app/src/units/builder/verify.rs:39`
- `validate_theme:raise ThemeError(f"generated image is missing: {path}")` — no test; Rust `deploy/src/files.rs:145`
- `validate_theme:raise ThemeError(f"generated install-state.json is invalid: ` — no test; Rust `deploy/src/files.rs:145`
- `validate_theme:raise ThemeError(f"generated theme.conf is inconsistent: {co` — no test; no Rust site found by message text
- `validate_theme:raise ThemeError(f"generated theme.conf is missing: {config_` — no test; no Rust site found by message text
- `windows_efi_arch:raise ThemeError(f"rEFInd has no version for this processor ` — test `deploy/src/tests/windows.rs::arch_follows_the_os_not_the_python_build`; Rust `deploy/src/windows.rs:171`

**b4. Environment variables read only by those paths**

- `env:GHOUL_LANG` — read only by the language of interactive prompts (Windows DEV choice, Linux install question), not by any safe mode. A case that merely sets it would exercise nothing, so none was recorded. Rust: `deploy::sys::SystemExt::polish`; test `app/src/units/builder/tests.rs::ghoul_lang_decides_the_prompt_language_before_the_locale_variables` (added now).
- `env:PATH` — read by `shutil.which` and every child process the deployment starts; on Windows `powershell` is found without it (checked: screen detection works with `PATH=C:/nonexistent`). No safe mode changes its output. No test sets it.
- `env:PATHEXT` — read on Windows by the executable lookup of the downloader/`which` (`deploy/src/sys.rs:457`). No safe mode reaches it. No test sets it.
- `env:SUDO_ASKPASS` — read only to choose `sudo -A` for the Linux deployment. Rust: `deploy::sys::SystemExt::sudo_prefix`; test `app/src/units/builder/tests.rs::sudo_asks_graphically_only_when_a_launcher_provides_a_prompt` (added now).
- `env:SystemRoot` — really read by the font search when WINDIR is empty: `build-no-font-systemroot` (exit 2, ignored by the reader); propose to bind. Also read by `_bcdedit` and the curl download (machine paths, `deploy/src/tests/misc.rs::curl_download_is_bounded`).
- `env:TEMP` — read by `tempfile` while a real build stages its files (1.5-5 minutes per run of the original); only the 7 cases of `rust/build-cases` build. No test sets it.
- `env:TMP` — same as TEMP.
- `env:TMPDIR` — same as TEMP (the POSIX spelling).
- `env:WINDIR` — really read by the font search: recorded as `build-no-font-windir` (and `trap-*` of it), but it exits 2 ("no monospace font found"), which the tool's reader ignores. Propose to bind it to that case. Rust: `render/src/types.rs::windows_dir`, test `render/tests/errors.rs::messages_match_python`.

### (c) Still open: needs a binding, a different recording, or a decision

**c1. The 21 flags of `build_and_deploy_theme.py` that exit-0 recorded cases pass**: see section 1; the other 13 flags are in (b1) and (e). If the owner binds, these are the cases that pass each flag (traps left out). The `link-*` cases exist so that every flag also stands after a value, which is what the reader needs once the `sys.argv` reads are gone.

- `flag:build_and_deploy_theme.py#--bluetooth` — cases: `bad-version`, `cfg-bom`, `cfg-dollar-key`, `cfg-dotted-keys` (+37 more)
- `flag:build_and_deploy_theme.py#--build-only` — cases: `check-build-only-flag`
- `flag:build_and_deploy_theme.py#--check-config` — cases: `bad-version`, `cfg-bom`, `cfg-dollar-key`, `cfg-dotted-keys` (+37 more)
- `flag:build_and_deploy_theme.py#--config` — cases: `bad-version`, `cfg-bom`, `cfg-dollar-key`, `cfg-dotted-keys` (+16 more)
- `flag:build_and_deploy_theme.py#--cpu` — cases: `check-hw-overrides`
- `flag:build_and_deploy_theme.py#--dry-run` — cases: `check-inert-flags`
- `flag:build_and_deploy_theme.py#--font` — cases: `check-inert-flags`
- `flag:build_and_deploy_theme.py#--gpu` — cases: `check-hw-overrides`
- `flag:build_and_deploy_theme.py#--list-themes` — cases: `list-themes`, `list-wins-over-check`
- `flag:build_and_deploy_theme.py#--no-config` — cases: `check-4k`, `check-bt-on`, `check-build-only-flag`, `check-fhd` (+16 more)
- `flag:build_and_deploy_theme.py#--non-interactive` — cases: `check-inert-flags`, `link-non-interactive`
- `flag:build_and_deploy_theme.py#--nvme` — cases: `check-hw-overrides`
- `flag:build_and_deploy_theme.py#--output-dir` — cases: `check-build-only-flag`, `check-inert-flags`
- `flag:build_and_deploy_theme.py#--ram` — cases: `check-hw-overrides`
- `flag:build_and_deploy_theme.py#--refind-dir` — cases: `check-inert-flags`
- `flag:build_and_deploy_theme.py#--refind-zip` — cases: `check-inert-flags`
- `flag:build_and_deploy_theme.py#--resolution` — cases: `bad-version`, `cfg-bom`, `cfg-dollar-key`, `cfg-duplicate-keys` (+35 more)
- `flag:build_and_deploy_theme.py#--secure-boot` — cases: `check-hw-overrides`, `check-secure-boot-auto`
- `flag:build_and_deploy_theme.py#--source-dir` — cases: `check-inert-flags`, `link-source-dir`
- `flag:build_and_deploy_theme.py#--theme` — cases: `cfg-theme-flag-wins`, `check-theme`, `check-theme-equals`, `check-unknown-theme`
- `flag:build_and_deploy_theme.py#--uefi-version` — cases: `check-hw-overrides`

**c2. Error paths a recorded CLI case reaches, which the tool cannot link (12)**: the ledger says "the message is not a plain string literal / is not an exported function of a bridged unit: bind a case". For each, the case whose output contains the message text is named; a binding is the owner's decision.

- `_ensure_graphics_dependencies:raise ThemeError( "no monospace font found (Cascadia Mono, C` — cases: `build-no-font-systemroot`, `build-no-font-windir`
- `load_options:raise ThemeError(f"invalid configuration {path}:\n - " + "\n` — cases: `bad-type`, `build-config-invalid`, `cfg-big-int`
- `load_skin:raise ThemeError(f"unknown theme '{name}'; available: {avail` — cases: `build-bad-theme-name`, `build-config-theme-unknown`, `build-unknown-theme`
- `parse_hex_color:raise ThemeError(f"invalid color (expected #RRGGBB): {value}` — cases: `build-config-invalid`, `cfg-errors-each-kind`
- `read_json_file:raise ThemeError(f"{what} {path} is nested too deeply") from` — cases: `cfg-deep-nesting`, `cfg-nesting-2998`
- `validate_options:raise ValueError( f"must be between {spec.minimum:g} and {sp` — cases: `cfg-big-int`, `cfg-errors-each-kind`
- `validate_options:raise ValueError( f"text up to {spec.max_len} characters, no` — cases: `cfg-control-in-text`, `cfg-entries-bad`, `cfg-errors-each-kind`
- `validate_options:raise ValueError("must be a list of up to 16 entries")` — cases: `cfg-entries-not-list`, `cfg-entries-too-many`
- `validate_options:raise ValueError("must be a number")` — cases: `bad-type`, `build-config-invalid`, `cfg-bool-as-number`
- `validate_options:raise ValueError("must be true or false")` — cases: `cfg-errors-each-kind`
- `validate_options:raise ValueError(f"must be one of {', '.join(spec.choices)}"` — cases: `cfg-errors-each-kind`, `cfg-resolution-choice`
- `validate_options:raise ValueError(f"up to 4 lines of {spec.max_len} character` — cases: `cfg-errors-each-kind`

**c3. Unit-level error paths (3)**: `validate_options` messages `must be true or false`, `must be a number`, `must be a list of up to 16 entries` have no recorded failure in the `rust/builder-rs` unit recording (the tool wants the exact message and type there). The CLI cases `cfg-errors-each-kind`, `cfg-entries-not-list`, `cfg-bool-as-number`, `cfg-inf`, `cfg-nan` do trigger them through the program. Closing them by a case means `rust-anything record rust/builder-rs --inputs ...`, which rewrites `rust/builder-rs/cases.jsonl`, outside what this task was allowed to touch.

- `validate_options:raise ValueError("must be a list of up to 16 entries")`
- `validate_options:raise ValueError("must be a number")`
- `validate_options:raise ValueError("must be true or false")`

**c4. Things I could not record, and why**

- Default configuration discovery (`boot-config.json` next to the script) and the default `--source-dir`/`--output-dir`: the original prints absolute paths of this PC and reads the owner's personal `boot-config.json`; recording would put both into the cases.
- Screen detection (`--resolution` omitted, no configuration resolution) and `--bluetooth auto`: PowerShell/CIM output of this PC (here a 3840x2160 screen), different on every machine; the parsers are covered by 6980 unit cases in `rust/builder-rs`.
- Theme loading failures (`load_skin`: broken `theme.json`, missing art, bad accent): `SKINS_DIR` is the original's own `themes/` folder, not the case sandbox; a case would have to write into the real `themes/`. Covered by `rust/render/tests/errors.rs`.
- A `--build-only` success (and so exit-0 cases for `--build-only` that build): 1.5-5 minutes per original run, run twice, plus traps. The 7 real builds live in `rust/build-cases`; `rust/render/tests/reference.rs` compares 43 PNGs per case pixel for pixel.
- Configuration file larger than 1 MB and a file that is not UTF-8: the case format holds text files only (or 1 MB per trap copy).
- Nested objects deeper than about 990 levels: Python dies with a `RecursionError` traceback inside `_flatten` (not caught by `main`); the Rust answer differs, and a traceback cannot be a stable case.
- `tools/make_release.py` itself: see section 4; `rust/release/tests/compare_python.rs` compares it with the original (`#[ignore]`, needs Python + minutes).

### (d) The families the ledger cannot prove complete, and what attesting each would assert

- **command** (now `unknown`: 1 site could not be enumerated (first at build_and_deploy_theme.py:7103)): attesting asserts that the program has no subcommands: every behaviour is selected by flags (argparse declares no command). Today the family is `unknown` only because of the `sys.argv` reads of section 1.
- **flag** (now `partial`: 1 site could not be enumerated (first at build_and_deploy_theme.py:7103)): attesting asserts that the 34 flags of `create_parser` (lines 1290-1380, all `add_argument`) are all the options the program accepts, and the 6 of `make_release.py`; the detector lists what argparse declares, `sys.argv` is only forwarded to the Pillow re-run.
- **route** (now `none-found`: no server entry point in the manifests or the code (shape cli)): attesting asserts that there is no server: the program is a command-line tool (`shape: cli`, no listener anywhere).
- **env** (now `partial`: 13 sites could not be enumerated (first at build_and_deploy_theme.py:1393)): attesting asserts that the 9 listed variables are all the environment the program reads. The ledger lists `13` sites it could not enumerate (`expanduser` reads HOME/USERPROFILE; `run_command` copies the whole environment into children; `_polish` reads `LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`, `PROCESSOR_ARCHITECTURE`, `PROCESSOR_ARCHITEW6432` through a loop or a mapping parameter); an attestation also asserts that those are covered by the rust/deploy tests.
- **error-path** (now `partial`: explicit failure statements of every inventoried file (throw/raise, exit calls, rejected promises); errors raised by called code, error callbacks and HTTP error responses are not followed): attesting asserts that `raise` statements are the program's only deliberate failures: errors raised by called code (OSError, KeyboardInterrupt, `subprocess` failures) are not listed and are mapped to `ghoul-cyber: <message>`, exit 2, by `main`'s `except (OSError, ThemeError, ValueError)`, which cases `missing-config`, `cfg-is-directory`, `bad-json` exercise.

`obligations . --check` lists exactly these five as unattested (`export` is complete and needs no attestation). After the owner settles section 1, `command` and `flag` may become `none-found`/`enumerated` and drop out of the list.

### (e) `tools/make_release.py`: 16 obligations (8 exports, 6 flags, 2 error paths)

Ported as `rust/release` (section 4). No CLI case of this tree can pass them (the tree records `build_and_deploy_theme.py`), so these stay open; proposed decision: bind or attest by the tests named, or waive the module-level names. Rust test names are in `rust/release/src/argparse.rs`, `release_tests.rs` and `tests/compare_python.rs` (the `compare` tests are `#[ignore]`: Python 3.12 + Pillow + git, about 7 minutes).

- `export:tools/make_release.py#INSTALL_TXT` — `release::INSTALL_TXT`; `release_tests::names_follow_the_original` (waive: a constant)
- `export:tools/make_release.py#REPO` — `real::repo_dir` (same rule as the builder's `script_directory_rule` in `app/src/units/builder/machine.rs`); no test of its own (waive: a constant)
- `export:tools/make_release.py#RESOLUTIONS` — `release::RESOLUTIONS`; used by every build test of `compare_python.rs::the_same_release_as_the_python_original` (waive: a constant)
- `export:tools/make_release.py#build_package` — `real::build_package`; `compare_python.rs::the_same_release_as_the_python_original` (ignored: file names, member names, text bytes, PNG pixels)
- `export:tools/make_release.py#git_version` — `release::git_version`; `release_tests::git_trouble_and_dirty_trees`, `prebuilt_packages_are_built_theme_by_theme_and_summed_in_name_order`
- `export:tools/make_release.py#load_builder` — no Rust counterpart: it imports the Python builder; the Rust program calls `render` directly (waive)
- `export:tools/make_release.py#main` — `release::run`/`execute`; the whole of `release_tests.rs` and `compare_python.rs`
- `export:tools/make_release.py#source_archive` — `release::source_archive`; `release_tests::source_archive_only`
- `flag:tools/make_release.py#--jobs` — `argparse::tests::defaults_and_values`, `abbreviations_and_errors_follow_argparse`; `release_tests::bad_pool_sizes_fail_after_the_banner`, `many_workers_report_in_completion_order_all_the_same`
- `flag:tools/make_release.py#--no-prebuilt` — `argparse::tests::defaults_and_values`; `release_tests::source_archive_only`
- `flag:tools/make_release.py#--out` — `argparse::tests::defaults_and_values`; `release_tests::source_archive_only`; `compare_python.rs` (every run)
- `flag:tools/make_release.py#--resolutions` — `argparse::tests::abbreviations_and_errors_follow_argparse`; `compare_python.rs::the_same_help_and_usage_errors_as_the_python_original`
- `flag:tools/make_release.py#--themes` — `argparse::tests::star_options_take_every_plain_word_and_may_be_empty`; `release_tests::unknown_themes_are_a_usage_error_before_anything_is_written`
- `flag:tools/make_release.py#--version` — `argparse::tests::defaults_and_values`; the reader never links it (it spells a version option)
- `error:tools/make_release.py#(module):raise SystemExit(main())` — `release/src/main.rs` (exit code of `run`); `compare_python.rs` compares exit codes
- `error:tools/make_release.py#main:parser.error(f"unknown themes: {', '.join(unknown)}")` — `release_tests::unknown_themes_are_a_usage_error_before_anything_is_written`, `compare_python.rs::the_binary_reports_unknown_themes_without_touching_anything`, `the_same_help_and_usage_errors_as_the_python_original`

## 4. `tools/make_release.py`

Ported as the separate program `rust/release` (binary `make_release`), not as a subcommand of the builder. It calls the Rust builder in process (`render::build_theme_with_progress`), on threads, and `git` as a child process like the original. The ledger has no way to model a second entry point (`app front-door` and `app wire` take one command list for one `run`), so it is a plain binary with its own tests: `cargo test` (fast: argument parser, names, order, sums, failures on a fake host) and `cargo test -- --ignored` (comparison with the Python original). The six flags `--version --out --themes --resolutions --jobs --no-prebuilt` stay listed as flag obligations of the Python file (section 4c).

