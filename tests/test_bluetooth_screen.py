"""Screen detection and Bluetooth-only detection: hardware edge cases, config
precedence and the fallbacks. Everything is fed through fake data, so nothing
here touches the real screen, keyboards or boot-config.json."""

from __future__ import annotations

import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

from tests.test_build_and_deploy_theme import load_subject

LETTER_KEYS = tuple(range(16, 26)) + tuple(range(30, 39))  # Q..P and A..L
MEDIA_KEYS = (113, 114, 115, 163, 164, 165, 166)  # mute, volume, play, next...


def key_bitmap(codes) -> str:
    """The `B: KEY=` value of /proc/bus/input/devices (64-bit words, high first)."""
    value = 0
    for code in codes:
        value |= 1 << code
    words = []
    while value:
        words.append(value & (1 << 64) - 1)
        value >>= 64
    return " ".join(f"{w:016x}" if i else f"{w:x}" for i, w in enumerate(words[::-1]))


def block(bus, name, handlers, ev, keys=None, phys=None, sysfs=None) -> str:
    lines = [f"I: Bus={bus} Vendor=0001 Product=0001 Version=0100", f'N: Name="{name}"']
    if phys:
        lines.append(f"P: Phys={phys}")
    if sysfs:
        lines.append(f"S: Sysfs={sysfs}")
    lines.append(f"H: Handlers={handlers}")
    lines.append(f"B: EV={ev}")
    if keys is not None:
        lines.append(f"B: KEY={key_bitmap(keys)}")
    return "\n".join(lines) + "\n\n"


def keyboard(bus, name="Keyboard", **kwargs) -> str:
    return block(bus, name, "sysrq kbd leds event3", "120013", LETTER_KEYS, **kwargs)


BT_KEYBOARD = keyboard("0005", "Logitech K380")
BT_MOUSE = block("0005", "MX Master 3", "mouse2 event8", "17")


class LinuxKeyboardTests(unittest.TestCase):
    def parse(self, *blocks):
        return load_subject().parse_linux_input_devices("".join(blocks))

    def test_key_bitmap_helper_matches_the_kernel_format(self):
        self.assertEqual(key_bitmap([0]), "1")
        self.assertEqual(key_bitmap([64]), "1 0000000000000000")

    def test_built_in_keyboards_on_host_and_spi_buses_are_wired(self):
        surface = keyboard(
            "0019", "Microsoft Surface Keyboard", sysfs="/devices/platform/surface/0"
        )
        apple = keyboard("001c", "Apple SPI Keyboard", sysfs="/devices/pci0000:00/spi")
        for text in (surface, apple):
            devices = self.parse(BT_MOUSE, text)
            self.assertTrue(devices.wired_keyboard, text)
            self.assertEqual(devices.bluetooth, ("MX Master 3",))

    def test_avrcp_headset_is_not_bluetooth_input(self):
        avrcp = block(
            "0005",
            "WH-1000XM4 (AVRCP)",
            "kbd event12",
            "100003",
            MEDIA_KEYS,
            sysfs="/devices/virtual/input/input12",
        )
        devices = self.parse(avrcp)
        self.assertEqual((devices.bluetooth, devices.wired_keyboard), ((), False))
        # even an AVRCP node that advertises letters is a media remote, not a keyboard
        sneaky = block("0005", "Buds (AVRCP)", "kbd event13", "120013", LETTER_KEYS)
        self.assertEqual(self.parse(sneaky).bluetooth, ())

    def test_bluetooth_keyboard_needs_the_letter_keys(self):
        media_only = block("0005", "BT Remote", "kbd event9", "120013", MEDIA_KEYS)
        self.assertEqual(self.parse(media_only).bluetooth, ())
        self.assertEqual(self.parse(BT_KEYBOARD).bluetooth, ("Logitech K380",))

    def test_usb_media_keys_and_virtual_devices_are_not_a_keyboard(self):
        headset = block(
            "0003", "USB Headset Consumer Control", "kbd event5", "120013", MEDIA_KEYS
        )
        uinput = keyboard("0003", "ydotoold", sysfs="/devices/virtual/input/input30")
        virtual_bus = keyboard("0006", "Virtual keyboard")
        for text in (headset, uinput, virtual_bus):
            self.assertFalse(self.parse(BT_KEYBOARD, text).wired_keyboard, text)

    def test_keyboard_interface_of_a_mouse_receiver_is_not_a_keyboard(self):
        receiver_keyboard = keyboard(
            "0003", "Logitech USB Receiver", phys="usb-0000:00:14.0-2/input0"
        )
        receiver_mouse = block(
            "0003",
            "Logitech USB Receiver Mouse",
            "mouse1 event4",
            "17",
            phys="usb-0000:00:14.0-2/input1",
        )
        devices = self.parse(BT_KEYBOARD, receiver_keyboard, receiver_mouse)
        self.assertFalse(devices.wired_keyboard)
        # the same receiver without a mouse interface is a real keyboard dongle
        self.assertTrue(self.parse(BT_KEYBOARD, receiver_keyboard).wired_keyboard)

    def test_usb_and_laptop_keyboards_are_still_wired(self):
        usb = keyboard("0003", "Corsair K70", phys="usb-0000:00:14.0-3/input0")
        mouse = block(
            "0003", "Mouse", "mouse1 event4", "17", phys="usb-0000:00:14.0-2/input0"
        )
        self.assertTrue(self.parse(BT_KEYBOARD, usb, mouse).wired_keyboard)
        laptop = keyboard("0011", "AT Translated Set 2 keyboard", phys="isa0060/serio0")
        self.assertTrue(self.parse(laptop, BT_MOUSE).wired_keyboard)

    def test_keyboard_with_an_integrated_touchpad_is_a_documented_trade_off(self):
        # A USB keyboard whose touchpad sits on the same port looks exactly like a
        # mouse receiver's boot keyboard (both pass the letter-key checks), so the
        # parser stays conservative: a false "only Bluetooth" costs an auto-boot
        # timeout, a false "wired" would leave a Bluetooth-only PC stuck in the menu.
        phys = "usb-0000:00:14.0-4/input"
        combo_keyboard = keyboard("0003", "Acme Keyboard", phys=phys + "0")
        touchpad = block("0003", "Acme Touchpad", "mouse2 event7", "17", phys=phys + "1")
        self.assertFalse(self.parse(BT_MOUSE, combo_keyboard, touchpad).wired_keyboard)


class WindowsKeyboardTests(unittest.TestCase):
    BT = (
        r"Keyboard|HID\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002046D_PID&B342\9&1"
        "|HID Keyboard Device|{aaaaaaaa-0000-0000-0000-000000000001}"
    )

    def parse(self, *lines):
        return load_subject().parse_windows_input_devices("\n".join((self.BT, *lines)))

    def test_probe_asks_for_the_container_id(self):
        script = load_subject().WINDOWS_INPUT_SCRIPT
        self.assertIn("DEVPKEY_Device_ContainerId", script)

    def test_keyboard_collection_of_a_mouse_container_is_not_a_keyboard(self):
        box = "{bbbbbbbb-0000-0000-0000-000000000002}"
        devices = self.parse(
            rf"Mouse|HID\VID_1532&PID_0084&MI_00\7&1|HID-compliant mouse|{box}",
            rf"Keyboard|HID\VID_9999&PID_0001&MI_01\7&2|HID Keyboard Device|{box}",
        )
        self.assertEqual(devices.bluetooth, ("Bluetooth keyboard",))
        self.assertFalse(devices.wired_keyboard)

    def test_composite_interface_of_a_known_mouse_is_not_a_keyboard(self):
        devices = self.parse(
            r"Mouse|HID\VID_046D&PID_C52B&MI_01&COL01\7&1|HID-compliant mouse|{c-1}",
            r"Keyboard|HID\VID_046D&PID_C52B&MI_00\7&2|HID Keyboard Device|{c-2}",
        )
        self.assertFalse(devices.wired_keyboard)

    def test_real_keyboard_and_unknown_containers_still_count(self):
        other = self.parse(
            r"Mouse|HID\VID_1532&PID_0084&MI_00\7&1|HID-compliant mouse|{c-1}",
            r"Keyboard|HID\VID_046D&PID_C31C\7&2|USB Input Device|{c-2}",
        )
        self.assertTrue(other.wired_keyboard)
        nil = "{00000000-0000-0000-0000-000000000000}"
        empty = self.parse(
            rf"Mouse|HID\VID_1532&PID_0084\7&1|HID-compliant mouse|{nil}",
            rf"Keyboard|ACPI\PNP0303\4&1|Standard PS/2 Keyboard|{nil}",
        )
        self.assertTrue(empty.wired_keyboard)  # an empty ContainerId proves nothing
        old_format = self.parse(r"Keyboard|HID\VID_046D&PID_C52B&MI_00\7&1|HID Keyboard")
        self.assertTrue(old_format.wired_keyboard)  # three-field output still parses

    def test_generic_container_of_built_in_devices_is_not_a_shared_container(self):
        # non-removable devices (laptop PS/2 or I2C keyboard and touchpad) all report
        # the same "everything" container: it proves nothing about being one device
        generic = "00000000-0000-0000-FFFF-FFFFFFFFFFFF"
        for box in (f"{{{generic}}}", generic, f"{{{generic.lower()}}}"):
            devices = self.parse(
                rf"Keyboard|ACPI\PNP0303\4&1|Standard PS/2 Keyboard|{box}",
                rf"Mouse|ACPI\ELAN0501\4&2|I2C touchpad|{box}",
            )
            self.assertEqual(devices.bluetooth, ("Bluetooth keyboard",), box)
            self.assertTrue(devices.wired_keyboard, box)

    def test_virtual_mice_do_not_hide_a_keyboard_in_their_container(self):
        box = "{dddddddd-0000-0000-0000-000000000004}"
        for prefix in ("ROOT", "SWD", "TERMINPUT_BUS", "VMBUS"):
            devices = self.parse(
                rf"Mouse|{prefix}\HID_MOUSE\1|Remote mouse|{box}",
                rf"Keyboard|HID\VID_046D&PID_C31C\7&2|USB Input Device|{box}",
            )
            self.assertTrue(devices.wired_keyboard, prefix)

    def test_combo_keyboard_with_a_pointing_device_is_a_documented_trade_off(self):
        # A keyboard that shares its container (or VID/PID interface) with a mouse
        # is treated as the mouse's own keyboard collection: gaming mice and
        # receivers expose one, and nothing tells the two cases apart. The price
        # is a false "only Bluetooth" (an extra auto-boot timeout when it was 0).
        box = "{eeeeeeee-0000-0000-0000-000000000005}"
        combo = self.parse(
            rf"Mouse|HID\VID_046D&PID_C52B&MI_01&COL01\7&1|HID-compliant mouse|{box}",
            rf"Keyboard|HID\VID_046D&PID_C52B&MI_00\7&2|HID Keyboard Device|{box}",
        )
        self.assertFalse(combo.wired_keyboard)
        subject = load_subject()
        _, notes = subject.apply_bluetooth_policy(
            dict(subject.default_options(), **{"refind.timeout": 0}), "auto", combo
        )
        self.assertTrue(any("Bluetooth-only" in note for note in notes))


class DetectInputDevicesTests(unittest.TestCase):
    def test_windows_listing_is_parsed(self):
        subject = load_subject()
        seen = []

        def runner(command):
            seen.append(command)
            listing = (
                r"Mouse|HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&02046D\8&2"
                "|HID-compliant mouse|{c-1}\n"
            )
            return SimpleNamespace(returncode=0, stdout=listing, stderr="")

        devices = subject.detect_input_devices("Windows", runner)
        self.assertEqual(devices, subject.InputDevices(("Bluetooth mouse",), False))
        self.assertEqual(seen[0][0], "powershell")

    def test_failed_powershell_leaves_the_menu_alone(self):
        subject = load_subject()
        runner = MagicMock(return_value=SimpleNamespace(returncode=1, stdout="x"))
        self.assertIsNone(subject.detect_input_devices("windows", runner))
        runner = MagicMock(side_effect=OSError("no powershell"))
        self.assertIsNone(subject.detect_input_devices("windows", runner))

    def test_linux_reads_proc_and_survives_errors(self):
        subject = load_subject()
        with patch.object(Path, "read_text", return_value=BT_KEYBOARD + BT_MOUSE):
            devices = subject.detect_input_devices("Linux")
        self.assertEqual(devices.bluetooth, ("Logitech K380", "MX Master 3"))
        with patch.object(Path, "read_text", side_effect=OSError("denied")):
            self.assertIsNone(subject.detect_input_devices("linux"))

    def test_unsupported_system_is_unknown(self):
        self.assertIsNone(load_subject().detect_input_devices("freebsd"))


class PolicyTests(unittest.TestCase):
    def setUp(self):
        self.subject = load_subject()
        self.only_bt = self.subject.InputDevices(("K380",), wired_keyboard=False)

    def options(self, **changes):
        return dict(self.subject.default_options(), **changes)

    def test_user_timeout_is_kept(self):
        adjusted, notes = self.subject.apply_bluetooth_policy(
            self.options(**{"refind.timeout": 5}), "auto", self.only_bt
        )
        self.assertEqual(adjusted["refind.timeout"], 5)
        self.assertIn("BT INPUT: OFFLINE PRE-BOOT // AUTO-BOOT 5s", adjusted["hud.custom_lines"])
        self.assertTrue(any("after 5 s" in note for note in notes))

    def test_negative_timeout_boots_immediately(self):
        adjusted, notes = self.subject.apply_bluetooth_policy(
            self.options(**{"refind.timeout": -1}), "auto", self.only_bt
        )
        self.assertEqual(
            adjusted["hud.custom_lines"], ("BT INPUT: OFFLINE PRE-BOOT // AUTO-BOOT",)
        )
        self.assertTrue(any("immediately" in note for note in notes))

    def test_on_forces_the_safe_menu_even_with_a_wired_keyboard(self):
        wired = self.subject.InputDevices(("K380",), wired_keyboard=True)
        adjusted, _ = self.subject.apply_bluetooth_policy(
            self.options(**{"refind.timeout": 0}), "on", wired
        )
        self.assertEqual(adjusted["refind.timeout"], self.subject.BLUETOOTH_SAFE_TIMEOUT)
        self.assertEqual(adjusted["refind.default_selection"], "+")

    def test_hint_is_not_duplicated(self):
        options = self.options(**{"refind.timeout": 0})
        once, _ = self.subject.apply_bluetooth_policy(options, "auto", self.only_bt)
        twice, _ = self.subject.apply_bluetooth_policy(once, "auto", self.only_bt)
        self.assertEqual(twice["hud.custom_lines"], once["hud.custom_lines"])
        self.assertEqual(len(twice["hud.custom_lines"]), 1)

    def test_full_hud_says_the_hint_was_skipped(self):
        options = self.options(**{"hud.custom_lines": ("a", "b", "c", "d")})
        adjusted, notes = self.subject.apply_bluetooth_policy(
            options, "auto", self.only_bt
        )
        self.assertEqual(adjusted["hud.custom_lines"], ("a", "b", "c", "d"))
        self.assertTrue(any("hud.custom_lines" in n and "skipped" in n for n in notes))

    def test_roomy_hud_adds_no_skip_note(self):
        _, notes = self.subject.apply_bluetooth_policy(
            self.options(), "auto", self.only_bt
        )
        self.assertFalse(any("skipped" in note for note in notes))


class SnapTests(unittest.TestCase):
    def test_small_screens_use_the_smallest_theme(self):
        subject = load_subject()
        R = subject.Resolution
        for size in ((1024, 600), (1024, 768), (1280, 600), (800, 480)):
            self.assertEqual(subject.snap_resolution(*size), R(1280, 720), size)

    def test_portrait_panels_are_rotated_first(self):
        subject = load_subject()
        R = subject.Resolution
        self.assertEqual(subject.snap_resolution(800, 1280), R(1280, 720))
        self.assertEqual(subject.snap_resolution(1200, 1920), R(1920, 1080))
        self.assertEqual(subject.snap_resolution(1080, 1920), R(1920, 1080))

    def test_nonsense_sizes_are_unknown(self):
        subject = load_subject()
        self.assertIsNone(subject.snap_resolution(0, 0))
        self.assertIsNone(subject.snap_resolution(-1, 1080))

    def test_a_small_detected_screen_is_not_thrown_away(self):
        subject = load_subject()
        with patch.object(subject, "_linux_screen_size", return_value=(800, 1280)):
            self.assertEqual(
                subject.detect_screen_resolution("linux"), subject.Resolution(1280, 720)
            )


class DetectScreenTests(unittest.TestCase):
    def test_windows_goes_through_the_win32_probe(self):
        subject = load_subject()
        with patch.object(subject, "_windows_screen_size", return_value=(1366, 768)):
            self.assertEqual(
                subject.detect_screen_resolution("Windows"), subject.Resolution(1280, 720)
            )

    def test_unknown_system_and_failed_probe_are_none(self):
        subject = load_subject()
        self.assertIsNone(subject.detect_screen_resolution("freebsd"))
        with patch.object(subject, "_windows_screen_size", return_value=None):
            self.assertIsNone(subject.detect_screen_resolution("windows"))

    def test_linux_without_usable_connectors_is_unknown(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            drm = Path(raw)
            self.assertIsNone(subject._linux_screen_size(drm))  # no connectors at all
            for name, status, modes in (
                ("card0-DP-1", "disconnected", "1920x1080\n"),
                ("card0-HDMI-A-1", "connected", ""),  # empty modes file
                ("card0-DP-2", "connected", "garbage\n"),
            ):
                (drm / name).mkdir()
                (drm / name / "status").write_text(status + "\n")
                (drm / name / "modes").write_text(modes)
            (drm / "card0-DP-3").mkdir()  # no files to read
            self.assertIsNone(subject._linux_screen_size(drm))

    def test_interlaced_mode_suffix_is_understood(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            drm = Path(raw) / "card0-HDMI-A-1"
            drm.mkdir()
            (drm / "status").write_text("connected\n")
            (drm / "modes").write_text("1920x1080i\n")
            self.assertEqual(subject._linux_screen_size(drm.parent), (1920, 1080))

    def test_windows_probe_reports_pixels_or_nothing(self):
        subject = load_subject()
        user32 = SimpleNamespace(
            SetProcessDPIAware=MagicMock(),
            GetSystemMetrics=lambda index: (1920, 1080)[index],
        )
        fake = SimpleNamespace(windll=SimpleNamespace(user32=user32))
        with patch.dict("sys.modules", {"ctypes": fake}):
            self.assertEqual(subject._windows_screen_size(), (1920, 1080))
            user32.SetProcessDPIAware.assert_called_once()
            user32.GetSystemMetrics = lambda index: 0
            self.assertIsNone(subject._windows_screen_size())
        with patch.dict("sys.modules", {"ctypes": SimpleNamespace()}):  # no windll
            self.assertIsNone(subject._windows_screen_size())


class MainHarness(unittest.TestCase):
    """Runs main() up to build_theme with detection and devices faked."""

    def setUp(self):
        self.subject = load_subject()

    def run_main(self, argv, config=None, screen=None, devices=None):
        subject = self.subject
        seen = {}

        def build(_source, _output, resolution, *_args, **kwargs):
            seen["resolution"] = resolution
            seen["options"] = kwargs["options"]
            raise subject.ThemeError("stop after choosing the options")

        screen_probe = MagicMock(return_value=screen)
        device_probe = MagicMock(return_value=devices)
        with tempfile.TemporaryDirectory() as raw:
            if config is None:
                argv = ["--no-config", *argv]
            else:
                path = Path(raw) / "config.json"
                path.write_text(json.dumps(config), encoding="utf-8")
                argv = ["--config", str(path), *argv]
            with (
                patch.object(subject, "detect_screen_resolution", screen_probe),
                patch.object(subject, "detect_input_devices", device_probe),
                patch.object(subject, "_ensure_graphics_dependencies"),
                patch.object(
                    subject, "detect_hardware", return_value=subject.HardwareInfo()
                ),
                patch.object(subject, "build_theme", side_effect=build),
                contextlib.redirect_stdout(io.StringIO()) as out,
            ):
                code = subject.main(argv)
        return SimpleNamespace(
            subject=subject, code=code, out=out.getvalue(), screen=screen_probe,
            devices=device_probe, **seen,
        )


class ScreenPrecedenceTests(MainHarness):
    def test_config_resolution_wins_over_detection(self):
        subject = self.subject
        detected = subject.Resolution(1920, 1080)
        for config in (
            {"layout": {"resolution": "1280x720"}},
            {"layout.resolution": "1280x720"},
        ):
            run = self.run_main(["--build-only"], config, screen=detected)
            self.assertEqual(run.resolution, subject.Resolution(1280, 720))
            run.screen.assert_not_called()

    def test_explicit_4k_in_the_config_also_wins(self):
        subject = self.subject
        run = self.run_main(
            ["--build-only"],
            {"layout": {"resolution": "3840x2160"}},
            screen=subject.Resolution(1920, 1080),
        )
        self.assertEqual(run.resolution, subject.Resolution(3840, 2160))
        run.screen.assert_not_called()

    def test_config_without_resolution_still_detects(self):
        subject = self.subject
        run = self.run_main(
            ["--build-only"],
            {"hud": {"custom_lines": ["X"]}},
            screen=subject.Resolution(1920, 1080),
        )
        self.assertEqual(run.resolution, subject.Resolution(1920, 1080))
        self.assertIn("screen: ", run.out)

    def test_undetectable_screen_falls_back_to_4k(self):
        subject = self.subject
        run = self.run_main(["--build-only"], screen=None)
        self.assertEqual(run.resolution, subject.Resolution(3840, 2160))
        self.assertNotIn("(detected", run.out)

    def test_command_line_beats_config_and_detection(self):
        subject = self.subject
        run = self.run_main(
            ["--build-only", "--resolution", "2560x1440"],
            {"layout": {"resolution": "1280x720"}},
            screen=subject.Resolution(1920, 1080),
        )
        self.assertEqual(run.resolution, subject.Resolution(2560, 1440))
        run.screen.assert_not_called()

    def test_check_config_shows_the_detected_screen_like_a_build(self):
        subject = self.subject
        run = self.run_main(
            ["--check-config"], screen=subject.Resolution(1920, 1080)
        )
        self.assertEqual(run.code, 0)
        run.screen.assert_called_once()
        self.assertIn("resolution: 1920x1080", run.out)
        self.assertIn("resolution 1920 1080", run.out)  # the theme.conf line
        self.assertIn("screen: 1920x1080 (detected", run.out)
        self.assertIn("configuration OK", run.out)

    def test_check_config_keeps_the_same_precedence_as_a_build(self):
        subject = self.subject
        detected = subject.Resolution(1920, 1080)
        configured = self.run_main(
            ["--check-config"], {"layout": {"resolution": "1280x720"}}, screen=detected
        )
        self.assertIn("resolution: 1280x720", configured.out)
        configured.screen.assert_not_called()
        explicit = self.run_main(
            ["--check-config", "--resolution", "2560x1440"],
            {"layout": {"resolution": "1280x720"}},
            screen=detected,
        )
        self.assertIn("resolution: 2560x1440", explicit.out)
        explicit.screen.assert_not_called()

    def test_undetectable_screen_says_which_default_is_used(self):
        for argv in (["--build-only"], ["--check-config"]):
            run = self.run_main(argv, screen=None)
            self.assertEqual(run.code, 0 if argv == ["--check-config"] else 2)
            self.assertIn("could not detect the screen", run.out)
            self.assertIn("3840x2160", run.out)
            self.assertIn("--resolution", run.out)
            self.assertIn("layout.resolution", run.out)

    def test_no_default_note_when_the_size_was_chosen(self):
        subject = self.subject
        for argv, config in (
            (["--build-only", "--resolution", "1280x720"], None),
            (["--build-only"], {"layout": {"resolution": "1280x720"}}),
        ):
            run = self.run_main(argv, config, screen=None)
            self.assertNotIn("could not detect", run.out)
        found = self.run_main(["--build-only"], screen=subject.Resolution(1920, 1080))
        self.assertNotIn("could not detect", found.out)

    def test_resolution_texts_say_the_screen_is_snapped_not_native(self):
        subject = self.subject
        help_text = " ".join(subject.create_parser(Path(".")).format_help().split())
        self.assertIn("closest supported", help_text)
        self.assertNotIn("native resolution", help_text)
        spec = subject.OPTION_BY_KEY["layout.resolution"]
        self.assertIn("najbli\u017csz", spec.help)
        self.assertNotIn("Natywna", spec.help)


class SaveOptionsTests(unittest.TestCase):
    def saved(self, existing, **kwargs):
        subject = load_subject()
        options = subject.default_options()
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "boot-config.json"
            if existing is not None:
                path.write_text(json.dumps(existing), encoding="utf-8")
            subject.save_options(options, path, **kwargs)
            return json.loads(path.read_text(encoding="utf-8")), subject

    def test_default_resolution_is_not_written_for_a_fresh_file(self):
        data, _ = self.saved(None)
        self.assertNotIn("layout", data)

    def test_explicit_4k_survives_a_resave(self):
        data, subject = self.saved({"layout": {"resolution": "3840x2160"}})
        self.assertEqual(data["layout"]["resolution"], "3840x2160")
        # and the next run therefore does not detect the screen
        flat = subject._flatten(data)
        self.assertIn("layout.resolution", flat)

    def test_caller_can_pin_the_resolution(self):
        data, _ = self.saved(None, keep=("layout.resolution",))
        self.assertEqual(data["layout"]["resolution"], "3840x2160")

    def test_unreadable_existing_file_is_ignored(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "boot-config.json"
            path.write_text("{ not json", encoding="utf-8")
            subject.save_options(subject.default_options(), path)
            self.assertNotIn("layout", json.loads(path.read_text(encoding="utf-8")))


class BluetoothPrecedenceTests(MainHarness):
    def setUp(self):
        super().setUp()
        self.only_bt = self.subject.InputDevices(("K380",), wired_keyboard=False)

    def test_command_line_mode_beats_the_config(self):
        config = {"refind": {"timeout": 0}, "input": {"bluetooth": "off"}}
        forced = self.run_main(
            ["--build-only", "--bluetooth", "on"], config, devices=self.only_bt
        )
        self.assertEqual(forced.options["refind.timeout"], 10)
        forced.devices.assert_not_called()  # "on" does not need to look
        config["input"]["bluetooth"] = "on"
        muted = self.run_main(
            ["--build-only", "--bluetooth", "off"], config, devices=self.only_bt
        )
        self.assertEqual(muted.options["refind.timeout"], 0)

    def test_config_mode_is_used_without_the_flag(self):
        config = {"refind": {"timeout": 0}, "input": {"bluetooth": "on"}}
        run = self.run_main(["--build-only"], config, devices=None)
        self.assertEqual(run.options["refind.timeout"], 10)

    def test_auto_mode_looks_at_the_devices(self):
        config = {"refind": {"timeout": 0}}
        run = self.run_main(["--build-only"], config, devices=self.only_bt)
        run.devices.assert_called_once()
        self.assertEqual(run.options["refind.timeout"], 10)
        unknown = self.run_main(["--build-only"], config, devices=None)
        self.assertEqual(unknown.options["refind.timeout"], 0)

    def test_undetectable_input_tells_the_user_to_force_the_mode(self):
        config = {"refind": {"timeout": 0}}
        run = self.run_main(["--build-only"], config, devices=None)
        self.assertEqual(run.options["refind.timeout"], 0)
        self.assertIn("bluetooth: could not list the keyboards", run.out)
        self.assertIn("--bluetooth on", run.out)
        forced = self.run_main(["--build-only", "--bluetooth", "on"], config)
        self.assertNotIn("could not list", forced.out)
        muted = self.run_main(["--build-only", "--bluetooth", "off"], config)
        self.assertNotIn("could not list", muted.out)
        self.assertNotIn("bluetooth:", muted.out)
        found = self.run_main(
            ["--build-only"], config, devices=self.subject.InputDevices()
        )
        self.assertNotIn("could not list", found.out)

    def test_policy_note_for_unlistable_devices_is_only_for_auto(self):
        subject = self.subject
        options = dict(subject.default_options())
        _, notes = subject.apply_bluetooth_policy(options, "auto", None)
        self.assertEqual(len(notes), 1)
        self.assertIn("--bluetooth on", notes[0])
        for mode in ("on", "off"):
            _, notes = subject.apply_bluetooth_policy(options, mode, None)
            self.assertFalse(any("could not list" in n for n in notes), mode)


class CheckConfigPolicyTests(MainHarness):
    """--check-config prints the theme.conf a build would install."""

    def setUp(self):
        super().setUp()
        self.only_bt = self.subject.InputDevices(("K380",), wired_keyboard=False)
        self.config = {"refind": {"timeout": 0}}

    def test_bluetooth_only_pc_gets_the_safe_menu_in_the_preview(self):
        run = self.run_main(["--check-config"], self.config, devices=self.only_bt)
        self.assertEqual(run.code, 0)
        run.devices.assert_called_once()
        self.assertIn("\ntimeout 10\n", run.out)
        self.assertIn('\ndefault_selection "+"', run.out)

    def test_policy_notes_come_before_the_theme_conf(self):
        run = self.run_main(["--check-config"], self.config, devices=self.only_bt)
        note = run.out.index("bluetooth: boot menu set up for a Bluetooth-only PC")
        self.assertLess(note, run.out.index("\ntimeout 10\n"))
        self.assertLess(note, run.out.index("\nresolution 3840"))
        self.assertLess(
            run.out.index("\ntimeout 10\n"), run.out.index("configuration OK")
        )

    def test_forced_and_disabled_modes_apply_in_the_preview(self):
        forced = self.run_main(
            ["--check-config", "--bluetooth", "on"], self.config, devices=None
        )
        forced.devices.assert_not_called()
        self.assertIn("\ntimeout 10\n", forced.out)
        muted = self.run_main(
            ["--check-config", "--bluetooth", "off"], self.config, devices=self.only_bt
        )
        muted.devices.assert_not_called()
        self.assertIn("\ntimeout 0\n", muted.out)
        self.assertNotIn("bluetooth:", muted.out)

    def test_preview_and_build_use_the_same_options(self):
        config = {"refind": {"timeout": 0}, "input": {"bluetooth": "on"}}
        built = self.run_main(["--build-only"], config, devices=None)
        previewed = self.run_main(["--check-config"], config, devices=None)
        self.assertEqual(built.options["refind.timeout"], 10)
        self.assertIn("\ntimeout 10\n", previewed.out)
        self.assertIn('\ndefault_selection "+"', previewed.out)

    def test_undetectable_input_is_reported_in_the_preview_too(self):
        run = self.run_main(["--check-config"], self.config, devices=None)
        self.assertIn("could not list the keyboards", run.out)
        self.assertIn("\ntimeout 0\n", run.out)


class MainOrderTests(unittest.TestCase):
    """What main() does before it prints anything, and what it skips."""

    def test_apply_plan_child_neither_probes_the_screen_nor_the_input(self):
        subject = load_subject()
        screen_probe = MagicMock(return_value=None)
        device_probe = MagicMock(return_value=None)
        with tempfile.TemporaryDirectory() as raw:
            plan = Path(raw) / "plan.json"
            plan.write_text("{}", encoding="utf-8")
            with (
                patch.object(subject, "detect_screen_resolution", screen_probe),
                patch.object(subject, "detect_input_devices", device_probe),
                patch.object(subject, "_ensure_graphics_dependencies") as deps,
                patch.object(subject, "deployment_plan_from_json") as parse,
                patch.object(subject, "apply_deployment") as apply,
                contextlib.redirect_stdout(io.StringIO()) as out,
            ):
                code = subject.main(["--no-config", "--_apply-plan", str(plan)])
        self.assertEqual(code, 0)
        apply.assert_called_once_with(parse.return_value)
        screen_probe.assert_not_called()
        device_probe.assert_not_called()
        deps.assert_not_called()
        self.assertNotIn("screen:", out.getvalue())
        self.assertIn("deployment completed", out.getvalue())

    def test_pillow_rerun_happens_before_anything_is_printed(self):
        # the re-run child prints everything again: the parent must not have
        subject = load_subject()
        screen_probe = MagicMock(return_value=subject.Resolution(1920, 1080))
        with tempfile.TemporaryDirectory() as raw:
            config = Path(raw) / "config.json"
            config.write_text("{}", encoding="utf-8")
            with (
                patch.object(subject, "detect_screen_resolution", screen_probe),
                patch.object(subject, "detect_input_devices", return_value=None),
                patch.object(
                    subject,
                    "_ensure_graphics_dependencies",
                    side_effect=subject.PillowRerun(5),
                ),
                contextlib.redirect_stdout(io.StringIO()) as out,
            ):
                code = subject.main(["--config", str(config), "--build-only"])
        self.assertEqual(code, 5)
        self.assertEqual(out.getvalue(), "")
        screen_probe.assert_not_called()

    def test_check_config_does_not_install_graphics_dependencies(self):
        subject = load_subject()
        with (
            patch.object(subject, "detect_screen_resolution", return_value=None),
            patch.object(subject, "detect_input_devices", return_value=None),
            patch.object(subject, "_ensure_graphics_dependencies") as deps,
            contextlib.redirect_stdout(io.StringIO()),
        ):
            code = subject.main(["--no-config", "--check-config"])
        self.assertEqual(code, 0)
        deps.assert_not_called()


if __name__ == "__main__":
    unittest.main()
