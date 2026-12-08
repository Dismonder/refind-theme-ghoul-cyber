//! Everything the deployment code takes from the machine goes through these traits, so tests use
//! fakes and temporary directories only (the Python tests monkeypatch the same points).

use std::io;
use std::path::{Path, PathBuf};

/// `subprocess.CompletedProcess[str]`.
#[derive(Clone, Debug, Default)]
pub struct CommandOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn ok(stdout: &str) -> Self {
        Self {
            code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }
    pub fn fail(code: i32, stdout: &str, stderr: &str) -> Self {
        Self {
            code,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }
}

/// A user-facing failure (`ThemeError`); `unreadable` marks `RefindUnreadableError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeError {
    pub message: String,
    pub unreadable: bool,
}

impl ThemeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            unreadable: false,
        }
    }
    pub fn unreadable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            unreadable: true,
        }
    }
}

impl std::fmt::Display for ThemeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ThemeError {}

pub type Result<T> = std::result::Result<T, ThemeError>;

/// Turn an error text of `builder-core` (`Kind: message`) into a `ThemeError` with the bare message,
/// which is what `str(exc)` gives in the original.
pub fn from_port(text: String) -> ThemeError {
    match text.split_once(": ") {
        Some((kind, rest)) if !kind.contains(' ') => ThemeError::new(rest),
        _ => ThemeError::new(text),
    }
}

/// `str(OSError)`.
pub fn io_text(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => format!("[Errno {code}] {e}"),
        None => e.to_string(),
    }
}

/// `run_command`: an external command without a shell, captured and decoded.
pub trait Runner {
    fn run(&self, argv: &[String]) -> io::Result<CommandOutput>;
}

impl<F> Runner for F
where
    F: Fn(&[String]) -> io::Result<CommandOutput>,
{
    fn run(&self, argv: &[String]) -> io::Result<CommandOutput> {
        self(argv)
    }
}

/// Local time as `(year, month, day, hour, minute, second)`.
pub type Stamp = (i64, u32, u32, u32, u32, u32);

/// The machine: platform, privileges, environment, files that may be root-only, terminal, and the
/// Windows probes. Defaults use `std` only; Windows-only probes default to "unknown".
pub trait System {
    /// `platform.system()`.
    fn platform(&self) -> String;
    /// `platform.machine()`.
    fn machine(&self) -> String {
        std::env::consts::ARCH.to_string()
    }
    /// `platform.processor()`.
    fn processor(&self) -> String {
        String::new()
    }
    /// `os.geteuid()`; `None` where it does not exist (Windows).
    fn euid(&self) -> Option<u32>;
    fn uid_gid(&self) -> (Option<u32>, Option<u32>);
    fn env(&self, name: &str) -> Option<String>;
    fn which(&self, name: &str) -> Option<String>;
    fn is_uefi(&self) -> bool;
    fn os_release_id(&self) -> String;
    fn is_dir(&self, path: &Path) -> io::Result<bool> {
        std::fs::metadata(path)
            .map(|m| m.is_dir())
            .or_else(not_found_is_false)
    }
    fn is_file(&self, path: &Path) -> io::Result<bool> {
        std::fs::metadata(path)
            .map(|m| m.is_file())
            .or_else(not_found_is_false)
    }
    fn path_exists(&self, path: &Path) -> bool {
        path.exists()
    }
    fn list_dir(&self, path: &Path) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(path)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    }
    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }
    fn remove_dir_all(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_dir_all(path)
    }
    fn disk_free(&self, path: &Path) -> io::Result<u64>;
    fn is_mount(&self, path: &Path) -> bool;
    /// `_mount_root`: the nearest ancestor of `path` (or `path`) that is a mount point.
    fn mount_root(&self, path: &Path) -> PathBuf {
        crate::refind::default_mount_root(self, path)
    }
    /// `tempfile.mkstemp`: a new empty file with an unpredictable name.
    fn make_temp_file(&self, prefix: &str, suffix: &str) -> io::Result<PathBuf> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for _ in 0..100 {
            let nonce = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let clock = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let name = format!(
                "{prefix}{:x}{nonce:x}{suffix}",
                clock ^ (u128::from(std::process::id()) << 40)
            );
            let path = std::env::temp_dir().join(name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no usable temporary file name",
        ))
    }
    /// `dt.datetime.now()`.
    fn now(&self) -> Stamp;
    /// `subprocess.run` called directly (sudo probes, interactive children): `capture` false
    /// leaves the child on the terminal.
    fn subprocess(&self, argv: &[String], capture: bool) -> io::Result<CommandOutput>;
    /// `input(prompt)`; end of input is `ErrorKind::UnexpectedEof`.
    fn input(&self, prompt: &str) -> io::Result<String>;
    fn out(&self, text: &str);
    fn err(&self, text: &str);

    // --- Windows probes ---------------------------------------------------------------------
    fn windows_is_admin(&self) -> bool {
        false
    }
    /// `GetFirmwareType() == UEFI`; `None` when unknown.
    fn windows_firmware_is_uefi(&self) -> Option<bool> {
        None
    }
    /// The SecureBoot registry value; `None` when it cannot be read.
    fn registry_secure_boot(&self) -> Option<bool> {
        None
    }
    /// `IsWow64Process2` native machine type.
    fn native_machine(&self) -> Option<u16> {
        None
    }
    /// `QueryDosDeviceW`: `\Device\HarddiskVolumeN` behind a drive such as `S:`.
    fn volume_device(&self, _drive: &str) -> Option<String> {
        None
    }
    /// `GetSystemMetrics(0), GetSystemMetrics(1)` after `SetProcessDPIAware`; `None` without the API.
    fn windows_screen_metrics(&self) -> Option<(i64, i64)> {
        None
    }
    /// `Path("X:\\").exists()`.
    fn drive_letter_in_use(&self, letter: char) -> bool {
        self.path_exists(Path::new(&format!("{letter}:\\")))
    }
    /// Root of the ESP that has `letter` assigned.
    fn esp_root(&self, letter: &str) -> PathBuf {
        PathBuf::from(format!("{letter}:\\"))
    }
    /// `GetUserDefaultUILanguage() & 0x3FF == 0x15`.
    fn windows_ui_polish(&self) -> bool {
        false
    }
}

fn not_found_is_false(e: io::Error) -> io::Result<bool> {
    match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Ok(false),
        _ => Err(e),
    }
}

/// Conveniences over `&dyn System`.
pub trait SystemExt {
    fn println(&self, text: &str);
    fn eprintln(&self, text: &str);
    fn is_unprivileged_posix(&self) -> bool;
    fn sudo_prefix(&self) -> Vec<String>;
    fn polish(&self) -> bool;
}

impl<S: System + ?Sized> SystemExt for S {
    fn println(&self, text: &str) {
        self.out(&format!("{text}\n"));
    }
    fn eprintln(&self, text: &str) {
        self.err(&format!("{text}\n"));
    }
    /// `_is_unprivileged_posix`: a normal user on Linux/macOS, where `sudo` can reach root-only files.
    fn is_unprivileged_posix(&self) -> bool {
        self.euid().is_some_and(|uid| uid != 0)
    }
    /// `sudo`, using the graphical password prompt when a launcher provides one.
    fn sudo_prefix(&self) -> Vec<String> {
        if self.env("SUDO_ASKPASS").is_some_and(|v| !v.is_empty()) {
            vec!["sudo".into(), "-A".into()]
        } else {
            vec!["sudo".into()]
        }
    }
    /// `_polish`: terminal prompts follow the system language.
    fn polish(&self) -> bool {
        let forced = self.env("GHOUL_LANG").unwrap_or_default().to_lowercase();
        if forced == "pl" || forced == "en" {
            return forced == "pl";
        }
        for name in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Some(value) = self.env(name).filter(|v| !v.is_empty()) {
                return value.to_lowercase().starts_with("pl");
            }
        }
        self.platform() == "Windows" && self.windows_ui_polish()
    }
}

pub fn strings<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    items.iter().map(|s| s.as_ref().to_string()).collect()
}

/// Python's `str.strip()`.
pub fn strip(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

/// `_command_encoding`: `"oem"` for native Windows tools, `"utf-8"` otherwise.
pub fn command_encoding(program: &str, windows: bool) -> &'static str {
    let base = program
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(program)
        .to_lowercase();
    let stem = base.rsplit_once('.').map_or(base.as_str(), |(s, _)| s);
    if windows && stem != "powershell" && stem != "pwsh" {
        "oem"
    } else {
        "utf-8"
    }
}

/// `_decode_output`: decode, then normalise newlines. `encoding` is `"utf-8"` or a code page as
/// `"cp852"` (see [`crate::codepage`]); a codec that does not exist reads as UTF-8 (the original's
/// `LookupError` case), bad bytes become U+FFFD.
pub fn decode_output(data: &[u8], encoding: &str) -> String {
    let text = crate::codepage::code_page_of(encoding)
        .and_then(|page| crate::codepage::decode(page, data))
        .unwrap_or_else(|| String::from_utf8_lossy(data).into_owned());
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// What `run_command` makes of a finished process (the spawning itself is `RealRunner`'s).
pub fn finish_command(
    program: &str,
    code: i32,
    stdout: &[u8],
    stderr: &[u8],
    encoding_for_oem: &str,
    windows: bool,
) -> CommandOutput {
    let encoding = match command_encoding(program, windows) {
        "oem" => encoding_for_oem,
        other => other,
    };
    CommandOutput {
        code,
        stdout: decode_output(stdout, encoding),
        stderr: decode_output(stderr, encoding),
    }
}

/// `run_command(check=True)` failure: `subprocess.CalledProcessError`.
#[derive(Debug)]
pub struct CalledProcessError {
    pub code: i32,
    pub output: CommandOutput,
}

pub fn check_command(
    output: CommandOutput,
) -> std::result::Result<CommandOutput, CalledProcessError> {
    if output.code != 0 {
        Err(CalledProcessError {
            code: output.code,
            output,
        })
    } else {
        Ok(output)
    }
}

/// The real thing. Used by the binary only; no test constructs it.
pub struct RealSystem;
pub struct RealRunner;

impl Runner for RealRunner {
    fn run(&self, argv: &[String]) -> io::Result<CommandOutput> {
        let (program, rest) = argv
            .split_first()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
        let result = std::process::Command::new(program)
            .args(rest)
            .env("LC_ALL", "C")
            .env("LANG", "C")
            .output()?;
        Ok(finish_command(
            program,
            result.status.code().unwrap_or(-1),
            &result.stdout,
            &result.stderr,
            &oem_codec(),
            cfg!(windows),
        ))
    }
}

/// The OEM code page of this Windows as a codec name (`cp852` on Polish Windows): Python's `"oem"`.
#[cfg(windows)]
fn oem_codec() -> String {
    format!("cp{}", crate::win::oem_code_page())
}

#[cfg(not(windows))]
fn oem_codec() -> String {
    "utf-8".into()
}

fn powershell_value(script: &str) -> Option<String> {
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

impl System for RealSystem {
    fn platform(&self) -> String {
        if cfg!(windows) {
            "Windows"
        } else if cfg!(target_os = "macos") {
            "Darwin"
        } else {
            "Linux"
        }
        .into()
    }
    fn processor(&self) -> String {
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()
    }
    fn euid(&self) -> Option<u32> {
        // shortcut: `id -u` keeps the crate free of unsafe code; costs one process per call.
        if !cfg!(unix) {
            return None;
        }
        let out = std::process::Command::new("id").arg("-u").output().ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }
    fn uid_gid(&self) -> (Option<u32>, Option<u32>) {
        let ask = |flag: &str| -> Option<u32> {
            let out = std::process::Command::new("id").arg(flag).output().ok()?;
            String::from_utf8_lossy(&out.stdout).trim().parse().ok()
        };
        if cfg!(unix) {
            (ask("-u"), ask("-g"))
        } else {
            (None, None)
        }
    }
    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
    fn which(&self, name: &str) -> Option<String> {
        let path = std::env::var_os("PATH")?;
        let exts: Vec<String> = if cfg!(windows) {
            std::env::var("PATHEXT")
                .unwrap_or(".COM;.EXE;.BAT;.CMD".into())
                .split(';')
                .map(str::to_lowercase)
                .collect()
        } else {
            Vec::new()
        };
        for dir in std::env::split_paths(&path) {
            for ext in std::iter::once(String::new()).chain(exts.iter().cloned()) {
                let candidate = dir.join(format!("{name}{ext}"));
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
        None
    }
    fn is_uefi(&self) -> bool {
        Path::new("/sys/firmware/efi").is_dir()
    }
    fn os_release_id(&self) -> String {
        let Ok(raw) = std::fs::read_to_string("/etc/os-release") else {
            return String::new();
        };
        raw.lines()
            .find_map(|line| line.strip_prefix("ID="))
            .map(|v| v.trim().trim_matches('"').to_lowercase())
            .unwrap_or_default()
    }
    fn disk_free(&self, path: &Path) -> io::Result<u64> {
        // shortcut: asks PowerShell (Windows) or df (elsewhere); no unsafe statvfs binding.
        let text = path.to_string_lossy().into_owned();
        let answer = if cfg!(windows) {
            let drive = &text[..text.len().min(2)];
            powershell_value(&format!(
                "[System.IO.DriveInfo]::new('{drive}\\').AvailableFreeSpace"
            ))
        } else {
            std::process::Command::new("df")
                .args(["--output=avail", "-B1", &text])
                .output()
                .ok()
                .and_then(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .nth(1)
                        .map(str::to_string)
                })
        };
        answer
            .and_then(|a| a.trim().parse().ok())
            .ok_or_else(|| io::Error::other("cannot read the free space"))
    }
    fn is_mount(&self, path: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            match (
                std::fs::metadata(path),
                path.parent().map(std::fs::metadata),
            ) {
                (Ok(a), Some(Ok(b))) => a.dev() != b.dev(),
                _ => false,
            }
        }
        #[cfg(not(unix))]
        {
            path.parent().is_none()
        }
    }
    fn now(&self) -> Stamp {
        // shortcut: UTC (std has no local time); only names backup files and stamps the marker.
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
        // civil-from-days (Howard Hinnant)
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = yoe + era * 400 + i64::from(month <= 2);
        (
            year,
            month,
            day,
            (rem / 3600) as u32,
            (rem % 3600 / 60) as u32,
            (rem % 60) as u32,
        )
    }
    fn subprocess(&self, argv: &[String], capture: bool) -> io::Result<CommandOutput> {
        let (program, rest) = argv
            .split_first()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
        let mut command = std::process::Command::new(program);
        command.args(rest);
        if capture {
            let out = command.output()?;
            Ok(CommandOutput {
                code: out.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            })
        } else {
            let status = command.status()?;
            Ok(CommandOutput::fail(status.code().unwrap_or(-1), "", ""))
        }
    }
    fn input(&self, prompt: &str) -> io::Result<String> {
        use std::io::Write;
        print!("{prompt}");
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    }
    fn out(&self, text: &str) {
        use std::io::Write;
        print!("{text}");
        let _ = io::stdout().flush();
    }
    fn err(&self, text: &str) {
        eprint!("{text}");
    }
    // The first Windows probes ask PowerShell / reg.exe; native_machine, volume_device and the OEM code
    // page are Win32 calls (`crate::win`).
    fn windows_is_admin(&self) -> bool {
        cfg!(windows)
            && powershell_value(
                "([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)",
            )
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }
    fn windows_firmware_is_uefi(&self) -> Option<bool> {
        if !cfg!(windows) {
            return None;
        }
        let out = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Control",
                "/v",
                "PEFirmwareType",
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let value = text.split_whitespace().last()?;
        match value {
            "0x2" => Some(true),
            "0x1" => Some(false),
            _ => None,
        }
    }
    fn registry_secure_boot(&self) -> Option<bool> {
        if !cfg!(windows) {
            return None;
        }
        let out = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Control\SecureBoot\State",
                "/v",
                "UEFISecureBootEnabled",
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        match text.split_whitespace().last()? {
            "0x0" => Some(false),
            v if v.starts_with("0x") => Some(true),
            _ => None,
        }
    }
    fn native_machine(&self) -> Option<u16> {
        #[cfg(windows)]
        {
            crate::win::native_machine()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    fn volume_device(&self, drive: &str) -> Option<String> {
        #[cfg(windows)]
        {
            crate::win::volume_device(drive)
        }
        #[cfg(not(windows))]
        {
            let _ = drive;
            None
        }
    }
    fn windows_screen_metrics(&self) -> Option<(i64, i64)> {
        if !cfg!(windows) {
            return None;
        }
        let script = "Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public class U { [DllImport(\"user32.dll\")] public static extern bool SetProcessDPIAware(); [DllImport(\"user32.dll\")] public static extern int GetSystemMetrics(int i); }'; [void][U]::SetProcessDPIAware(); \"$([U]::GetSystemMetrics(0)) $([U]::GetSystemMetrics(1))\"";
        let text = powershell_value(script)?;
        let mut it = text.split_whitespace().map(|n| n.parse::<i64>());
        match (it.next(), it.next()) {
            (Some(Ok(w)), Some(Ok(h))) => Some((w, h)),
            _ => None,
        }
    }
    fn windows_ui_polish(&self) -> bool {
        powershell_value("(Get-UICulture).LCID -band 0x3FF").is_some_and(|v| v == "21")
    }
}

/// Fetches a URL (the original's `urllib.request.urlopen(...).read(limit)`).
pub trait Downloader {
    fn get(&self, url: &str, timeout_secs: u32, limit: usize) -> io::Result<Vec<u8>>;
}

/// Everything one deployment step needs from the machine.
pub struct Ctx<'a> {
    pub sys: &'a dyn System,
    pub runner: &'a dyn Runner,
    pub http: &'a dyn Downloader,
}

/// The `curl` command line of [`CurlDownloader`]. Stricter than the original's fallback: only https,
/// also after a redirect (the SHA-256 or signature check stays the real guard).
pub fn curl_args(url: &str, timeout_secs: u32, limit: usize) -> Vec<String> {
    let mut args: Vec<String> = [
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-time",
    ]
    .map(String::from)
    .into();
    args.extend([
        timeout_secs.to_string(),
        "--max-filesize".into(),
        limit.to_string(),
        url.into(),
    ]);
    args
}

/// Up to `limit + 1` bytes (like `response.read(limit + 1)`): `--max-filesize` does not bound a chunked
/// body, so the reader is cut here and the caller sees "more than the limit" by the length.
pub fn read_capped(reader: impl io::Read, limit: usize) -> io::Result<Vec<u8>> {
    use io::Read;
    let mut data = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut data)?;
    Ok(data)
}

/// Shells out to `curl` (`curl.exe` on Windows) the way the original's fallback methods do.
pub struct CurlDownloader;

impl Downloader for CurlDownloader {
    fn get(&self, url: &str, timeout_secs: u32, limit: usize) -> io::Result<Vec<u8>> {
        let program = if cfg!(windows) { "curl.exe" } else { "curl" };
        let mut child = std::process::Command::new(program)
            .args(curl_args(url, timeout_secs, limit))
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let body = read_capped(stdout, limit);
        let over = body.as_ref().is_ok_and(|data| data.len() > limit);
        if over {
            let _ = child.kill(); // an endless body: stop curl instead of waiting for --max-time
        }
        let out = child.wait_with_output()?;
        let body = body?;
        if over || out.status.success() {
            Ok(body)
        } else {
            let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(io::Error::other(text))
        }
    }
}
