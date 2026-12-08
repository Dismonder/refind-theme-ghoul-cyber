"""Linux install fixes: root-only ESP, memtest on Arch, pacman, lsblk, findmnt."""

from __future__ import annotations

import contextlib
import io
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from tests.test_build_and_deploy_theme import load_subject

PARTUUID = "11111111-2222-3333-4444-555555555555"


def _done(command, code=0, out="", err=""):
    return subprocess.CompletedProcess(command, code, out, err)


class ArchMemtestTests(unittest.TestCase):
    # boot/memtest86+/memtest86x64.efi + memtest86ia32.efi: the real file list of
    # memtest86+-efi 8.10-1 (archlinux.org, 2026-10-08); there is no memtest.efi
    ARCH_FILES = {
        "/boot/memtest86+/memtest86x64.efi",
        "/boot/memtest86+/memtest86ia32.efi",
    }

    def test_sources_and_arch_fallback_know_the_real_package_layout(self):
        subject = load_subject()
        sources = subject.EXTRA_TOOLS["memtest"][2]
        self.assertIn("/boot/memtest86+/memtest86x64.efi", sources)
        self.assertIn("/boot/memtest86+/memtest.efi", sources)  # older packages
        _package, member, destination = subject.ARCH_EFI_FALLBACK["memtest"]
        self.assertEqual(member, "boot/memtest86+/memtest86x64.efi")
        self.assertTrue(destination.endswith(".efi"))

    def test_memtest_found_after_installing_the_arch_package(self):
        subject = load_subject()
        installed = []

        def runner(command):
            if command[:2] == ("pacman", "-Si"):
                return _done(command, out=f"Name            : {command[2]}\n")
            if command[:2] == ("pacman", "-S"):
                installed.append(command)
            return _done(command)

        def exists(path, _runner):
            return bool(installed) and path.as_posix() in self.ARCH_FILES

        with (
            patch.object(subject, "_root_file_exists", side_effect=exists),
            patch.object(subject.os, "geteuid", return_value=0, create=True),
        ):
            planned = subject.plan_extra_tools(
                ("memtest",), Path("/boot"), runner, manager="pacman"
            )
        self.assertEqual(
            planned, (("/boot/memtest86+/memtest86x64.efi", "memtest86.efi"),)
        )


class PacmanPartialUpgradeTests(unittest.TestCase):
    def test_never_runs_sy_with_packages(self):
        subject = load_subject()
        calls = []

        def runner(command):
            calls.append(command)
            return _done(command, 1, "", "error: target not found: python-pillow")

        with patch.object(subject.os, "geteuid", return_value=0, create=True):
            with self.assertRaisesRegex(subject.ThemeError, "pacman -Syu"):
                subject.bootstrap_linux_dependencies(
                    ("Pillow",), runner, manager="pacman"
                )
        self.assertEqual([c[1] for c in calls], ["-S"])
        self.assertFalse([c for c in calls if "-Sy" in c])

    def test_other_managers_still_refresh_and_retry(self):
        subject = load_subject()
        self.assertIsNone(subject.LINUX_PACKAGE_MANAGERS["pacman"].refresh)
        for name, spec in subject.LINUX_PACKAGE_MANAGERS.items():
            if name != "pacman":
                self.assertIsNotNone(spec.refresh, name)


class DependencyListTests(unittest.TestCase):
    def test_findmnt_is_not_required(self):
        subject = load_subject()
        present = {"efibootmgr": "/usr/bin/efibootmgr", "lsblk": "/usr/bin/lsblk"}
        self.assertEqual(subject.missing_linux_dependencies(present.get), ())
        for name, manager in subject.LINUX_PACKAGE_MANAGERS.items():
            self.assertNotIn("findmnt", manager.names, name)


class FindRefindDirTests(unittest.TestCase):
    def _esp(self, root: Path, *, binary: bool = True) -> Path:
        folder = root / "EFI" / "refind"
        folder.mkdir(parents=True)
        (folder / "refind.conf").write_text("timeout 5\n", encoding="utf-8")
        if binary:
            (folder / "refind_x64.efi").write_bytes(b"MZ")
        return folder

    def test_privileged_probe_requires_a_refind_binary(self):
        subject = load_subject()
        calls = []

        def sudo(command, **_kwargs):
            calls.append(command)
            if command[2] == "test":
                return _done(command)
            return _done(command, out="refind.conf\nicons\n")  # no refind_*.efi

        with tempfile.TemporaryDirectory() as raw:
            hidden = Path(raw) / "EFI" / "refind"  # not visible to this user
            with (
                patch.object(subject, "_is_unprivileged_posix", return_value=True),
                patch.object(subject.subprocess, "run", side_effect=sudo),
                patch.object(subject, "_permission_denied", return_value=False),
            ):
                with self.assertRaises(subject.ThemeError):
                    subject.find_refind_dir(None, (hidden,))
                self.assertTrue(calls)

                def with_binary(command, **kwargs):
                    if command[2] == "ls":
                        return _done(command, out="refind.conf\nrefind_x64.efi\n")
                    return _done(command)

                with patch.object(subject.subprocess, "run", side_effect=with_binary):
                    self.assertEqual(
                        subject.find_refind_dir(None, (hidden,)), hidden.resolve()
                    )

    def test_missing_sudo_is_not_a_traceback(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            with (
                patch.object(subject, "_is_unprivileged_posix", return_value=True),
                patch.object(subject.subprocess, "run", side_effect=FileNotFoundError),
            ):
                with self.assertRaises(subject.ThemeError):
                    subject.find_refind_dir(None, (Path(raw) / "EFI" / "refind",))

    def test_unreadable_explicit_directory_is_not_called_invalid(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            target = Path(raw) / "EFI" / "refind"
            with (
                patch.object(subject, "_is_unprivileged_posix", return_value=False),
                patch.object(subject, "_permission_denied", return_value=True),
            ):
                with self.assertRaises(subject.RefindUnreadableError) as caught:
                    subject.find_refind_dir(target, ())
        message = str(caught.exception)
        self.assertIn("root-only", message)
        self.assertNotIn("invalid rEFInd directory", message)

    def test_unreadable_partitions_are_named_in_the_not_found_error(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            candidate = Path(raw) / "EFI" / "refind"
            with (
                patch.object(subject, "_is_unprivileged_posix", return_value=False),
                patch.object(subject, "_permission_denied", return_value=True),
            ):
                with self.assertRaisesRegex(
                    subject.RefindUnreadableError, "could not be read"
                ):
                    subject.find_refind_dir(None, (candidate,))

    def test_plain_missing_directory_stays_a_plain_error(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            with patch.object(subject, "_is_unprivileged_posix", return_value=False):
                with self.assertRaises(subject.ThemeError) as caught:
                    subject.find_refind_dir(Path(raw) / "nope", ())
                self.assertNotIsInstance(
                    caught.exception, subject.RefindUnreadableError
                )
                with self.assertRaises(subject.ThemeError) as caught:
                    subject.find_refind_dir(None, (Path(raw) / "nope",))
                self.assertNotIsInstance(
                    caught.exception, subject.RefindUnreadableError
                )

    def test_readable_esp_is_found_without_sudo(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            folder = self._esp(Path(raw))
            with patch.object(
                subject.subprocess, "run", side_effect=AssertionError("no sudo")
            ):
                self.assertEqual(
                    subject.find_refind_dir(None, (folder,)), folder.resolve()
                )


class RootFileExistsTests(unittest.TestCase):
    def test_permission_error_falls_back_to_sudo_test(self):
        subject = load_subject()
        calls = []

        def runner(command):
            calls.append(command)
            return _done(command)

        def denied(self):
            raise PermissionError

        with (
            patch.object(subject, "_is_unprivileged_posix", return_value=True),
            patch.object(subject.Path, "is_file", denied),
        ):
            self.assertTrue(subject._root_file_exists(Path("/boot/efi/x.efi"), runner))
        self.assertEqual(calls[0][-3:-1], ("test", "-f"))

    def test_root_and_non_posix_do_not_ask_sudo(self):
        subject = load_subject()

        def runner(command):
            raise AssertionError("must not run sudo")

        def denied(self):
            raise PermissionError

        with (
            patch.object(subject, "_is_unprivileged_posix", return_value=False),
            patch.object(subject.Path, "is_file", denied),
        ):
            self.assertFalse(subject._root_file_exists(Path("/boot/efi/x"), runner))

    @unittest.skipUnless(os.name == "posix", "needs a POSIX os.name")
    def test_unprivileged_posix_follows_the_effective_uid(self):
        subject = load_subject()
        with patch.object(subject.os, "geteuid", return_value=0, create=True):
            self.assertFalse(subject._is_unprivileged_posix())
        with patch.object(subject.os, "geteuid", return_value=1000, create=True):
            self.assertTrue(subject._is_unprivileged_posix())


class RunLinuxDeployTests(unittest.TestCase):
    """run_linux_deploy end to end with fake commands and a fake ESP."""

    def setUp(self):
        self.subject = load_subject()  # one module: ThemeError must be the same class

    def _esp(self, root: Path, *, refind: bool = True) -> None:
        folder = root / "EFI" / "refind"
        folder.mkdir(parents=True)
        if refind:
            (folder / "refind.conf").write_text("timeout 5\n", encoding="utf-8")
            (folder / "refind_x64.efi").write_bytes(b"MZ")

    def _runner(self, esp: Path, *, efibootmgr: str, lsblk_calls=None, old_lsblk=False):
        def lsblk_json(key):
            return json.dumps(
                {
                    "blockdevices": [
                        {
                            "path": "/dev/sda1",
                            "type": "part",
                            "partuuid": PARTUUID,
                            "label": "ESP",
                            "partlabel": None,
                            "size": 536870912,
                            key: [str(esp)] if key == "mountpoints" else str(esp),
                        }
                    ]
                }
            )

        def runner(command):
            if command[0] == "efibootmgr":
                return _done(command, out=efibootmgr)
            if command[0] == "lsblk":
                columns = command[-1]
                if lsblk_calls is not None:
                    lsblk_calls.append(columns)
                if columns.endswith("MOUNTPOINTS"):
                    if old_lsblk:
                        return _done(
                            command, 1, "", "lsblk: unknown column: MOUNTPOINTS"
                        )
                    return _done(command, out=lsblk_json("mountpoints"))
                return _done(command, out=lsblk_json("mountpoint"))
            raise AssertionError(f"unexpected command {command}")

        return runner

    def _deploy(self, runner, **overrides):
        subject = self.subject
        values = dict(
            dry_run=True,
            refind_dir=None,
            non_interactive=True,
            install_refind=False,
            extra_tools=(),
        )
        values.update(overrides)
        args = SimpleNamespace(**values)
        out = io.StringIO()
        with tempfile.TemporaryDirectory() as raw:
            build = SimpleNamespace(output_dir=Path(raw) / "dist")
            with (
                patch.object(subject.platform, "system", return_value="Linux"),
                patch.object(subject, "is_uefi_boot", return_value=True),
                patch.object(subject, "missing_linux_dependencies", return_value=()),
                patch.object(subject, "_os_release_id", return_value=""),
                patch.object(subject, "_is_unprivileged_posix", return_value=False),
                contextlib.redirect_stdout(out),
            ):
                subject.run_linux_deploy(build, args, runner)
        return out.getvalue()

    NO_FILE_ENTRIES = "BootCurrent: 0001\nTimeout: 1 seconds\nBootOrder: 0001\n"

    def test_pc_without_file_boot_entries_still_finds_refind(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            self._esp(esp)
            with patch.object(
                subject,
                "install_refind",
                side_effect=AssertionError("rEFInd is already installed"),
            ):
                text = self._deploy(self._runner(esp, efibootmgr=self.NO_FILE_ENTRIES))
        self.assertIn("rEFInd:", text)
        self.assertIn("refind", text.casefold())

    def test_old_lsblk_without_mountpoints_column_is_retried(self):
        subject = self.subject
        columns = []
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            self._esp(esp)
            with patch.object(
                subject,
                "install_refind",
                side_effect=AssertionError("rEFInd is already installed"),
            ):
                text = self._deploy(
                    self._runner(
                        esp,
                        efibootmgr=self.NO_FILE_ENTRIES,
                        lsblk_calls=columns,
                        old_lsblk=True,
                    )
                )
        self.assertTrue(columns[0].endswith("MOUNTPOINTS"))
        self.assertTrue(columns[1].endswith("MOUNTPOINT"))
        self.assertIn("rEFInd:", text)

    def test_dry_run_with_refind_missing_installs_nothing(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            self._esp(esp, refind=False)
            runner = self._runner(esp, efibootmgr=self.NO_FILE_ENTRIES)
            with patch.object(
                subject,
                "install_refind",
                side_effect=AssertionError("dry run must not install rEFInd"),
            ):
                with self.assertRaisesRegex(subject.ThemeError, "was not found"):
                    self._deploy(runner)

    def test_root_only_esp_non_interactive_fails_instead_of_reinstalling(self):
        subject = self.subject
        unreadable = subject.RefindUnreadableError("ESP is root-only; use sudo")
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            runner = self._runner(esp, efibootmgr=self.NO_FILE_ENTRIES)
            with (
                patch.object(subject, "find_refind_dir", side_effect=unreadable),
                patch.object(
                    subject,
                    "install_refind",
                    side_effect=AssertionError("must not reinstall rEFInd"),
                ),
                patch.object(
                    subject.subprocess,
                    "run",
                    side_effect=AssertionError("no password prompt"),
                ),
                patch.object(subject.os, "geteuid", return_value=1000, create=True),
            ):
                for dry_run in (False, True):
                    with self.assertRaisesRegex(subject.ThemeError, "root-only"):
                        self._deploy(runner, dry_run=dry_run, install_refind=True)

    def test_root_only_esp_interactive_asks_for_sudo_and_retries(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            found = esp / "EFI" / "refind"
            runner = self._runner(esp, efibootmgr=self.NO_FILE_ENTRIES)
            searches = []

            def find(explicit, candidates):
                searches.append(explicit)
                if len(searches) == 1:
                    raise subject.RefindUnreadableError("ESP is root-only")
                return found

            sudo = []

            def fake_run(command, **_kwargs):
                sudo.append(list(command))
                return _done(command)

            with (
                patch.object(subject, "find_refind_dir", side_effect=find),
                patch.object(
                    subject,
                    "install_refind",
                    side_effect=AssertionError("must not reinstall rEFInd"),
                ),
                patch.object(subject.subprocess, "run", side_effect=fake_run),
                patch.object(subject.os, "geteuid", return_value=1000, create=True),
                patch.dict(os.environ, {"SUDO_ASKPASS": ""}),
            ):
                text = self._deploy(runner, non_interactive=False)
        self.assertEqual(sudo, [["sudo", "-v"]])
        self.assertEqual(len(searches), 2)
        self.assertIn(str(found), text)

    def test_root_only_esp_with_explicit_refind_dir_also_asks_for_sudo(self):
        subject = self.subject
        explicit = Path("/boot/efi/EFI/refind")
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            runner = self._runner(esp, efibootmgr=self.NO_FILE_ENTRIES)
            searches = []

            def find(path, candidates):
                searches.append(path)
                if len(searches) == 1:
                    raise subject.RefindUnreadableError("cannot read")
                return explicit

            sudo = []
            with (
                patch.object(subject, "find_refind_dir", side_effect=find),
                patch.object(
                    subject.subprocess,
                    "run",
                    side_effect=lambda c, **k: sudo.append(list(c)) or _done(c),
                ),
                patch.object(subject.os, "geteuid", return_value=1000, create=True),
                patch.dict(os.environ, {"SUDO_ASKPASS": ""}),
            ):
                self._deploy(runner, non_interactive=False, refind_dir=explicit)
        self.assertEqual(sudo, [["sudo", "-v"]])
        self.assertEqual(searches, [explicit, explicit])

    def test_failed_password_prompt_does_not_reinstall(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            runner = self._runner(Path(raw), efibootmgr=self.NO_FILE_ENTRIES)
            with (
                patch.object(
                    subject,
                    "find_refind_dir",
                    side_effect=subject.RefindUnreadableError("ESP is root-only"),
                ),
                patch.object(
                    subject,
                    "install_refind",
                    side_effect=AssertionError("must not reinstall rEFInd"),
                ),
                patch.object(
                    subject.subprocess, "run", side_effect=lambda c, **k: _done(c, 1)
                ),
                patch.object(subject.os, "geteuid", return_value=1000, create=True),
            ):
                with self.assertRaisesRegex(subject.ThemeError, "root-only"):
                    self._deploy(runner, non_interactive=False, install_refind=True)


class FakeSudo:
    """`sudo` on a PC whose ESP only root may read (the answers of a real sudo)."""

    def __init__(self, esp=None, *, cached=False, password_ok=True, installed=False):
        self.esp = Path(esp).as_posix() if esp is not None else ""
        self.cached = cached  # credentials already cached when the run starts
        self.password_ok = password_ok  # what `sudo -v` achieves
        self.installed = installed  # EFI/refind with rEFInd exists on the ESP
        self.calls: list[list[str]] = []

    def __call__(self, command, **_kwargs):
        command = list(command)
        self.calls.append(command)
        if command[:2] == ["sudo", "-v"]:
            self.cached = self.cached or self.password_ok
            return _done(command, 0 if self.password_ok else 1)
        if command[:2] != ["sudo", "-n"]:
            raise AssertionError(f"unexpected command {command}")
        if not self.cached:
            return _done(command, 1, "", "sudo: a password is required")
        verb, path = command[2], command[-1].replace("\\", "/")
        if verb == "true":
            return _done(command)
        refind = (
            self.installed
            and path.startswith(self.esp)
            and path.endswith("EFI/refind/refind.conf")
        )
        if verb == "test":
            return _done(command, 0 if refind else 1)
        if verb == "ls":
            return _done(command, out="refind.conf\nrefind_x64.efi\n")
        raise AssertionError(f"unexpected command {command}")

    @property
    def asked_password(self):
        return ["sudo", "-v"] in self.calls


class RootOnlyEspTests(unittest.TestCase):
    """Fedora mounts the ESP with umask=0077: this user cannot even stat inside it.

    The unprivileged probe really raises PermissionError here (os.stat/listdir),
    only `sudo` is faked, so the whole find_refind_dir / run_linux_deploy path runs.
    """

    NO_FILE_ENTRIES = RunLinuxDeployTests.NO_FILE_ENTRIES

    def setUp(self):
        self.subject = load_subject()

    @contextlib.contextmanager
    def _root_only(self, esp: Path, sudo: FakeSudo):
        subject = self.subject
        root = os.path.normcase(str(esp))
        real_stat, real_listdir = os.stat, os.listdir

        def hidden(path):
            try:
                text = os.path.normcase(os.fspath(path))
            except TypeError:
                return False
            return text.startswith(root + os.sep)

        def stat(path, *args, **kwargs):
            if hidden(path):
                raise PermissionError(13, "Permission denied", str(path))
            return real_stat(path, *args, **kwargs)

        def listdir(path="."):
            if hidden(path):
                raise PermissionError(13, "Permission denied", str(path))
            return real_listdir(path)

        with (
            patch.object(subject, "_is_unprivileged_posix", return_value=True),
            patch.object(subject.os, "geteuid", return_value=1000, create=True),
            patch.object(subject.os, "stat", stat),
            patch.object(subject.os, "listdir", listdir),
            patch.object(subject.subprocess, "run", side_effect=sudo),
            patch.dict(os.environ, {"SUDO_ASKPASS": ""}),
        ):
            yield

    def _deploy(self, esp, sudo, installer, **overrides):
        """run_linux_deploy up to the point where rEFInd is located (or raised)."""
        subject = self.subject
        values = dict(
            dry_run=False,
            refind_dir=None,
            non_interactive=False,
            install_refind=True,
            extra_tools=(),
        )
        values.update(overrides)
        runner = RunLinuxDeployTests._runner(self, esp, efibootmgr=self.NO_FILE_ENTRIES)
        located = []
        real_find = subject.find_refind_dir

        def spy(explicit, candidates):
            result = real_find(explicit, candidates)
            located.append(result)
            return result

        real_candidates = subject._refind_candidates

        def only_the_fake_esp(entries):
            # the machine's own /boot and /efi are not part of the test: a CI runner
            # has a real root-only ESP there, which would count as a second partition
            return tuple(
                path
                for path in real_candidates(entries)
                if not path.as_posix().startswith(("/boot/", "/efi/"))
            )

        with tempfile.TemporaryDirectory() as raw:
            build = SimpleNamespace(output_dir=Path(raw) / "dist")
            with (
                patch.object(subject.platform, "system", return_value="Linux"),
                patch.object(subject, "is_uefi_boot", return_value=True),
                patch.object(subject, "missing_linux_dependencies", return_value=()),
                patch.object(subject, "_os_release_id", return_value=""),
                patch.object(
                    subject, "_refind_candidates", side_effect=only_the_fake_esp
                ),
                patch.object(subject, "install_refind", side_effect=installer),
                patch.object(subject, "find_refind_dir", side_effect=spy),
                self._root_only(esp, sudo),
                contextlib.redirect_stdout(io.StringIO()),
                # the plan itself is not under test: stop once rEFInd is located
                patch.object(
                    subject, "_read_previous_assignments", side_effect=StopIteration
                ),
            ):
                with contextlib.suppress(StopIteration):
                    subject.run_linux_deploy(build, SimpleNamespace(**values), runner)
        return located[-1] if located else None

    def test_fresh_install_after_sudo_v_reaches_install_refind(self):
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            sudo = FakeSudo(esp, cached=False, installed=False)
            installs = []

            def install(*_args, **_kwargs):
                installs.append(sudo.cached)
                sudo.installed = True  # refind-install put it on the ESP

            located = self._deploy(esp, sudo, install)
            expected = (esp / "EFI" / "refind").resolve()
        self.assertTrue(sudo.asked_password)
        self.assertEqual(installs, [True])  # installed once, with sudo cached
        self.assertEqual(located, expected)

    def test_existing_refind_is_found_after_sudo_v(self):
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            sudo = FakeSudo(esp, cached=False, installed=True)

            def install(*_args, **_kwargs):
                raise AssertionError("rEFInd is already installed")

            located = self._deploy(esp, sudo, install)
            expected = (esp / "EFI" / "refind").resolve()
        self.assertTrue(sudo.asked_password)
        self.assertEqual(located, expected)

    def test_cached_sudo_needs_no_password_prompt_for_a_fresh_install(self):
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            sudo = FakeSudo(esp, cached=True, installed=False)
            installs = []

            def install(*_args, **_kwargs):
                installs.append(1)
                sudo.installed = True

            self._deploy(esp, sudo, install, non_interactive=True)
        self.assertFalse(sudo.asked_password)
        self.assertEqual(installs, [1])

    def test_non_interactive_without_cached_sudo_stops_with_the_clear_error(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            sudo = FakeSudo(esp, cached=False, installed=False)

            def install(*_args, **_kwargs):
                raise AssertionError("must not reinstall rEFInd blindly")

            with self.assertRaises(subject.RefindUnreadableError) as caught:
                self._deploy(esp, sudo, install, non_interactive=True)
        self.assertFalse(sudo.asked_password)
        self.assertIn("1 partition(s)", str(caught.exception))
        self.assertIn("sudo -v", str(caught.exception))

    def test_dry_run_never_installs_even_with_cached_sudo(self):
        subject = self.subject
        for cached in (False, True):
            with self.subTest(cached=cached), tempfile.TemporaryDirectory() as raw:
                esp = Path(raw)
                sudo = FakeSudo(esp, cached=cached, installed=False)

                def install(*_args, **_kwargs):
                    raise AssertionError("dry run must not install rEFInd")

                with self.assertRaisesRegex(subject.ThemeError, "rEFInd"):
                    self._deploy(esp, sudo, install, dry_run=True)

    def test_wrong_password_with_an_unreadable_esp_does_not_reinstall(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            sudo = FakeSudo(esp, cached=False, password_ok=False, installed=True)

            def install(*_args, **_kwargs):
                raise AssertionError("an existing rEFInd must not be installed over")

            with self.assertRaises(subject.RefindUnreadableError):
                self._deploy(esp, sudo, install)
        self.assertTrue(sudo.asked_password)

    def test_explicit_directory_on_a_root_only_esp_is_conclusively_absent(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            esp = Path(raw)
            target = esp / "EFI" / "refind"
            with self._root_only(esp, FakeSudo(esp, cached=True, installed=False)):
                with self.assertRaises(subject.ThemeError) as caught:
                    subject.find_refind_dir(target, ())
            self.assertNotIsInstance(caught.exception, subject.RefindUnreadableError)
            with self._root_only(esp, FakeSudo(esp, cached=False, installed=False)):
                with self.assertRaises(subject.RefindUnreadableError):
                    subject.find_refind_dir(target, ())

    def test_message_counts_partitions_not_candidate_paths(self):
        subject = self.subject
        with tempfile.TemporaryDirectory() as raw:
            first, second = Path(raw) / "a", Path(raw) / "b"
            candidates = (
                first / "EFI" / "refind",
                first / "EFI" / "BOOT",
                second / "EFI" / "refind",
                second / "EFI" / "BOOT",
            )
            with (
                patch.object(subject, "_is_unprivileged_posix", return_value=False),
                patch.object(subject, "_permission_denied", return_value=True),
                patch.object(
                    subject, "_mount_root", side_effect=lambda path: path.parent.parent
                ),
            ):
                with self.assertRaisesRegex(
                    subject.RefindUnreadableError, r"2 partition\(s\)"
                ):
                    subject.find_refind_dir(None, candidates)

    def test_mount_root_is_the_nearest_mount_point(self):
        subject = self.subject
        with patch.object(
            subject.os.path, "ismount", side_effect=lambda p: Path(p).as_posix() == "/boot/efi"
        ):
            self.assertEqual(
                subject._mount_root(Path("/boot/efi/EFI/refind")), Path("/boot/efi")
            )


class SecureBootUnknownTests(unittest.TestCase):
    def test_linux_install_says_the_state_could_not_be_read(self):
        subject = load_subject()
        out = io.StringIO()
        with (
            patch.object(subject, "secure_boot_enabled", return_value=None),
            contextlib.redirect_stdout(out),
        ):
            with self.assertRaises(subject.ThemeError):
                subject.install_refind(lambda c: None, interactive=False)
        self.assertIn("could not read the Secure Boot state", out.getvalue())


if __name__ == "__main__":
    unittest.main()
