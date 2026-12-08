# packaging

How the release set of the Rust program is made. Nothing here publishes anything.

| Path | What |
| :--- | :--- |
| `package.py` | `program` (one archive: Windows zip or Linux tar.gz), `sums` (`SHA256SUMS.txt`, and the two hashes of the AUR template when the Linux archive is there), `all` (boot manager image + cargo build + `make_release` + checks + program archive + sums for the host OS, into `release/<version>/`), `check-native` (the program embeds the boot manager image), `check-crt` (a Windows exe imports no Visual C++ runtime DLL) |
| `test_package.py` | tests of `package.py` (`python -m pytest packaging`) |
| `linux/ghoul-cyber` | `/usr/bin/ghoul-cyber` of the `.deb` and the AUR package: sends the built theme to `~/.cache/ghoul-cyber` (the program folder in `/usr/lib` is root-owned) unless `--output...` is given |
| `linux/build-deb.sh` | builds the `.deb` from the Linux program archive with `dpkg-deb` only |
| `linux/aur/PKGBUILD` | AUR template (`ghoul-cyber-bin`), not published, not run; its `sha256sums` are placeholders that make `makepkg` fail until filled in |
| `windows/scoop/ghoul-cyber.json` | Scoop manifest template, not published, not run |
| `windows/winget/` | winget manifest templates (`winget validate` passes with the placeholder hash), not submitted |

The files in the program archives are the ones git tracks (working-tree content, minus `export-ignore`): `themes/`, `ai_icons/`,
the root images the builder reads, the launcher of that OS, `LICENSE`, both READMEs and `boot-config.example.json`.

The program embeds the UEFI boot manager (`--boot-manager native`) only if `rust/bootmgr/target/ghoulx64.efi` exists when it is
compiled, so the image is built first: `rustup target add x86_64-unknown-uefi`, then `cargo xtask build` in `rust/bootmgr`, then
`cargo build --release -p build_and_deploy_theme` in `rust`. `all` does these steps (unless `--skip-build`) and then refuses to
package a program for which `check-native` finds no image (it runs `--build-only --boot-manager native` and needs a non-empty
`esp/EFI/ghoul/ghoulx64.efi`). On Windows `all` also runs `check-crt`: `rust/.cargo/config.toml` links the C runtime statically, so
the exe starts on a PC without the Visual C++ Redistributable. `.github/workflows/release.yml` and `ci.yml` run the same steps and
checks; the release workflow stops before any build when the release of the tag is already published and only fills a draft.

```bash
python packaging/package.py all --version v3.0.0 --out release -- --jobs 4     # everything for this OS
python packaging/package.py program --os linux --binary rust/target/release/build_and_deploy_theme --version v3.0.0 --out release/v3.0.0
sh packaging/linux/build-deb.sh v3.0.0 release/v3.0.0/ghoul-cyber-program-v3.0.0-linux-x86_64.tar.gz release/v3.0.0
```

Templates (Scoop, winget, AUR): after a release exists, put the real URL and the hash from its `SHA256SUMS.txt` in (`all` and `sums` print the `sha256sums=(...)` line of the AUR template), then test them
on a machine of that kind.
