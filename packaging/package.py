#!/usr/bin/env python3
"""The program archives of the Rust build and the checksum file of a release folder.

    python packaging/package.py program --os windows --binary <exe> --version v3.0.0 --out release/v3.0.0
    python packaging/package.py program --os linux   --binary <elf> --version v3.0.0 --out release/v3.0.0
    python packaging/package.py sums --dir release/v3.0.0
    python packaging/package.py all --version v3.0.0 [--out release] [--skip-build] [-- make_release flags]
    python packaging/package.py check-native --binary <program> [--home <repo>]
    python packaging/package.py check-crt --binary <exe>

`program` writes ghoul-cyber-program-<version>-<os>-x86_64.(zip|tar.gz): the binary, the launcher of that
OS, LICENSE, both READMEs, boot-config.example.json and the data the binary reads (themes/, ai_icons/ and
the source images of the repository root), taken from the files git tracks (working-tree content, minus
`export-ignore`), so a personal boot-config.json or a generated file can never get in.
`sums` (re)writes SHA256SUMS.txt for every other file of a folder.
`all` is the one-command local run for the host OS: the boot manager image (`cargo xtask build`), cargo build,
tools make_release (the theme zips and the source archive), the check that the program embeds the image, the
program archive, the checksums and the two hashes of the AUR template.
`check-native` runs the program as `--build-only --boot-manager native` and needs a non-empty
esp/EFI/ghoul/ghoulx64.efi; `check-crt` fails if a Windows exe imports the Visual C++ runtime or the universal CRT.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import os
import platform
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
ARCH = "x86_64"
TARGETS = {
    "windows": {
        "binary": "build_and_deploy_theme.exe",
        "launcher": "install-windows.cmd",
        "kind": "zip",
    },
    "linux": {
        "binary": "build_and_deploy_theme",
        "launcher": "install-linux.sh",
        "kind": "tar.gz",
    },
}
DOCS = ["LICENSE", "README.md", "README.pl.md", "boot-config.example.json"]
IMAGE_SUFFIXES = (".png", ".jpg", ".jpeg")


def git(*args: str, repo: Path = REPO) -> bytes:
    return subprocess.run(
        ["git", "-C", str(repo), *args], check=True, capture_output=True
    ).stdout


def tracked(repo: Path = REPO) -> list[str]:
    return [
        p for p in git("ls-files", "-z", repo=repo).decode("utf-8").split("\0") if p
    ]


def export_ignored(paths: list[str], repo: Path = REPO) -> set[str]:
    """Paths (or a folder above them) marked `export-ignore`, the rule `git archive` applies."""
    wanted = set(paths)
    for path in paths:
        wanted.update(
            str(parent) for parent in Path(path).parents if str(parent) != "."
        )
    request = "\0".join(sorted(wanted)).encode("utf-8")
    out = (
        subprocess.run(
            ["git", "-C", str(repo), "check-attr", "-z", "--stdin", "export-ignore"],
            input=request,
            check=True,
            capture_output=True,
        )
        .stdout.decode("utf-8")
        .split("\0")
    )
    marked = {out[i] for i in range(0, len(out) - 2, 3) if out[i + 2] == "set"}
    return {
        p
        for p in paths
        if p in marked or any(str(parent) in marked for parent in Path(p).parents)
    }


def data_files(os_name: str, repo: Path = REPO) -> list[str]:
    """Repository paths that go into the program archive of `os_name`, sorted."""
    files = tracked(repo)
    skip = export_ignored(files, repo)
    wanted = {TARGETS[os_name]["launcher"], *DOCS}
    for path in files:
        if path in skip:
            continue
        root_image = (
            "/" not in path
            and path.lower().endswith(IMAGE_SUFFIXES)
            and "preview" not in path.lower()
        )
        if path.startswith(("themes/", "ai_icons/")) or root_image:
            wanted.add(path)
    missing = sorted(w for w in wanted if w not in set(files))
    if missing:
        raise SystemExit(
            f"not tracked by git (nothing to package): {', '.join(missing)}"
        )
    return sorted(wanted)


def epoch(repo: Path = REPO) -> int:
    """Fixed time stamp of the members: SOURCE_DATE_EPOCH, else the last commit."""
    if os.environ.get("SOURCE_DATE_EPOCH"):
        return int(os.environ["SOURCE_DATE_EPOCH"])
    try:
        return int(git("log", "-1", "--format=%ct", repo=repo).decode().strip())
    except (OSError, subprocess.CalledProcessError, ValueError):
        return 1_700_000_000


def archive_name(version: str, os_name: str) -> str:
    return f"ghoul-cyber-program-{version}-{os_name}-{ARCH}.{TARGETS[os_name]['kind']}"


def build_program_archive(
    os_name: str, binary: Path, version: str, out_dir: Path, repo: Path = REPO
) -> Path:
    spec = TARGETS[os_name]
    if not binary.is_file():
        raise SystemExit(f"binary not found: {binary}")
    top = f"ghoul-cyber-{version}-{os_name}-{ARCH}"
    # (member name, bytes source, mode): the binary and the launcher are the only executables
    members = [(spec["binary"], binary, 0o755)]
    for path in data_files(os_name, repo):
        members.append(
            (path, repo / path, 0o755 if path == spec["launcher"] else 0o644)
        )
    out_dir.mkdir(parents=True, exist_ok=True)
    target = out_dir / archive_name(version, os_name)
    stamp = epoch(repo)
    if spec["kind"] == "zip":
        # zip stores times from 1980 on
        date_time = time.gmtime(max(stamp, 315_532_800))[:6]
        with zipfile.ZipFile(
            target, "w", zipfile.ZIP_DEFLATED, compresslevel=6
        ) as archive:
            for name, source, mode in members:
                info = zipfile.ZipInfo(f"{top}/{name}", date_time)
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = (0o100000 | mode) << 16
                archive.writestr(info, source.read_bytes())
    else:
        with (
            open(target, "wb") as raw,
            gzip.GzipFile(fileobj=raw, mode="wb", mtime=stamp, compresslevel=9) as gz,
        ):
            with tarfile.open(
                fileobj=gz, mode="w", format=tarfile.PAX_FORMAT
            ) as archive:
                for name, source, mode in members:
                    info = tarfile.TarInfo(f"{top}/{name}")
                    data = source.read_bytes()
                    info.size, info.mode, info.mtime = len(data), mode, stamp
                    info.uid = info.gid = 0
                    info.uname = info.gname = "root"
                    archive.addfile(info, io.BytesIO(data))
    return target


def write_sums(folder: Path) -> Path:
    lines = []
    for path in sorted(
        p for p in folder.iterdir() if p.is_file() and p.name != "SHA256SUMS.txt"
    ):
        digest = hashlib.sha256()
        with open(path, "rb") as handle:
            for block in iter(lambda: handle.read(1 << 20), b""):
                digest.update(block)
        lines.append(f"{digest.hexdigest()}  {path.name}")
    target = folder / "SHA256SUMS.txt"
    target.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    return target


def pe_imports(path: Path) -> list[str]:
    """DLL names a 64-bit Windows exe imports (import table and delay-load table), lower case."""
    data = path.read_bytes()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[pe : pe + 4] != b"PE\0\0":
        raise SystemExit(f"not a PE file: {path}")
    sections, _, _, _, opt_size = struct.unpack_from("<HIIIH", data, pe + 6)
    opt = pe + 24
    if struct.unpack_from("<H", data, opt)[0] != 0x20B:
        raise SystemExit(f"not a PE32+ (64-bit) file: {path}")
    table = opt + opt_size
    spans = []
    for i in range(sections):
        _, vsize, vaddr, rawsize, rawptr = struct.unpack_from(
            "<8sIIII", data, table + 40 * i
        )
        spans.append((vaddr, max(vsize, rawsize), rawptr))

    def offset(rva: int) -> int:
        for vaddr, size, rawptr in spans:
            if vaddr <= rva < vaddr + size:
                return rva - vaddr + rawptr
        raise SystemExit(f"bad RVA {rva:#x} in {path}")

    def cstring(rva: int) -> str:
        start = offset(rva)
        return data[start : data.index(b"\0", start)].decode("ascii").lower()

    names: list[str] = []
    # (data directory index, descriptor size, offset of the name RVA in a descriptor)
    for index, size, name_at in ((1, 20, 12), (13, 32, 4)):
        rva, length = struct.unpack_from("<II", data, opt + 112 + 8 * index)
        if not rva:
            continue
        start = offset(rva)
        while start + size <= len(data):
            name_rva = struct.unpack_from("<I", data, start + name_at)[0]
            if not name_rva:
                break
            names.append(cstring(name_rva))
            start += size
    return names


# the Visual C++ runtime and the universal CRT: a PC without the redistributable lacks them
CRT_DLLS = (
    "vcruntime",
    "msvcp",
    "msvcr",
    "concrt",
    "vcomp",
    "ucrtbase",
    "api-ms-win-crt-",
)


def check_static_crt(binary: Path) -> int:
    imports = pe_imports(binary)
    bad = [name for name in imports if name.startswith(CRT_DLLS)]
    print(f"{binary.name} imports: {', '.join(sorted(set(imports)))}")
    if bad:
        print(
            f"ERROR: the C runtime is linked dynamically: {', '.join(sorted(set(bad)))}"
        )
        return 1
    print("OK: no Visual C++ runtime or universal CRT DLL is imported")
    return 0


def check_native_embedded(binary: Path, home: Path | None = None) -> int:
    """Run the program as a build-only native install and demand a non-empty EFI/ghoul/ghoulx64.efi."""
    env = {k: v for k, v in os.environ.items() if k != "GHOUL_CYBER_HOME"}
    if home:
        env["GHOUL_CYBER_HOME"] = str(home)
    with tempfile.TemporaryDirectory(prefix="ghoul-native-") as tmp:
        command = [
            str(binary.resolve()), "--build-only", "--boot-manager", "native",
            "--no-config", "--resolution", "1280x720", "--bluetooth", "off",
            "--cpu", "X", "--ram", "X", "--gpu", "X", "--nvme", "X",
            "--secure-boot", "off", "--output-dir", tmp,
        ]  # fmt: skip
        run = subprocess.run(
            command, env=env, cwd=tmp, capture_output=True, text=True, errors="replace"
        )
        image = Path(tmp) / "esp" / "EFI" / "ghoul" / "ghoulx64.efi"
        size = image.stat().st_size if image.is_file() else 0
        if run.returncode != 0 or not size:
            print(run.stdout[-1500:], run.stderr[-1500:], sep="\n")
            print(
                f"ERROR: --boot-manager native wrote no ghoulx64.efi (exit {run.returncode}): "
                "build rust/bootmgr first (`cargo xtask build`), then the program"
            )
            return 1
    print(f"OK: the program embeds the boot manager image ({size} bytes)")
    return 0


def sha256_of(path: Path, text: bool = False) -> str:
    data = path.read_bytes()
    if text:  # a Windows checkout may have CRLF; the published file is LF
        data = data.replace(b"\r\n", b"\n")
    return hashlib.sha256(data).hexdigest()


def print_template_sums(folder: Path) -> None:
    """The two hashes the AUR template needs, when the Linux program archive is in `folder`."""
    for tarball in sorted(folder.glob("ghoul-cyber-program-*-linux-x86_64.tar.gz")):
        print(
            "AUR PKGBUILD: sha256sums=("
            f"'{sha256_of(tarball)}' '{sha256_of(REPO / 'packaging/linux/ghoul-cyber', True)}')"
        )


def host_os() -> str:
    return {"Windows": "windows", "Linux": "linux"}.get(platform.system(), "")


def run_all(args: argparse.Namespace, passthrough: list[str]) -> int:
    os_name = host_os()
    if not os_name:
        raise SystemExit("`all` builds for Windows or Linux only")
    rust = args.rust_dir
    exe = ".exe" if os_name == "windows" else ""
    if not args.skip_build:
        # the boot manager image first: build.rs of the program embeds rust/bootmgr/target/ghoulx64.efi
        subprocess.run(
            ["cargo", "xtask", "build"], cwd=args.rust_dir / "bootmgr", check=True
        )
        subprocess.run(
            [
                "cargo",
                "build",
                "--release",
                "-p",
                "build_and_deploy_theme",
                "-p",
                "make_release",
            ],
            cwd=rust,
            check=True,
        )
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", rust / "target")) / "release"
    out_dir = args.out / args.version
    env = dict(os.environ, GHOUL_CYBER_HOME=str(REPO))
    if not args.no_make_release:
        subprocess.run(
            [
                str(target_dir / f"make_release{exe}"),
                "--version",
                args.version,
                "--out",
                str(args.out),
                *passthrough,
            ],
            check=True,
            env=env,
        )
    out_dir.mkdir(parents=True, exist_ok=True)
    binary = target_dir / ("build_and_deploy_theme" + exe)
    # the archive must hold a program that can install the native boot manager
    if check_native_embedded(binary, REPO):
        return 1
    if os_name == "windows" and check_static_crt(binary):
        return 1
    print(
        f"program archive: {build_program_archive(os_name, binary, args.version, out_dir).name}"
    )
    print(f"checksums: {write_sums(out_dir).name}")
    print_template_sums(out_dir)
    return 0


def main(argv: list[str] | None = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    passthrough: list[str] = []
    if "--" in argv:
        split = argv.index("--")
        argv, passthrough = argv[:split], argv[split + 1 :]
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = parser.add_subparsers(dest="command", required=True)
    program = sub.add_parser("program", help="one program archive for one OS")
    program.add_argument("--os", choices=sorted(TARGETS), required=True)
    program.add_argument("--binary", type=Path, required=True)
    program.add_argument("--version", required=True)
    program.add_argument("--out", type=Path, required=True)
    sums = sub.add_parser("sums", help="write SHA256SUMS.txt for a folder")
    sums.add_argument("--dir", type=Path, required=True)
    everything = sub.add_parser("all", help="build and package everything for this OS")
    everything.add_argument("--version", required=True)
    everything.add_argument("--out", type=Path, default=REPO / "release")
    everything.add_argument(
        "--rust-dir",
        type=Path,
        default=REPO / "rust",
        help="the cargo workspace (default: rust/)",
    )
    everything.add_argument(
        "--skip-build", action="store_true", help="use the binaries cargo already built"
    )
    everything.add_argument(
        "--no-make-release",
        action="store_true",
        help="only the program archive and the sums",
    )
    crt = sub.add_parser(
        "check-crt", help="fail if a Windows exe imports the C runtime DLLs"
    )
    crt.add_argument("--binary", type=Path, required=True)
    native = sub.add_parser(
        "check-native", help="fail if the program has no embedded boot manager image"
    )
    native.add_argument("--binary", type=Path, required=True)
    native.add_argument("--home", type=Path, help="GHOUL_CYBER_HOME (default: unset)")
    args = parser.parse_args(argv)
    if args.command == "check-crt":
        return check_static_crt(args.binary)
    if args.command == "check-native":
        return check_native_embedded(args.binary, args.home)
    if args.command == "program":
        print(build_program_archive(args.os, args.binary, args.version, args.out))
    elif args.command == "sums":
        print(write_sums(args.dir))
        print_template_sums(args.dir)
    else:
        return run_all(args, passthrough)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
