"""Installing on other people's PCs: paths with spaces, missing Pillow,
screens other than 4K and Bluetooth-only keyboards."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path, PureWindowsPath
from types import SimpleNamespace
from unittest.mock import patch

from tests.test_build_and_deploy_theme import load_subject

LINUX_INPUT = """\
I: Bus=0019 Vendor=0000 Product=0001 Version=0000
N: Name="Power Button"
H: Handlers=kbd event0
B: EV=3

I: Bus=0005 Vendor=046d Product=b342 Version=0001
N: Name="Logitech K380"
H: Handlers=sysrq kbd leds event7
B: EV=12001f
B: KEY=1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe

I: Bus=0005 Vendor=046d Product=b034 Version=0001
N: Name="MX Master 3"
H: Handlers=mouse2 event8
B: EV=17
"""
LAPTOP_KEYBOARD = """
I: Bus=0011 Vendor=0001 Product=0001 Version=ab83
N: Name="AT Translated Set 2 keyboard"
H: Handlers=sysrq kbd leds event3
B: EV=120013
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe
"""


class ElevationTests(unittest.TestCase):
    def test_command_line_survives_spaces_and_apostrophes(self):
        subject = load_subject()
        script = subject.elevation_script(
            r"C:\Users\O'Brien\Python\python.exe",
            [
                r"C:\Users\Jan Kowalski\pliki do boot\build_and_deploy_theme.py",
                "--_log",
                "x y.log",
            ],
        )
        self.assertIn(r"-FilePath 'C:\Users\O''Brien\Python\python.exe'", script)
        self.assertIn(
            '-ArgumentList \'"C:\\Users\\Jan Kowalski\\pliki do boot\\build_and_deploy_theme.py" '
            '--_log "x y.log"\'',
            script,
        )
        self.assertIn("exit 1223", script)  # a cancelled UAC prompt is not success

    def test_cancelled_uac_reports_nothing_changed(self):
        subject = load_subject()
        with patch.object(
            subject,
            "_powershell",
            return_value=SimpleNamespace(returncode=1223, stdout="", stderr=""),
        ):
            with self.assertRaisesRegex(subject.ThemeError, "Nothing was changed"):
                subject._run_elevated(["--_windows-remove"], dry_run=True)

    def test_refind_dir_is_passed_to_the_elevated_child(self):
        subject = load_subject()
        calls = []
        args = SimpleNamespace(
            refind_dir=Path("S:/EFI/refind"), refind_zip=None, dry_run=False
        )
        with (
            patch.object(subject, "_windows_is_admin", return_value=False),
            patch.object(
                subject,
                "_run_elevated",
                side_effect=lambda arguments, dry_run: calls.append(arguments),
            ),
            patch.object(
                subject,
                "install_theme_windows",
                side_effect=AssertionError("must not write without admin rights"),
            ),
        ):
            subject.run_windows_install(SimpleNamespace(output_dir=Path("dist")), args)
        self.assertIn("--refind-dir", calls[0])


class ScreenTests(unittest.TestCase):
    def test_snap_picks_the_largest_theme_that_fits(self):
        subject = load_subject()
        R = subject.Resolution
        self.assertEqual(subject.snap_resolution(1920, 1080), R(1920, 1080))
        self.assertEqual(subject.snap_resolution(2560, 1600), R(2560, 1440))
        self.assertEqual(subject.snap_resolution(1366, 768), R(1280, 720))
        self.assertEqual(subject.snap_resolution(3440, 1440), R(2560, 1440))
        self.assertEqual(subject.snap_resolution(1024, 600), R(1280, 720))  # too small

    def test_linux_prefers_the_internal_panel(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            drm = Path(raw)
            for name, status, modes in (
                ("card1-HDMI-A-1", "connected", "3840x2160\n"),
                ("card1-eDP-1", "connected", "1920x1200\n1600x900\n"),
                ("card1-DP-2", "disconnected", ""),
            ):
                (drm / name).mkdir()
                (drm / name / "status").write_text(status + "\n")
                (drm / name / "modes").write_text(modes)
            self.assertEqual(subject._linux_screen_size(drm), (1920, 1200))

    def test_main_uses_the_detected_screen(self):
        subject = load_subject()
        seen = []

        def build(_source, _output, resolution, *_args, **_kwargs):
            seen.append(resolution)
            raise subject.ThemeError("stop after choosing the resolution")

        with (
            patch.object(
                subject,
                "detect_screen_resolution",
                return_value=subject.Resolution(1920, 1080),
            ),
            patch.object(subject, "_ensure_graphics_dependencies"),
            patch.object(
                subject, "detect_hardware", return_value=subject.HardwareInfo()
            ),
            patch.object(subject, "detect_input_devices", return_value=None),
            patch.object(subject, "build_theme", side_effect=build),
        ):
            self.assertEqual(subject.main(["--no-config", "--build-only"]), 2)
            subject.main(["--no-config", "--build-only", "--resolution", "2560x1440"])
        self.assertEqual(
            seen, [subject.Resolution(1920, 1080), subject.Resolution(2560, 1440)]
        )


class BluetoothTests(unittest.TestCase):
    def test_linux_bluetooth_only_desktop(self):
        subject = load_subject()
        devices = subject.parse_linux_input_devices(LINUX_INPUT)
        self.assertEqual(devices.bluetooth, ("Logitech K380", "MX Master 3"))
        self.assertFalse(devices.wired_keyboard)  # the power button is not a keyboard

    def test_linux_laptop_keyboard_counts_as_wired(self):
        subject = load_subject()
        devices = subject.parse_linux_input_devices(LINUX_INPUT + LAPTOP_KEYBOARD)
        self.assertTrue(devices.wired_keyboard)

    def test_windows_device_classes(self):
        subject = load_subject()
        listing = "\n".join(
            (
                r"Keyboard|HID\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002046D_PID&B342\9&1|HID Keyboard Device",
                r"Mouse|HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&02046D\8&2|HID-compliant mouse",
                r"Keyboard|ROOT\RDP_KBD\0000|Terminal Server Keyboard Driver",
            )
        )
        devices = subject.parse_windows_input_devices(listing)
        self.assertEqual(devices.bluetooth, ("Bluetooth keyboard", "Bluetooth mouse"))
        self.assertFalse(devices.wired_keyboard)
        wired = subject.parse_windows_input_devices(
            listing
            + "\n"
            + r"Keyboard|HID\VID_046D&PID_C52B&MI_00\7&1|HID Keyboard Device"
        )
        self.assertTrue(wired.wired_keyboard)

    def test_bluetooth_only_pc_never_waits_forever(self):
        subject = load_subject()
        options = subject.default_options()
        options["refind.timeout"] = 0
        devices = subject.InputDevices(("Logitech K380",), wired_keyboard=False)
        adjusted, notes = subject.apply_bluetooth_policy(options, "auto", devices)
        self.assertEqual(adjusted["refind.timeout"], subject.BLUETOOTH_SAFE_TIMEOUT)
        self.assertEqual(adjusted["refind.default_selection"], "+")
        self.assertTrue(any("USB keyboard" in note for note in notes))
        conf = subject.render_theme_conf(adjusted, subject.Resolution(1920, 1080))
        self.assertIn("timeout 10", conf)
        self.assertIn('default_selection "+"', conf)
        hint = "BT INPUT: OFFLINE PRE-BOOT // AUTO-BOOT 10s"
        self.assertEqual(adjusted["hud.custom_lines"], (hint,))
        hud = subject.hud_text_lines(subject.HardwareInfo(), adjusted)
        self.assertEqual(hud[-1], hint)  # shown on the boot screen
        _, errors, _ = subject.validate_options(subject.nest_options(adjusted))
        self.assertEqual(errors, [])

    def test_boot_screen_hint_respects_a_full_hud(self):
        subject = load_subject()
        options = subject.default_options()
        options["hud.custom_lines"] = ("a", "b", "c", "d")
        devices = subject.InputDevices(("K380",), wired_keyboard=False)
        adjusted, _ = subject.apply_bluetooth_policy(options, "auto", devices)
        self.assertEqual(adjusted["hud.custom_lines"], ("a", "b", "c", "d"))

    def test_user_choices_are_kept(self):
        subject = load_subject()
        options = subject.default_options()
        options["refind.default_selection"] = "CachyOS"
        devices = subject.InputDevices(("K380",), wired_keyboard=False)
        adjusted, _ = subject.apply_bluetooth_policy(options, "auto", devices)
        self.assertEqual(adjusted["refind.default_selection"], "CachyOS")
        self.assertEqual(adjusted["refind.timeout"], 10)
        off, notes = subject.apply_bluetooth_policy(
            dict(options, **{"refind.timeout": 0}), "off", devices
        )
        self.assertEqual((off["refind.timeout"], notes), (0, []))

    def test_wired_keyboard_or_unknown_devices_change_nothing(self):
        subject = load_subject()
        options = dict(subject.default_options(), **{"refind.timeout": 0})
        with_wired = subject.InputDevices(("K380",), wired_keyboard=True)
        self.assertEqual(
            subject.apply_bluetooth_policy(options, "auto", with_wired)[0], options
        )
        unknown, notes = subject.apply_bluetooth_policy(options, "auto", None)
        self.assertEqual(unknown, options)  # nothing changes, but the user is told
        self.assertEqual(len(notes), 1)
        self.assertIn("--bluetooth on", notes[0])
        forced, _ = subject.apply_bluetooth_policy(options, "on", None)
        self.assertEqual(forced["refind.timeout"], subject.BLUETOOTH_SAFE_TIMEOUT)

    def test_option_is_validated(self):
        subject = load_subject()
        options, errors, _ = subject.validate_options({"input": {"bluetooth": "on"}})
        self.assertEqual((options["input.bluetooth"], errors), ("on", []))
        _, errors, _ = subject.validate_options({"input": {"bluetooth": "maybe"}})
        self.assertTrue(errors)


class PillowBootstrapTests(unittest.TestCase):
    def test_windows_installs_pillow_with_this_python(self):
        subject = load_subject()
        commands = []

        def pip(command):
            commands.append(command)
            return subprocess.CompletedProcess(command, 0)

        with (
            patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")),
            patch.object(subject.platform, "system", return_value="Windows"),
            patch.object(subject, "_reload_pillow", side_effect=(False, True)),
            patch.object(subject.subprocess, "run", side_effect=pip),
            patch.object(subject, "is_monospace_font_available", return_value=True),
        ):
            subject._ensure_graphics_dependencies()
        self.assertEqual(commands[0][:4], [sys.executable, "-m", "pip", "install"])
        self.assertIn("Pillow", commands[0])

    def test_failed_install_explains_the_exact_command(self):
        subject = load_subject()
        with (
            patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")),
            patch.object(subject.platform, "system", return_value="Windows"),
            patch.object(subject, "_reload_pillow", return_value=False),
            patch.object(
                subject.subprocess,
                "run",
                return_value=subprocess.CompletedProcess([], 1),
            ),
        ):
            with self.assertRaisesRegex(subject.ThemeError, "-m pip install Pillow"):
                subject._ensure_graphics_dependencies()


class SafetyChecksTests(unittest.TestCase):
    def test_system_esp_is_listed_first(self):
        subject = load_subject()
        self.assertIn("Sort-Object { -not $_.IsSystem }", subject.WINDOWS_ESP_SCRIPT)

    def test_unknown_bitlocker_state_is_not_treated_as_off(self):
        subject = load_subject()
        script = subject.WINDOWS_BITLOCKER_PAUSE
        self.assertIn("'InvalidNamespace','InvalidClass','NotFound'", script)
        self.assertIn("throw\n}", script)  # any other query error stops the install

    def test_secure_boot_falls_back_to_the_firmware(self):
        subject = load_subject()
        answers = {"True": True, "False": False, "": None}
        for stdout, expected in answers.items():
            with (
                patch.dict(sys.modules, {"winreg": None}),
                patch.object(
                    subject,
                    "_powershell",
                    return_value=SimpleNamespace(returncode=0, stdout=stdout + "\n"),
                ),
            ):
                self.assertIs(subject.windows_secure_boot_enabled(), expected, stdout)

    def test_font_option_reaches_every_renderer(self):
        subject = load_subject()
        loaded = []
        fake_font = SimpleNamespace(
            truetype=lambda path, size: loaded.append(path) or "font"
        )
        with tempfile.TemporaryDirectory() as raw:
            font = Path(raw) / "mine.ttf"
            font.write_bytes(b"x")
            with (
                patch.object(subject, "PREFERRED_FONT", font),
                patch.object(subject, "ImageFont", fake_font),
            ):
                subject.find_font(None, 12)
            self.assertEqual(loaded, [str(font.resolve())])

    def test_linux_dry_run_installs_nothing(self):
        subject = load_subject()
        args = SimpleNamespace(dry_run=True, refind_dir=None, non_interactive=True)
        with (
            patch.object(subject.platform, "system", return_value="Linux"),
            patch.object(subject, "is_uefi_boot", return_value=True),
            patch.object(
                subject, "missing_linux_dependencies", return_value=["efibootmgr"]
            ),
            patch.object(
                subject,
                "bootstrap_linux_dependencies",
                side_effect=AssertionError("dry run must not install"),
            ),
        ):
            with self.assertRaisesRegex(subject.ThemeError, "nothing was changed"):
                subject.run_linux_deploy(SimpleNamespace(output_dir=Path("dist")), args)


class StaleBootEntryTests(unittest.TestCase):
    """A 'rEFInd' firmware entry left by another disk or a cloned system."""

    REFIND = "{11111111-2222-3333-4444-555555555555}"

    def _run(self, volume: str | None):
        from tests.test_build_and_deploy_theme import (
            BCD_FIRMWARE,
            WindowsRefindInstallTests,
        )

        subject = load_subject()
        first = BCD_FIRMWARE.replace(
            "{9dea862c-5cdd-4e70-acc1-f32b344d4795}\r\n                        "
            + self.REFIND,
            self.REFIND
            + "\r\n                        {9dea862c-5cdd-4e70-acc1-f32b344d4795}",
        )
        self.assertNotEqual(first, BCD_FIRMWARE)  # the fixture whitespace still matches
        runner, calls = WindowsRefindInstallTests()._runner(first)
        # a drive letter on every OS: Path(...).drive is empty on Linux
        refind = PureWindowsPath("S:/EFI/refind")
        with (
            patch.object(subject, "_volume_device", return_value=volume),
            patch.object(
                subject,
                "_refind_marker_loader",
                return_value="\\EFI\\refind\\refind_x64.efi",
            ),
            patch.object(subject, "windows_secure_boot_enabled", return_value=False),
        ):
            subject.ensure_refind_boot_entry(refind, runner=runner)
            drive = refind.drive
        return [c[1:] for c in calls if c[0].casefold().endswith("bcdedit.exe")], drive

    def test_entry_on_another_disk_is_repointed(self):
        bcd, drive = self._run("\\Device\\HarddiskVolume7")
        self.assertIn(("/set", self.REFIND, "device", f"partition={drive}"), bcd)

    def test_entry_on_this_disk_is_left_alone(self):
        bcd, _ = self._run("\\Device\\HarddiskVolume1")
        self.assertEqual(len(bcd), 1)  # only the listing

    def test_unknown_volume_is_left_alone(self):
        bcd, _ = self._run(None)
        self.assertEqual(len(bcd), 1)


class LinuxSecureBootTests(unittest.TestCase):
    def test_unreadable_efivars_fall_back_to_mokutil(self):
        subject = load_subject()
        for stdout, expected in (
            ("SecureBoot enabled\n", True),
            ("SecureBoot disabled\n", False),
            ("EFI variables are not supported\n", None),
        ):
            with (
                tempfile.TemporaryDirectory() as raw,
                patch.object(subject.shutil, "which", return_value="/usr/bin/mokutil"),
                patch.object(
                    subject,
                    "run_command",
                    return_value=subprocess.CompletedProcess([], 0, stdout, ""),
                ),
            ):
                self.assertIs(subject.secure_boot_enabled(Path(raw)), expected, stdout)

    def test_efivar_wins_over_mokutil(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            (Path(raw) / f"SecureBoot-{subject.EFI_GLOBAL}").write_bytes(
                b"\x06\x00\x00\x00\x01"
            )
            with patch.object(
                subject, "run_command", side_effect=AssertionError("not needed")
            ):
                self.assertIs(subject.secure_boot_enabled(Path(raw)), True)


if __name__ == "__main__":
    unittest.main()
