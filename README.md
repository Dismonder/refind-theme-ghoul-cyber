# Ghoul Cyber – rEFInd Bootloader Theme

**🇬🇧 English** | [🇵🇱 Polski](README.pl.md)

> **A modern cyberpunk theme for the rEFInd boot manager, designed for 4K OLED / QHD / FHD panels, with automatic hardware detection and one-command deployment.**

[![GitHub Releases](https://img.shields.io/badge/GitHub-Releases-blue?style=for-the-badge&logo=github)](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases)
[![License](https://img.shields.io/badge/License-GCPL--1.0-orange?style=for-the-badge)](LICENSE)
[![Theme Studio](https://img.shields.io/badge/App-Theme%20Studio-FF003C?style=for-the-badge&logo=github)](https://github.com/Dismonder/ghoul-cyber-theme-studio)

> 🖥️ **New: [Ghoul Cyber – Theme Studio](https://github.com/Dismonder/ghoul-cyber-theme-studio)** — the app for this theme. Pick one of 28 themes, tune it with a live preview and build or install it with one click, on Linux and Windows. **[⬇️ Download](https://github.com/Dismonder/ghoul-cyber-theme-studio/releases/latest)**

![Ghoul Cyber Preview](full_bootloader_preview_1080p.png)

---

## ☕ Support the Author

If you like the theme, it looks great on your screen, or it saved you some configuration time — you can buy me a virtual coffee:

[![Buy me a coffee on BuyCoffee.to](https://img.shields.io/badge/BuyCoffee.to-Buy%20a%20coffee%20(BLIK)-37AC49?style=for-the-badge&logo=buy-me-a-coffee&logoColor=white)](https://buycoffee.to/dismonder)
[![Support on Ko-fi](https://img.shields.io/badge/Ko--fi-Support-FF5E5B?style=for-the-badge&logo=ko-fi&logoColor=white)](https://ko-fi.com/dismonder)
[![Become a Patron on Patronite](https://img.shields.io/badge/Patronite-Become%20a%20Patron-EC1D24?style=for-the-badge)](https://patronite.pl/Dismonder)
[![GitHub Sponsors](https://img.shields.io/badge/GitHub%20Sponsors-Dismonder-EA4AAA?style=for-the-badge&logo=github-sponsors&logoColor=white)](https://github.com/sponsors/Dismonder)

- 🌍 **[Ko-fi.com/dismonder](https://ko-fi.com/dismonder)** – international support (PayPal / cards, 0% platform fee).
- 🐙 **[GitHub Sponsors (Dismonder)](https://github.com/sponsors/Dismonder)** – GitHub's own sponsorship program.
- 🇵🇱 **[BuyCoffee.to/dismonder](https://buycoffee.to/dismonder)** – quick coffee in PLN (BLIK, card, Apple Pay / Google Pay).
- 🏆 **[Patronite.pl/Dismonder](https://patronite.pl/Dismonder)** – monthly patronage / subscription.

---

## 👤 Author & Signature

- **Author / Creator:** **Dismonder**
- **Releases:** [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases)
- **Copyright:** © 2026 Dismonder. All Rights Reserved.
- **License:** [Ghoul Cyber Protective License (GCPL-1.0)](LICENSE)

---

## 📜 License Summary

This project is covered by a dedicated protective license, **GCPL-1.0 (Ghoul Cyber Protective License)**:

✅ **You MAY:**
- Download, install and use the theme free of charge on your own devices (desktops, laptops, handheld consoles).
- Modify the files and configuration for your own private use (e.g. custom resolutions, custom EFI labels).

❌ **You may NOT:**
- **REDISTRIBUTE IT UNDER YOUR OWN NAME:** publishing, sharing or re-uploading the theme under your own name, initials, nickname or brand, or presenting it as your own work, is strictly prohibited.
- **REMOVE THE AUTHOR'S DETAILS:** removing or obscuring the `Dismonder` signature, copyright notices or the license file from the code, configuration files and documentation is prohibited.
- **USE IT COMMERCIALLY:** selling the theme, charging for it, or bundling it into paid commercial packages without the author's written permission is prohibited.

The full, legally binding license text in Polish and English is in the [LICENSE](LICENSE) file.

---

## 🎮 Features

- **Native 4K UHD geometry (3840×2160):**
  - Large 768×768 px OS icons (ideal for 4K / OLED screens).
  - 240×240 px tool icons, 864×864 px / 270×270 px selection frames.
  - Support for 1440p (2560×1440), 1080p (1920×1080) and other 16:9 resolutions.
- **Fully automated installer (`build_and_deploy_theme`, a Rust program; the Python script `build_and_deploy_theme.py` does the same):**
  - **Linux (any major distribution):** fully automatic — installs missing packages with your package manager, installs rEFInd itself if it is missing (after asking), maps UEFI NVRAM entries to the right boot cards (*Windows DEV*, *Windows Gaming*, *CachyOS* — each only if you have it; Linux-only PCs are fine), installs the assets to `/boot/efi/EFI/refind/themes/ghoul-cyber` and safely updates `refind.conf` (with a transactional backup and rollback).
  - **Windows:** with `--install` (or one click in Theme Studio) installs the theme — and when the PC has no rEFInd, first downloads it (SHA-256 checked), copies it to the EFI partition and adds it to the boot menu in front of Windows. Without `--install` it builds a ready-to-copy package in `dist/ghoul-cyber`.
- **Asset generator with live telemetry:**
  - Automatically prints your CPU, RAM, GPU, NVMe drive and Secure Boot status onto the wallpaper.
  - Generates the full set of tool and OS icons (Windows, CachyOS, Linux, Arch, Debian, Ubuntu, Fedora, macOS and more).

---

## ✅ Requirements

| | Requirement |
| :--- | :--- |
| Firmware | PC booting in **UEFI** mode (not Legacy BIOS / CSM) — check with `ls /sys/firmware/efi/efivars` |
| Linux | Any distribution with `pacman` (Arch, CachyOS, EndeavourOS, Manjaro), `apt` (Debian, Ubuntu, Mint, Pop!_OS), `dnf` (Fedora), `zypper` (openSUSE), `xbps` (Void) or `apk` (Alpine) — missing packages are installed automatically |
| Python | Not needed for the release archives (they hold the [Rust program](#-the-rust-program)). For the Python script from a source download: **Python 3.9+** (Pillow 8.2+ is installed or upgraded automatically; on Windows `install-windows.cmd` can install Python itself) |
| Boot manager | **rEFInd** — if it is missing, the installer offers to install it for you |

### No rEFInd yet?

Nothing to do by hand: when rEFInd is not found, the installer asks *"rEFInd is not installed. Install it now?"*, installs the distribution package and runs `refind-install` (your current boot loader stays in the firmware menu). Use `--install-refind` to skip the question.

| Situation | What happens |
| :--- | :--- |
| PC started in legacy BIOS / CSM | stops with an explanation — rEFInd needs UEFI |
| **Secure Boot is on** | stops with an explanation — an unsigned rEFInd would not start; turn Secure Boot off or install rEFInd with shim/MOK yourself |
| openSUSE | rEFInd is not in the official repositories — the installer points you to the [official download](https://www.rodsbooks.com/refind/getting.html) |
| No Windows / another Linux than CachyOS | fine — the theme is installed and rEFInd picks the matching icons (`os_linux`, `os_ubuntu`, `os_fedora`, …) itself |
| **Only Windows on the PC** | fine — the installer adds rEFInd from Windows by itself (double-click `install-windows.cmd` or one click in Theme Studio), see the [step-by-step guide](#-only-windows-on-your-pc-step-by-step-guide) |

The installer looks for rEFInd in `/boot/EFI/refind`, `/boot/efi/EFI/refind`, `/efi/EFI/refind` and on every mounted partition (or pass `--refind-dir`).

---

## 🚀 Quick Start

> 📦 **Ready-made releases:** program archives for Windows and Linux (no Python needed, see [The Rust program](#-the-rust-program)), pre-built theme packages (4K / 1440p / 1080p) and the full installer archive are available on the **[Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases)** page.

### ⚡ Easiest: ready-made installer

Download the program archive for your system from [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases) (`ghoul-cyber-program-<version>-windows-x86_64.zip` or `...-linux-x86_64.tar.gz`), unpack it completely and run the launcher as described below: it runs the Rust program inside the archive and needs no Python. Debian, Ubuntu and Mint can use the `.deb` instead (`sudo apt install ./ghoul-cyber_<version>_amd64.deb`, then `ghoul-cyber --dry-run`).

| System | What to run |
| :--- | :--- |
| **Windows** | Download the repository ([ZIP](https://github.com/Dismonder/refind-theme-ghoul-cyber/archive/refs/heads/main.zip)), **unpack it** (right-click → Extract All; the installer refuses to run from inside the ZIP or from a network share) and double-click **`install-windows.cmd`**. It looks for a working Python 3.9+ and, if there is none, offers to install Python 3.12 with winget. Then it builds the theme for your screen and installs it with rEFInd — confirm the administrator prompt. When started by double-click, the window waits for a key at the end so you can read the result. |
| **Linux** | Not a double-click file: open a terminal in the unpacked folder and run **`sh install-linux.sh`** (works without the executable bit; `./install-linux.sh` does too when it is executable). `sh install-linux.sh --dry-run` only shows what would happen. Needs Python 3.9+ and asks for your `sudo` password when it writes to the ESP. |

Both pass extra options on, e.g. `install-windows.cmd --theme night-city`; relative paths in those options (`--config`, `--font`, ...) mean the folder you typed them in. On Windows the line "Restart the PC to see the new boot screen." appears only after a real installation. Your screen resolution, Pillow and the fonts are detected or installed automatically (with `--dry-run` nothing is installed).

Steps 1-4 below use the Python script from the repository. With the Rust program run `build_and_deploy_theme` (`build_and_deploy_theme.exe` on Windows) with the same options instead of `python3 build_and_deploy_theme.py`.

### 1. Get the repository

```bash
git clone https://github.com/Dismonder/refind-theme-ghoul-cyber.git
cd refind-theme-ghoul-cyber
```

### 2. Dry run (recommended)
Checks your environment, reads the telemetry and inspects the rEFInd loader without changing anything — it installs no packages either (if Pillow or a font is missing, it only says what a real run would install):

```bash
python3 build_and_deploy_theme.py --dry-run
```

If you have two Windows installations, the script asks which one is the *DEV* one. At the end it prints the deployment plan (which boot entry gets which icon and where rEFInd lives).

### 3. Deploy on CachyOS / Linux (automatic)
Running the script with no arguments performs full detection, builds the 4K theme and activates it in rEFInd:

```bash
python3 build_and_deploy_theme.py
```

*The script asks for your `sudo` password (only for writing to the ESP) and installs any missing packages (`python-pillow`, `efibootmgr`, fonts) when needed.* After a reboot, the new theme is active.

### 4. Build the theme package only (Build-Only / Windows)
On Windows, or when you only want to generate the theme files without touching the ESP:

```bash
python3 build_and_deploy_theme.py --build-only
```
On Windows use `py` instead of `python3` (`py build_and_deploy_theme.py --build-only`). The files end up in `dist/ghoul-cyber/`.

---

## 🦀 The Rust program

`build_and_deploy_theme` (`build_and_deploy_theme.exe` on Windows) is the main program. It takes the same options and the same `boot-config.json` as the Python script and needs neither Python nor Pillow. The Python script `build_and_deploy_theme.py` stays in the repository and still works.

- **Same result:** in 6 reference builds, all 43 PNG files of each build were identical, pixel for pixel, to the Python build, and `theme.conf` was identical byte for byte.
- **Faster:** building the 1080p theme took several times less time than the Python script on the same PC.
- **Where it looks for its files:** the folder in the environment variable `GHOUL_CYBER_HOME` if it is set, otherwise the nearest folder above the program that contains `themes/`, otherwise the current folder. In a release archive that is the unpacked folder. `themes/`, the source images and `boot-config.json` are read from there, and the default output is `dist/ghoul-cyber` in it.
- **How far it was tested:** the build was compared with the Python script (see the first point). The Linux deployment and the Windows install and removal were tested with test doubles, not yet on a real PC with this program, and the Linux build has not been run by the author yet. Start with `--dry-run` (Linux) or `--build-only`.

### Release archives

Every [release](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases) has, besides the theme packages and the source archive, `SHA256SUMS.txt` and these program archives:

| File | For | Contents |
| :--- | :--- | :--- |
| `ghoul-cyber-program-<version>-windows-x86_64.zip` | Windows, 64-bit | `build_and_deploy_theme.exe`, `install-windows.cmd`, the themes and source images, `LICENSE`, both READMEs |
| `ghoul-cyber-program-<version>-linux-x86_64.tar.gz` | Linux, 64-bit, glibc 2.35 or newer | `build_and_deploy_theme`, `install-linux.sh`, the same data |
| `ghoul-cyber_<version>_amd64.deb` | Debian 12, Ubuntu 22.04 or newer, and Mint based on them (64-bit) | the same files under `/usr/lib/ghoul-cyber`, command `ghoul-cyber` |

The program archives contain the boot manager image, and the Windows program does not need the Visual C++ Redistributable. The launchers `install-windows.cmd` and `install-linux.sh` run the program that sits next to them; without it (a source download) they use Python instead. The `.deb` command `ghoul-cyber` writes the built theme to `~/.cache/ghoul-cyber/ghoul-cyber` unless you pass `--output-dir`; give your settings with `--config`.

### Build from source

```bash
cd rust
cargo build --release -p build_and_deploy_theme
```

You need a recent Rust toolchain (the workspace uses edition 2024) and a C compiler (FreeType is compiled from source). To include the native boot manager (see below), build its image first: `rustup target add x86_64-unknown-uefi`, then `cargo xtask build` in `rust/bootmgr`, then build the program as above; without the image the program still builds, and only `--boot-manager native` stops with a message. Built inside the repository, `rust/target/release/build_and_deploy_theme` finds the repository's `themes/` by itself; with another `CARGO_TARGET_DIR` set `GHOUL_CYBER_HOME` to the repository. Tests: `cargo test --workspace --exclude render` (and `cargo test --release -p render`, which needs the reference images that `rust/render/tools/make_reference.py` makes). The release set for your OS is made by `python packaging/package.py all --version vX.Y.Z`.

### Experimental: this project's own boot manager

`--boot-manager native` (or `"boot_manager": "native"` in `boot-config.json`) installs this project's own UEFI boot manager (`rust/bootmgr`) instead of rEFInd. The default stays `refind`.

- **What it installs:** the folder `EFI/ghoul/` on the EFI System Partition (`ghoulx64.efi`, `theme.conf` and the theme files) and a firmware boot entry named `Ghoul Cyber`. It never writes `EFI/BOOT/BOOTX64.EFI` or `EFI/refind`.
- **Secure Boot:** the image is not signed, so the install refuses to run when Secure Boot is on.
- **Try it without touching a disk:** `--build-only --boot-manager native` writes the folder to `<output-dir>/esp/EFI/ghoul/` and changes nothing else.
- **Removal:** `--remove-native` (Windows only) removes the folder `EFI/ghoul` and the firmware entry `Ghoul Cyber`, and only if that folder was installed by this program. It supports `--dry-run` and can be combined with `--remove-refind`; `--remove-refind` alone removes rEFInd only. On Linux `--remove-native` prints how to remove it by hand: delete `EFI/ghoul` on the EFI partition and the boot entry with `efibootmgr -B -b <number>`.
- **Behaviour:** without a graphics output the boot manager shows a text menu; on a fatal error it returns to the firmware (the next boot entry) instead of powering off; an entry whose launch failed is not remembered as the last booted one.
- **How far it was tested:** only in QEMU (21 scenarios); never on real hardware, not with Secure Boot enforcing and not with a mouse. Its own screens, such as error messages, use a plain built-in font. If you try it, keep a way to boot without it (the boot-menu key of your firmware).

---

## 🪟 Manual install on Windows

Without `--install` the script never touches the boot partition on Windows. If you prefer to do it all by hand, build the package (`build_and_deploy_theme.exe --build-only`, or `py build_and_deploy_theme.py --build-only` from the repository) **or** download a ready-made `ghoul-cyber-v*.zip` from [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases), then in a terminal **running as Administrator**:

```powershell
mountvol S: /S
robocopy dist\ghoul-cyber S:\EFI\refind\themes\ghoul-cyber /E
notepad S:\EFI\refind\refind.conf
mountvol S: /D
```

In `refind.conf` append at the very end:

```
include themes/ghoul-cyber/theme.conf
```

> 💡 With a manual install, also check `themes/ghoul-cyber/theme.conf`: the `resolution` line must match your monitor, and the sample `menuentry "Windows 11 Gaming"` block can be removed or adapted to your own disks.

---

## 💻 Only Windows on your PC? Step-by-step guide

You don't need Linux to get this boot screen — **one double-click does everything**. **Your files are safe:** nothing on the Windows drive is formatted, shrunk or moved. Only about 1 MB of rEFInd plus the theme goes onto the hidden EFI partition, and Windows stays in the BIOS boot menu as a fallback.

### Step 1 — Save your BitLocker recovery key (just in case)
Go to https://aka.ms/myrecoverykey, find your key and **write it down** or take a photo of it. The program pauses BitLocker itself before every boot change, so you should not need the key — but it is good to have.

### Step 2 — Run the installer
Download `ghoul-cyber-program-<version>-windows-x86_64.zip` from [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases), **unpack it** and double-click **`install-windows.cmd`** (no Python needed). With the repository [ZIP](https://github.com/Dismonder/refind-theme-ghoul-cyber/archive/refs/heads/main.zip) instead, the launcher uses Python and offers to install it if it is missing. Your screen resolution is detected automatically. Confirm the administrator prompt. The program then:

1. checks that the PC runs in **UEFI** mode and that **Secure Boot** is off,
2. downloads the official rEFInd 0.14.2 and checks its SHA-256 checksum,
3. copies it to the EFI partition (next to Windows, nothing is overwritten),
4. pauses BitLocker for the next 2 restarts (Windows turns it back on by itself),
5. adds a **new** *rEFInd* boot entry in front of *Windows Boot Manager* (which stays untouched),
6. installs and activates the theme.

**Prefer to pick a theme with a live preview?** Use **[Theme Studio](https://github.com/Dismonder/ghoul-cyber-theme-studio/releases/latest)** instead: pick a theme, set the resolution **to match your screen** (Settings → System → Display) and click **BUILD AND INSTALL**. It does the same steps.

<sub>Prefer the command line? `build_and_deploy_theme.exe --install` (from the repository: `py build_and_deploy_theme.py --install`; add `--resolution 1920x1080` only to force another size).</sub>

> 🎧 A **Bluetooth** keyboard does not work in the boot menu (the firmware has no Bluetooth). If it is your only keyboard, the installer makes the menu start the last used system by itself instead of waiting forever — see [Bluetooth keyboards and mice](#-bluetooth-keyboards-and-mice).

### Step 3 — Only if the program says Secure Boot is on
rEFInd is not signed by Microsoft, so it would not start with Secure Boot on — the program then installs nothing and only pauses BitLocker right away, so that turning Secure Boot off does not end with a recovery-key prompt.

1. Open the BIOS/UEFI settings. Easiest: Command Prompt as administrator → `shutdown /r /fw /t 0` (or press `F2`, `F10`, `Del` or `Esc` right after power-on).
2. Find **Secure Boot**, set it to **Disabled**, then save and exit (usually `F10`).
3. Once Windows is back, run the installer (or click **BUILD AND INSTALL**) again.

If the program says the PC runs in **Legacy BIOS** mode, rEFInd will not work on it.

### Step 4 — Restart 🎉
You will see the Ghoul Cyber screen with a Windows tile. Press Enter (or wait a few seconds) and Windows starts as usual.

### Something wrong?
- **Windows starts instead of rEFInd:** move *rEFInd* to the top of the boot order in the BIOS. Some laptops (often HP) ignore the order set from Windows — then add an entry in the BIOS by hand with the path `\EFI\refind\refind_x64.efi` (HP: *Customized Boot*). Do not rename or replace Microsoft's files.
- **Black screen or rEFInd does not start:** right after power-on press the boot-menu key (`F12`, `F9` or `Esc`) and choose **Windows Boot Manager** — Windows starts normally.
- **After a big Windows update Windows starts directly again:** run the installer (or click **BUILD AND INSTALL**) once more — the program puts rEFInd first again.
- **No internet:** download `refind-bin-0.14.2.zip` from the [official rEFInd page](https://www.rodsbooks.com/refind/getting.html) and pass it: `build_and_deploy_theme.exe --install --refind-zip refind-bin-0.14.2.zip` (`py build_and_deploy_theme.py ...` does the same from the repository).
- **Undo everything:** `build_and_deploy_theme.exe --remove-refind` (or `py build_and_deploy_theme.py --remove-refind`) removes the *rEFInd* boot entry and the `EFI\refind` folder (theme included) — only if this program installed them. Then you can turn Secure Boot back on in the BIOS.

---

## ⚙️ Main CLI Options

| Option | Description |
| :--- | :--- |
| `--resolution WIDTHxHEIGHT` | Target 16:9 resolution (640x360 to 7680x4320). Without it: `layout.resolution` in `boot-config.json` (even `3840x2160`), else **your screen** snapped to the largest preset that fits it (presets: `3840x2160`, `2560x1440`, `1920x1080`, `1600x900`, `1280x720`; portrait panels are rotated first, a screen below 1280x720 gets `1280x720`), else `3840x2160` (also when the screen cannot be read — a `screen:` line then says so). The result is printed as `screen: ...`; `--check-config` follows the same rules |
| `--bluetooth {auto,on,off}` | How to handle Bluetooth-only keyboards, see [Bluetooth](#-bluetooth-keyboards-and-mice) |
| `--build-only` | Builds the theme into `dist/` without touching the ESP or the rEFInd config |
| `--dry-run` | Checks the environment and prints the planned operations without modifying the disk or installing anything |
| `--non-interactive` | Fails instead of asking which Windows installation is DEV |
| `--install-refind` | Linux: install rEFInd without asking when it is missing |
| `--source-dir PATH` | Path to the directory with the raw source graphics |
| `--output-dir PATH` | Output path for the generated theme |
| `--refind-dir PATH` | Path to the rEFInd directory on the mounted ESP |
| `--cpu`, `--gpu`, `--ram`, `--nvme` | Manually override the telemetry text printed on the wallpaper |
| `--secure-boot {auto,on,off}` | Manually set the Secure Boot indicator |
| `--font PATH` | Path to a custom TTF/OTF font, used for every generated image (a missing or invalid file stops the run) |
| `--theme NAME` | Visual theme from `themes/` (default `ghoul-cyber`) |
| `--list-themes` | Prints the available themes |
| `--config PATH` | Settings file (default: `boot-config.json` next to the script, if present) |
| `--check-config` | Validates the settings and prints the `theme.conf` a build would install (detected screen and Bluetooth protection included) |
| `--install` | Windows: also install the built theme into rEFInd (asks for UAC); installs rEFInd itself first if it is missing |
| `--refind-zip FILE` | Windows: use a downloaded `refind-bin-0.14.2.zip` instead of downloading it |
| `--remove-refind` | Windows: remove the rEFInd this program installed (boot entry, `EFI\refind` and the theme) |
| `--remove-native` | Windows: remove the native boot manager this program installed (boot entry `Ghoul Cyber` and `EFI\ghoul`); on Linux it prints how to remove it by hand |
| `--boot-manager {refind,native}` | Boot manager to install: `refind` (default) or `native` (this project's own, experimental: not tested on real hardware; refuses to install when Secure Boot is on), see [The Rust program](#-the-rust-program) |

---

## 🖥️ Theme Studio — build your own boot screen

**Theme Studio** — the app that lets you pick a theme, tune it with a **live preview** and build or install it in one click (Polish / English, Linux and Windows) — lives in its own repository and uses this one as its engine:

### 👉 [Dismonder/ghoul-cyber-theme-studio](https://github.com/Dismonder/ghoul-cyber-theme-studio) · [⬇️ download](https://github.com/Dismonder/ghoul-cyber-theme-studio/releases/latest)

Everything it does is also available from the command line of this repository (`build_and_deploy_theme.py`, settings in `boot-config.json` — below).

---

## 🧩 Customisation (`boot-config.json`)

One JSON file controls the layout, what is shown and how rEFInd behaves. Theme Studio writes it for you; you can also edit it by hand — only the values you change need to be there. See [`boot-config.example.json`](boot-config.example.json).

| Section | What you can change |
| :--- | :--- |
| `layout` | screen resolution (one of the presets, icons scale with it automatically; the screen is detected when it is not set), how many system tiles are visible at once (the rest scroll by one), scroll arrows on/off (off by default), tile and tool icon size, selection frame size, artwork scale / brightness, how much the art is dimmed under the UI |
| `hud` | accent colour, title / tagline / kanji column (on/off and own text), which hardware rows are shown, up to 4 own text rows, status line and its text, decorations, key-hint bar, scanlines, glitch bars, the original Ghoul overlay |
| `cards` | numbers on the OS tiles on/off, and their order (empty = automatic: your menu entries first, then the systems found on this PC; tiles left out of the list get no number) |
| `refind` | timeout, default entry (`+` = last booted), how many tools the bottom row shows at most (most important first — rEFInd never scrolls that row), which tools are shown (default: BIOS, reboot, power, about, boot order, hidden entries + every tool that exists), extra tools to add from your distribution's packages into `EFI/tools` (EFI Shell: Arch/CachyOS, Debian/Ubuntu; MemTest86+: Arch, Debian/Ubuntu — CachyOS has no EFI build), hidden UI elements, where to scan, mouse / touch, skipped folders and files, maximum number of entries |
| `input` | `bluetooth`: `auto` (default), `on` or `off` — how the boot menu copes with a Bluetooth-only keyboard, see [Bluetooth keyboards and mice](#-bluetooth-keyboards-and-mice) |
| `entries` | your own menu entries: name, tile (`cachyos`, `win_dev`, `win_game`, `windows`, `linux`, …), EFI loader, partition and kernel options |

```bash
python3 build_and_deploy_theme.py --check-config          # validate + print the generated theme.conf
python3 build_and_deploy_theme.py --config my-look.json    # use another settings file
```

Every value is validated (type, range, allowed characters) before anything is built, and the file is picked up automatically when it sits next to the script.

> 🔢 The index numbers are not baked into the tiles any more: the builder finds the number painted on each card, paints it out and draws the right one (same place, size, weight and colour) — so a Linux-only PC gets `01`, not `03`.

> 🐧 Every theme also ships a generic **LINUX** tile (`card_linux.png` → `icons/os_linux.png`) for distributions other than CachyOS; `card_linux_gnu.png` keeps the earlier "GNU // LINUX" variant.

> ℹ️ Earlier versions hard-coded a `Windows 11 Gaming` menu entry pointing at one specific disk. It is gone: add your own through **Menu entries** (or `entries`) if you need it.

---

## 🎨 Alternative Themes

Besides the original Ghoul Cyber look, twenty-seven anime- and game-inspired OLED variants are included. Each one has its own AI artwork, OS cards and accent color. The installer, the telemetry text and the rEFInd layout are the same for all of them, and the theme is always installed as `themes/ghoul-cyber`.

> 🎭 **Fan art.** These twenty-seven themes are unofficial, non-commercial fan art inspired by popular anime and games — not affiliated with or endorsed by their creators or rights holders; all characters and trademarks belong to their owners. Theme Studio marks them as *FAN ART*. Rights holders can request removal via an issue — see [`themes/FAN-ART.md`](themes/FAN-ART.md).

| Theme | Accent | Vibe |
| :--- | :--- | :--- |
| `cursed-domain` | violet `#A020F0` | occult sorcery, cursed energy, broken torii |
| `chainsaw-devil` | orange `#FF6A00` | devil-hunter horror, chainsaws, ink splatter |
| `titan-fall` | amber `#FFB21A` | colossal giant over the wall, grappling soldier |
| `mecha-unit` | green `#7CFF3A` | 90s biomechanical mecha, hex warning HUD |
| `demon-blade` | cyan `#2BB8FF` | Taisho swordsman, ukiyo-e water dragon, wisteria |
| `neon-ronin` | magenta `#FF2E97` | cyberpunk ronin with oni mask, neon rain |
| `void-horizon` | gold `#FFC24B` | black hole, lone astronaut |
| `shadow-monarch` | indigo `#5B6CFF` | shadow sovereign, dungeon gate rift |
| `dragon-ki` | yellow `#FFE23B` | martial-arts power-up, ki aura, lightning |
| `soul-reaper` | mint `#19FFC2` | cracked hollow mask, cleaver sword, black butterflies |
| `frost-mage` | ice blue `#9FE8FF` | elf mage, ice magic circle, snowy ruins |
| `sakura-storm` | pink `#FF8FC7` | samurai under a full moon, cherry-blossom storm |
| `elden-lord` | gold `#E8B84A` | souls-like knight, golden great tree, grace |
| `night-city` | yellow `#FCEE0A` | cyberpunk merc, yellow-collar jacket, megacity, glitch |
| `hell-slayer` | hellfire `#FF4A1C` | armored demon slayer, skulls, lava |
| `hollow-vessel` | periwinkle `#A8B8FF` | tiny horned knight, bug kingdom caverns, bench |
| `wolf-witcher` | silver `#D9E1EC` | white-haired monster hunter, wolf medallion, two swords |
| `rockerboy` | red `#FF2A3C` | legendary rockerboy, aviator shades, chrome arm, ink |
| `edgerunner` | cyan `#00E5FF` | merc duo back to back, collar implants, smart pistol |
| `violet-circuit` | violet `#B44CFF` | runner with a violet circuit face implant, ink |
| `green-line` | green `#39FF6A` | fixer with green optics and an armored collar, ink |
| `pink-static` | pink `#FF3EA5` | braided street runner, hot-pink implants, ink |
| `gold-throne` | gold `#FFB800` | crime king on a lion throne, golden crown implant |
| `glitch-shard` | neon pink `#FF2A6D` | anime glitch entity, shattered mane, green mask |
| `blue-avenger` | blue `#2F5BFF` | anime avenger, spiky navy hair, red war paint |
| `masked-braid` | pink `#FF4FA8` | anime corpo defector, pink braid, chrome mask |
| `weak-king` | teal `#2EE6D6` | anime veteran edgerunner, red shades, grey long coat |

```bash
python3 build_and_deploy_theme.py --theme cursed-domain
```

A preview of each theme is in `themes/<name>/preview.jpg`. To make your own, add a folder `themes/<name>/` containing `art.png`/`art.jpg` (16:9, artwork in the top-right and bottom-left corners on pure black), an optional `selection_item_linux/windev/wingame.png` card set, and a `theme.json`:

```json
{ "accent": "#A020F0", "title": "CURSED_DOMAIN_v1.0", "kanji": "呪術核", "tagline": "[ DOMAIN :: EXPANSION ]", "art_brightness": 1.0 }
```

---

## 🎧 Bluetooth keyboards and mice

rEFInd runs **before** Windows or Linux, and PC firmware has no Bluetooth — so a Bluetooth keyboard or mouse does nothing in the boot menu (it starts working once the system is up). Keyboards with a **USB receiver/dongle** (Logitech Unifying/Bolt, most gaming sets) and wired or built-in laptop keyboards work fine. In `auto` mode a keyboard interface that belongs to a mouse or its receiver does not count as a wired keyboard, and Bluetooth headsets (media keys) are not treated as input; on Windows `auto` therefore cannot tell a keyboard receiver from a mouse receiver while a Bluetooth keyboard is present — use `--bluetooth on` then. If the keyboards cannot be listed at all, `auto` changes nothing and the installer says so; use `--bluetooth on` on a Bluetooth-only PC.

The installer checks which keyboards are connected (`input.bluetooth`, default `auto`):

| Situation | What the installer does |
| :--- | :--- |
| Bluetooth **and** a wired/built-in keyboard | nothing changes — it reminds you to use the wired one in the menu |
| **Only** Bluetooth input | the menu never waits forever: if `timeout` was `0` it becomes 10 s, and with no default system set it starts the **last used** one (`default_selection +`). The boot screen shows `BT INPUT: OFFLINE PRE-BOOT // AUTO-BOOT 10s` (with the real timeout; plain `AUTO-BOOT` when it is negative) — but only when `hud.custom_lines` has a free row (at most 4 own rows); with 4 own rows the hint is skipped and the installer says so. Plug in any USB keyboard to pick another system |
| `--bluetooth on` | forces this protection: the same as above even when nothing is detected (e.g. the keyboard was off during the install) |
| `--bluetooth off` | no changes at all |

The same setting is in `boot-config.json` as `"input": {"bluetooth": "auto"}`.

---

## 🛠️ Troubleshooting

**The keyboard does nothing in the boot menu** — it is probably a Bluetooth keyboard; see [Bluetooth keyboards and mice](#-bluetooth-keyboards-and-mice).

**Windows or GRUB boots instead of rEFInd** — move rEFInd to the front of the UEFI boot order (or do it in your BIOS):

```bash
efibootmgr                         # find the "rEFInd Boot Manager" entry number
sudo efibootmgr -o 0001,0000,0003  # put it first
```

**An OS is missing from the menu** — `theme.conf` hides `EFI/refind` and `EFI/BOOT` via `dont_scan_dirs` (set in Theme Studio → Behaviour). Remove the entry you need from that line.

---

## ♻️ Uninstall

Everything the installer changes is backed up:

1. Remove the block between `# BEGIN ghoul-cyber managed theme` and `# END ghoul-cyber managed theme` from `refind.conf` — **or** restore the backup `refind.conf.ghoul-cyber-<date>.bak` from the rEFInd directory.
2. Restore the original OS icons from the `*.png.ghoul-cyber.bak` files next to your OS loaders.
3. Delete the `EFI/refind/themes/ghoul-cyber` directory.

---

## 🧪 Test Suite

The project ships with unit tests covering the build contract, asset geometry, transactional ESP writes and UEFI parsing:

```bash
python3 -m pytest tests
```

The Rust program has its own tests (they need a Rust toolchain):

```bash
cd rust
cargo test --workspace --exclude render
```

`tests/test_robustness.py` is a randomised stress test ("fuzzing"): garbage settings, broken JSON and images, odd `efibootmgr` / `lsblk` / PowerShell output. Every case must either work or stop with a clear message. Make it heavier and replay a failure by its seed:

```bash
FUZZ_ROUNDS=500 FUZZ_SEED=1234 python3 -m pytest tests/test_robustness.py
```
