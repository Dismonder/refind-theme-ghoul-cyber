//! Generated from `python build_and_deploy_theme.py --help` at 80 columns (argparse in Python 3.12.10),
//! then `--boot-manager` and `--remove-native` added to the parser definition the same way (ADR-033, ADR-036): the layout is what
//! argparse prints for it. The usage and help text are fixed by the parser definition and the module
//! docstring of the original.

pub const USAGE: &str = r#"usage: build_and_deploy_theme.py [-h] [--resolution RESOLUTION]
                                 [--theme THEME] [--list-themes]
                                 [--config CONFIG] [--no-config]
                                 [--check-config] [--source-dir SOURCE_DIR]
                                 [--output-dir OUTPUT_DIR]
                                 [--refind-dir REFIND_DIR] [--font FONT]
                                 [--cpu CPU] [--ram RAM] [--gpu GPU]
                                 [--nvme NVME] [--uefi-version UEFI_VERSION]
                                 [--secure-boot {auto,on,off}]
                                 [--bluetooth {auto,on,off}] [--build-only]
                                 [--dry-run] [--non-interactive]
                                 [--install-refind] [--install]
                                 [--refind-zip REFIND_ZIP] [--remove-refind]
                                 [--remove-native]
                                 [--boot-manager {refind,native}]
"#;

pub const HELP: &str = r#"usage: build_and_deploy_theme.py [-h] [--resolution RESOLUTION]
                                 [--theme THEME] [--list-themes]
                                 [--config CONFIG] [--no-config]
                                 [--check-config] [--source-dir SOURCE_DIR]
                                 [--output-dir OUTPUT_DIR]
                                 [--refind-dir REFIND_DIR] [--font FONT]
                                 [--cpu CPU] [--ram RAM] [--gpu GPU]
                                 [--nvme NVME] [--uefi-version UEFI_VERSION]
                                 [--secure-boot {auto,on,off}]
                                 [--bluetooth {auto,on,off}] [--build-only]
                                 [--dry-run] [--non-interactive]
                                 [--install-refind] [--install]
                                 [--refind-zip REFIND_ZIP] [--remove-refind]
                                 [--remove-native]
                                 [--boot-manager {refind,native}]

Ghoul Cyber rEFInd Theme Builder & Deployer. Author: Dismonder Copyright: (c)
2026 Dismonder. All rights reserved. License: Ghoul Cyber Protective License
(GCPL-1.0) - see LICENSE Notice: Permitted for personal, non-commercial use.
Redistribution under another name/initials or claiming authorship is strictly
prohibited. Build and, on Linux, deploy the ghoul-cyber rEFInd theme. Run
without arguments on CachyOS to build the 4K theme, discover rEFInd, assign
the DEV/GAMING/CachyOS cards, deploy the assets, and activate the theme. On
Windows, an argument-free run only builds dist/ghoul-cyber; --install also
installs it - and rEFInd itself first, if the PC has none.

options:
  -h, --help            show this help message and exit
  --resolution RESOLUTION
                        target 16:9 resolution (default: the configuration
                        file, else this screen's size snapped to the closest
                        supported preset that fits it, else 3840x2160)
  --theme THEME         visual theme from themes/ (default: ghoul-cyber)
  --list-themes         print available themes
  --config CONFIG       customisation file (default: boot-config.json next to
                        this script, if present)
  --no-config           ignore any customisation file
  --check-config        validate the customisation file, print the generated
                        theme.conf and exit
  --source-dir SOURCE_DIR
  --output-dir OUTPUT_DIR
  --refind-dir REFIND_DIR
  --font FONT
  --cpu CPU
  --ram RAM
  --gpu GPU
  --nvme NVME
  --uefi-version UEFI_VERSION
  --secure-boot {auto,on,off}
  --bluetooth {auto,on,off}
                        Bluetooth keyboard/mouse handling: auto (detect), on
                        (this PC uses only Bluetooth input: never wait forever
                        in the menu), off
  --build-only          build dist only; never modify an EFI System Partition
  --dry-run             build and print the Linux deployment plan without
                        applying it
  --non-interactive     fail instead of asking which Windows installation is
                        DEV
  --install-refind      Linux: install rEFInd (package + refind-install)
                        without asking if it is missing
  --install             Windows: also install the built theme into rEFInd on
                        the EFI partition (asks for UAC); installs rEFInd
                        itself first if it is missing
  --refind-zip REFIND_ZIP
                        Windows: use this downloaded refind-bin zip instead of
                        downloading it
  --remove-refind       Windows: remove the rEFInd this program installed
                        (boot entry, EFI/refind and the theme)
  --remove-native       Windows: remove the native boot manager this program
                        installed (boot entry and EFI/ghoul)
  --boot-manager {refind,native}
                        boot manager to install: refind (default) or native
                        (this project's own, experimental: not tested on real
                        hardware or with Secure Boot)
"#;
