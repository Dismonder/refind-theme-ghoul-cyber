"""Windows elevation and download fallbacks: quoting, the elevated child's log,
console encodings, HTTP protocol errors and the proxy."""

from __future__ import annotations

import hashlib
import http.client
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from tests.test_build_and_deploy_theme import load_subject

CURLY = "\u2018\u2019\u201a\u201b"


class PowerShellQuoteTests(unittest.TestCase):
    def test_every_powershell_single_quote_is_doubled(self):
        subject = load_subject()
        self.assertEqual(subject._ps_quote("a'b"), "'a''b'")
        for quote in "'" + CURLY:
            self.assertEqual(
                subject._ps_quote(f"Jan{quote}s"), f"'Jan{quote}{quote}s'", repr(quote)
            )

    def test_elevation_script_survives_typographic_apostrophes(self):
        subject = load_subject()
        script = subject.elevation_script(
            "C:\\Users\\Jan\u2019s\\python.exe",
            ["C:\\Users\\Jan\u2018s dir\\build.py", "--_log", "x.log"],
        )
        self.assertIn("-FilePath 'C:\\Users\\Jan\u2019\u2019s\\python.exe'", script)
        self.assertIn("Jan\u2018\u2018s dir", script)

    def test_download_fallback_quotes_typographic_apostrophes(self):
        subject = load_subject()
        commands = []
        runner = lambda command: commands.append(command) or SimpleNamespace(
            returncode=0, stdout="", stderr=""
        )
        target = Path("C:/Users/Jan\u2019s/refind.zip")
        with patch.object(subject.sys, "platform", "win32"):
            methods = dict(
                subject._download_methods("https://x.test/a\u2019b.zip", target, runner)
            )
        methods["PowerShell"]()
        script = commands[0][-1]
        self.assertIn("a\u2019\u2019b.zip", script)
        self.assertIn("Jan\u2019\u2019s", script)


class DownloadFallbackTests(unittest.TestCase):
    def _powershell_script(self, subject):
        commands = []
        runner = lambda command: commands.append(command) or SimpleNamespace(
            returncode=0, stdout="", stderr=""
        )
        with patch.object(subject.sys, "platform", "win32"):
            methods = dict(
                subject._download_methods("https://x.test/r.zip", Path("r.zip"), runner)
            )
        methods["PowerShell"]()
        return commands[0][-1]

    def test_powershell_download_is_bounded_and_uses_the_proxy_credentials(self):
        script = self._powershell_script(load_subject())
        self.assertIn("-TimeoutSec", script)
        self.assertIn("DefaultWebProxy.Credentials", script)
        self.assertIn("DefaultNetworkCredentials", script)

    def test_curl_download_is_bounded(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            curl = Path(raw) / "System32" / "curl.exe"
            curl.parent.mkdir()
            curl.write_bytes(b"")
            commands = []
            runner = lambda command: commands.append(command) or SimpleNamespace(
                returncode=0, stdout="", stderr=""
            )
            with (
                patch.object(subject.sys, "platform", "win32"),
                patch.dict(os.environ, {"SystemRoot": raw}),
            ):
                methods = dict(
                    subject._download_methods("https://x.test/r.zip", Path("r.zip"), runner)
                )
            methods["curl.exe"]()
        self.assertIn("--max-time", commands[0])

    def test_http_protocol_errors_do_not_stop_the_other_methods(self):
        subject = load_subject()
        payload = b"the official zip"

        def good():
            self.target.write_bytes(payload)

        for error in (
            http.client.BadStatusLine("garbage"),
            http.client.IncompleteRead(b"abc", 10),
            subprocess.TimeoutExpired("curl.exe", 300),
        ):

            def bad(error=error):
                raise error

            def fake_methods(url, target, runner):
                self.target = target
                return [("Python", bad), ("curl.exe", good)]

            with (
                patch.object(subject, "_download_methods", fake_methods),
                patch.object(
                    subject, "REFIND_ZIP_SHA256", hashlib.sha256(payload).hexdigest()
                ),
            ):
                self.assertEqual(subject.fetch_refind_zip(), payload, repr(error))

    def test_http_protocol_errors_end_as_theme_error(self):
        subject = load_subject()
        with (
            patch.object(
                subject.sys, "platform", "linux"
            ),  # only the Python method exists
            patch(
                "urllib.request.urlopen",
                side_effect=http.client.BadStatusLine("garbage"),
            ),
        ):
            with self.assertRaisesRegex(subject.ThemeError, "cannot download rEFInd"):
                subject.fetch_refind_zip()


class ElevatedLogTests(unittest.TestCase):
    def _fixed_log(self, directory, content):
        path = Path(directory) / "unpredictable-name.log"

        def fake_mkstemp(*args, **kwargs):
            fd = os.open(str(path), os.O_CREAT | os.O_WRONLY)
            return fd, str(path)

        def fake_powershell(script, runner=None, _content=content):
            if _content:
                path.write_text(_content, encoding="utf-8")
            return self.result

        return path, fake_mkstemp, fake_powershell

    def _run(self, *, returncode, stdout="", stderr="", content=""):
        subject = load_subject()
        self.result = SimpleNamespace(returncode=returncode, stdout=stdout, stderr=stderr)
        with tempfile.TemporaryDirectory() as raw:
            path, fake_mkstemp, fake_powershell = self._fixed_log(raw, content)
            captured = io.StringIO()
            with (
                patch.object(subject.tempfile, "mkstemp", fake_mkstemp),
                patch.object(subject, "_powershell", fake_powershell),
                patch.object(subject.sys, "stdout", captured),
            ):
                try:
                    subject._run_elevated(["--_windows-remove"], dry_run=False)
                    error = None
                except subject.ThemeError as exc:
                    error = str(exc)
            return error, captured.getvalue(), path.exists()

    def test_log_name_is_created_by_the_parent_and_not_predictable(self):
        subject = load_subject()
        seen = []

        def fake_powershell(script, runner=None):
            seen.append(script)
            return SimpleNamespace(returncode=0, stdout="", stderr="")

        with patch.object(subject, "_powershell", fake_powershell):
            subject._run_elevated(["--_windows-remove"], dry_run=False)
        self.assertNotIn(f"ghoul-cyber-install-{os.getpid()}.log", seen[0])
        self.assertIn("ghoul-cyber-install-", seen[0])

    def test_real_error_of_the_child_is_not_reported_as_cancelled(self):
        error, printed, left = self._run(returncode=2, content="ghoul-cyber: boom\n")
        self.assertIn("stopped with an error (code 2)", error)
        self.assertNotIn("cancelled", error)
        self.assertIn("ghoul-cyber: boom", printed)
        self.assertFalse(left)

    def test_successful_child_prints_its_log_and_removes_it(self):
        error, printed, left = self._run(returncode=0, content="installed\n")
        self.assertIsNone(error)
        self.assertIn("installed", printed)
        self.assertFalse(left)

    def test_cancelled_uac_includes_the_powershell_detail(self):
        error, _, left = self._run(returncode=1223, stdout="The operation was canceled")
        self.assertIn("Nothing was changed", error)
        self.assertIn("The operation was canceled", error)
        self.assertFalse(left)

    def test_powershell_failure_without_child_output_is_not_a_real_error(self):
        error, _, _ = self._run(returncode=1, stderr="ParserError")
        self.assertIn("Nothing was changed", error)
        self.assertIn("ParserError", error)

    def test_child_refuses_a_log_that_is_a_symlink(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            victim = Path(raw) / "victim.txt"
            victim.write_text("keep me", encoding="utf-8")
            link = Path(raw) / "log.log"
            try:
                link.symlink_to(victim)
            except (OSError, NotImplementedError):
                self.skipTest("symlinks are not available on this system")
            with self.assertRaises(OSError):
                subject._open_child_log(link)
            self.assertEqual(victim.read_text(encoding="utf-8"), "keep me")

    def test_child_refuses_a_log_that_is_a_reparse_point(self):
        # a junction or other reparse point on Windows: lstat reports a regular
        # mode, only st_file_attributes (FILE_ATTRIBUTE_REPARSE_POINT) tells
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "log.log"
            path.write_text("keep me", encoding="utf-8")
            info = SimpleNamespace(st_mode=0o100644, st_file_attributes=0x400)
            with patch.object(subject.os, "lstat", return_value=info):
                with self.assertRaisesRegex(OSError, "link"):
                    subject._open_child_log(path)
            self.assertEqual(path.read_text(encoding="utf-8"), "keep me")

    def test_child_writes_a_regular_log(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "log.log"
            path.write_text("", encoding="utf-8")
            with subject._open_child_log(path) as handle:
                handle.write("hello")
            self.assertEqual(path.read_text(encoding="utf-8"), "hello")


class UnexpectedChildErrorTests(unittest.TestCase):
    def _elevated_main(self, raw, error):
        subject = load_subject()
        log = Path(raw) / "child.log"
        log.write_text("", encoding="utf-8")
        with (
            patch.object(subject.sys, "stdout", sys.stdout),
            patch.object(subject.sys, "stderr", sys.stderr),
            patch.object(subject, "install_theme_windows", side_effect=error),
        ):
            code = subject.main(
                ["--_windows-install", str(Path(raw) / "dist"), "--_log", str(log)]
            )
            restored = sys.stderr
        return subject, code, log.read_text(encoding="utf-8"), restored

    def test_unexpected_exception_is_logged_with_a_traceback(self):
        with tempfile.TemporaryDirectory() as raw:
            subject, code, text, restored = self._elevated_main(
                raw, AttributeError("malformed state")
            )
        self.assertNotEqual(code, 0)
        self.assertIn("ghoul-cyber: unexpected error", text)
        self.assertIn("AttributeError", text)
        self.assertIn("Traceback", text)
        self.assertIs(restored, sys.stderr)

    def test_parent_reports_a_crashed_child_as_an_error_not_a_cancel(self):
        with tempfile.TemporaryDirectory() as raw:
            _, code, text, _ = self._elevated_main(raw, KeyError("boom"))
        self.assertTrue(text)  # the child always leaves something for the parent
        runner = ElevatedLogTests()
        error, printed, _ = runner._run(returncode=code, content=text)
        self.assertIn("stopped with an error", error)
        self.assertNotIn("Nothing was changed", error)
        self.assertIn("KeyError", printed)


class RefindDirTests(unittest.TestCase):
    def test_elevated_child_forwards_refind_dir(self):
        subject = load_subject()
        calls = []
        with tempfile.TemporaryDirectory() as raw:
            log = Path(raw) / "child.log"
            with (
                patch.object(subject.sys, "stdout", sys.stdout),
                patch.object(subject.sys, "stderr", sys.stderr),
                patch.object(
                    subject,
                    "install_theme_windows",
                    side_effect=lambda *a, **k: calls.append((a, k)),
                ),
            ):
                code = subject.main(
                    [
                        "--_windows-install",
                        str(Path(raw) / "dist"),
                        "--refind-dir",
                        str(Path(raw) / "refind"),
                        "--_log",
                        str(log),
                    ]
                )
        self.assertEqual(code, 0)
        self.assertEqual(calls[0][0][1], Path(raw) / "refind")

    def test_admin_path_forwards_refind_dir(self):
        subject = load_subject()
        calls = []
        args = SimpleNamespace(
            refind_dir=Path("S:/EFI/refind"), refind_zip=None, dry_run=False
        )
        with (
            patch.object(subject, "_windows_is_admin", return_value=True),
            patch.object(
                subject,
                "install_theme_windows",
                side_effect=lambda *a, **k: calls.append((a, k)),
            ),
        ):
            subject.run_windows_install(SimpleNamespace(output_dir=Path("dist")), args)
        self.assertEqual(calls[0][0][1], Path("S:/EFI/refind"))


class ConsoleEncodingTests(unittest.TestCase):
    def test_powershell_forces_utf8_output(self):
        subject = load_subject()
        scripts = []
        subject._powershell(
            "Get-Date",
            runner=lambda command: scripts.append(command)
            or SimpleNamespace(returncode=0, stdout="", stderr=""),
        )
        self.assertEqual(scripts[0][0], "powershell")
        self.assertTrue(
            scripts[0][-1].startswith("[Console]::OutputEncoding = [Text.Encoding]::UTF8;")
        )

    def test_main_survives_a_console_that_cannot_print_polish_letters(self):
        subject = load_subject()
        raw = io.BytesIO()
        console = io.TextIOWrapper(raw, encoding="ascii", errors="strict")
        with (
            patch.object(subject.sys, "stdout", console),
            patch.object(subject, "list_skins", return_value=["\u0179r\u00f3d\u0142o"]),
        ):
            code = subject.main(["--list-themes"])
            console.flush()
        self.assertEqual(code, 0)
        self.assertIn(b"?r?d?o", raw.getvalue())

    def test_native_windows_tools_are_read_in_the_oem_code_page(self):
        subject = load_subject()
        with patch.object(subject.sys, "platform", "win32"):
            self.assertEqual(subject._command_encoding("C:/Windows/System32/bcdedit.exe"), "oem")
            self.assertEqual(subject._command_encoding("mountvol"), "oem")
            self.assertEqual(subject._command_encoding("powershell"), "utf-8")
            self.assertEqual(subject._command_encoding("C:/x/pwsh.exe"), "utf-8")
        with patch.object(subject.sys, "platform", "linux"):
            self.assertEqual(subject._command_encoding("efibootmgr"), "utf-8")

    def test_oem_bytes_are_decoded_without_garbling(self):
        subject = load_subject()
        # cp852 (Polish Windows OEM code page): 0xA9 is the letter e with ogonek
        self.assertEqual(
            subject._decode_output(b"Odmowa dost\xa9pu.\r\n", "cp852"),
            "Odmowa dost\u0119pu.\n",
        )
        # an unknown or broken byte never raises
        self.assertEqual(subject._decode_output(b"a\xffb", "utf-8"), "a\ufffdb")
        self.assertEqual(subject._decode_output(b"x", "no-such-codec"), "x")

    def test_run_command_uses_the_chosen_encoding_and_normalises_newlines(self):
        subject = load_subject()
        program = "import sys; sys.stdout.buffer.write(b'dost\\xa9pu\\r\\nline\\r\\n')"
        with patch.object(subject, "_command_encoding", return_value="cp852"):
            result = subject.run_command((sys.executable, "-c", program))
        self.assertEqual(result.stdout, "dost\u0119pu\nline\n")
        self.assertEqual(result.returncode, 0)

    def test_run_command_check_raises(self):
        subject = load_subject()
        with self.assertRaises(subprocess.CalledProcessError) as caught:
            subject.run_command(
                (sys.executable, "-c", "import sys; print('bad'); sys.exit(3)"),
                check=True,
            )
        self.assertEqual(caught.exception.returncode, 3)
        self.assertIn("bad", caught.exception.stdout)


if __name__ == "__main__":
    unittest.main()
