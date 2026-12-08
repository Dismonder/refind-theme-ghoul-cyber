# Python test -> Rust test

Rust names are `tests::<module>::<name>` in `src/tests/`. "adapted" = same fake data and the same
assertions, but the fake point differs because Rust cannot monkeypatch a function (see the notes).
Python totals per file are the full files, so the tests outside this crate's half are listed too.

Result: 277 Python tests in scope (the whole of the six dedicated files, the 52 deploy-related ones of
test_build_and_deploy_theme.py and 1 of test_robustness.py): **186 ported**, **91 not ported** = 33 in
test_bluetooth_screen (`main()`, option precedence, builder-rs policy), 41 in test_dependencies (Pillow, Python
version, fonts, `main()`), 17 others (each with its reason in the tables). 220 Rust tests pass.

## tests/test_linux_deploy.py (31 ported, 0 not)

| Python | Rust |
|---|---|
| ArchMemtestTests.test_sources_and_arch_fallback_know_the_real_package_layout | linux::sources_and_arch_fallback_know_the_real_package_layout |
| ArchMemtestTests.test_memtest_found_after_installing_the_arch_package | linux::memtest_found_after_installing_the_arch_package |
| PacmanPartialUpgradeTests.test_never_runs_sy_with_packages | linux::never_runs_sy_with_packages |
| PacmanPartialUpgradeTests.test_other_managers_still_refresh_and_retry | linux::other_managers_still_refresh_and_retry |
| DependencyListTests.test_findmnt_is_not_required | linux::findmnt_is_not_required |
| FindRefindDirTests.test_privileged_probe_requires_a_refind_binary | refind::privileged_probe_requires_a_refind_binary |
| FindRefindDirTests.test_missing_sudo_is_not_a_traceback | refind::missing_sudo_is_not_a_traceback |
| FindRefindDirTests.test_unreadable_explicit_directory_is_not_called_invalid | refind::unreadable_explicit_directory_is_not_called_invalid (adapted: `_permission_denied` -> a root-only dir in `Fake::deny`) |
| FindRefindDirTests.test_unreadable_partitions_are_named_in_the_not_found_error | refind::unreadable_partitions_are_named_in_the_not_found_error (adapted, same) |
| FindRefindDirTests.test_plain_missing_directory_stays_a_plain_error | refind::plain_missing_directory_stays_a_plain_error |
| FindRefindDirTests.test_readable_esp_is_found_without_sudo | refind::readable_esp_is_found_without_sudo (a process start panics) |
| RootFileExistsTests.test_permission_error_falls_back_to_sudo_test | refind::permission_error_falls_back_to_sudo_test (adapted: PermissionError from the denied dir) |
| RootFileExistsTests.test_root_and_non_posix_do_not_ask_sudo | refind::root_and_non_posix_do_not_ask_sudo |
| RootFileExistsTests.test_unprivileged_posix_follows_the_effective_uid (skipped on Windows) | refind::unprivileged_posix_follows_the_effective_uid (runs everywhere) |
| RunLinuxDeployTests.test_pc_without_file_boot_entries_still_finds_refind | deploy::pc_without_file_boot_entries_still_finds_refind |
| RunLinuxDeployTests.test_old_lsblk_without_mountpoints_column_is_retried | deploy::old_lsblk_without_mountpoints_column_is_retried |
| RunLinuxDeployTests.test_dry_run_with_refind_missing_installs_nothing | deploy::dry_run_with_refind_missing_installs_nothing |
| RunLinuxDeployTests.test_root_only_esp_non_interactive_fails_instead_of_reinstalling | deploy::root_only_esp_non_interactive_fails_instead_of_reinstalling (adapted: real `find_refind_dir` on a denied ESP + fake sudo instead of a patched `find_refind_dir`) |
| RunLinuxDeployTests.test_root_only_esp_interactive_asks_for_sudo_and_retries | deploy::interactive_run_asks_for_sudo_once_and_prints_the_found_directory_in_a_dry_run (adapted, same; asserts exactly one `sudo -v`) |
| RunLinuxDeployTests.test_root_only_esp_with_explicit_refind_dir_also_asks_for_sudo | deploy::root_only_esp_with_explicit_refind_dir_also_asks_for_sudo (adapted, same) |
| RunLinuxDeployTests.test_failed_password_prompt_does_not_reinstall | deploy::failed_password_prompt_does_not_reinstall (adapted; the installer is a fake `refind-install` that must not run) |
| RootOnlyEspTests.test_fresh_install_after_sudo_v_reaches_install_refind | deploy::fresh_install_after_sudo_v_reaches_install_refind (adapted: the real `install_refind` runs, the fake runner plays `refind-install`) |
| RootOnlyEspTests.test_existing_refind_is_found_after_sudo_v | deploy::existing_refind_is_found_after_sudo_v |
| RootOnlyEspTests.test_cached_sudo_needs_no_password_prompt_for_a_fresh_install | deploy::cached_sudo_needs_no_password_prompt_for_a_fresh_install |
| RootOnlyEspTests.test_non_interactive_without_cached_sudo_stops_with_the_clear_error | deploy::non_interactive_without_cached_sudo_stops_with_the_clear_error |
| RootOnlyEspTests.test_dry_run_never_installs_even_with_cached_sudo | deploy::dry_run_never_installs_even_with_cached_sudo |
| RootOnlyEspTests.test_wrong_password_with_an_unreadable_esp_does_not_reinstall | deploy::wrong_password_with_an_unreadable_esp_does_not_reinstall |
| RootOnlyEspTests.test_explicit_directory_on_a_root_only_esp_is_conclusively_absent | deploy::explicit_directory_on_a_root_only_esp_is_conclusively_absent |
| RootOnlyEspTests.test_message_counts_partitions_not_candidate_paths | refind::message_counts_partitions_not_candidate_paths |
| RootOnlyEspTests.test_mount_root_is_the_nearest_mount_point | refind::mount_root_is_the_nearest_mount_point |
| SecureBootUnknownTests.test_linux_install_says_the_state_could_not_be_read | linux::linux_install_says_the_secure_boot_state_could_not_be_read |

## tests/test_windows_disk.py (32 ported, 3 not)

| Python | Rust |
|---|---|
| BitLockerStateTests.test_known_states_let_the_install_continue | windows::known_states_let_the_install_continue |
| BitLockerStateTests.test_unknown_state_stops_the_install | windows::unknown_state_stops_the_install |
| BitLockerStateTests.test_failing_cim_query_makes_the_script_exit_non_zero | NOT PORTED: runs the script on real Windows PowerShell. Its property (any other query error is re-thrown) is checked on the script text in windows::a_paused_bitlocker_is_announced_and_the_script_carries_the_restart_count |
| BitLockerBeforeBootChainTests.test_restoring_the_binary_pauses_bitlocker_even_when_rEFInd_is_first | windows::restoring_the_binary_pauses_bitlocker_even_when_refind_is_first |
| BitLockerBeforeBootChainTests.test_fresh_install_pauses_bitlocker_only_once | windows::fresh_install_pauses_bitlocker_only_once |
| BitLockerBeforeBootChainTests.test_unreadable_bitlocker_state_writes_nothing | windows::unreadable_bitlocker_state_writes_nothing |
| BitLockerBeforeBootChainTests.test_dry_run_writes_and_runs_nothing | windows::dry_run_writes_and_runs_nothing |
| SecureBootOnRerunTests.test_secure_boot_on_blocks_the_boot_order_change | windows::secure_boot_on_blocks_the_boot_order_change |
| SecureBootOnRerunTests.test_rEFInd_that_is_first_already_warns_with_secure_boot_on | windows::refind_that_is_first_already_warns_with_secure_boot_on |
| SecureBootOnRerunTests.test_rEFInd_that_is_first_already_is_a_no_op_with_secure_boot_off | windows::refind_that_is_first_already_is_a_no_op_with_secure_boot_off |
| SecureBootOnRerunTests.test_fresh_install_does_not_read_secure_boot_again | windows::fresh_install_does_not_read_secure_boot_again (asserts the registry probe was never asked) |
| SecureBootOnRerunTests.test_unknown_secure_boot_warns_and_continues | windows::unknown_secure_boot_warns_and_continues |
| SecureBootOnRerunTests.test_secure_boot_off_continues | windows::secure_boot_off_continues |
| SecureBootOnRerunTests.test_files_just_written_were_checked_by_the_installer | windows::files_just_written_were_checked_by_the_installer |
| RollbackReportTests.test_failed_rollback_names_the_orphan_entry | windows::failed_rollback_names_the_orphan_entry |
| RollbackReportTests.test_interrupt_still_rolls_the_new_entry_back | windows::interrupt_still_rolls_the_new_entry_back (adapted: an interrupted command, not KeyboardInterrupt) |
| DirectoryRollbackReportTests.test_a_directory_that_could_not_be_removed_is_reported | windows::a_directory_that_could_not_be_removed_is_reported |
| DirectoryRollbackReportTests.test_a_removed_directory_is_not_reported | windows::a_removed_directory_is_not_reported |
| RealMachineArchTests.test_native_machine_beats_the_emulated_environment | windows::native_machine_beats_the_emulated_environment |
| RealMachineArchTests.test_unknown_or_failed_lookup_falls_back_to_the_environment | windows::unknown_or_failed_lookup_falls_back_to_the_environment |
| RealMachineArchTests.test_default_lookup_is_none_off_windows | NOT PORTED: tests the ctypes wrapper `windows_native_machine`; the Rust probe is `System::native_machine` (real one returns None, see deviations) |
| RealMachineArchTests.test_real_environment_uses_the_native_lookup | windows::native_machine_beats_the_emulated_environment (same check: the System probe is always the "real" lookup) |
| RealMachineArchTests.test_real_lookup_returns_a_known_machine_type | NOT PORTED: calls kernel32 IsWow64Process2 (Windows only, real API) |
| BootScreenSecureBootTests.test_probe_result_maps_to_on_off_unknown | detect::probe_result_maps_to_on_off_unknown |
| BootScreenSecureBootTests.test_probe_script_does_not_turn_a_failure_into_false | detect::probe_script_does_not_turn_a_failure_into_false |
| BootScreenSecureBootTests.test_unreadable_secure_boot_is_unknown_not_off | detect::unreadable_secure_boot_is_unknown_not_off |
| BootScreenSecureBootTests.test_registry_answers_when_the_unelevated_probe_cannot | detect::registry_answers_when_the_unelevated_probe_cannot |
| BootScreenSecureBootTests.test_a_readable_probe_is_not_overridden | detect::a_readable_probe_is_not_overridden |
| SystemEspChoiceTests.test_rEFInd_goes_to_the_first_esp_that_holds_windows | windows::refind_goes_to_the_first_esp_that_holds_windows |
| SystemEspChoiceTests.test_an_esp_without_windows_is_skipped | windows::an_esp_without_windows_is_skipped |
| SystemEspChoiceTests.test_esp_list_keeps_the_order_of_the_system_esp_first_script | windows::esp_list_keeps_the_order_of_the_system_esp_first_script |
| StaleEntryDriveLetterTests.test_drive_letter_form | windows::drive_letter_form |
| StaleEntryDriveLetterTests.test_drive_letter_is_compared_case_insensitively | windows::drive_letter_is_compared_case_insensitively |
| StaleEntryDriveLetterTests.test_volume_device_form | windows::volume_device_form |
| StaleEntryDriveLetterTests.test_unknown_volume_leaves_the_entry_alone | windows::unknown_volume_leaves_the_entry_alone |

## tests/test_windows_elevation.py (22 ported, 3 not)

| Python | Rust |
|---|---|
| PowerShellQuoteTests.test_every_powershell_single_quote_is_doubled | misc::every_powershell_single_quote_is_doubled |
| PowerShellQuoteTests.test_elevation_script_survives_typographic_apostrophes | misc::elevation_script_survives_typographic_apostrophes |
| PowerShellQuoteTests.test_download_fallback_quotes_typographic_apostrophes | misc::download_fallback_quotes_typographic_apostrophes |
| DownloadFallbackTests.test_powershell_download_is_bounded_and_uses_the_proxy_credentials | misc::powershell_download_is_bounded_and_uses_the_proxy_credentials |
| DownloadFallbackTests.test_curl_download_is_bounded | misc::curl_download_is_bounded |
| DownloadFallbackTests.test_http_protocol_errors_do_not_stop_the_other_methods | windows::errors_of_any_kind_do_not_stop_the_other_methods (adapted: io error kinds instead of http.client exceptions) |
| DownloadFallbackTests.test_http_protocol_errors_end_as_theme_error | windows::http_protocol_errors_end_as_theme_error |
| ElevatedLogTests.test_log_name_is_created_by_the_parent_and_not_predictable | misc::log_name_is_created_by_the_parent_and_not_predictable |
| ElevatedLogTests.test_real_error_of_the_child_is_not_reported_as_cancelled | misc::real_error_of_the_child_is_not_reported_as_cancelled |
| ElevatedLogTests.test_successful_child_prints_its_log_and_removes_it | misc::successful_child_prints_its_log_and_removes_it |
| ElevatedLogTests.test_cancelled_uac_includes_the_powershell_detail | misc::cancelled_uac_includes_the_powershell_detail |
| ElevatedLogTests.test_powershell_failure_without_child_output_is_not_a_real_error | misc::powershell_failure_without_child_output_is_not_a_real_error |
| ElevatedLogTests.test_child_refuses_a_log_that_is_a_symlink | misc::child_refuses_a_log_that_is_a_symlink (real symlink; returns early where symlinks are not allowed, like the skip) |
| ElevatedLogTests.test_child_refuses_a_log_that_is_a_reparse_point | misc::child_refuses_a_log_that_is_a_reparse_point (adapted: the decision `is_link_like`, no lstat mock) |
| ElevatedLogTests.test_child_writes_a_regular_log | misc::child_writes_a_regular_log |
| UnexpectedChildErrorTests.test_unexpected_exception_is_logged_with_a_traceback | NOT PORTED: `main()` of the child (dispatch of `--_windows-install` and its traceback log) is not in this crate |
| UnexpectedChildErrorTests.test_parent_reports_a_crashed_child_as_an_error_not_a_cancel | misc::parent_reports_a_crashed_child_as_an_error_not_a_cancel (parent half; the child's log is simulated) |
| RefindDirTests.test_elevated_child_forwards_refind_dir | NOT PORTED: `main()` argument handling of the elevated child |
| RefindDirTests.test_admin_path_forwards_refind_dir | misc::admin_path_forwards_refind_dir (adapted: a dry run that prints the directory it found) |
| ConsoleEncodingTests.test_powershell_forces_utf8_output | misc::powershell_forces_utf8_output |
| ConsoleEncodingTests.test_main_survives_a_console_that_cannot_print_polish_letters | NOT PORTED: `main()` and Python's stdout error handler |
| ConsoleEncodingTests.test_native_windows_tools_are_read_in_the_oem_code_page | misc::native_windows_tools_are_read_in_the_oem_code_page |
| ConsoleEncodingTests.test_oem_bytes_are_decoded_without_garbling | misc::oem_bytes_are_decoded_without_garbling |
| ConsoleEncodingTests.test_run_command_uses_the_chosen_encoding_and_normalises_newlines | misc::run_command_uses_the_chosen_encoding_and_normalises_newlines (adapted: `finish_command`; no child process is spawned) |
| ConsoleEncodingTests.test_run_command_check_raises | misc::run_command_check_raises (adapted: `check_command` on a finished result) |

## tests/test_install_robustness.py (17 ported, 9 not)

| Python | Rust |
|---|---|
| ElevationTests.test_command_line_survives_spaces_and_apostrophes | misc::command_line_survives_spaces_and_apostrophes |
| ElevationTests.test_cancelled_uac_reports_nothing_changed | misc::cancelled_uac_reports_nothing_changed |
| ElevationTests.test_refind_dir_is_passed_to_the_elevated_child | misc::refind_dir_is_passed_to_the_elevated_child |
| ScreenTests.test_snap_picks_the_largest_theme_that_fits | detect::snap_picks_the_largest_theme_that_fits |
| ScreenTests.test_linux_prefers_the_internal_panel | detect::linux_prefers_the_internal_panel |
| ScreenTests.test_main_uses_the_detected_screen | NOT PORTED: `main()` resolution precedence |
| BluetoothTests.test_linux_bluetooth_only_desktop | input::linux_bluetooth_only_desktop |
| BluetoothTests.test_linux_laptop_keyboard_counts_as_wired | input::linux_laptop_keyboard_counts_as_wired |
| BluetoothTests.test_windows_device_classes | input::windows_device_classes |
| BluetoothTests.test_bluetooth_only_pc_never_waits_forever, test_boot_screen_hint_respects_a_full_hud, test_user_choices_are_kept, test_wired_keyboard_or_unknown_devices_change_nothing, test_option_is_validated | NOT PORTED (5): `apply_bluetooth_policy`, `render_theme_conf`, `hud_text_lines`, `validate_options` live in builder-rs (their recorded cases match) |
| PillowBootstrapTests.test_windows_installs_pillow_with_this_python, test_failed_install_explains_the_exact_command | NOT PORTED (2): Pillow bootstrap, dropped on purpose |
| SafetyChecksTests.test_system_esp_is_listed_first | windows::system_esp_is_listed_first |
| SafetyChecksTests.test_unknown_bitlocker_state_is_not_treated_as_off | windows::unknown_bitlocker_state_is_not_treated_as_off |
| SafetyChecksTests.test_secure_boot_falls_back_to_the_firmware | detect::secure_boot_falls_back_to_the_firmware |
| SafetyChecksTests.test_font_option_reaches_every_renderer | NOT PORTED: renderer/font, not deployment |
| SafetyChecksTests.test_linux_dry_run_installs_nothing | deploy::linux_dry_run_installs_nothing |
| StaleBootEntryTests.test_entry_on_another_disk_is_repointed | windows::entry_on_another_disk_is_repointed |
| StaleBootEntryTests.test_entry_on_this_disk_is_left_alone | windows::entry_on_this_disk_is_left_alone |
| StaleBootEntryTests.test_unknown_volume_is_left_alone | windows::unknown_volume_is_left_alone_in_a_rerun |
| LinuxSecureBootTests.test_unreadable_efivars_fall_back_to_mokutil | linux::unreadable_efivars_fall_back_to_mokutil |
| LinuxSecureBootTests.test_efivar_wins_over_mokutil | linux::efivar_wins_over_mokutil |

## tests/test_dependencies.py (5 ported, 41 not)

| Python | Rust |
|---|---|
| PythonCompatibilityTests.test_text_files_are_written_with_lf_on_every_python | misc::text_files_are_written_with_lf (the bytes; the `newline=` keyword is Python's) |
| ElevatedChildTests.test_hash_check_needs_no_pillow | misc::hash_check_needs_no_pillow (a verifier = the parent that validates pixels; `None` = hashes only) |
| ElevatedChildTests.test_hash_check_detects_a_changed_image | misc::hash_check_detects_a_changed_image |
| ElevatedChildTests.test_hash_check_detects_a_missing_image_and_a_missing_hash | misc::hash_check_detects_a_missing_image_and_a_missing_hash |
| ElevatedChildTests.test_administrator_running_the_script_directly_still_validates_pixels | misc::administrator_running_directly_validates_pixels_but_the_elevated_child_checks_hashes |
| ElevatedChildTests.test_elevated_child_installs_without_validating_pixels | NOT PORTED: goes through `main()` (`--_windows-install`); the property is the `None` verifier of the test above |
| the rest of PythonCompatibilityTests, PillowCompatibilityTests, PillowBootstrapBranchTests, TooOldPillowRerunTests, ExplicitFontTests, DryRunTests (Pillow/font dependency checks, Python version, `main()` plumbing) | NOT PORTED (40): Pillow bootstrap/re-run, `_python_version_problem`, font and Python-version checks: intentionally dropped, see below |

## tests/test_bluetooth_screen.py (28 ported, 33 not)

| Python | Rust |
|---|---|
| LinuxKeyboardTests (8: key_bitmap_helper, built_in_keyboards, avrcp, letter_keys, usb_media_keys, receiver_keyboard, usb_and_laptop, integrated_touchpad) | detect::key_bitmap_helper_matches_the_kernel_format, built_in_keyboards_on_host_and_spi_buses_are_wired, avrcp_headset_is_not_bluetooth_input, bluetooth_keyboard_needs_the_letter_keys, usb_media_keys_and_virtual_devices_are_not_a_keyboard, keyboard_interface_of_a_mouse_receiver_is_not_a_keyboard, usb_and_laptop_keyboards_are_still_wired, keyboard_with_an_integrated_touchpad_is_a_documented_trade_off (call the ported parser) |
| WindowsKeyboardTests (7: probe_asks_for_the_container_id, mouse_container, composite_interface, real_keyboard, generic_container, virtual_mice, combo_trade_off) | detect::probe_asks_for_the_container_id, keyboard_collection_of_a_mouse_container_is_not_a_keyboard, composite_interface_of_a_known_mouse_is_not_a_keyboard, real_keyboard_and_unknown_containers_still_count, generic_container_of_built_in_devices_is_not_a_shared_container, virtual_mice_do_not_hide_a_keyboard_in_their_container, combo_keyboard_with_a_pointing_device_is_a_documented_trade_off (the "Bluetooth-only" note half belongs to builder-rs) |
| DetectInputDevicesTests.test_windows_listing_is_parsed | detect::windows_listing_is_parsed |
| DetectInputDevicesTests.test_failed_powershell_leaves_the_menu_alone | detect::failed_powershell_leaves_the_menu_alone |
| DetectInputDevicesTests.test_linux_reads_proc_and_survives_errors | detect::linux_reads_proc_and_survives_errors |
| DetectInputDevicesTests.test_unsupported_system_is_unknown | detect::unsupported_system_is_unknown |
| SnapTests (4) | detect::small_screens_use_the_smallest_theme, portrait_panels_are_rotated_first, nonsense_sizes_are_unknown, a_small_detected_screen_is_not_thrown_away |
| DetectScreenTests.test_windows_goes_through_the_win32_probe | detect::windows_goes_through_the_win32_probe |
| DetectScreenTests.test_unknown_system_and_failed_probe_are_none | detect::unknown_system_and_failed_probe_are_none |
| DetectScreenTests.test_linux_without_usable_connectors_is_unknown | detect::linux_without_usable_connectors_is_unknown |
| DetectScreenTests.test_interlaced_mode_suffix_is_understood | detect::interlaced_mode_suffix_is_understood |
| DetectScreenTests.test_windows_probe_reports_pixels_or_nothing | detect::windows_probe_reports_pixels_or_nothing |
| PolicyTests (6) | NOT PORTED (6): `apply_bluetooth_policy` is a builder-rs function |
| ScreenPrecedenceTests (10), SaveOptionsTests (4), BluetoothPrecedenceTests (5), CheckConfigPolicyTests (5), MainOrderTests (3) | NOT PORTED (27): drive `main()`, option precedence and `save_options`, which are not part of this half |

## tests/test_build_and_deploy_theme.py (deploy parts: 50 ported, 2 not)

| Python | Rust |
|---|---|
| HardwareTelemetryTests (3) | detect::windows_cim_payload_is_normalized, linux_fixture_uses_proc_and_command_fallbacks, explicit_overrides_win_over_detection |
| UefiAssignmentTests.test_parses_enriches_and_assigns_three_boot_entries | refind::parses_enriches_and_assigns_three_boot_entries |
| UefiAssignmentTests.test_modern_efibootmgr_parsing_and_kernel_fallback | refind::modern_efibootmgr_parsing_and_kernel_fallback |
| UefiAssignmentTests.test_ambiguous_windows_requires_choice_or_fails_noninteractive | refind::ambiguous_windows_requires_choice_or_fails_noninteractive |
| UefiAssignmentTests.test_previous_mapping_must_match_guid_and_loader | refind::previous_mapping_must_match_guid_and_loader |
| UefiAssignmentTests.test_loader_icon_uses_same_directory_and_png_stem | refind::loader_icon_uses_same_directory_and_png_stem |
| DeploymentPrimitiveTests.test_refind_candidate_requires_config_and_binary | refind::refind_candidate_requires_config_and_binary |
| DeploymentPrimitiveTests.test_explicit_invalid_refind_path_does_not_fall_through | refind::explicit_invalid_refind_path_does_not_fall_through |
| DeploymentPrimitiveTests.test_managed_block_is_last_idempotent_and_preserves_crlf_bom | linux::managed_block_is_last_idempotent_and_preserves_crlf_bom |
| DeploymentPrimitiveTests.test_transaction_restores_replaced_file_and_removes_created_file | linux::transaction_restores_replaced_file_and_removes_created_file |
| LinuxWorkflowTests.test_missing_dependencies_map_to_cachyos_packages | linux::missing_dependencies_map_to_cachyos_packages |
| LinuxWorkflowTests.test_graphics_bootstrap_installs_monospace_font_on_linux | NOT PORTED: Pillow/font bootstrap |
| LinuxWorkflowTests.test_deployment_plan_json_round_trip | misc::deployment_plan_json_round_trip |
| LinuxWorkflowTests.test_apply_deployment_copies_theme_icons_and_activates_last | linux::apply_deployment_copies_theme_icons_and_activates_last (the theme is a hand-made built-theme fixture, not `build_theme`) |
| LinuxWorkflowTests.test_main_build_only_creates_theme | NOT PORTED: `main()` and the builder |
| WindowsInstallTests.test_installs_theme_and_activates_it_with_backup | windows::installs_theme_and_activates_it_with_backup |
| WindowsInstallTests.test_failure_rolls_everything_back | windows::failure_rolls_everything_back (adapted: a non-UTF-8 refind.conf makes the activation fail instead of a patched `update_managed_config`) |
| WindowsInstallTests.test_lists_esp_partitions | windows::lists_esp_partitions |
| WindowsRefindInstallTests (18: parses_translated_bcdedit, takes_only_the_needed_files, rejects_a_zip, download x4, arch_follows_the_os, installs_refind_as_a_new_first_boot_entry, failed_boot_entry, bitlocker_cannot_be_paused, secure_boot_or_legacy_bios, never_overwrites, full_esp, rerun_only, damaged_marker, install_theme_installs_refind_first, remove_deletes_only) | windows::parses_translated_bcdedit_by_guid_and_path, takes_only_the_needed_files_from_the_zip, rejects_a_zip_that_is_not_the_official_release, download_survives_missing_root_certificates_on_a_fresh_windows, download_tries_every_method_and_mirror_until_the_checksum_matches, download_without_internet_explains_and_changes_nothing, download_on_linux_uses_the_built_in_method_only, arch_follows_the_os_not_the_python_build, installs_refind_as_a_new_first_boot_entry, failed_boot_entry_removes_everything_it_added, bitlocker_that_cannot_be_paused_stops_before_the_boot_order, secure_boot_or_legacy_bios_changes_nothing, never_overwrites_a_folder_it_does_not_own, full_esp_is_refused_before_any_change, rerun_only_puts_refind_first_again, damaged_marker_is_reported_and_changes_nothing, install_theme_installs_refind_first_when_missing, remove_deletes_only_what_it_installed (the patched `fetch_refind_zip`, `windows_*` probes and `mounted_windows_esps` are `Fake` state; the download tests use the built-in method named "built-in" where Python says "Python") |
| DependencyBootstrapTests (4) | linux::pacman_never_refreshes_databases_for_a_single_package, apt_refreshes_lists_and_keeps_debconf_quiet, unpackaged_or_unknown_manager_fails_clearly, every_manager_knows_every_dependency |
| RefindInstallTests.test_refuses_with_secure_boot_on | linux::refuses_with_secure_boot_on (an efivars file instead of a patched probe) |
| RefindInstallTests.test_declined_or_non_interactive_does_nothing | linux::declined_or_non_interactive_does_nothing |
| RefindInstallTests.test_installs_package_then_runs_refind_install | linux::installs_package_then_runs_refind_install |
| RefindInstallTests.test_linux_only_and_other_distros_need_no_windows | refind::linux_only_and_other_distros_need_no_windows |
| RefindInstallTests.test_extra_tools_are_installed_from_packages_and_optional | linux::extra_tools_are_installed_from_packages_and_optional |
| RefindInstallTests.test_extra_tools_skip_a_package_that_is_only_provided | linux::extra_tools_skip_a_package_that_is_only_provided (the fallback is seen as the request for memtest86+-efi on the fake downloader) |
| RefindInstallTests.test_arch_efi_fallback_verifies_before_extracting | linux::arch_efi_fallback_verifies_before_extracting |
| RefindInstallTests.test_extra_tools_in_the_privileged_plan_are_checked | misc::extra_tools_in_the_privileged_plan_are_checked |
| RefindInstallTests.test_finds_refind_installed_as_fallback_loader | refind::finds_refind_installed_as_fallback_loader |
| RefindInstallTests.test_three_windows_choice_never_pairs_a_system_with_itself | refind::three_windows_choice_never_pairs_a_system_with_itself |

## tests/test_robustness.py (1 ported)

| Python | Rust |
|---|---|
| RobustnessTests.test_system_output_parsers_fail_cleanly | misc::system_output_parsers_fail_cleanly (deterministic xorshift corpus instead of `random`; efibootmgr, lsblk, plan JSON, ESP listing) |

`test_detect_systems_never_raises` (card detection) is not in this half.

## Added in Rust (no Python counterpart)

detect: `linux_commands_are_collected_and_dmidecode_retries_with_sudo`, `linux_files_read_proc_and_the_first_secure_boot_variable`;
refind: `an_invalid_dev_choice_is_refused`, `the_cachyos_kernel_is_found_when_no_entry_names_it`,
`a_kernel_link_leaving_the_boot_tree_is_ignored_and_sudo_lists_it`, `candidates_of_a_loader_inside_refind_follow_its_directory`,
`choosing_dev_interactively_prints_the_menu_and_accepts_a_valid_number`; deploy: `deployment_needs_linux_and_uefi`,
`dry_run_lists_the_mapping_and_skips_a_duplicate_target`, `the_plan_json_handed_to_root_names_the_targets`;
linux: `a_missing_loader_stops_before_anything_is_written`, `a_failing_step_rolls_every_file_back`, `an_unknown_role_is_refused`,
`a_volume_that_is_not_mounted_is_mounted_and_unmounted_again`, `ensure_volume_mounted_refuses_unsafe_devices_and_other_systems`,
`efi_paths_never_leave_the_volume`, `arch_fallback_refuses_a_strange_file_name_and_reports_a_failed_lookup`;
windows/misc: ESP letter mount/unmount, remove dry run, plan validation messages, publish helper, owned paths, verifier sizes, elevated command line.

## Python-only concerns dropped on purpose

`_load_pillow`/`_require_pillow`, `_in_venv`, `_reload_pillow`, `_ensure_graphics_dependencies` and the Pillow re-run
(`PillowRerun`, lines 7056-7200), `_python_version_problem`, `is_monospace_font_available` / font search, the `ctypes`
wrappers as such (their jobs are `System` probes).

## Where the original re-invokes itself (the Rust version takes `self_exe`)

| Original | Rust |
|---|---|
| `run_linux_deploy`: `sudo [-n] -- sys.executable script --_apply-plan <plan.json>` | `linux::run_linux_deploy(.., self_exe, ..)` runs `sudo [-n] -- <self_exe> --_apply-plan <plan.json>` |
| `run_windows_install` -> `_run_elevated(["--_windows-install", <theme dir>, [--refind-zip Z] [--refind-dir D]])` | `windows::run_windows_install(.., self_exe, ..)` |
| `run_windows_remove` -> `_run_elevated(["--_windows-remove"])` | `windows::run_windows_remove(.., self_exe)` |
| `_run_elevated`: `Start-Process sys.executable <script> <args> --_log <log> [--dry-run]` | `windows::run_elevated(ctx, self_exe, args, dry_run)`: `Start-Process <self_exe> <args> --_log <log> [--dry-run]` |
| the child side (`main()` handling `--_apply-plan`, `--_windows-*`, `--_log`) | not in this crate; `plan::deployment_plan_from_json`, `linux::apply_deployment`, `windows::install_theme_windows` / `remove_refind_windows` and `windows::open_child_log` are what it calls |
