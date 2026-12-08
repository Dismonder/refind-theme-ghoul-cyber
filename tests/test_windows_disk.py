"""Windows disk / boot-chain safety: BitLocker before any boot-chain change, the
Secure Boot check on re-runs, rollback reporting, the boot-screen probe and the
ESP choice. Every system call is faked; nothing touches a real disk or BCD."""

from __future__ import annotations

import contextlib
import io
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path, PureWindowsPath
from types import SimpleNamespace
from unittest.mock import patch

from tests.test_build_and_deploy_theme import BCD_FIRMWARE, NEW_ENTRY, load_subject

REFIND = "{11111111-2222-3333-4444-555555555555}"
BOOTMGR = "{9dea862c-5cdd-4e70-acc1-f32b344d4795}"
LOADER = r"\EFI\refind\refind_x64.efi"
VOLUME1 = "\\Device\\HarddiskVolume1"
VOLUME7 = "\\Device\\HarddiskVolume7"


def install_helper():
    """Fake runner and ESP builders of WindowsRefindInstallTests.

    Imported on demand: a module-level import would make pytest collect (and
    run) that whole class a second time from this file.
    """
    from tests.test_build_and_deploy_theme import WindowsRefindInstallTests

    return WindowsRefindInstallTests()


def refind_first_listing() -> str:
    """BCD_FIRMWARE with the rEFInd entry already first in the display order."""
    first = BCD_FIRMWARE.replace(
        BOOTMGR + "\r\n                        " + REFIND,
        REFIND + "\r\n                        " + BOOTMGR,
    )
    assert first != BCD_FIRMWARE  # the fixture whitespace changed otherwise
    return first


def refind_listing(device: str) -> str:
    """Firmware listing whose rEFInd entry starts from `device` (as bcdedit prints it)."""
    return (
        "Firmware Boot Manager\r\n"
        "---------------------\r\n"
        "identifier              {a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}\r\n"
        f"displayorder            {BOOTMGR}\r\n"
        f"                        {REFIND}\r\n"
        "\r\n"
        "Firmware Application (101fffff)\r\n"
        "-------------------------------\r\n"
        f"identifier              {REFIND}\r\n"
        f"device                  {device}\r\n"
        f"path                    {LOADER}\r\n"
        "description             rEFInd\r\n"
    )


def write_marker(directory: Path, subject) -> None:
    (directory / subject.REFIND_MARKER).write_text(
        json.dumps({"loader": LOADER}), encoding="utf-8"
    )


class BitLockerStateTests(unittest.TestCase):
    """pause_bitlocker with the realistic outcomes of WINDOWS_BITLOCKER_PAUSE."""

    def _pause(self, subject, returncode: int, stdout: str, stderr: str = ""):
        calls = []

        def runner(command):
            calls.append(command)
            return SimpleNamespace(returncode=returncode, stdout=stdout, stderr=stderr)

        with contextlib.redirect_stdout(io.StringIO()):
            subject.pause_bitlocker(runner)
        return calls

    def test_known_states_let_the_install_continue(self):
        subject = load_subject()
        for stdout in ("none\r\n", "off\r\n", "paused\r\n"):
            with self.subTest(stdout=stdout):
                self.assertEqual(len(self._pause(subject, 0, stdout)), 1)

    def test_unknown_state_stops_the_install(self):
        subject = load_subject()
        cases = (
            (1, "none\r\n", ""),  # right word, but the script failed
            (1, "paused\r\n", ""),
            (1, "", "Access denied"),  # Get-CimInstance threw
            (0, "garbage\r\n", ""),
            (0, "", ""),
        )
        for returncode, stdout, stderr in cases:
            with self.subTest(returncode=returncode, stdout=stdout, stderr=stderr):
                with self.assertRaisesRegex(subject.ThemeError, "BitLocker"):
                    self._pause(subject, returncode, stdout, stderr)

    @unittest.skipUnless(sys.platform == "win32", "runs Windows PowerShell")
    def test_failing_cim_query_makes_the_script_exit_non_zero(self):
        subject = load_subject()
        if not shutil.which("powershell"):
            self.skipTest("powershell.exe not found")
        script = "function Get-CimInstance { throw 'boom' }\n" + (
            subject.WINDOWS_BITLOCKER_PAUSE % subject.BITLOCKER_PAUSE_REBOOTS
        )
        result = subject._powershell(script)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("none", (result.stdout or "").casefold())


class BitLockerBeforeBootChainTests(unittest.TestCase):
    """The rEFInd binary is part of the measured boot chain."""

    def setUp(self):
        self.helper = install_helper()
        self.subject = load_subject()
        # the entry exists and is first, so no boot-order change is needed
        patcher = patch.object(self.subject, "_volume_device", return_value=VOLUME1)
        patcher.start()
        self.addCleanup(patcher.stop)

    def _damaged_install(self, raw: str) -> tuple[Path, Path]:
        esp = self.helper._esp(Path(raw))
        target = esp / "EFI" / "refind"
        target.mkdir(parents=True)
        write_marker(target, self.subject)  # marker and entry are left, the binary is gone
        return esp, target

    def test_restoring_the_binary_pauses_bitlocker_even_when_rEFInd_is_first(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp, target = self._damaged_install(raw)
            base, calls = self.helper._runner(refind_first_listing())
            seen = []

            def runner(command):
                if command[0] == "powershell":
                    seen.append((target / "refind_x64.efi").exists())
                return base(command)

            uefi, secure, arch, fetch = self.helper._ready(subject)
            with uefi, secure, arch, fetch:
                subject.install_refind_windows([esp], runner=runner)
            self.assertEqual(seen, [False])  # paused once, before the binary was written
            self.assertEqual((target / "refind_x64.efi").read_bytes(), b"EFI-BINARY")
            self.assertEqual(
                [c[0] for c in self.helper._bcd(calls)], ["/enum"]
            )  # the entry was first already

    def test_fresh_install_pauses_bitlocker_only_once(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp = self.helper._esp(Path(raw))
            runner, calls = self.helper._runner(BCD_FIRMWARE.replace("refind_x64", "x"))
            uefi, secure, arch, fetch = self.helper._ready(subject)
            with uefi, secure, arch, fetch:
                subject.install_refind_windows([esp], runner=runner)
            self.assertEqual(sum(c[0] == "powershell" for c in calls), 1)

    def test_unreadable_bitlocker_state_writes_nothing(self):
        subject = self.subject
        for damaged in (True, False):
            with self.subTest(damaged=damaged), tempfile.TemporaryDirectory() as raw:
                if damaged:
                    esp, target = self._damaged_install(raw)
                else:
                    esp = self.helper._esp(Path(raw))
                    target = esp / "EFI" / "refind"
                base, calls = self.helper._runner(refind_first_listing())

                def runner(command):
                    if command[0] == "powershell":  # Get-CimInstance failed
                        calls.append(tuple(command))
                        return subprocess.CompletedProcess(command, 1, "", "denied")
                    return base(command)

                uefi, secure, arch, fetch = self.helper._ready(subject)
                with uefi, secure, arch, fetch:
                    with self.assertRaisesRegex(subject.ThemeError, "BitLocker"):
                        subject.install_refind_windows([esp], runner=runner)
                self.assertFalse((target / "refind_x64.efi").exists())
                self.assertEqual(self.helper._bcd(calls), [])
                self.assertEqual(target.exists(), damaged)

    def test_dry_run_writes_and_runs_nothing(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp, target = self._damaged_install(raw)
            runner, calls = self.helper._runner(refind_first_listing())
            uefi, secure, arch, fetch = self.helper._ready(subject)
            with uefi, secure, arch, fetch, contextlib.redirect_stdout(io.StringIO()):
                subject.install_refind_windows([esp], dry_run=True, runner=runner)
            self.assertEqual(calls, [])
            self.assertFalse((target / "refind_x64.efi").exists())


class SecureBootOnRerunTests(unittest.TestCase):
    """ensure_refind_boot_entry is also the path of an already installed rEFInd."""

    def _ensure(self, listing: str, secure, **kwargs):
        subject = load_subject()
        helper = install_helper()
        runner, calls = helper._runner(listing)
        out = io.StringIO()
        error = None
        with (
            patch.object(subject, "_volume_device", return_value=VOLUME1),
            patch.object(subject, "_refind_marker_loader", return_value=LOADER),
            patch.object(subject, "windows_secure_boot_enabled", return_value=secure),
            contextlib.redirect_stdout(out),
        ):
            try:
                subject.ensure_refind_boot_entry(
                    PureWindowsPath("S:/EFI/refind"), runner=runner, **kwargs
                )
            except subject.ThemeError as exc:
                error = exc
        return calls, out.getvalue(), error

    def test_secure_boot_on_blocks_the_boot_order_change(self):
        for dry_run in (False, True):
            with self.subTest(dry_run=dry_run):
                calls, _, error = self._ensure(BCD_FIRMWARE, True, dry_run=dry_run)
                self.assertIsNotNone(error)
                self.assertIn("Secure Boot is ON", str(error))
                self.assertIn("boot order was not changed", str(error))
                self.assertIn("shutdown /r /fw /t 0", str(error))
                self.assertTrue(calls[0][0].casefold().endswith("bcdedit.exe"))
                self.assertFalse(any("/set" in c for c in calls))
                programs = [c[0] for c in calls[1:]]
                if dry_run:
                    # nothing is paused, the user is told to do it
                    self.assertEqual(programs, [])
                    self.assertIn("Turn BitLocker off", str(error))
                else:
                    # turning Secure Boot off changes the TPM measurements:
                    # BitLocker is paused before the user goes into the firmware
                    self.assertEqual(programs, ["powershell"])
                    self.assertNotIn("Turn BitLocker off", str(error))

    def test_rEFInd_that_is_first_already_warns_with_secure_boot_on(self):
        calls, out, error = self._ensure(refind_first_listing(), True)
        self.assertIsNone(error)
        self.assertIn("first boot entry", out)
        self.assertIn("Secure Boot is ON", out)
        self.assertIn("shutdown /r /fw /t 0", out)
        self.assertEqual([c[0] for c in calls[1:]], ["powershell"])
        self.assertFalse(any("/set" in c for c in calls))

    def test_rEFInd_that_is_first_already_is_a_no_op_with_secure_boot_off(self):
        calls, out, error = self._ensure(refind_first_listing(), False)
        self.assertIsNone(error)
        self.assertEqual(len(calls), 1)
        self.assertIn("first boot entry", out)
        self.assertNotIn("Secure Boot", out)

    def test_fresh_install_does_not_read_secure_boot_again(self):
        subject = load_subject()
        helper = install_helper()
        runner, _ = helper._runner(refind_first_listing())
        with (
            patch.object(subject, "_volume_device", return_value=VOLUME1),
            patch.object(subject, "_refind_marker_loader", return_value=LOADER),
            patch.object(
                subject, "windows_secure_boot_enabled", side_effect=AssertionError
            ),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            subject.ensure_refind_boot_entry(
                PureWindowsPath("S:/EFI/refind"), runner=runner, boot_chain_changed=True
            )

    def test_unknown_secure_boot_warns_and_continues(self):
        calls, out, error = self._ensure(BCD_FIRMWARE, None)
        self.assertIsNone(error)
        self.assertIn("Secure Boot", out)
        self.assertTrue(any("/addfirst" in c for c in calls))

    def test_secure_boot_off_continues(self):
        calls, _, error = self._ensure(BCD_FIRMWARE, False)
        self.assertIsNone(error)
        self.assertTrue(any(c[0] == "powershell" for c in calls))
        self.assertTrue(any("/addfirst" in c for c in calls))

    def test_files_just_written_were_checked_by_the_installer(self):
        subject = load_subject()
        helper = install_helper()
        runner, calls = helper._runner(BCD_FIRMWARE)
        with (
            patch.object(subject, "_volume_device", return_value=VOLUME1),
            patch.object(subject, "_refind_marker_loader", return_value=LOADER),
            patch.object(
                subject,
                "windows_secure_boot_enabled",
                side_effect=AssertionError("checked twice"),
            ),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            subject.ensure_refind_boot_entry(
                PureWindowsPath("S:/EFI/refind"),
                runner=runner,
                boot_chain_changed=True,
            )
        # BitLocker was paused by the installer before the files were written
        self.assertFalse(any(c[0] == "powershell" for c in calls))
        self.assertTrue(any("/addfirst" in c for c in calls))


class RollbackReportTests(unittest.TestCase):
    def _run(self, fail_on: str, *, interrupt: bool = False):
        subject = load_subject()
        helper = install_helper()
        base, calls = helper._runner(BCD_FIRMWARE.replace("refind_x64", "x"), fail_on=fail_on)

        def runner(command):
            args = tuple(command)[1:]
            if args[:1] == ("/delete",):
                calls.append(tuple(command))
                return subprocess.CompletedProcess(command, 1, "", "Access denied")
            if interrupt and fail_on in args:
                calls.append(tuple(command))
                raise KeyboardInterrupt
            return base(command)

        out = io.StringIO()
        with (
            patch.object(subject, "_refind_marker_loader", return_value=LOADER),
            patch.object(subject, "windows_secure_boot_enabled", return_value=False),
            contextlib.redirect_stdout(out),
        ):
            raised = None
            try:
                subject.ensure_refind_boot_entry(
                    PureWindowsPath("S:/EFI/refind"), runner=runner
                )
            except BaseException as exc:  # noqa: BLE001 - KeyboardInterrupt included
                raised = exc
        return raised, out.getvalue(), calls, subject

    def test_failed_rollback_names_the_orphan_entry(self):
        raised, out, calls, subject = self._run("/addfirst")
        self.assertIsInstance(raised, subject.ThemeError)
        self.assertIn("/addfirst", str(raised))  # the original error is kept
        self.assertIn(NEW_ENTRY, out)
        self.assertIn(f"bcdedit /delete {NEW_ENTRY}", out)

    def test_interrupt_still_rolls_the_new_entry_back(self):
        raised, out, calls, _ = self._run("path", interrupt=True)
        self.assertIsInstance(raised, KeyboardInterrupt)
        deletes = [c for c in calls if "/delete" in c]
        self.assertEqual(len(deletes), 1)
        self.assertIn(NEW_ENTRY, deletes[0])
        self.assertIn(f"bcdedit /delete {NEW_ENTRY}", out)  # the delete failed too


class DirectoryRollbackReportTests(unittest.TestCase):
    """install_refind_windows removes EFI/refind when the boot entry fails."""

    def _install(self, *, rmtree_works: bool):
        subject = load_subject()
        helper = install_helper()
        base, _ = helper._runner(BCD_FIRMWARE.replace("refind_x64", "x"), fail_on="/addfirst")

        def runner(command):
            if tuple(command)[1:2] == ("/delete",):
                return subprocess.CompletedProcess(command, 1, "", "Access denied")
            return base(command)

        out = io.StringIO()
        with tempfile.TemporaryDirectory() as raw:
            esp = helper._esp(Path(raw))
            target = esp / "EFI" / "refind"
            uefi, secure, arch, fetch = helper._ready(subject)
            real_rmtree = shutil.rmtree
            blocked = patch.object(
                subject.shutil,
                "rmtree",
                side_effect=lambda *a, **k: None,
            )
            with uefi, secure, arch, fetch, contextlib.redirect_stdout(out):
                with contextlib.ExitStack() as stack:
                    if not rmtree_works:
                        stack.enter_context(blocked)
                    with self.assertRaises(subject.ThemeError):
                        subject.install_refind_windows([esp], runner=runner)
            left = target.exists()
            real_rmtree(target, ignore_errors=True)
        return out.getvalue(), left, target

    def test_a_directory_that_could_not_be_removed_is_reported(self):
        out, left, target = self._install(rmtree_works=False)
        self.assertTrue(left)
        self.assertIn(f"bcdedit /delete {NEW_ENTRY}", out)
        self.assertIn(f"could not remove {target}", out)

    def test_a_removed_directory_is_not_reported(self):
        out, left, target = self._install(rmtree_works=True)
        self.assertFalse(left)
        self.assertNotIn(f"could not remove {target}", out)


class RealMachineArchTests(unittest.TestCase):
    """An x64 Python on a Windows-on-ARM PC must still pick the ARM rEFInd."""

    def test_native_machine_beats_the_emulated_environment(self):
        subject = load_subject()
        emulated = {"PROCESSOR_ARCHITECTURE": "AMD64"}
        for native, expected in ((0xAA64, "aa64"), (0x8664, "x64"), (0x14C, "ia32")):
            with self.subTest(native=hex(native)):
                self.assertEqual(
                    subject.windows_efi_arch(emulated, native_machine=lambda n=native: n),
                    expected,
                )

    def test_unknown_or_failed_lookup_falls_back_to_the_environment(self):
        subject = load_subject()
        arm = {"PROCESSOR_ARCHITECTURE": "ARM64"}
        for lookup in (lambda: None, lambda: 0, lambda: 0x1C0):
            self.assertEqual(subject.windows_efi_arch(arm, native_machine=lookup), "aa64")

        def broken():
            raise OSError("no kernel32")

        self.assertEqual(subject.windows_efi_arch(arm, native_machine=broken), "aa64")

    def test_default_lookup_is_none_off_windows(self):
        subject = load_subject()
        with patch.object(subject.sys, "platform", "linux"):
            self.assertIsNone(subject.windows_native_machine())

    def test_real_environment_uses_the_native_lookup(self):
        subject = load_subject()
        env = {"PROCESSOR_ARCHITECTURE": "AMD64"}
        with (
            patch.dict(subject.os.environ, env),
            patch.object(subject, "windows_native_machine", return_value=0xAA64),
        ):
            self.assertEqual(subject.windows_efi_arch(), "aa64")
        with (
            patch.dict(subject.os.environ, {"PROCESSOR_ARCHITECTURE": "ARM64"}),
            patch.object(subject, "windows_native_machine", return_value=None),
        ):
            self.assertEqual(subject.windows_efi_arch(), "aa64")

    @unittest.skipUnless(sys.platform == "win32", "kernel32.IsWow64Process2")
    def test_real_lookup_returns_a_known_machine_type(self):
        subject = load_subject()
        self.assertIn(subject.windows_native_machine(), (0x8664, 0xAA64, 0x14C, None))


class BootScreenSecureBootTests(unittest.TestCase):
    def _payload(self, **extra) -> str:
        return json.dumps({"Cpu": "Test CPU", **extra})

    def test_probe_result_maps_to_on_off_unknown(self):
        subject = load_subject()
        cases = (
            ({"SecureBoot": True}, "ON"),
            ({"SecureBoot": False}, "OFF"),
            ({"SecureBoot": None}, "UNKNOWN"),
            ({}, "UNKNOWN"),
        )
        for extra, expected in cases:
            with self.subTest(extra=extra):
                info = subject.parse_windows_cim(self._payload(**extra))
                self.assertEqual(info.secure_boot, expected)

    def test_probe_script_does_not_turn_a_failure_into_false(self):
        subject = load_subject()
        self.assertNotIn("[bool]$secure", subject.WINDOWS_CIM_SCRIPT)
        self.assertNotIn("$secure = $false", subject.WINDOWS_CIM_SCRIPT)

    def _detect(self, stdout: str, registry, returncode: int = 0):
        subject = load_subject()

        def runner(command):
            return subprocess.CompletedProcess(command, returncode, stdout, "")

        with patch.object(subject, "windows_secure_boot_enabled", return_value=registry):
            return subject.detect_hardware(
                "Windows", subject.HardwareOverrides(), runner
            )

    def test_unreadable_secure_boot_is_unknown_not_off(self):
        info = self._detect(self._payload(SecureBoot=None), None)
        self.assertEqual(info.secure_boot, "UNKNOWN")
        self.assertEqual(self._detect("", None, returncode=1).secure_boot, "UNKNOWN")

    def test_registry_answers_when_the_unelevated_probe_cannot(self):
        self.assertEqual(
            self._detect(self._payload(SecureBoot=None), True).secure_boot, "ON"
        )
        self.assertEqual(
            self._detect(self._payload(SecureBoot=None), False).secure_boot, "OFF"
        )

    def test_a_readable_probe_is_not_overridden(self):
        info = self._detect(self._payload(SecureBoot=True), False)
        self.assertEqual(info.secure_boot, "ON")


class SystemEspChoiceTests(unittest.TestCase):
    def setUp(self):
        self.helper = install_helper()
        self.subject = load_subject()

    def _install(self, esps):
        runner, _ = self.helper._runner(BCD_FIRMWARE.replace("refind_x64", "x"))
        uefi, secure, arch, fetch = self.helper._ready(self.subject)
        with uefi, secure, arch, fetch, contextlib.redirect_stdout(io.StringIO()):
            return self.subject.install_refind_windows(esps, runner=runner)

    def test_rEFInd_goes_to_the_first_esp_that_holds_windows(self):
        with tempfile.TemporaryDirectory() as raw:
            esp_a = self.helper._esp(Path(raw) / "a")
            esp_b = self.helper._esp(Path(raw) / "b")
            self.assertEqual(self._install([esp_a, esp_b]), esp_a / "EFI" / "refind")
            self.assertTrue((esp_a / "EFI" / "refind" / "refind_x64.efi").is_file())
            self.assertFalse((esp_b / "EFI" / "refind").exists())
            shutil.rmtree(esp_a / "EFI" / "refind")
            self.assertEqual(self._install([esp_b, esp_a]), esp_b / "EFI" / "refind")
            self.assertFalse((esp_a / "EFI" / "refind").exists())

    def test_an_esp_without_windows_is_skipped(self):
        with tempfile.TemporaryDirectory() as raw:
            other = self.helper._esp(Path(raw) / "a", windows=False)
            windows = self.helper._esp(Path(raw) / "b")
            self.assertEqual(
                self._install([other, windows]), windows / "EFI" / "refind"
            )

    def test_esp_list_keeps_the_order_of_the_system_esp_first_script(self):
        subject = self.subject

        def runner(command):
            # what WINDOWS_ESP_SCRIPT prints: the system ESP (disk 1) first
            return subprocess.CompletedProcess(command, 0, "1:1:C\n0:1:S\n", "")

        self.assertEqual(
            subject.list_windows_esps(runner), [(1, 1, "C"), (0, 1, "S")]
        )
        with (
            patch.object(subject, "_windows_is_admin", return_value=True),
            subject.mounted_windows_esps(runner) as roots,
        ):
            self.assertEqual([str(r)[0] for r in roots], ["C", "S"])


class StaleEntryDriveLetterTests(unittest.TestCase):
    """entry_on_other_partition with a drive letter, on every OS."""

    def _stale(self, device: str, volume: str | None, drive: str = "S:") -> bool:
        subject = load_subject()
        with patch.object(subject, "_volume_device", return_value=volume):
            return subject.entry_on_other_partition(
                refind_listing(device), REFIND, drive
            )

    def test_drive_letter_form(self):
        self.assertFalse(self._stale("partition=S:", VOLUME1))
        self.assertTrue(self._stale("partition=D:", VOLUME1))

    def test_drive_letter_is_compared_case_insensitively(self):
        self.assertFalse(self._stale("partition=s:", VOLUME1))
        self.assertFalse(self._stale("partition=S:", VOLUME1, drive="s:"))

    def test_volume_device_form(self):
        self.assertFalse(self._stale("partition=" + VOLUME1, VOLUME1))
        self.assertFalse(self._stale("partition=" + VOLUME1.lower(), VOLUME1))
        self.assertTrue(self._stale("partition=" + VOLUME7, VOLUME1))

    def test_unknown_volume_leaves_the_entry_alone(self):
        self.assertFalse(self._stale("partition=" + VOLUME7, None))


if __name__ == "__main__":
    unittest.main()
