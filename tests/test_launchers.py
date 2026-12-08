"""The double-click launchers (install-windows.cmd, install-linux.sh): line
endings, file mode, Python discovery, argument forwarding and messages."""

from __future__ import annotations

import contextlib
import io
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from tests.test_build_and_deploy_theme import ROOT, load_subject

CMD = ROOT / "install-windows.cmd"
SH = ROOT / "install-linux.sh"
IS_WINDOWS = os.name == "nt"
POSIX_SH = shutil.which("sh") if not IS_WINDOWS else None


def git(*arguments: str) -> str | None:
    """Output of a git command in the repository, None when git or the repo is missing."""
    if shutil.which("git") is None:
        return None
    try:
        result = subprocess.run(
            ["git", *arguments],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=60,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    return result.stdout if result.returncode == 0 else None


class LauncherFileTests(unittest.TestCase):
    def test_cmd_is_ascii_with_crlf_only(self):
        raw = CMD.read_bytes()
        self.assertTrue(all(byte < 128 for byte in raw), "non-ASCII byte in the .cmd")
        self.assertEqual(raw.count(b"\n"), raw.count(b"\r\n"), "bare LF in the .cmd")
        self.assertNotIn(b"\r\r", raw)

    def test_sh_is_posix_sh_with_lf_only(self):
        raw = SH.read_bytes()
        self.assertTrue(raw.startswith(b"#!/bin/sh\n"))
        self.assertNotIn(b"\r", raw)

    def test_gitattributes_forces_eol_for_launchers(self):
        rules = {
            line.split()[0]: line.split()[1:]
            for line in (ROOT / ".gitattributes").read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        }
        self.assertIn("eol=crlf", rules.get("*.cmd", []))
        self.assertIn("eol=lf", rules.get("*.sh", []))

    def test_git_reports_eol_attributes(self):
        cmd = git("check-attr", "eol", "--", "install-windows.cmd")
        sh = git("check-attr", "eol", "--", "install-linux.sh")
        if cmd is None or sh is None:
            self.skipTest("git or the repository is not available")
        self.assertTrue(cmd.strip().endswith("crlf"), cmd)
        self.assertTrue(sh.strip().endswith("lf"), sh)

    def test_sh_is_executable_in_the_git_index(self):
        listing = git("ls-files", "-s", "--", "install-linux.sh")
        if not listing:
            self.skipTest("install-linux.sh is not in a git index here")
        self.assertTrue(listing.startswith("100755"), listing)

    @unittest.skipIf(POSIX_SH is None, "sh is not available (Windows)")
    def test_sh_passes_syntax_check(self):
        result = subprocess.run([POSIX_SH, "-n", str(SH)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_sh_does_not_change_directory(self):
        text = SH.read_text(encoding="utf-8")
        code = [ln for ln in text.splitlines() if not ln.lstrip().startswith("#")]
        self.assertFalse([ln for ln in code if ln.lstrip().startswith("cd ")], code)


class WindowsLauncherStaticTests(unittest.TestCase):
    def setUp(self):
        self.text = CMD.read_bytes().decode("ascii")
        self.code = [
            ln for ln in self.text.splitlines() if not ln.lower().startswith("rem ")
        ]

    def test_forwards_arguments_on_one_plain_line_by_absolute_path(self):
        lines = [ln for ln in self.code if "%*" in ln]
        # one line for the Rust program next to the launcher, one for the Python script
        self.assertEqual(len(lines), 2, lines)
        # not indented: "%*" inside a ( ) block breaks on a ")" in an argument
        exe = [ln for ln in lines if ln.startswith('"%~dp0build_and_deploy_theme.exe"')]
        py = [ln for ln in lines if ln.startswith("%PY%")]
        self.assertEqual((len(exe), len(py)), (1, 1), lines)
        self.assertIn('"%~dp0build_and_deploy_theme.py"', py[0])
        for line in lines:
            self.assertIn("--install %*", line)

    def test_the_program_next_to_the_launcher_is_looked_for_before_python(self):
        text = self.text
        exe_check = text.index('if exist "%~dp0build_and_deploy_theme.exe"')
        self.assertLess(exe_check, text.index("call :find_python"))
        # the data folder is required for both programs
        self.assertLess(text.index('if not exist "%~dp0themes\\"'), exe_check)

    def test_does_not_change_directory_or_code_page(self):
        joined = "\n".join(self.code).lower()
        for forbidden in ("cd ", "pushd", "chcp"):
            self.assertNotIn(forbidden, joined)

    def test_every_python_candidate_is_run_and_version_checked(self):
        probes = [ln for ln in self.code if "sys.version_info" in ln]
        # each py.exe path, "py -3" and "python"
        self.assertGreaterEqual(len(probes), 3, probes)
        for line in probes:
            self.assertIn("(3, 9)", line)
        for line in self.code:
            if 'set "PY=' in line and line.strip() != 'set "PY="':
                self.assertIn("sys.version_info", line)  # never accepted unchecked

    def test_unpack_and_network_share_messages_exist(self):
        self.assertIn("Unpack the whole ZIP", self.text)
        self.assertIn("network share", self.text)

    def test_restart_hint_comes_from_the_builder_not_the_launcher(self):
        self.assertNotIn("Restart the PC", self.text)
        self.assertIn(":find_python", self.text)
        self.assertIn(":no_python", self.text)


SYSTEM32 = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
CMD_EXE = str(SYSTEM32 / "cmd.exe")
PAUSED = "PAUSED-MARKER"  # ASCII stand-in for the localized text of `pause`
STUB_BUILDER = """import os, sys
print("BUILDER-RAN", ascii(sys.executable))
print("BUILDER-CWD", ascii(os.getcwd()))
print("BUILDER-ARGS", ascii(sys.argv[1:]))
"""


class HermeticLauncher:
    """Runs a copy of install-windows.cmd with a fully controlled PATH,
    LOCALAPPDATA and SystemRoot, and a stub in place of the builder.

    Interpreters are real executables (a batch file started without `call`
    would never return to the launcher): copies of where.exe stand for the
    Store placeholder or a broken py.exe (non-zero on the version probe), and
    a directory junction to this Python is the working one.
    """

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name).resolve()
        self.localappdata = self.tmp / "local app data"
        (self.localappdata / "Programs" / "Python").mkdir(parents=True)
        self.fake_root = self.tmp / "no system root"  # no py.exe in here
        self.fake_root.mkdir()
        self.work = self.tmp / "work dir"
        self.work.mkdir()

    def junction_to_python(self, link: Path) -> Path:
        """`link` becomes this Python's folder; returns link/python.exe."""
        import _winapi

        home = Path(getattr(sys, "base_prefix", sys.prefix))
        link.parent.mkdir(parents=True, exist_ok=True)
        _winapi.CreateJunction(str(home), str(link))
        # LIFO: runs before the temporary directory is removed, and only the
        # junction goes away - never the folder it points to
        self.addCleanup(os.rmdir, str(link))
        self.assertTrue((link / "python.exe").is_file())
        return link / "python.exe"

    def failing_exes(self, directory: Path, *names: str) -> None:
        directory.mkdir(parents=True, exist_ok=True)
        for name in names:
            shutil.copyfile(SYSTEM32 / "where.exe", directory / name)

    def make_launcher(self, folder: str = "launcher dir") -> Path:
        directory = self.tmp / folder
        (directory / "themes").mkdir(parents=True)
        (directory / "build_and_deploy_theme.py").write_text(STUB_BUILDER, encoding="ascii")
        text = CMD.read_bytes().decode("ascii")
        self.assertIn("&& pause", text)
        copy = directory / "install-windows.cmd"
        copy.write_bytes(text.replace("&& pause", f"&& echo {PAUSED}").encode("ascii"))
        return copy

    def env(self, *path_dirs: Path) -> dict:
        return {
            "PATH": os.pathsep.join([*(str(d) for d in path_dirs), str(SYSTEM32)]),
            "LOCALAPPDATA": str(self.localappdata),
            "SystemRoot": str(self.fake_root),
            "windir": str(self.fake_root),
            "TEMP": str(self.tmp),
            "TMP": str(self.tmp),
        }

    def run_line(self, command, env, *, cwd=None, stdin_text=None):
        # a string command goes to CreateProcess untouched: nothing to quote by hand
        return subprocess.run(
            command,
            cwd=cwd or self.work,
            env=env,
            input=stdin_text,
            stdin=None if stdin_text is not None else subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="ascii",
            errors="replace",
            timeout=300,
            shell=False,
        )

    @staticmethod
    def cmd_c(launcher: Path, *arguments: str) -> str:
        """`cmd /c ""launcher" "arg" ..."` - the outer pair of quotes survives cmd's rule."""
        quoted = "".join(f' "{argument}"' for argument in arguments)
        return f'{CMD_EXE} /c ""{launcher}"{quoted}"'

    def run_launcher(self, launcher: Path, env, *arguments: str):
        return self.run_line(self.cmd_c(launcher, *arguments), env)

    def ran_with(self, result) -> str:
        """sys.executable the stub builder reported (lower case)."""
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, 0, output)
        lines = [ln for ln in output.splitlines() if ln.startswith("BUILDER-RAN ")]
        self.assertEqual(len(lines), 1, output)
        return lines[0].split(" ", 1)[1].casefold()


@unittest.skipUnless(IS_WINDOWS, "cmd.exe launcher")
class WindowsLauncherRunTests(HermeticLauncher, unittest.TestCase):
    def test_lone_copy_asks_to_unpack_the_zip(self):
        lone = self.tmp / "Temp1_zip with space" / "install-windows.cmd"
        lone.parent.mkdir()
        shutil.copyfile(CMD, lone)
        result = self.run_launcher(lone, self.env())
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("Unpack the whole ZIP", result.stdout)
        self.assertNotIn("winget", result.stdout.lower())

    def test_failing_candidates_fall_through_to_the_localappdata_python(self):
        launcher = self.make_launcher()
        bin_dir = self.tmp / "bin"
        # py.exe and python.exe both fail the version probe (Store placeholder, broken launcher)
        self.failing_exes(bin_dir, "py.exe", "python.exe")
        self.failing_exes(self.localappdata / "Programs" / "Python" / "Launcher", "py.exe")
        good = self.junction_to_python(
            self.localappdata / "Programs" / "Python" / "Python312"
        )
        result = self.run_launcher(launcher, self.env(bin_dir))
        self.assertEqual(self.ran_with(result), ascii(str(good)).casefold())

    def test_missing_py_gives_9009_and_python_on_path_beats_the_localappdata_one(self):
        launcher = self.make_launcher()
        good = self.junction_to_python(self.tmp / "on path")  # no py.exe anywhere
        later = self.junction_to_python(
            self.localappdata / "Programs" / "Python" / "Python312"
        )
        result = self.run_launcher(launcher, self.env(good.parent))
        self.assertEqual(self.ran_with(result), ascii(str(good)).casefold())
        self.assertNotEqual(ascii(str(good)).casefold(), ascii(str(later)).casefold())

    def test_broken_py_is_skipped_before_a_working_python(self):
        launcher = self.make_launcher()
        broken = self.tmp / "broken"
        self.failing_exes(broken, "py.exe")
        good = self.junction_to_python(self.tmp / "on path")
        result = self.run_launcher(launcher, self.env(broken, good.parent))
        self.assertEqual(self.ran_with(result), ascii(str(good)).casefold())

    def test_no_python_anywhere_fails_with_the_install_hint(self):
        launcher = self.make_launcher()
        broken = self.tmp / "broken"
        self.failing_exes(broken, "py.exe", "python.exe")
        result = self.run_launcher(launcher, self.env(broken))
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, 1, output)
        self.assertIn("Python 3 is not installed", output)
        self.assertIn("python.org/downloads", output)
        self.assertNotIn("BUILDER-RAN", output)

    def test_forwards_arguments_and_keeps_the_callers_directory(self):
        launcher = self.make_launcher()
        good = self.junction_to_python(self.tmp / "on path")
        result = self.run_launcher(
            launcher,
            self.env(good.parent),
            "--config",
            "rel dir/my config.json",
            "--theme",
            "a&b",
        )
        self.ran_with(result)
        self.assertIn("BUILDER-CWD " + ascii(str(self.work)), result.stdout)
        self.assertIn(
            "BUILDER-ARGS "
            + ascii(["--install", "--config", "rel dir/my config.json", "--theme", "a&b"]),
            result.stdout,
        )

    def make_exe_launcher(self, folder: str = "program dir", *, with_script=False, themes=True) -> Path:
        """A release-archive layout: the launcher next to build_and_deploy_theme.exe.

        The program is a copy of cmd.exe: started with the launcher's arguments it opens a prompt
        that reads the commands in stdin, so a test can print `%cmdcmdline%` (the arguments it got)
        and choose its exit code.
        """
        directory = self.tmp / folder
        directory.mkdir(parents=True)
        if themes:
            (directory / "themes").mkdir()
        if with_script:
            (directory / "build_and_deploy_theme.py").write_text(STUB_BUILDER, encoding="ascii")
        shutil.copyfile(CMD_EXE, directory / "build_and_deploy_theme.exe")
        text = CMD.read_bytes().decode("ascii")
        copy = directory / "install-windows.cmd"
        copy.write_bytes(text.replace("&& pause", f"&& echo {PAUSED}").encode("ascii"))
        return copy

    EXE_SCRIPT = "echo EXE-ARGS %cmdcmdline%\r\necho EXE-CWD %cd%\r\nexit 5\r\n"

    def run_exe_launcher(self, launcher: Path, env, *arguments: str):
        command = self.cmd_c(launcher, *arguments)
        return self.run_line(command, env, stdin_text=self.EXE_SCRIPT)

    def test_adjacent_program_runs_without_any_python(self):
        launcher = self.make_exe_launcher()
        broken = self.tmp / "broken"
        self.failing_exes(broken, "py.exe", "python.exe")  # nothing usable on the PATH
        result = self.run_exe_launcher(
            launcher, self.env(broken), "--config", "rel dir/my config.json", "--theme", "a&b"
        )
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, 5, output)  # the program's exit code
        self.assertIn(  # cmd prints the program path and the arguments with two spaces between
            'build_and_deploy_theme.exe" --install "--config" "rel dir/my config.json" "--theme" "a&b"',
            output.replace('.exe"  --install', '.exe" --install'),
        )
        self.assertIn("EXE-CWD " + str(self.work), output)  # the folder the caller typed in
        self.assertIn("Something went wrong - read the message above", output)
        for absent in ("Python 3 is not installed", "winget", "python.org"):
            self.assertNotIn(absent, output)

    def test_adjacent_program_wins_over_a_working_python_and_the_script(self):
        launcher = self.make_exe_launcher(with_script=True)
        good = self.junction_to_python(self.tmp / "on path")
        result = self.run_exe_launcher(launcher, self.env(good.parent))
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, 5, output)
        self.assertIn("EXE-ARGS", output)
        self.assertNotIn("BUILDER-RAN", output)

    def test_adjacent_program_without_the_data_folder_asks_to_unpack(self):
        launcher = self.make_exe_launcher(themes=False)
        result = self.run_exe_launcher(launcher, self.env())
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, 1, output)
        self.assertIn("Unpack the whole ZIP", output)
        self.assertNotIn("EXE-ARGS", output)

    def test_exe_launcher_pauses_only_after_a_double_click(self):
        launcher = self.make_exe_launcher("Jan & (Ola) !x 100%")
        command = f'{CMD_EXE} /c ""{launcher}" "'
        result = self.run_line(command, self.env(), stdin_text=self.EXE_SCRIPT)
        self.assertIn("EXE-ARGS", result.stdout)
        self.assertIn(PAUSED, result.stdout)

    def test_real_builder_end_to_end_with_a_controlled_path(self):
        good = self.junction_to_python(self.tmp / "on path")
        (self.work / "my config.json").write_text("{}", encoding="utf-8")
        env = self.env(good.parent)
        plain = self.run_launcher(CMD, env, "--no-config", "--check-config")
        relative = self.run_launcher(CMD, env, "--config", "my config.json", "--check-config")
        self.assertEqual(plain.returncode, 0, plain.stdout + plain.stderr)
        self.assertIn("configuration OK", plain.stdout)
        self.assertEqual(relative.returncode, 0, relative.stdout + relative.stderr)
        self.assertIn("using customisation: my config.json", relative.stdout)

    def test_list_themes_prints_no_install_message(self):
        good = self.junction_to_python(self.tmp / "on path")
        result = self.run_launcher(CMD, self.env(good.parent), "--list-themes")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertNotIn("Restart", result.stdout)
        self.assertNotIn("Done.", result.stdout)


@unittest.skipUnless(IS_WINDOWS, "cmd.exe launcher")
class WindowsLauncherPauseTests(HermeticLauncher, unittest.TestCase):
    """The window stays open only when Explorer started the file.

    Explorer runs exactly   cmd.exe /c ""<full path>" "   - PowerShell, a plain
    `cmd /c path args` and an interactive prompt must not pause. The pause is
    observed through an ASCII marker (the real text of `pause` is localized).
    """

    # a folder with a space, &, parentheses, ! and % in it: quoting must hold
    FOLDER = "Jan & (Ola) !x 100%"

    def setUp(self):
        super().setUp()
        self.launcher = self.make_launcher(self.FOLDER)
        good = self.junction_to_python(self.tmp / "on path")
        self.environment = self.env(good.parent)

    def check(self, result, *, paused: bool):
        output = result.stdout + result.stderr
        self.assertIn("BUILDER-RAN", output)  # the launcher really ran to its end
        self.assertEqual(PAUSED in output, paused, output)

    def test_explorer_double_click_pauses(self):
        command = f'{CMD_EXE} /c ""{self.launcher}" "'
        self.check(self.run_line(command, self.environment), paused=True)

    def test_cmd_c_with_arguments_does_not_pause(self):
        command = f'{CMD_EXE} /c ""{self.launcher}" --list-themes "a b""'
        self.check(self.run_line(command, self.environment), paused=False)
        self.check(self.run_launcher(self.launcher, self.environment, "x"), paused=False)

    def test_cmd_c_without_arguments_does_not_pause(self):
        command = f'{CMD_EXE} /c ""{self.launcher}""'
        self.check(self.run_line(command, self.environment), paused=False)

    def test_interactive_prompt_does_not_pause(self):
        result = self.run_line(
            [CMD_EXE, "/q"],
            self.environment,
            stdin_text=f'"{self.launcher}" --list-themes\r\nexit\r\n',
        )
        self.check(result, paused=False)

    def test_powershell_does_not_pause(self):
        powershell = SYSTEM32 / "WindowsPowerShell" / "v1.0" / "powershell.exe"
        if not powershell.is_file():
            self.skipTest("Windows PowerShell is not available")
        quoted = str(self.launcher).replace("'", "''")
        script = (
            f"$env:PATH = '{self.environment['PATH']}'; "
            f"$env:LOCALAPPDATA = '{self.environment['LOCALAPPDATA']}'; "
            f"$env:SystemRoot = '{self.environment['SystemRoot']}'; "
            f"& '{quoted}' --list-themes 'a b'"
        )
        result = self.run_line(
            [str(powershell), "-NoProfile", "-NonInteractive", "-Command", script],
            dict(os.environ),
        )
        self.check(result, paused=False)


FAKE_PYTHON = """#!/bin/sh
if [ "$1" = "-c" ]; then exit "${FAKE_PROBE:-0}"; fi
{ pwd; for a in "$@"; do printf '%s\\n' "$a"; done; } > "$FAKE_OUT"
exit 7
"""


FAKE_PROGRAM = """#!/bin/sh
{ pwd; for a in "$@"; do printf '%s\\n' "$a"; done; } > "$FAKE_OUT"
exit 9
"""


@unittest.skipIf(POSIX_SH is None, "install-linux.sh needs a POSIX sh")
class LinuxLauncherRunTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name).resolve()
        self.repo = self.tmp / "refind theme" / "pliki do boot"
        self.repo.mkdir(parents=True)
        self.launcher = self.repo / "install-linux.sh"
        shutil.copyfile(SH, self.launcher)
        self.launcher.chmod(0o755)
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        self.out = self.tmp / "fake.out"
        self.work = self.tmp / "work dir"
        self.work.mkdir()

    def fake(self, name: str, probe_exit: int = 0):
        path = self.bin / name
        path.write_text(
            FAKE_PYTHON.replace("${FAKE_PROBE:-0}", str(probe_exit)),
            encoding="utf-8",
        )
        path.chmod(path.stat().st_mode | stat.S_IXUSR)

    def run_launcher(self, *arguments: str, launcher: Path | None = None, path=None):
        env = {
            "PATH": path if path is not None else f"{self.bin}{os.pathsep}/usr/bin{os.pathsep}/bin",
            "FAKE_OUT": str(self.out),
        }
        return subprocess.run(
            [POSIX_SH, str(launcher or self.launcher), *arguments],
            cwd=self.work,
            env=env,
            capture_output=True,
            text=True,
            timeout=60,
        )

    def recorded(self) -> list[str]:
        return self.out.read_text(encoding="utf-8").splitlines()

    def test_forwards_arguments_and_keeps_the_callers_directory(self):
        self.fake("python3")
        result = self.run_launcher("--theme", "night city", "--config", "rel/my config.json")
        self.assertEqual(result.returncode, 7, result.stderr)  # exec: exit code of python
        cwd, script, *forwarded = self.recorded()
        self.assertEqual(cwd, str(self.work))  # no cd into the repository
        self.assertEqual(script, str(self.repo / "build_and_deploy_theme.py"))
        self.assertEqual(forwarded, ["--theme", "night city", "--config", "rel/my config.json"])

    def test_old_python3_falls_back_to_python(self):
        self.fake("python3", probe_exit=1)
        self.fake("python")
        result = self.run_launcher("--dry-run")
        self.assertEqual(result.returncode, 7, result.stderr)
        self.assertEqual(self.recorded()[2:], ["--dry-run"])

    def test_symlinked_launcher_finds_the_real_builder(self):
        self.fake("python3")
        link_dir = self.tmp / "links"
        link_dir.mkdir()
        link = link_dir / "install-linux.sh"
        try:
            link.symlink_to(self.launcher)
        except OSError:
            self.skipTest("symlinks are not available")
        self.run_launcher("--list-themes", launcher=link)
        self.assertEqual(self.recorded()[1], str(self.repo / "build_and_deploy_theme.py"))

    def test_missing_python_explains_what_to_install(self):
        tools = self.tmp / "tools"
        tools.mkdir()
        for tool in ("dirname", "readlink"):
            found = shutil.which(tool)
            if found:
                (tools / tool).symlink_to(found)
        result = self.run_launcher("--dry-run", path=str(tools))
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Python 3.9+ is missing", result.stdout)
        self.assertFalse(self.out.exists())

    def fake_program(self, mode: int = 0o755) -> Path:
        """build_and_deploy_theme next to the launcher: the Rust program of a release archive."""
        program = self.repo / "build_and_deploy_theme"
        program.write_text(FAKE_PROGRAM, encoding="utf-8")
        program.chmod(mode)
        return program

    def test_adjacent_program_wins_over_python_and_keeps_the_callers_directory(self):
        self.fake("python3")
        self.fake_program()
        result = self.run_launcher("--theme", "night city", "--config", "rel/my config.json")
        self.assertEqual(result.returncode, 9, result.stderr)  # exec: the program's exit code
        cwd, *forwarded = self.recorded()
        self.assertEqual(cwd, str(self.work))
        self.assertEqual(forwarded, ["--theme", "night city", "--config", "rel/my config.json"])

    def test_adjacent_program_needs_no_python(self):
        self.fake_program()
        tools = self.tmp / "tools"
        tools.mkdir()
        for tool in ("dirname", "readlink"):
            found = shutil.which(tool)
            if found:
                (tools / tool).symlink_to(found)
        result = self.run_launcher("--dry-run", path=str(tools))
        self.assertEqual(result.returncode, 9, result.stderr)
        self.assertEqual(self.recorded()[1:], ["--dry-run"])

    def test_symlinked_launcher_finds_the_adjacent_program(self):
        self.fake_program()
        link_dir = self.tmp / "links"
        link_dir.mkdir()
        link = link_dir / "install-linux.sh"
        try:
            link.symlink_to(self.launcher)
        except OSError:
            self.skipTest("symlinks are not available")
        result = self.run_launcher("--list-themes", launcher=link)
        self.assertEqual(result.returncode, 9, result.stderr)
        self.assertEqual(self.recorded()[1:], ["--list-themes"])

    def test_program_without_the_executable_bit_says_what_to_do(self):
        self.fake("python3")
        self.fake_program(mode=0o644)
        result = self.run_launcher("--dry-run")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("is not executable", result.stdout)
        self.assertIn("chmod +x", result.stdout)
        self.assertFalse(self.out.exists())  # neither the program nor Python ran

    def test_real_builder_resolves_relative_options_against_the_caller(self):
        (self.work / "my config.json").write_text("{}", encoding="utf-8")
        try:
            (self.repo / "build_and_deploy_theme.py").symlink_to(
                ROOT / "build_and_deploy_theme.py"
            )
            (self.bin / "python3").symlink_to(sys.executable)
        except OSError:
            self.skipTest("symlinks are not available")
        result = self.run_launcher(
            "--config",
            "my config.json",
            "--check-config",
            path=f"{self.bin}{os.pathsep}/usr/bin{os.pathsep}/bin",
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("using customisation: my config.json", result.stdout)
        self.assertIn("configuration OK", result.stdout)


class RestartHintTests(unittest.TestCase):
    """The builder, not the launcher, says when a restart is needed."""

    def run_install(self, dry_run=False):
        subject = load_subject()
        args = SimpleNamespace(refind_zip=None, refind_dir=None, dry_run=dry_run)
        build = SimpleNamespace(output_dir=Path("dist") / "ghoul-cyber")
        out = io.StringIO()
        with contextlib.ExitStack() as stack:
            stack.enter_context(
                patch.object(subject, "_windows_is_admin", return_value=True)
            )
            install = stack.enter_context(
                patch.object(subject, "install_theme_windows")
            )
            stack.enter_context(contextlib.redirect_stdout(out))
            subject.run_windows_install(build, args)
        return out.getvalue(), install

    def test_real_install_says_to_restart(self):
        text, install = self.run_install()
        install.assert_called_once()
        self.assertIn("Restart the PC to see the new boot screen", text)

    def test_dry_run_does_not_say_to_restart(self):
        text, install = self.run_install(dry_run=True)
        install.assert_called_once()
        self.assertNotIn("Restart", text)

    def test_failed_install_does_not_say_to_restart(self):
        subject = load_subject()
        args = SimpleNamespace(refind_zip=None, refind_dir=None, dry_run=False)
        build = SimpleNamespace(output_dir=Path("dist") / "ghoul-cyber")
        out = io.StringIO()
        with contextlib.ExitStack() as stack:
            stack.enter_context(
                patch.object(subject, "_windows_is_admin", return_value=True)
            )
            stack.enter_context(
                patch.object(
                    subject,
                    "install_theme_windows",
                    side_effect=subject.ThemeError("boom"),
                )
            )
            stack.enter_context(contextlib.redirect_stdout(out))
            stack.enter_context(self.assertRaises(subject.ThemeError))
            subject.run_windows_install(build, args)
        self.assertNotIn("Restart", out.getvalue())


if __name__ == "__main__":
    unittest.main()
