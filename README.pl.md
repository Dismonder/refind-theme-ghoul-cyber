# Ghoul Cyber – rEFInd Bootloader Theme

[🇬🇧 English](README.md) | **🇵🇱 Polski**

> **Nowoczesny, cyberpunkowy motyw dla bootloadera rEFInd zaprojektowany z myślą o panelach 4K OLED / QHD / FHD z automatyczną detekcją i wdrożeniem.**

[![GitHub Releases](https://img.shields.io/badge/GitHub-Releases-blue?style=for-the-badge&logo=github)](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases)
[![Licencja](https://img.shields.io/badge/Licencja-GCPL--1.0-orange?style=for-the-badge)](LICENSE)
[![Theme Studio](https://img.shields.io/badge/Aplikacja-Theme%20Studio-FF003C?style=for-the-badge&logo=github)](https://github.com/Dismonder/ghoul-cyber-theme-studio)

> 🖥️ **Nowość: [Ghoul Cyber – Theme Studio](https://github.com/Dismonder/ghoul-cyber-theme-studio)** — aplikacja do tego motywu. Wybierz jeden z 28 motywów, dopasuj go z podglądem na żywo i zbuduj albo zainstaluj jednym kliknięciem, na Linuksie i Windowsie. **[⬇️ Pobierz](https://github.com/Dismonder/ghoul-cyber-theme-studio/releases/latest)**

![Ghoul Cyber Preview](full_bootloader_preview_1080p.png)

---

## ☕ Wesprzyj projekt (Support the Author)

Jeśli motyw przypadł Ci do gustu, świetnie wygląda na Twoim ekranie lub zaoszczędził Ci konfiguracji – możesz docenić pracę i postawić wirtualną kawę:

[![Postaw kawę na BuyCoffee.to](https://img.shields.io/badge/BuyCoffee.to-Postaw%20kawę%20(BLIK)-37AC49?style=for-the-badge&logo=buy-me-a-coffee&logoColor=white)](https://buycoffee.to/dismonder)
[![Support on Ko-fi](https://img.shields.io/badge/Ko--fi-Support-FF5E5B?style=for-the-badge&logo=ko-fi&logoColor=white)](https://ko-fi.com/dismonder)
[![Zostań Patronem na Patronite](https://img.shields.io/badge/Patronite-Zostań%20Patronem-EC1D24?style=for-the-badge)](https://patronite.pl/Dismonder)
[![GitHub Sponsors](https://img.shields.io/badge/GitHub%20Sponsors-Dismonder-EA4AAA?style=for-the-badge&logo=github-sponsors&logoColor=white)](https://github.com/sponsors/Dismonder)

- 🇵🇱 **[BuyCoffee.to/dismonder](https://buycoffee.to/dismonder)** – szybka kawa w PLN (BLIK, karta, Apple Pay / Google Pay).
- 🌍 **[Ko-fi.com/dismonder](https://ko-fi.com/dismonder)** – wsparcie zagraniczne (PayPal / karty, 0% prowizji platformy).
- 🏆 **[Patronite.pl/Dismonder](https://patronite.pl/Dismonder)** – comiesięczne wsparcie patronackie / subskrypcja.
- 🐙 **[GitHub Sponsors (Dismonder)](https://github.com/sponsors/Dismonder)** – bezpośredni program sponsoringu GitHub.

---

## 👤 Autor i Podpis (Author & Signature)

- **Autor / Creator:** **Dismonder**
- **Wydania / Releases:** [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases)
- **Copyright:** © 2026 Dismonder. Wszystkie prawa zastrzeżone / All Rights Reserved.
- **Licencja:** [Ghoul Cyber Protective License (GCPL-1.0)](LICENSE)

---

## 📜 Licencja (License Summary)

Projekt objęty jest dedykowaną licencją ochronną **GCPL-1.0 (Ghoul Cyber Protective License)**:

✅ **Co MOŻESZ robić:**
- Bezpłatnie pobierać, instalować i używać motywu na własnych urządzeniach (komputery stacjonarne, laptopy, konsole handheld).
- Modyfikować pliki i konfigurację na własny, prywatny użytek (np. własne rozdzielczości, własne etykiety EFI).

❌ **Czego KATEGORYCZNIE NIE WOLNO robić:**
- **ZAKAZ ROZPOWSZECHNIANIA POD WŁASNYMI INICJAŁAMI / NAZWISKIEM:** Zabrania się publikowania, udostępniania i re-uploadu motywu pod własnym nazwiskiem, inicjałami, pseudonimem, marką lub jako rzekomo własnego projektu (bezwzględny zakaz przywłaszczania autorstwa).
- **ZAKAZ USUWANIA DANYCH AUTORA:** Zabrania się usuwania lub zamazywania podpisu, pseudonimu `Dismonder`, not prawno-autorskich i pliku licencji z kodu, plików konfiguracyjnych i dokumentacji.
- **ZAKAZ UŻYTKU KOMERCYJNEGO:** Zabrania się sprzedaży motywu, pobierania za niego opłat lub dołączania go do płatnych pakietów komercyjnych bez pisemnej zgody autora.

Pełny, prawnie wiążący tekst licencji w języku polskim i angielskim znajduje się w pliku [LICENSE](LICENSE).

---

## 🎮 Kluczowe cechy (Features)

- **Natywna geometria 4K UHD (3840×2160):**
  - Duże ikony systemowe 768×768 px (idealne na ekrany 4K / OLED).
  - Narzędzia funkcyjne 240×240 px, ramki wyboru 864×864 px / 270×270 px.
  - Obsługa rozdzielczości 1440p (2560×1440) oraz 1080p (1920×1080) i innych formatów 16:9.
- **W pełni zautomatyzowany instalator (`build_and_deploy_theme`, program w Rust; skrypt w Pythonie `build_and_deploy_theme.py` robi to samo):**
  - **Linux (każda popularna dystrybucja):** Pełny automat — doinstalowuje brakujące pakiety menedżerem pakietów Twojej dystrybucji, sam instaluje rEFInd, jeśli go brakuje (po zapytaniu), mapuje wpisy UEFI NVRAM na właściwe karty rozruchowe (*Windows DEV*, *Windows Gaming*, *CachyOS* — każdą tylko jeśli ją masz; komputer z samym Linuksem też jest OK), instaluje assety do `/boot/efi/EFI/refind/themes/ghoul-cyber` i bezpiecznie aktualizuje `refind.conf` (z transakcyjnym backupem i rollbackiem).
  - **Windows:** z `--install` (albo jednym kliknięciem w Theme Studio) instaluje motyw — a gdy na komputerze nie ma rEFInd, najpierw sam go pobiera (sprawdzając sumę SHA-256), kopiuje na partycję EFI i dodaje do menu rozruchu przed Windowsem. Bez `--install` buduje gotową paczkę do katalogu `dist/ghoul-cyber`.
- **Generator assetów z dynamiczną telemetrią:**
  - Automatyczne nakładanie informacji o procesorze (CPU), pamięci RAM, karcie graficznej (GPU), dysku NVMe i stanie Secure Boot na tapetę tła.
  - Generowanie kompletnego zestawu ikon narzędziowych i systemowych (Windows, CachyOS, Linux, Arch, Debian, Ubuntu, Fedora, macOS i inne).

---

## ✅ Wymagania (Requirements)

| | Wymaganie |
| :--- | :--- |
| Firmware | Rozruch w trybie **UEFI** (nie Legacy BIOS / CSM) — sprawdzisz przez `ls /sys/firmware/efi/efivars` |
| Linux | Każda dystrybucja z `pacman` (Arch, CachyOS, EndeavourOS, Manjaro), `apt` (Debian, Ubuntu, Mint, Pop!_OS), `dnf` (Fedora), `zypper` (openSUSE), `xbps` (Void) albo `apk` (Alpine) — brakujące pakiety instalują się same |
| Python | Niepotrzebny dla archiwów wydań (zawierają [program w Rust](#-program-w-rust)). Dla skryptu w Pythonie z pobranych źródeł: **Python 3.9+** (Pillow 8.2+ doinstaluje się lub zaktualizuje sam; na Windowsie `install-windows.cmd` umie zainstalować też Pythona) |
| Bootloader | **rEFInd** — jeśli go nie ma, instalator zaproponuje, że zainstaluje go za Ciebie |

### Nie masz jeszcze rEFInd?

Nic nie musisz robić ręcznie: gdy rEFInd nie zostanie znaleziony, instalator zapyta *„rEFInd is not installed. Install it now?”*, zainstaluje pakiet z Twojej dystrybucji i uruchomi `refind-install` (dotychczasowy bootloader zostaje w menu firmware). Flaga `--install-refind` pomija pytanie.

| Sytuacja | Co się dzieje |
| :--- | :--- |
| Komputer uruchomiony w trybie legacy BIOS / CSM | zatrzymuje się z wyjaśnieniem — rEFInd wymaga UEFI |
| **Włączony Secure Boot** | zatrzymuje się z wyjaśnieniem — niepodpisany rEFInd by nie wystartował; wyłącz Secure Boot albo zainstaluj rEFInd z shim/MOK samodzielnie |
| openSUSE | rEFInd nie ma w oficjalnych repozytoriach — instalator wskaże [oficjalne pobieranie](https://www.rodsbooks.com/refind/getting.html) |
| Brak Windowsa / inny Linux niż CachyOS | bez problemu — motyw się instaluje, a rEFInd sam dobiera ikony (`os_linux`, `os_ubuntu`, `os_fedora`, …) |
| **Na komputerze jest tylko Windows** | bez problemu — instalator sam wgra rEFInd z poziomu Windowsa (dwuklik na `install-windows.cmd` albo jedno kliknięcie w Theme Studio), zobacz [poradnik krok po kroku](#-masz-tylko-windowsa-poradnik-krok-po-kroku) |

Instalator szuka rEFInd w `/boot/EFI/refind`, `/boot/efi/EFI/refind`, `/efi/EFI/refind` oraz na każdej zamontowanej partycji (albo podaj `--refind-dir`).

---

## 🚀 Szybki start (Quick Start)

> 📦 **Gotowe wydania:** archiwa programu dla Windowsa i Linuksa (bez Pythona, zob. [Program w Rust](#-program-w-rust)), gotowe, spakowane archiwa motywu (4K / 1440p / 1080p) i instalatora możesz pobrać bezpośrednio z zakładki **[Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases)**.

### ⚡ Najprościej: gotowy instalator

Pobierz archiwum programu dla swojego systemu z [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases) (`ghoul-cyber-program-<wersja>-windows-x86_64.zip` albo `...-linux-x86_64.tar.gz`), rozpakuj je w całości i uruchom launcher zgodnie z opisem niżej: uruchamia program w Rust z archiwum i nie potrzebuje Pythona. Debian, Ubuntu i Mint mogą użyć paczki `.deb` (`sudo apt install ./ghoul-cyber_<wersja>_amd64.deb`, potem `ghoul-cyber --dry-run`).

| System | Co uruchomić |
| :--- | :--- |
| **Windows** | Pobierz repozytorium ([ZIP](https://github.com/Dismonder/refind-theme-ghoul-cyber/archive/refs/heads/main.zip)), **rozpakuj je** (prawy przycisk → Wyodrębnij wszystko; instalator nie uruchomi się z wnętrza ZIP-a ani z udziału sieciowego) i kliknij dwukrotnie **`install-windows.cmd`**. Szuka działającego Pythona 3.9+, a gdy go nie ma, proponuje instalację Pythona 3.12 przez winget. Potem buduje motyw pod Twój ekran i instaluje go razem z rEFInd — potwierdź okno administratora. Po uruchomieniu dwuklikiem okno na końcu czeka na klawisz, żebyś mógł przeczytać wynik. |
| **Linux** | To nie jest plik na dwuklik: otwórz terminal w rozpakowanym folderze i uruchom **`sh install-linux.sh`** (działa bez bitu wykonywalności; `./install-linux.sh` też, gdy plik jest wykonywalny). `sh install-linux.sh --dry-run` tylko pokaże, co by zrobił. Wymaga Pythona 3.9+; o hasło `sudo` zapyta przy zapisie na ESP. |

Oba przekazują dodatkowe opcje dalej, np. `install-windows.cmd --theme night-city`; ścieżki względne w tych opcjach (`--config`, `--font`, ...) liczą się od folderu, w którym je wpisano. Na Windowsie komunikat „Restart the PC to see the new boot screen.” pojawia się dopiero po prawdziwej instalacji. Rozdzielczość ekranu, Pillow i czcionki wykrywają się albo instalują same (z `--dry-run` nic się nie instaluje).

Kroki 1-4 poniżej używają skryptu w Pythonie z repozytorium. Z programem w Rust uruchom `build_and_deploy_theme` (`build_and_deploy_theme.exe` na Windowsie) z tymi samymi opcjami zamiast `python3 build_and_deploy_theme.py`.

### 1. Pobranie repozytorium

```bash
git clone https://github.com/Dismonder/refind-theme-ghoul-cyber.git
cd refind-theme-ghoul-cyber
```

### 2. Tryb symulacji (Dry-Run) — zalecany
Pozwala sprawdzić zaplanowane działania, odczytać telemetrię i zbadać loader rEFInd bez wprowadzania jakichkolwiek zmian — nie instaluje też żadnych pakietów (gdy brakuje Pillow lub czcionki, tylko napisze, co zainstalowałby prawdziwy przebieg):

```bash
python3 build_and_deploy_theme.py --dry-run
```

Jeśli masz dwie instalacje Windows, skrypt zapyta, która z nich to *DEV*. Na końcu wypisze plan wdrożenia (który wpis dostanie którą ikonę i gdzie leży rEFInd).

### 3. Wdrożenie na CachyOS / Linux (automatyczne)
Uruchomienie skryptu bez argumentów wykonuje pełną detekcję, budowę motywu 4K oraz aktywację w rEFInd:

```bash
python3 build_and_deploy_theme.py
```

*Skrypt w razie potrzeby zapyta o hasło `sudo` (tylko do zapisu na ESP) i automatycznie uzupełni brakujące pakiety (`python-pillow`, `efibootmgr`, fonty).* Po restarcie nowy motyw jest aktywny.

### 4. Budowa samej paczki motywu (Build-Only / Windows)
Na systemie Windows lub gdy chcesz jedynie wygenerować pliki motywu bez dotykania partycji rozruchowej ESP:

```bash
python3 build_and_deploy_theme.py --build-only
```
Na Windowsie zamiast `python3` wpisz `py` (`py build_and_deploy_theme.py --build-only`). Pliki trafią do katalogu `dist/ghoul-cyber/`.

---

## 🦀 Program w Rust

`build_and_deploy_theme` (`build_and_deploy_theme.exe` na Windowsie) to główny program. Przyjmuje te same opcje i ten sam `boot-config.json` co skrypt w Pythonie i nie potrzebuje ani Pythona, ani Pillow. Skrypt `build_and_deploy_theme.py` zostaje w repozytorium i nadal działa.

- **Ten sam wynik:** w 6 budowach wzorcowych wszystkie 43 pliki PNG każdej budowy były identyczne, piksel w piksel, z budową Pythona, a `theme.conf` był identyczny co do bajta.
- **Szybciej:** zbudowanie motywu 1080p trwało kilka razy krócej niż skrypt w Pythonie na tym samym komputerze.
- **Gdzie szuka swoich plików:** w folderze z zmiennej środowiskowej `GHOUL_CYBER_HOME`, jeśli jest ustawiona, w przeciwnym razie w najbliższym folderze nad programem, który zawiera `themes/`, a w ostateczności w bieżącym folderze. W archiwum wydania to rozpakowany folder. Stamtąd czytane są `themes/`, grafiki źródłowe i `boot-config.json`, a domyślne wyjście to `dist/ghoul-cyber` w nim.
- **Jak daleko to przetestowano:** budowę porównano ze skryptem w Pythonie (zob. pierwszy punkt). Wdrożenie na Linuksie oraz instalację i usuwanie na Windowsie przetestowano na atrapach, jeszcze nie na prawdziwym komputerze z tym programem, a wersji dla Linuksa autor jeszcze nie uruchomił. Zacznij od `--dry-run` (Linux) albo `--build-only`.

### Archiwa wydań

Każde [wydanie](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases) ma oprócz paczek motywu i archiwum źródeł plik `SHA256SUMS.txt` oraz te archiwa programu:

| Plik | Dla | Zawartość |
| :--- | :--- | :--- |
| `ghoul-cyber-program-<wersja>-windows-x86_64.zip` | Windows, 64-bit | `build_and_deploy_theme.exe`, `install-windows.cmd`, motywy i grafiki źródłowe, `LICENSE`, oba README |
| `ghoul-cyber-program-<wersja>-linux-x86_64.tar.gz` | Linux, 64-bit, glibc 2.35 lub nowszy | `build_and_deploy_theme`, `install-linux.sh`, te same dane |
| `ghoul-cyber_<wersja>_amd64.deb` | Debian 12, Ubuntu 22.04 lub nowszy i oparte na nich Mint (64-bit) | te same pliki w `/usr/lib/ghoul-cyber`, polecenie `ghoul-cyber` |

Archiwa programu zawierają obraz boot managera, a program dla Windowsa nie wymaga Visual C++ Redistributable. Launchery `install-windows.cmd` i `install-linux.sh` uruchamiają program leżący obok nich; gdy go nie ma (pobrane źródła), używają Pythona. Polecenie `ghoul-cyber` z paczki `.deb` zapisuje zbudowany motyw w `~/.cache/ghoul-cyber/ghoul-cyber`, chyba że podasz `--output-dir`; własne ustawienia podaj przez `--config`.

### Budowa ze źródeł

```bash
cd rust
cargo build --release -p build_and_deploy_theme
```

Potrzebujesz aktualnego Rusta (workspace używa edycji 2024) i kompilatora C (FreeType jest kompilowany ze źródeł). Aby dołączyć własny boot manager (patrz niżej), zbuduj najpierw jego obraz: `rustup target add x86_64-unknown-uefi`, potem `cargo xtask build` w `rust/bootmgr`, potem zbuduj program jak wyżej; bez obrazu program nadal się buduje, a tylko `--boot-manager native` zatrzymuje się z komunikatem. Zbudowany w repozytorium, `rust/target/release/build_and_deploy_theme` sam znajduje `themes/` repozytorium; przy innym `CARGO_TARGET_DIR` ustaw `GHOUL_CYBER_HOME` na repozytorium. Testy: `cargo test --workspace --exclude render` (oraz `cargo test --release -p render`, który wymaga obrazów wzorcowych robionych przez `rust/render/tools/make_reference.py`). Komplet wydania dla Twojego systemu robi `python packaging/package.py all --version vX.Y.Z`.

### Eksperymentalnie: własny boot manager projektu

`--boot-manager native` (albo `"boot_manager": "native"` w `boot-config.json`) instaluje własny boot manager UEFI tego projektu (`rust/bootmgr`) zamiast rEFInd. Domyślnie nadal jest `refind`.

- **Co instaluje:** folder `EFI/ghoul/` na partycji systemowej EFI (`ghoulx64.efi`, `theme.conf` i pliki motywu) oraz wpis rozruchowy firmware o nazwie `Ghoul Cyber`. Nigdy nie zapisuje `EFI/BOOT/BOOTX64.EFI` ani `EFI/refind`.
- **Secure Boot:** obraz nie jest podpisany, więc instalacja odmawia działania, gdy Secure Boot jest włączony.
- **Wypróbuj bez dotykania dysku:** `--build-only --boot-manager native` zapisuje folder w `<output-dir>/esp/EFI/ghoul/` i niczego więcej nie zmienia.
- **Usuwanie:** `--remove-native` (tylko Windows) usuwa folder `EFI/ghoul` i wpis firmware `Ghoul Cyber`, i to tylko wtedy, gdy ten folder zainstalował ten program. Obsługuje `--dry-run` i można go łączyć z `--remove-refind`; samo `--remove-refind` usuwa tylko rEFInd. Na Linuksie `--remove-native` wypisuje, jak usunąć to ręcznie: skasuj `EFI/ghoul` na partycji EFI i wpis rozruchowy poleceniem `efibootmgr -B -b <numer>`.
- **Zachowanie:** bez wyjścia graficznego boot manager pokazuje menu tekstowe; przy błędzie krytycznym wraca do firmware (następny wpis rozruchowy) zamiast wyłączać komputer; wpis, którego uruchomienie się nie powiodło, nie jest zapamiętywany jako ostatnio uruchomiony.
- **Jak daleko to przetestowano:** tylko w QEMU (21 scenariuszy); nigdy na prawdziwym sprzęcie, nie z włączonym Secure Boot i nie z myszą. Jego własne ekrany, np. komunikaty o błędach, używają prostej wbudowanej czcionki. Jeśli ją wypróbujesz, zachowaj sposób uruchomienia systemu bez niej (klawisz menu rozruchu w Twoim firmware).

---

## 🪟 Ręczna instalacja na Windowsie

Bez `--install` skrypt na Windowsie nie dotyka partycji rozruchowej. Jeśli wolisz zrobić wszystko ręcznie, zbuduj paczkę (`build_and_deploy_theme.exe --build-only`, a z repozytorium `py build_and_deploy_theme.py --build-only`) **albo** pobierz gotowe archiwum `ghoul-cyber-v*.zip` z [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases), a następnie w terminalu **uruchomionym jako administrator**:

```powershell
mountvol S: /S
robocopy dist\ghoul-cyber S:\EFI\refind\themes\ghoul-cyber /E
notepad S:\EFI\refind\refind.conf
mountvol S: /D
```

W `refind.conf` dopisz na samym końcu:

```
include themes/ghoul-cyber/theme.conf
```

> 💡 Przy ręcznej instalacji zajrzyj też do `themes/ghoul-cyber/theme.conf`: linijka `resolution` musi pasować do Twojego monitora, a przykładowy blok `menuentry "Windows 11 Gaming"` możesz usunąć albo dostosować do swoich dysków.

---

## 💻 Masz tylko Windowsa? Poradnik krok po kroku

Nie potrzebujesz Linuksa, żeby mieć ten ekran startowy — **wszystko robi jeden dwuklik**. **Twoje pliki są bezpieczne:** nic na dysku z Windowsem nie jest formatowane, zmniejszane ani przenoszone. Na ukrytą partycję EFI trafia tylko ok. 1 MB rEFInd i sam motyw, a Windows zostaje w menu rozruchu BIOS-u jako zapasowe wyjście.

### Krok 1 — Zapisz klucz odzyskiwania BitLocker (na wszelki wypadek)
Wejdź na https://aka.ms/myrecoverykey, znajdź swój klucz i **zapisz go** na kartce albo zrób mu zdjęcie. Program sam wstrzymuje BitLockera przed każdą zmianą rozruchu, więc klucz nie powinien być potrzebny — ale lepiej go mieć.

### Krok 2 — Uruchom instalator
Pobierz `ghoul-cyber-program-<wersja>-windows-x86_64.zip` z [Releases](https://github.com/Dismonder/refind-theme-ghoul-cyber/releases), **rozpakuj je** i kliknij dwukrotnie **`install-windows.cmd`** (Python niepotrzebny). Przy ZIP-ie repozytorium ([ZIP](https://github.com/Dismonder/refind-theme-ghoul-cyber/archive/refs/heads/main.zip)) launcher używa Pythona i, gdy go brakuje, proponuje jego instalację. Rozdzielczość ekranu wykrywa się sama. Potwierdź okienko uprawnień administratora. Program sam:

1. sprawdza, czy komputer działa w trybie **UEFI** i czy **Secure Boot** jest wyłączony,
2. pobiera oficjalny rEFInd 0.14.2 i sprawdza jego sumę SHA-256,
3. kopiuje go na partycję EFI (obok Windowsa, nic nie nadpisuje),
4. wstrzymuje BitLockera na 2 najbliższe restarty (potem Windows sam go włącza),
5. dodaje **nowy** wpis rozruchowy *rEFInd* przed *Windows Boot Manager* (ten zostaje nietknięty),
6. instaluje i włącza motyw.

**Wolisz wybrać motyw z podglądem na żywo?** Użyj zamiast tego **[Theme Studio](https://github.com/Dismonder/ghoul-cyber-theme-studio/releases/latest)**: wybierz motyw, ustaw rozdzielczość **taką jak ma Twój ekran** (Ustawienia → System → Ekran) i kliknij **ZBUDUJ I ZAINSTALUJ**. Wykonuje te same kroki.

<sub>Wolisz wiersz poleceń? `build_and_deploy_theme.exe --install` (z repozytorium: `py build_and_deploy_theme.py --install`; `--resolution 1920x1080` dodaj tylko, by wymusić inny rozmiar).</sub>

> 🎧 Klawiatura **Bluetooth** nie działa w menu rozruchu (firmware nie obsługuje Bluetooth). Jeśli to Twoja jedyna klawiatura, instalator sprawi, że menu samo uruchomi ostatnio używany system zamiast czekać bez końca — zob. [Klawiatury i myszy Bluetooth](#-klawiatury-i-myszy-bluetooth).

### Krok 3 — Tylko jeśli program napisze, że Secure Boot jest włączony
rEFInd nie jest podpisany przez Microsoft, więc przy włączonym Secure Boot by nie wystartował — program wtedy niczego nie instaluje, tylko od razu wstrzymuje BitLockera, żeby wyłączenie Secure Boot nie skończyło się pytaniem o klucz.

1. Wejdź do BIOS-u/UEFI. Najprościej: Wiersz polecenia jako administrator → `shutdown /r /fw /t 0` (albo `F2`, `F10`, `Del` lub `Esc` zaraz po włączeniu).
2. Znajdź **Secure Boot**, ustaw **Disabled**, zapisz i wyjdź (zwykle `F10`).
3. Po starcie Windowsa uruchom instalator (albo kliknij **ZBUDUJ I ZAINSTALUJ**) jeszcze raz.

Jeśli program napisze, że komputer działa w trybie **Legacy BIOS**, rEFInd na nim nie zadziała.

### Krok 4 — Restart 🎉
Zobaczysz ekran Ghoul Cyber z kafelkiem Windows. Naciśnij Enter (albo odczekaj kilka sekund), a Windows uruchomi się jak zwykle.

### Coś nie działa?
- **Zamiast rEFInd startuje Windows:** w BIOS-ie przesuń *rEFInd* na początek kolejności rozruchu. Niektóre laptopy (często HP) ignorują kolejność ustawioną z Windowsa — wtedy dodaj w BIOS-ie wpis ręcznie ze ścieżką `\EFI\refind\refind_x64.efi` (HP: *Customized Boot*). Nie zmieniaj nazw i nie podmieniaj plików Microsoftu.
- **Czarny ekran albo rEFInd nie startuje:** zaraz po włączeniu naciśnij klawisz menu rozruchu (`F12`, `F9` albo `Esc`) i wybierz **Windows Boot Manager** — Windows uruchomi się normalnie.
- **Po dużej aktualizacji Windows znów startuje od razu:** uruchom instalator jeszcze raz (albo kliknij **ZBUDUJ I ZAINSTALUJ**) — program ustawi rEFInd z powrotem jako pierwszy.
- **Brak internetu:** pobierz `refind-bin-0.14.2.zip` z [oficjalnej strony rEFInd](https://www.rodsbooks.com/refind/getting.html) i podaj go: `build_and_deploy_theme.exe --install --refind-zip refind-bin-0.14.2.zip` (z repozytorium to samo robi `py build_and_deploy_theme.py ...`).
- **Cofnięcie wszystkiego:** `build_and_deploy_theme.exe --remove-refind` (albo `py build_and_deploy_theme.py --remove-refind`) usuwa wpis *rEFInd* z menu rozruchu i folder `EFI\refind` (razem z motywem) — tylko jeśli zainstalował je ten program. Potem możesz z powrotem włączyć Secure Boot w BIOS-ie.

---

## ⚙️ Najważniejsze parametry CLI

| Parametr | Opis |
| :--- | :--- |
| `--resolution WIDTHxHEIGHT` | Docelowa rozdzielczość 16:9 (od 640x360 do 7680x4320). Bez niej: `layout.resolution` w `boot-config.json` (także `3840x2160`), inaczej **Twój ekran** dopasowany do największego mieszczącego się wzorca (wzorce: `3840x2160`, `2560x1440`, `1920x1080`, `1600x900`, `1280x720`; ekrany pionowe są najpierw obracane, ekran poniżej 1280x720 dostaje `1280x720`), inaczej `3840x2160` (także gdy nie da się odczytać ekranu — mówi o tym wtedy wiersz `screen:`). Wynik wypisuje się jako `screen: ...`; `--check-config` stosuje te same zasady |
| `--bluetooth {auto,on,off}` | Obsługa komputerów z samą klawiaturą Bluetooth, zob. [Bluetooth](#-klawiatury-i-myszy-bluetooth) |
| `--build-only` | Generuje motyw do `dist/` bez ingerencji w ESP i konfigurację rEFInd |
| `--dry-run` | Sprawdza środowisko i wypisuje planowane operacje bez modyfikowania dysku i bez instalowania czegokolwiek |
| `--non-interactive` | Kończy się błędem zamiast pytać, która instalacja Windows to DEV |
| `--install-refind` | Linux: zainstaluj rEFInd bez pytania, jeśli go brakuje |
| `--source-dir PATH` | Ścieżka do katalogu z surowymi grafikami źródłowymi |
| `--output-dir PATH` | Ścieżka wyjściowa dla wygenerowanego motywu |
| `--refind-dir PATH` | Ścieżka do katalogu rEFInd na zamontowanej partycji ESP |
| `--cpu`, `--gpu`, `--ram`, `--nvme` | Ręczne nadpisanie danych telemetrycznych wypisywanych na tapecie |
| `--secure-boot {auto,on,off}` | Ręczne ustawienie wskaźnika Secure Boot |
| `--font PATH` | Ścieżka do własnego pliku fontu TTF/OTF, używanego we wszystkich generowanych grafikach (brakujący lub nieprawidłowy plik zatrzymuje przebieg) |
| `--theme NAZWA` | Motyw wizualny z katalogu `themes/` (domyślnie `ghoul-cyber`) |
| `--list-themes` | Wypisuje dostępne motywy |
| `--config ŚCIEŻKA` | Plik ustawień (domyślnie `boot-config.json` obok skryptu, jeśli istnieje) |
| `--check-config` | Sprawdza ustawienia i pokazuje `theme.conf` dokładnie taki, jaki zainstalowałby instalator (z wykrytym ekranem i ochroną Bluetooth) |
| `--install` | Windows: po zbudowaniu instaluje motyw w rEFInd (pyta o UAC); gdy rEFInd brakuje, najpierw instaluje rEFInd |
| `--refind-zip PLIK` | Windows: użyj pobranego `refind-bin-0.14.2.zip` zamiast pobierać go z internetu |
| `--remove-refind` | Windows: usuń rEFInd zainstalowany przez ten program (wpis rozruchowy, `EFI\refind` i motyw) |
| `--remove-native` | Windows: usuń własny boot manager zainstalowany przez ten program (wpis rozruchowy `Ghoul Cyber` i `EFI\ghoul`); na Linuksie wypisuje, jak usunąć go ręcznie |
| `--boot-manager {refind,native}` | Boot manager do zainstalowania: `refind` (domyślnie) albo `native` (własny projektu, eksperymentalny: nie testowany na prawdziwym sprzęcie; odmawia instalacji, gdy Secure Boot jest włączony), zob. [Program w Rust](#-program-w-rust) |

---

## 🖥️ Theme Studio — własny ekran startowy w kilka chwil

**Theme Studio** — aplikacja, w której wybierasz motyw, dopasowujesz go z **podglądem na żywo** i budujesz albo instalujesz jednym kliknięciem (polski / angielski, Linux i Windows) — ma własne repozytorium i używa tego jako silnika:

### 👉 [Dismonder/ghoul-cyber-theme-studio](https://github.com/Dismonder/ghoul-cyber-theme-studio) · [⬇️ pobierz](https://github.com/Dismonder/ghoul-cyber-theme-studio/releases/latest)

Wszystko, co robi, jest też dostępne z wiersza poleceń tego repozytorium (`build_and_deploy_theme.py`, ustawienia w `boot-config.json` — niżej).

---

## 🧩 Personalizacja (`boot-config.json`)

Jeden plik JSON steruje układem, tym, co się wyświetla, i zachowaniem rEFInd. Theme Studio zapisuje go za Ciebie; możesz też edytować go ręcznie — wystarczy wpisać tylko zmienione wartości. Przykład: [`boot-config.example.json`](boot-config.example.json).

| Sekcja | Co można zmienić |
| :--- | :--- |
| `layout` | rozdzielczość ekranu (jeden ze wzorców, ikony skalują się same; gdy nie jest ustawiona, ekran jest wykrywany), ile kafelków systemów widać naraz (reszta przewija się o jeden), strzałki przewijania (domyślnie wyłączone), rozmiar kafelków i ikon narzędzi, wielkość ramki zaznaczenia, skala i jasność grafiki, przyciemnienie grafiki pod interfejsem |
| `hud` | kolor akcentu, tytuł / hasło / kolumna znaków (włącz/wyłącz i własny tekst), które wiersze sprzętu, do 4 własnych wierszy, wiersz statusu i jego tekst, ozdobniki, pasek podpowiedzi, linie skanowania, paski glitch, oryginalna nakładka Ghoul |
| `cards` | numery na kafelkach systemów (włącz/wyłącz) i ich kolejność (puste = automatycznie: najpierw Twoje wpisy menu, potem systemy wykryte na tym komputerze; kafelki spoza listy nie dostają numeru) |
| `refind` | czas do startu, domyślny wpis (`+` = ostatnio uruchomiony), ile najwyżej narzędzi w dolnym rzędzie (najważniejsze pierwsze — rEFInd nie przewija tego rzędu), które narzędzia (domyślnie: BIOS, restart, wyłączenie, informacje, kolejność rozruchu, ukryte wpisy + każde narzędzie, które istnieje), dodatkowe narzędzia doinstalowywane z pakietów dystrybucji do `EFI/tools` (EFI Shell: Arch/CachyOS, Debian/Ubuntu; MemTest86+: Arch, Debian/Ubuntu — CachyOS nie ma wersji EFI), ukryte elementy, gdzie szukać systemów, mysz / dotyk, pomijane katalogi i pliki, maks. liczba wpisów |
| `input` | `bluetooth`: `auto` (domyślnie), `on` lub `off` — jak menu rozruchu radzi sobie z samą klawiaturą Bluetooth, zob. [Klawiatury i myszy Bluetooth](#-klawiatury-i-myszy-bluetooth) |
| `entries` | własne wpisy menu: nazwa, kafelek (`cachyos`, `win_dev`, `win_game`, `windows`, `linux`, …), loader EFI, partycja i opcje jądra |

```bash
python3 build_and_deploy_theme.py --check-config          # sprawdź + pokaż wygenerowany theme.conf
python3 build_and_deploy_theme.py --config moj-wyglad.json # użyj innego pliku ustawień
```

Każda wartość jest sprawdzana (typ, zakres, dozwolone znaki), zanim cokolwiek zostanie zbudowane, a plik leżący obok skryptu jest wczytywany automatycznie.

> 🔢 Numery nie są już „wypalone” w kafelkach: builder znajduje numer namalowany na karcie, zamalowuje go i rysuje właściwy (w tym samym miejscu, rozmiarze, grubości i kolorze) — komputer z samym Linuksem dostanie `01`, a nie `03`.

> 🐧 Każdy motyw ma też ogólny kafelek **LINUX** (`card_linux.png` → `icons/os_linux.png`) dla dystrybucji innych niż CachyOS; `card_linux_gnu.png` zostaje jako wcześniejszy wariant „GNU // LINUX”.

> ℹ️ Wcześniejsze wersje miały na sztywno wpis `Windows 11 Gaming` wskazujący jeden konkretny dysk. Został usunięty — jeśli go potrzebujesz, dodaj własny w **Wpisy menu** (albo `entries`).

---

## 🎨 Alternatywne motywy

Oprócz oryginalnego Ghoul Cyber w repozytorium jest dwadzieścia siedem wariantów OLED inspirowanych anime i grami. Każdy ma własną grafikę AI, własne kafelki systemów i własny kolor akcentu. Instalator, telemetria i układ rEFInd są wspólne, a motyw zawsze instaluje się jako `themes/ghoul-cyber`.

> 🎭 **Fan art.** Tych dwadzieścia siedem motywów to nieoficjalny, niekomercyjny fan art inspirowany popularnymi anime i grami — niepowiązany z twórcami ani właścicielami praw i niewspierany przez nich; wszystkie postacie i znaki towarowe należą do ich właścicieli. Theme Studio oznacza je jako *FAN ART*. Właściciele praw mogą poprosić o usunięcie przez zgłoszenie (issue) — zobacz [`themes/FAN-ART.md`](themes/FAN-ART.md).

| Motyw | Akcent | Klimat |
| :--- | :--- | :--- |
| `cursed-domain` | fiolet `#A020F0` | okultystyczna magia, przeklęta energia, zniszczone torii |
| `chainsaw-devil` | pomarańcz `#FF6A00` | horror łowców diabłów, piły łańcuchowe, rozbryzgi tuszu |
| `titan-fall` | bursztyn `#FFB21A` | gigant zza muru, żołnierz na linkach |
| `mecha-unit` | zieleń `#7CFF3A` | biomechaniczne mecha z lat 90., heksagonalny HUD |
| `demon-blade` | cyjan `#2BB8FF` | szermierz z ery Taisho, wodny smok ukiyo-e, glicynia |
| `neon-ronin` | magenta `#FF2E97` | cyberpunkowy ronin w masce oni, neonowy deszcz |
| `void-horizon` | złoto `#FFC24B` | czarna dziura, samotny astronauta |
| `shadow-monarch` | indygo `#5B6CFF` | władca cieni, portal do lochu |
| `dragon-ki` | żółć `#FFE23B` | sztuki walki, aura ki, błyskawice |
| `soul-reaper` | mięta `#19FFC2` | pęknięta maska hollow, wielki miecz, czarne motyle |
| `frost-mage` | lodowy błękit `#9FE8FF` | elfia czarodziejka, lodowy krąg magiczny, ośnieżone ruiny |
| `sakura-storm` | róż `#FF8FC7` | samuraj pod pełnią księżyca, burza płatków wiśni |
| `elden-lord` | złoto `#E8B84A` | rycerz w stylu souls, złote drzewo, łaska |
| `night-city` | żółty `#FCEE0A` | cyberpunkowy najemnik, kurtka z żółtym kołnierzem, megamiasto, glitch |
| `hell-slayer` | piekielny `#FF4A1C` | opancerzony pogromca demonów, czaszki, lawa |
| `hollow-vessel` | barwinek `#A8B8FF` | mały rogaty rycerz, jaskinie królestwa owadów, ławka |
| `wolf-witcher` | srebro `#D9E1EC` | siwowłosy łowca potworów, medalion wilka, dwa miecze |
| `rockerboy` | czerwony `#FF2A3C` | legendarny rockerboy, pilotki, chromowane ramię, tusz |
| `edgerunner` | cyjan `#00E5FF` | duet najemników plecami do siebie, implanty, smart pistolet |
| `violet-circuit` | fiolet `#B44CFF` | runnerka z fioletowym implantem na twarzy, tusz |
| `green-line` | zielony `#39FF6A` | fixer z zielonymi optykami i pancernym kołnierzem, tusz |
| `pink-static` | różowy `#FF3EA5` | uliczna runnerka z warkoczykami, różowe implanty, tusz |
| `gold-throne` | złoty `#FFB800` | król półświatka na tronie z lwem, złota korona-implant |
| `glitch-shard` | neonowy róż `#FF2A6D` | anime glitch, postrzępiona grzywa, zielona maska |
| `blue-avenger` | niebieski `#2F5BFF` | anime mściciel, granatowe kolce włosów, czerwone znaki |
| `masked-braid` | różowy `#FF4FA8` | anime korpo-dezerterka, różowy warkocz, maska |
| `weak-king` | turkus `#2EE6D6` | anime weteran edgerunner, czerwone okulary, szary płaszcz |

```bash
python3 build_and_deploy_theme.py --theme cursed-domain
```

Podgląd każdego motywu znajdziesz w `themes/<nazwa>/preview.jpg`. Własny motyw tworzysz, dodając folder `themes/<nazwa>/` z plikiem `art.png`/`art.jpg` (16:9, grafika w prawym górnym i lewym dolnym rogu na czystej czerni), opcjonalnym zestawem kafelków `selection_item_linux/windev/wingame.png` i plikiem `theme.json`:

```json
{ "accent": "#A020F0", "title": "CURSED_DOMAIN_v1.0", "kanji": "呪術核", "tagline": "[ DOMAIN :: EXPANSION ]", "art_brightness": 1.0 }
```

---

## 🎧 Klawiatury i myszy Bluetooth

rEFInd działa **przed** Windowsem i Linuksem, a firmware komputera nie obsługuje Bluetooth — dlatego klawiatura czy mysz Bluetooth nic nie robi w menu rozruchu (zaczyna działać dopiero po starcie systemu). Klawiatury z **odbiornikiem/donglem USB** (Logitech Unifying/Bolt, większość zestawów gamingowych) oraz przewodowe i wbudowane w laptopa działają normalnie. W trybie `auto` interfejs klawiatury należący do myszy lub jej odbiornika nie liczy się jako klawiatura przewodowa, a słuchawki Bluetooth (klawisze multimedialne) nie są traktowane jako urządzenie wejścia; na Windowsie `auto` nie odróżni więc odbiornika klawiatury od odbiornika myszy, gdy podłączona jest klawiatura Bluetooth — użyj wtedy `--bluetooth on`. Jeśli w ogóle nie da się odczytać listy klawiatur, `auto` niczego nie zmienia, a instalator o tym informuje; na komputerze z samym Bluetoothem użyj `--bluetooth on`.

Instalator sprawdza, jakie klawiatury są podłączone (`input.bluetooth`, domyślnie `auto`):

| Sytuacja | Co robi instalator |
| :--- | :--- |
| Bluetooth **i** klawiatura przewodowa/wbudowana | nic nie zmienia — przypomina, żeby w menu używać przewodowej |
| **Tylko** urządzenia Bluetooth | menu nigdy nie czeka bez końca: `timeout` równy `0` zmienia na 10 s, a bez ustawionego domyślnego systemu startuje **ostatnio używany** (`default_selection +`). Ekran rozruchu pokazuje `BT INPUT: OFFLINE PRE-BOOT // AUTO-BOOT 10s` (z prawdziwym czasem; samo `AUTO-BOOT`, gdy jest ujemny) — ale tylko gdy w `hud.custom_lines` jest wolny wiersz (najwyżej 4 własne); przy 4 własnych wierszach podpowiedź jest pomijana i instalator o tym informuje. Żeby wybrać inny system, podłącz dowolną klawiaturę USB |
| `--bluetooth on` | wymusza tę ochronę: jak wyżej, nawet gdy nic nie wykryto (np. klawiatura była wyłączona podczas instalacji) |
| `--bluetooth off` | żadnych zmian |

To samo ustawienie w `boot-config.json`: `"input": {"bluetooth": "auto"}`.

---

## 🛠️ Rozwiązywanie problemów

**Klawiatura nic nie robi w menu rozruchu** — to pewnie klawiatura Bluetooth; zob. [Klawiatury i myszy Bluetooth](#-klawiatury-i-myszy-bluetooth).

**Zamiast rEFInd startuje Windows albo GRUB** — ustaw rEFInd na początku kolejności rozruchu UEFI (albo zrób to w BIOS-ie):

```bash
efibootmgr                         # znajdź numer wpisu "rEFInd Boot Manager"
sudo efibootmgr -o 0001,0000,0003  # ustaw go jako pierwszy
```

**W menu brakuje systemu** — `theme.conf` ukrywa `EFI/refind` i `EFI/BOOT` przez `dont_scan_dirs` (ustawisz to w Theme Studio → Zachowanie). Usuń z tej linijki wpis, którego potrzebujesz.

---

## ♻️ Odinstalowanie

Wszystko, co zmienia instalator, ma kopię zapasową:

1. Usuń z `refind.conf` blok między `# BEGIN ghoul-cyber managed theme` a `# END ghoul-cyber managed theme` — **albo** przywróć kopię `refind.conf.ghoul-cyber-<data>.bak` z katalogu rEFInd.
2. Przywróć oryginalne ikony systemów z plików `*.png.ghoul-cyber.bak` obok loaderów.
3. Usuń katalog `EFI/refind/themes/ghoul-cyber`.

---

## 🧪 Testy (Test Suite)

Projekt posiada zestaw testów jednostkowych pokrywających kontrakt budowania, geometrię assetów, transakcyjność zapisu ESP i parsowanie UEFI:

```bash
python3 -m pytest tests
```

Program w Rust ma własne testy (potrzebują Rusta):

```bash
cd rust
cargo test --workspace --exclude render
```

`tests/test_robustness.py` to losowy test obciążeniowy („fuzzing”): śmieciowe ustawienia, uszkodzone pliki JSON i obrazy, nietypowe wyjście `efibootmgr` / `lsblk` / PowerShella. Każdy przypadek musi albo zadziałać, albo zatrzymać się z czytelnym komunikatem. Mocniejsza wersja i odtworzenie błędu po ziarnie:

```bash
FUZZ_ROUNDS=500 FUZZ_SEED=1234 python3 -m pytest tests/test_robustness.py
```
