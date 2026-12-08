"""Dependencies and runtime: Python 3.9, old Pillow, --font, --dry-run and the
elevated Windows child.

Nothing here touches the network, a package manager, a real disk or the
administrator prompt: pip, the distribution's installer and the platform are
replaced by fakes.
"""

from __future__ import annotations

import ast
import contextlib
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import types
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from tests.test_build_and_deploy_theme import SUBJECT_PATH, load_subject


def _fake_pillow(version: str, *, resampling: bool) -> dict[str, types.ModuleType]:
    """sys.modules entries for a Pillow of the given version."""
    package = types.ModuleType("PIL")
    package.__version__ = version
    package.__path__ = []  # lets `from PIL import X` fall back to sys.modules
    modules = {"PIL": package}
    for name in (
        "Image",
        "ImageChops",
        "ImageDraw",
        "ImageEnhance",
        "ImageFilter",
        "ImageFont",
        "ImageOps",
    ):
        module = types.ModuleType(f"PIL.{name}")
        modules[f"PIL.{name}"] = module
        setattr(package, name, module)
    image = modules["PIL.Image"]
    for number, constant in enumerate(("NEAREST", "BOX", "BILINEAR", "BICUBIC")):
        setattr(image, constant, 100 + number)
    image.LANCZOS = 200
    if resampling:
        image.Resampling = SimpleNamespace(
            NEAREST=0, BOX=1, BILINEAR=2, BICUBIC=3, LANCZOS=1
        )
    return modules


def _system_font(subject) -> Path:
    for candidate in subject.FONT_CANDIDATES:
        if candidate.is_file():
            return candidate
    raise unittest.SkipTest("no monospace system font on this machine")


class PythonCompatibilityTests(unittest.TestCase):
    """The launchers accept Python 3.9; nothing newer may creep into the script."""

    @classmethod
    def setUpClass(cls):
        cls.source = SUBJECT_PATH.read_text(encoding="utf-8")
        cls.tree = ast.parse(cls.source, feature_version=(3, 9))

    def _annotation_nodes(self) -> set[int]:
        """ids of every node inside an annotation (lazy under __future__)."""
        inside: set[int] = set()
        for node in ast.walk(self.tree):
            annotations = []
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                annotations.append(node.returns)
            elif isinstance(node, ast.arg):
                annotations.append(node.annotation)
            elif isinstance(node, ast.AnnAssign):
                annotations.append(node.annotation)
            for annotation in annotations:
                if annotation is not None:
                    inside.update(id(child) for child in ast.walk(annotation))
        return inside

    def test_no_python_310_only_calls(self):
        too_new_keywords = {
            ("write_text", "newline"),
            ("read_text", "newline"),
            ("zip", "strict"),
            ("dataclass", "slots"),
            ("dataclass", "kw_only"),
            ("rmtree", "onexc"),
        }
        too_new_names = {
            "pairwise",
            "StrEnum",
            "TypeAlias",
            "ParamSpec",
            "Self",
            "aiter",
            "anext",
            "tomllib",
            "stdlib_module_names",
            "is_junction",
            "ExceptionGroup",
            "BaseExceptionGroup",
        }
        problems = []
        for node in ast.walk(self.tree):
            if isinstance(node, ast.Call):
                function = node.func
                name = getattr(function, "attr", getattr(function, "id", ""))
                for keyword in node.keywords:
                    if (name, keyword.arg) in too_new_keywords:
                        problems.append(f"line {node.lineno}: {name}({keyword.arg}=)")
            names = []
            if isinstance(node, ast.Attribute):
                names.append(node.attr)
            elif isinstance(node, ast.Name):
                names.append(node.id)
            elif isinstance(node, (ast.Import, ast.ImportFrom)):
                names += [alias.name.split(".")[0] for alias in node.names]
                if isinstance(node, ast.ImportFrom) and node.module:
                    names.append(node.module.split(".")[0])
            for name in names:
                if name in too_new_names:
                    problems.append(f"line {node.lineno}: {name}")
        self.assertEqual(problems, [])

    def test_no_runtime_union_syntax(self):
        """`X | None` outside an annotation fails on 3.9."""
        inside = self._annotation_nodes()
        problems = [
            f"line {node.lineno}"
            for node in ast.walk(self.tree)
            if isinstance(node, ast.BinOp)
            and isinstance(node.op, ast.BitOr)
            and id(node) not in inside
            and any(
                isinstance(side, ast.Constant) and side.value is None
                for side in (node.left, node.right)
            )
        ]
        self.assertEqual(problems, [])

    def test_text_files_are_written_with_lf_on_every_python(self):
        subject = load_subject()
        newlines = []
        real_open = Path.open

        def recording_open(path, *args, **kwargs):
            newlines.append(kwargs.get("newline"))
            return real_open(path, *args, **kwargs)

        with tempfile.TemporaryDirectory() as raw:
            target = Path(raw) / "theme.conf"
            with patch.object(Path, "open", recording_open):
                subject._write_text_lf(target, "a\nb\nżółw\n")
            # LF is asked for explicitly, so Windows does not write CRLF either
            # (on Linux the bytes alone would pass without it)
            self.assertEqual(newlines, ["\n"])
            self.assertEqual(target.read_bytes(), "a\nb\nżółw\n".encode("utf-8"))

    def test_old_python_gets_a_friendly_message(self):
        subject = load_subject()
        self.assertIsNone(subject._python_version_problem((3, 9, 0)))
        self.assertIsNone(subject._python_version_problem((3, 12, 1, "final", 0)))
        message = subject._python_version_problem((3, 8, 10, "final", 0))
        self.assertIn("3.9", message)
        self.assertIn("3.8.10", message)
        err = io.StringIO()
        with (
            patch.object(subject, "_python_version_problem", return_value="too old"),
            patch.object(
                subject,
                "create_parser",
                side_effect=AssertionError("must stop before parsing"),
            ),
            contextlib.redirect_stderr(err),
        ):
            self.assertEqual(subject.main(["--list-themes"]), 2)
        self.assertIn("too old", err.getvalue())


class PillowCompatibilityTests(unittest.TestCase):
    def test_version_parsing(self):
        subject = load_subject()
        parse = subject._pillow_version
        self.assertEqual(parse(SimpleNamespace(__version__="9.0.1")), (9, 0, 1))
        self.assertEqual(parse(SimpleNamespace(__version__="10.1.0.dev0")), (10, 1, 0))
        self.assertEqual(parse(SimpleNamespace(__version__="8.2")), (8, 2, 0))
        self.assertEqual(parse(SimpleNamespace(__version__="12")), (12, 0, 0))
        self.assertEqual(parse(SimpleNamespace(__version__="weird")), ())
        self.assertEqual(parse(SimpleNamespace()), ())

    def test_pillow_before_9_1_is_usable_through_the_legacy_constants(self):
        subject = load_subject()
        modules = _fake_pillow("9.0.1", resampling=False)
        with patch.dict(sys.modules, modules):
            self.assertIsNone(subject._load_pillow())
        image = modules["PIL.Image"]
        self.assertEqual(subject.RESAMPLE_LANCZOS, image.LANCZOS)
        self.assertEqual(subject.RESAMPLE_BILINEAR, image.BILINEAR)
        self.assertEqual(subject.RESAMPLE_BICUBIC, image.BICUBIC)
        self.assertEqual(subject.RESAMPLE_BOX, image.BOX)

    def test_modern_pillow_uses_the_resampling_enum(self):
        subject = load_subject()
        modules = _fake_pillow("11.0.0", resampling=True)
        with patch.dict(sys.modules, modules):
            self.assertIsNone(subject._load_pillow())
        enum = modules["PIL.Image"].Resampling
        self.assertEqual(subject.RESAMPLE_LANCZOS, enum.LANCZOS)
        self.assertEqual(subject.RESAMPLE_BOX, enum.BOX)

    def test_the_installed_pillow_provides_the_constants(self):
        subject = load_subject()
        if subject.PIL_IMPORT_ERROR is not None:
            self.skipTest("Pillow is not installed")
        for name in ("LANCZOS", "BILINEAR", "BICUBIC", "BOX"):
            self.assertIsNotNone(getattr(subject, f"RESAMPLE_{name}"), name)

    def test_renderers_do_not_use_the_9_1_only_names(self):
        source = SUBJECT_PATH.read_text(encoding="utf-8")
        self.assertEqual(source.count("Image.Resampling"), 0)
        self.assertNotIn("font_size=", source)  # ImageDraw.text(font_size=) is 10.1+

    def test_pillow_older_than_the_minimum_counts_as_missing(self):
        subject = load_subject()
        modules = _fake_pillow("8.1.2", resampling=False)
        with patch.dict(sys.modules, modules):
            error = subject._load_pillow()
            self.assertIsInstance(error, ImportError)
            self.assertIn("8.1.2", str(error))
            self.assertIn("older", str(error))
            # the old copy must not stay cached, or the retry after pip finds it again
            for name in modules:
                self.assertNotIn(name, sys.modules)

    def test_minimum_is_the_oldest_pillow_with_every_api_the_script_uses(self):
        subject = load_subject()
        # ImageDraw.rounded_rectangle arrived in 8.2.0 and is the newest API left
        self.assertEqual(subject.MIN_PILLOW, (8, 2, 0))

    def test_too_old_pillow_is_upgraded_not_kept(self):
        subject = load_subject()
        commands = []
        with (
            patch.object(
                subject, "PIL_IMPORT_ERROR", ImportError("Pillow 8.1.2 is older")
            ),
            patch.object(subject.platform, "system", return_value="Windows"),
            patch.object(subject, "_in_venv", return_value=False),
            patch.object(subject, "_reload_pillow", side_effect=(False, True)),
            patch.object(
                subject.subprocess,
                "run",
                side_effect=lambda command: (
                    commands.append(command) or subprocess.CompletedProcess(command, 0)
                ),
            ),
            patch.object(subject, "is_monospace_font_available", return_value=True),
        ):
            subject._ensure_graphics_dependencies()
        self.assertIn("--upgrade", commands[0])


class PillowBootstrapBranchTests(unittest.TestCase):
    """Linux package manager, venv, --user, PEP 668 and the missing restart loop."""

    def _run(self, subject, *, system="Linux", venv=False, reload=(True,), pip=0):
        events = []

        def fake_pip(command):
            events.append(("pip", command))
            return subprocess.CompletedProcess(command, pip)

        with (
            patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")),
            patch.object(subject.platform, "system", return_value=system),
            patch.object(subject, "_in_venv", return_value=venv),
            patch.object(
                subject,
                "bootstrap_linux_dependencies",
                side_effect=lambda names: events.append(("distro", tuple(names))),
            ),
            patch.object(subject, "_reload_pillow", side_effect=reload),
            patch.object(subject.subprocess, "run", side_effect=fake_pip),
            patch.object(
                subject.os,
                "execv",
                side_effect=AssertionError("Pillow bootstrap must not restart"),
            ),
            patch.object(subject, "is_monospace_font_available", return_value=True),
        ):
            try:
                subject._ensure_graphics_dependencies()
            except subject.ThemeError as exc:
                events.append(("error", str(exc)))
        return events

    def test_linux_uses_the_distribution_package_first(self):
        events = self._run(load_subject(), reload=(True,))
        self.assertEqual(events, [("distro", ("Pillow",))])  # no pip needed

    def test_linux_falls_back_to_pip_user_when_the_package_does_not_help(self):
        events = self._run(load_subject(), reload=(False, True))
        self.assertEqual(events[0], ("distro", ("Pillow",)))
        command = events[1][1]
        self.assertEqual(events[1][0], "pip")
        self.assertIn("--user", command)
        self.assertEqual(len(events), 2)

    def test_linux_continues_when_there_is_no_package_manager(self):
        subject = load_subject()
        events = []
        with (
            patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")),
            patch.object(subject.platform, "system", return_value="Linux"),
            patch.object(subject, "_in_venv", return_value=False),
            patch.object(
                subject,
                "bootstrap_linux_dependencies",
                side_effect=subject.ThemeError("no supported package manager"),
            ),
            patch.object(subject, "_reload_pillow", side_effect=(False, True)),
            patch.object(
                subject.subprocess,
                "run",
                side_effect=lambda command: (
                    events.append(command) or subprocess.CompletedProcess(command, 0)
                ),
            ),
            patch.object(subject, "is_monospace_font_available", return_value=True),
        ):
            subject._ensure_graphics_dependencies()
        self.assertEqual(len(events), 1)

    def test_venv_skips_the_distribution_and_the_user_flag(self):
        events = self._run(load_subject(), venv=True, reload=(False, True))
        self.assertEqual([kind for kind, _ in events], ["pip"])
        command = events[0][1]
        self.assertNotIn("--user", command)
        self.assertEqual(command[:4], [sys.executable, "-m", "pip", "install"])

    def test_windows_installs_for_the_user_and_never_calls_the_distribution(self):
        events = self._run(load_subject(), system="Windows", reload=(False, True))
        self.assertEqual([kind for kind, _ in events], ["pip"])
        self.assertIn("--user", events[0][1])

    def test_externally_managed_python_reports_the_manual_command(self):
        # PEP 668: pip refuses (exit code 1); nothing may be forced or retried
        events = self._run(load_subject(), reload=(False,), pip=1)
        kinds = [kind for kind, _ in events]
        self.assertEqual(kinds, ["distro", "pip", "error"])
        message = events[-1][1]
        self.assertIn(f'"{sys.executable}" -m pip install Pillow', message)
        self.assertNotIn("--break-system-packages", str(events[1][1]))

    def test_pip_that_cannot_start_is_a_failed_install(self):
        subject = load_subject()

        def broken(_command):
            raise OSError("no pip")

        with patch.object(subject, "_in_venv", return_value=False):
            self.assertFalse(subject._pip_install_pillow(broken))

    def test_the_bootstrap_has_no_restart_in_the_source(self):
        self.assertNotIn("execv", SUBJECT_PATH.read_text(encoding="utf-8"))

    def test_reload_puts_a_fresh_user_site_in_front_of_the_system_one(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            user_site = Path(raw) / "site-packages"
            user_site.mkdir()
            with (
                patch.object(subject.sys, "path", ["/system/dist-packages"]),
                patch("site.ENABLE_USER_SITE", True),
                patch("site.getusersitepackages", return_value=str(user_site)),
                patch.object(subject, "_load_pillow", return_value=None),
            ):
                self.assertTrue(subject._reload_pillow())
                self.assertEqual(subject.sys.path[0], str(user_site))
        self.assertIsNone(subject.PIL_IMPORT_ERROR)

    def test_reload_reports_a_pillow_that_is_still_missing(self):
        subject = load_subject()
        with (
            patch.object(subject, "_load_pillow", return_value=ImportError("gone")),
            patch("site.ENABLE_USER_SITE", False),
        ):
            self.assertFalse(subject._reload_pillow())


class TooOldPillowRerunTests(unittest.TestCase):
    """A Pillow that was already imported cannot be reloaded in this process (its
    C extension stays cached), so the command is re-run in a child after pip."""

    def _run(self, subject, *, was_old, env=None, pip=0, child=0, child_error=None):
        calls = []

        def fake_run(command, **kwargs):
            calls.append((list(command), kwargs))
            if "pip" in command:
                return subprocess.CompletedProcess(command, pip)
            if child_error is not None:
                raise child_error
            return subprocess.CompletedProcess(command, child)

        outcome = []
        with (
            patch.dict(os.environ, env or {}),
            patch.object(
                subject, "PIL_IMPORT_ERROR", ImportError("Pillow 8.1.2 is older")
            ),
            patch.object(subject, "PILLOW_LOADED_OLD", was_old),
            patch.object(subject.platform, "system", return_value="Windows"),
            patch.object(subject, "_in_venv", return_value=False),
            patch.object(subject, "_reload_pillow", side_effect=(False, True)) as reload,
            patch.object(subject.subprocess, "run", side_effect=fake_run),
            patch.object(subject.sys, "argv", ["build_and_deploy_theme.py", "--dry-run-x"]),
            patch.object(subject, "is_monospace_font_available", return_value=True),
        ):
            if env is None:
                os.environ.pop(subject.PILLOW_RERUN_ENV, None)
            try:
                subject._ensure_graphics_dependencies()
            except (subject.PillowRerun, subject.ThemeError) as exc:
                outcome.append(exc)
        return calls, outcome, reload

    def test_loading_a_too_old_pillow_is_remembered(self):
        subject = load_subject()
        modules = _fake_pillow("8.1.2", resampling=False)
        with patch.dict(sys.modules, modules), patch.object(
            subject, "PILLOW_LOADED_OLD", False
        ):
            self.assertIsInstance(subject._load_pillow(), ImportError)
            self.assertTrue(subject.PILLOW_LOADED_OLD)

    def test_upgrade_of_an_imported_pillow_reruns_the_command_in_a_child(self):
        subject = load_subject()
        calls, outcome, reload = self._run(subject, was_old=True, child=7)
        self.assertEqual([("pip" in c) for c, _ in calls], [True, False])
        child, kwargs = calls[1]
        self.assertEqual(
            child, [sys.executable, "build_and_deploy_theme.py", "--dry-run-x"]
        )
        self.assertEqual(kwargs["env"][subject.PILLOW_RERUN_ENV], "1")
        self.assertEqual(len(outcome), 1)
        self.assertIsInstance(outcome[0], subject.PillowRerun)
        self.assertEqual(outcome[0].code, 7)
        self.assertEqual(reload.call_count, 1)  # only the pre-pip attempt

    def test_missing_pillow_is_still_reloaded_in_process(self):
        subject = load_subject()
        calls, outcome, reload = self._run(subject, was_old=False)
        self.assertEqual([("pip" in c) for c, _ in calls], [True])
        self.assertEqual(outcome, [])
        self.assertEqual(reload.call_count, 2)

    def test_failed_pip_does_not_rerun_anything(self):
        subject = load_subject()
        calls, outcome, _ = self._run(subject, was_old=True, pip=1)
        self.assertEqual(len(calls), 1)
        self.assertIsInstance(outcome[0], subject.ThemeError)

    def test_the_child_that_still_sees_an_old_pillow_neither_upgrades_nor_reruns(self):
        subject = load_subject()
        calls, outcome, _ = self._run(
            subject, was_old=True, env={"GHOUL_CYBER_PILLOW_RERUN": "1"}
        )
        self.assertEqual(calls, [])
        self.assertIsInstance(outcome[0], subject.ThemeError)
        self.assertIn("-m pip install", str(outcome[0]))

    def test_a_child_that_cannot_start_asks_for_a_manual_rerun(self):
        subject = load_subject()
        calls, outcome, _ = self._run(
            subject, was_old=True, child_error=OSError("no process")
        )
        self.assertIsInstance(outcome[0], subject.ThemeError)
        self.assertIn("run this command again", str(outcome[0]))

    def test_main_returns_the_childs_exit_code(self):
        subject = load_subject()
        with (
            patch.object(
                subject, "_ensure_graphics_dependencies", side_effect=subject.PillowRerun(5)
            ),
        ):
            code = subject.main(
                ["--no-config", "--resolution", "1920x1080", "--build-only"]
            )
        self.assertEqual(code, 5)


class ExplicitFontTests(unittest.TestCase):
    def test_a_missing_font_is_an_error_not_a_silent_fallback(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            with self.assertRaisesRegex(subject.ThemeError, "--font .*typo.ttf"):
                subject.find_font(Path(raw) / "typo.ttf", 12)
            with patch.object(subject, "PREFERRED_FONT", Path(raw) / "typo.ttf"):
                with self.assertRaisesRegex(subject.ThemeError, "--font"):
                    subject.find_font(None, 12)

    def test_a_file_that_is_not_a_font_is_an_error(self):
        subject = load_subject()
        if subject.PIL_IMPORT_ERROR is not None:
            self.skipTest("Pillow is not installed")
        with tempfile.TemporaryDirectory() as raw:
            bogus = Path(raw) / "notes.ttf"
            bogus.write_text("this is not a font", encoding="utf-8")
            with self.assertRaisesRegex(subject.ThemeError, "not a readable"):
                subject.find_font(bogus, 12)

    def test_a_bad_font_stops_the_dependency_check_before_any_install(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            with (
                patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")),
                patch.object(subject.platform, "system", return_value="Linux"),
                patch.object(
                    subject,
                    "bootstrap_linux_dependencies",
                    side_effect=AssertionError("must not install"),
                ),
                patch.object(
                    subject, "_pip_install_pillow", side_effect=AssertionError("pip")
                ),
            ):
                with self.assertRaisesRegex(subject.ThemeError, "--font"):
                    subject._ensure_graphics_dependencies(Path(raw) / "typo.ttf")

    def test_main_rejects_a_mistyped_font_and_builds_nothing(self):
        subject = load_subject()
        err = io.StringIO()
        with tempfile.TemporaryDirectory() as raw:
            with (
                patch.object(
                    subject, "build_theme", side_effect=AssertionError("must not build")
                ),
                contextlib.redirect_stderr(err),
            ):
                code = subject.main(
                    [
                        "--no-config",
                        "--build-only",
                        "--resolution",
                        "1920x1080",
                        "--font",
                        str(Path(raw) / "typo.ttf"),
                    ]
                )
        self.assertEqual(code, 2)
        self.assertIn("--font", err.getvalue())

    def test_main_hands_the_font_to_every_renderer(self):
        subject = load_subject()
        seen = {}

        def build(_source, _output, _resolution, _hardware, font_path, **_kwargs):
            seen["argument"] = font_path
            seen["preferred"] = subject.PREFERRED_FONT
            raise subject.ThemeError("stop after the font was handed over")

        with (
            patch.object(subject, "_ensure_graphics_dependencies"),
            patch.object(
                subject, "detect_hardware", return_value=subject.HardwareInfo()
            ),
            patch.object(subject, "detect_input_devices", return_value=None),
            patch.object(subject, "build_theme", side_effect=build),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            font = Path("fonts") / "mine.ttf"
            subject.main(
                ["--no-config", "--resolution", "1920x1080", "--font", str(font)]
            )
        self.assertEqual(seen, {"argument": font, "preferred": font})

    def test_fallback_renderers_load_the_explicit_font(self):
        subject = load_subject()
        if subject.PIL_IMPORT_ERROR is not None:
            self.skipTest("Pillow is not installed")
        real = subject.ImageFont
        loaded = []
        recording = SimpleNamespace(
            truetype=lambda path, size: (
                loaded.append(str(path)) or real.truetype(str(system), size)
            )
        )
        system = _system_font(subject)
        with tempfile.TemporaryDirectory() as raw:
            mine = Path(raw) / "mine.ttf"
            shutil.copyfile(system, mine)
            with (
                patch.object(subject, "PREFERRED_FONT", mine),
                patch.object(subject, "ImageFont", recording),
            ):
                subject.render_cyber_icon(96, "os_arch")
                subject.render_cyber_card(
                    96, glyph="win", title="WINDOWS", label="CORE", index="01"
                )
            self.assertIn(str(mine.resolve()), loaded)
            # only the CJK probe of the card may look at other files
            cjk = {str(c) for c in subject.CJK_FONT_CANDIDATES}
            self.assertLessEqual(set(loaded) - {str(mine.resolve())}, cjk)

    def test_windows_fonts_are_looked_up_on_the_system_drive(self):
        with tempfile.TemporaryDirectory() as raw:
            for variable in ("WINDIR", "SystemRoot"):
                with patch.dict(
                    "os.environ", {"WINDIR": "", "SystemRoot": "", variable: raw}
                ):
                    subject = load_subject()
                fonts = Path(raw) / "Fonts"
                names = {c.name for c in subject.FONT_CANDIDATES if c.parent == fonts}
                self.assertTrue(
                    {"consola.ttf", "lucon.ttf", "cour.ttf"} <= names, variable
                )
                cjk = [c for c in subject.CJK_FONT_CANDIDATES if c.parent == fonts]
                self.assertTrue(cjk, variable)

    def test_windows_font_directory_falls_back_to_c(self):
        with patch.dict("os.environ", {"WINDIR": "", "SystemRoot": ""}):
            subject = load_subject()
        windows = [
            c for c in subject.FONT_CANDIDATES if c.name in ("consola.ttf", "cour.ttf")
        ]
        self.assertTrue(windows)
        for candidate in windows:
            self.assertEqual(candidate.parts[-2], "Fonts")


class DryRunTests(unittest.TestCase):
    ARGS = ["--no-config", "--dry-run", "--resolution", "1920x1080"]

    def _forbid_installs(self, subject):
        return (
            patch.object(
                subject,
                "bootstrap_linux_dependencies",
                side_effect=AssertionError("dry run must not install packages"),
            ),
            patch.object(
                subject, "_pip_install_pillow", side_effect=AssertionError("no pip")
            ),
            patch.object(
                subject.subprocess, "run", side_effect=AssertionError("no process")
            ),
            patch.object(
                subject, "build_theme", side_effect=AssertionError("must not build")
            ),
        )

    def test_dry_run_with_pillow_missing_installs_nothing(self):
        subject = load_subject()
        err = io.StringIO()
        with contextlib.ExitStack() as stack:
            for guard in self._forbid_installs(subject):
                stack.enter_context(guard)
            stack.enter_context(
                patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL"))
            )
            stack.enter_context(
                patch.object(subject.platform, "system", return_value="Linux")
            )
            stack.enter_context(patch.object(subject, "_in_venv", return_value=False))
            stack.enter_context(
                patch.object(subject, "linux_package_manager", return_value="apt-get")
            )
            stack.enter_context(contextlib.redirect_stderr(err))
            code = subject.main(self.ARGS)
        self.assertEqual(code, 2)
        message = err.getvalue()
        self.assertIn("dry run", message)
        self.assertIn("python3-pil", message)  # what a real run would install
        self.assertIn("nothing was changed", message)

    def test_dry_run_names_the_pip_install_on_windows(self):
        subject = load_subject()
        with contextlib.ExitStack() as stack:
            for guard in self._forbid_installs(subject):
                stack.enter_context(guard)
            stack.enter_context(
                patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL"))
            )
            stack.enter_context(
                patch.object(subject.platform, "system", return_value="Windows")
            )
            with self.assertRaisesRegex(subject.ThemeError, r"pip install.*Pillow"):
                subject._ensure_graphics_dependencies(dry_run=True)

    def test_dry_run_with_only_the_font_missing_continues(self):
        subject = load_subject()
        output = io.StringIO()
        with contextlib.ExitStack() as stack:
            for guard in self._forbid_installs(subject):
                stack.enter_context(guard)
            stack.enter_context(patch.object(subject, "PIL_IMPORT_ERROR", None))
            stack.enter_context(
                patch.object(subject, "is_monospace_font_available", return_value=False)
            )
            stack.enter_context(
                patch.object(subject.platform, "system", return_value="Linux")
            )
            stack.enter_context(
                patch.object(subject, "linux_package_manager", return_value="apt-get")
            )
            stack.enter_context(contextlib.redirect_stdout(output))
            subject._ensure_graphics_dependencies(dry_run=True)  # no exception
        self.assertIn("fonts-dejavu-core", output.getvalue())
        self.assertIn("dry run", output.getvalue())

    def test_main_passes_dry_run_to_the_dependency_check(self):
        subject = load_subject()
        calls = []
        with (
            patch.object(
                subject,
                "_ensure_graphics_dependencies",
                side_effect=lambda *a, **k: calls.append((a, k)),
            ),
            patch.object(
                subject, "detect_hardware", return_value=subject.HardwareInfo()
            ),
            patch.object(subject, "detect_input_devices", return_value=None),
            patch.object(
                subject, "build_theme", side_effect=subject.ThemeError("stop")
            ),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            subject.main(self.ARGS)
            subject.main([a for a in self.ARGS if a != "--dry-run"])
        self.assertTrue(calls[0][1]["dry_run"])
        self.assertFalse(calls[1][1]["dry_run"])


class ElevatedChildTests(unittest.TestCase):
    """The administrator child must not need the invoking user's Pillow."""

    def _theme(self, subject, root: Path) -> Path:
        theme = root / "theme"
        theme.mkdir()
        hashes = {}
        for relative in subject.IMAGE_SIZES:
            target = theme / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(b"png:" + relative.encode("utf-8"))
            hashes[relative] = hashlib.sha256(target.read_bytes()).hexdigest()
        conf = theme / "theme.conf"
        conf.write_bytes(b"banner themes/ghoul-cyber/background.png\n")
        hashes["theme.conf"] = hashlib.sha256(conf.read_bytes()).hexdigest()
        state = {
            "format_version": 1,
            "resolution": "1920x1080",
            "geometry": {
                "big": subject.BIG_ICON_SIZE,
                "small": subject.SMALL_ICON_SIZE,
                "selection_scale": subject.SELECTION_SCALE,
            },
            "sha256": hashes,
        }
        (theme / "install-state.json").write_text(json.dumps(state), encoding="utf-8")
        return theme

    def test_hash_check_needs_no_pillow(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            theme = self._theme(subject, Path(raw))
            with patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")):
                with self.assertRaisesRegex(subject.ThemeError, "Pillow is required"):
                    subject._load_theme_state(theme)  # the parent validates pixels
                state, resolution = subject._load_theme_state(
                    theme, verify_images=False
                )
            self.assertEqual(str(resolution), "1920x1080")
            self.assertIn("sha256", state)

    def test_hash_check_detects_a_changed_image(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            theme = self._theme(subject, Path(raw))
            victim = theme / next(iter(subject.IMAGE_SIZES))
            victim.write_bytes(b"swapped after the build")
            with patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")):
                with self.assertRaisesRegex(subject.ThemeError, "changed|modified"):
                    subject._load_theme_state(theme, verify_images=False)

    def test_hash_check_detects_a_missing_image_and_a_missing_hash(self):
        subject = load_subject()
        with tempfile.TemporaryDirectory() as raw:
            theme = self._theme(subject, Path(raw))
            first = theme / next(iter(subject.IMAGE_SIZES))
            first.unlink()
            with self.assertRaisesRegex(subject.ThemeError, "missing"):
                subject._load_theme_state(theme, verify_images=False)
        with tempfile.TemporaryDirectory() as raw:
            theme = self._theme(subject, Path(raw))
            state_path = theme / "install-state.json"
            state = json.loads(state_path.read_text(encoding="utf-8"))
            state["sha256"].pop("theme.conf")
            state_path.write_text(json.dumps(state), encoding="utf-8")
            with self.assertRaisesRegex(subject.ThemeError, "theme.conf"):
                subject._load_theme_state(theme, verify_images=False)

    def test_elevated_child_installs_without_validating_pixels(self):
        subject = load_subject()
        seen = {}

        def fake_install(theme, refind_dir, **kwargs):
            seen.update(kwargs)
            return Path("S:/EFI/refind")

        with tempfile.TemporaryDirectory() as raw:
            with (
                patch.object(subject, "PIL_IMPORT_ERROR", ImportError("no PIL")),
                patch.object(
                    subject, "install_theme_windows", side_effect=fake_install
                ),
                # the child replaces sys.stdout/sys.stderr; restore them afterwards
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                code = subject.main(["--_windows-install", raw, "--dry-run"])
        self.assertEqual(code, 0)
        self.assertIs(seen.get("verify_images"), False)

    def test_administrator_running_the_script_directly_still_validates_pixels(self):
        subject = load_subject()
        seen = []
        with (
            patch.object(subject, "_windows_is_admin", return_value=True),
            patch.object(
                subject,
                "install_theme_windows",
                side_effect=lambda *a, **k: seen.append(k),
            ),
        ):
            subject.run_windows_install(
                SimpleNamespace(output_dir=Path("dist")),
                SimpleNamespace(refind_dir=None, refind_zip=None, dry_run=True),
            )
        # an administrator running the script directly has its own Pillow
        self.assertNotIn("verify_images", seen[0])


if __name__ == "__main__":
    unittest.main()
