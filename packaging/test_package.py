"""packaging/package.py: what goes into the program archives, and the checksum file.

python -m pytest packaging -q        (from the repository root; needs git and the tracked files)
"""

from __future__ import annotations

import hashlib
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import package  # noqa: E402


class ProgramArchiveTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.tmp = Path(cls._tmp.name)
        cls.exe = cls.tmp / "build_and_deploy_theme.exe"
        cls.exe.write_bytes(b"MZ windows")
        cls.elf = cls.tmp / "build_and_deploy_theme"
        cls.elf.write_bytes(b"\x7fELF linux")
        cls.out = cls.tmp / "out"
        cls.zip = package.build_program_archive("windows", cls.exe, "v9.9.9", cls.out)
        cls.tar = package.build_program_archive("linux", cls.elf, "v9.9.9", cls.out)

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def names(self, which):
        if which == "zip":
            with zipfile.ZipFile(self.zip) as archive:
                return [n.split("/", 1)[1] for n in archive.namelist()]
        with tarfile.open(self.tar) as archive:
            return [n.split("/", 1)[1] for n in archive.getnames()]

    def test_file_names_follow_the_release_naming(self):
        self.assertEqual(self.zip.name, "ghoul-cyber-program-v9.9.9-windows-x86_64.zip")
        self.assertEqual(
            self.tar.name, "ghoul-cyber-program-v9.9.9-linux-x86_64.tar.gz"
        )

    def test_one_top_folder_with_the_program_launcher_data_and_docs(self):
        windows, linux = set(self.names("zip")), set(self.names("tar"))
        common = {
            "LICENSE",
            "README.md",
            "README.pl.md",
            "boot-config.example.json",
            "background.png",
        }
        self.assertTrue(common <= windows and common <= linux)
        self.assertIn("build_and_deploy_theme.exe", windows)
        self.assertIn("install-windows.cmd", windows)
        self.assertNotIn("install-linux.sh", windows)
        self.assertIn("build_and_deploy_theme", linux)
        self.assertIn("install-linux.sh", linux)
        self.assertNotIn("install-windows.cmd", linux)
        for names in (windows, linux):
            self.assertTrue(any(n.startswith("themes/") for n in names))
            self.assertTrue(any(n.startswith("ai_icons/") for n in names))

    def test_nothing_personal_or_generated_gets_in(self):
        for names in (self.names("zip"), self.names("tar")):
            for name in names:
                self.assertNotEqual(name, "boot-config.json")
                self.assertFalse(
                    name.startswith(
                        (
                            "dist/",
                            "rust/",
                            "tests/",
                            "docs/",
                            "release/",
                            "ai_icons/legacy/",
                        )
                    ),
                    name,
                )
                self.assertFalse(name.endswith((".py", ".mp4", ".wav")), name)
                self.assertNotIn("card_linux_gnu.png", name)
                self.assertFalse(
                    "/" not in name and "preview" in name.lower(), name
                )  # README screenshots

    def test_tar_modes_and_owner(self):
        with tarfile.open(self.tar) as archive:
            for member in archive.getmembers():
                name = member.name.split("/", 1)[1]
                executable = name in ("build_and_deploy_theme", "install-linux.sh")
                self.assertEqual(member.mode, 0o755 if executable else 0o644, name)
                self.assertEqual((member.uid, member.gid, member.uname), (0, 0, "root"))

    def test_launchers_keep_their_line_endings(self):
        with zipfile.ZipFile(self.zip) as archive:
            cmd = archive.read(
                next(n for n in archive.namelist() if n.endswith("install-windows.cmd"))
            )
        self.assertEqual(cmd.count(b"\n"), cmd.count(b"\r\n"))
        with tarfile.open(self.tar) as archive:
            sh = archive.extractfile(
                next(n for n in archive.getnames() if n.endswith("install-linux.sh"))
            ).read()
        self.assertNotIn(b"\r", sh)

    def test_the_binary_is_the_given_file(self):
        with zipfile.ZipFile(self.zip) as archive:
            self.assertEqual(
                archive.read(next(n for n in archive.namelist() if n.endswith(".exe"))),
                b"MZ windows",
            )

    def test_missing_binary_stops(self):
        with self.assertRaises(SystemExit):
            package.build_program_archive("linux", self.tmp / "nope", "v1", self.out)

    def test_sums_list_every_other_file_and_match(self):
        sums = package.write_sums(self.out)
        lines = sums.read_text(encoding="utf-8").splitlines()
        self.assertEqual(
            [line.split("  ", 1)[1] for line in lines],
            sorted([self.zip.name, self.tar.name]),
        )
        for line in lines:
            digest, name = line.split("  ", 1)
            self.assertEqual(
                digest, hashlib.sha256((self.out / name).read_bytes()).hexdigest()
            )
        self.assertNotIn(b"\r", sums.read_bytes())


class ProgramChecksTests(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "win32", "reads a Windows exe")
    def test_pe_imports_lists_the_dlls_of_an_exe(self):
        self.assertIn("kernel32.dll", package.pe_imports(Path(sys.executable)))

    def test_a_file_that_is_not_an_exe_stops(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "x.exe"
            fake.write_bytes(b"MZ" + bytes(0x100))
            with self.assertRaises(SystemExit):
                package.pe_imports(fake)

    def test_the_native_check_fails_for_a_program_without_the_image(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / ("fake.cmd" if sys.platform == "win32" else "fake.sh")
            body = "@exit 0" if sys.platform == "win32" else "#!/bin/sh\nexit 0"
            fake.write_text(body)
            fake.chmod(0o755)
            self.assertEqual(package.check_native_embedded(fake), 1)


if __name__ == "__main__":
    unittest.main()
