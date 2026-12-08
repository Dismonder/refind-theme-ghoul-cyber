//! `main` of `tools/make_release.py`: the source archive, the ready-made packages (built in
//! parallel, reported in completion order), `SHA256SUMS.txt` and the summary line.
//!
//! The builds run in this process, on threads, through `render::build_theme_with_progress` (the
//! original starts one worker process per package that imports the Python builder; the Rust
//! builder keeps no global state but a thread-local font choice, so threads are equivalent and
//! cheaper). `git` is still run as a child process, exactly as the original does.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};

use sha2::{Digest, Sha256};

use crate::argparse::{self, Args, Parse, RESOLUTION_NAMES};

/// `RESOLUTIONS`.
pub const RESOLUTIONS: [(&str, (i64, i64)); 3] = [
    ("4k", (3840, 2160)),
    ("1440p", (2560, 1440)),
    ("1080p", (1920, 1080)),
];

/// `INSTALL_TXT` as the original's `str.format` sees it (the `\\` of the source is one backslash).
const INSTALL_TXT: &str = "Ghoul Cyber {version} - {theme} - {res} ({width}x{height})
================================================================

Recommended: use the installer instead (refind-theme-ghoul-cyber-{version}.zip).
It builds the theme for your own PC - your hardware on the background, your
systems numbered in order, your settings - and installs rEFInd if it is missing.

Manual install (this package):
 1. Copy the folder \"ghoul-cyber\" to the EFI partition as
      EFI/refind/themes/ghoul-cyber
    (Linux: usually /boot/efi/EFI/refind or /boot/EFI/refind.
     Windows: open an administrator terminal, \"mountvol S: /S\", then S:\\EFI\\refind)
 2. Add this line at the end of EFI/refind/refind.conf:
      include themes/ghoul-cyber/theme.conf
 3. Reboot.

Zalecane: użyj instalatora (refind-theme-ghoul-cyber-{version}.zip) - buduje
motyw pod Twój komputer i sam instaluje rEFInd, jeśli go brakuje.

Instalacja ręczna (ta paczka):
 1. Skopiuj folder \"ghoul-cyber\" na partycję EFI jako EFI/refind/themes/ghoul-cyber
 2. Dopisz na końcu EFI/refind/refind.conf linię:
      include themes/ghoul-cyber/theme.conf
 3. Uruchom komputer ponownie.
";

/// `INSTALL_TXT.format(version=..., theme=..., res=..., width=..., height=...)`, in one pass.
pub fn install_txt(version: &str, theme: &str, res: &str, width: i64, height: i64) -> String {
    let (width, height) = (width.to_string(), height.to_string());
    let mut out = String::with_capacity(INSTALL_TXT.len() + 64);
    let mut rest = INSTALL_TXT;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        let name = &rest[open + 1..open + close];
        match name {
            "version" => out.push_str(version),
            "theme" => out.push_str(theme),
            "res" => out.push_str(res),
            "width" => out.push_str(&width),
            "height" => out.push_str(&height),
            other => {
                out.push('{');
                out.push_str(other);
                out.push('}');
            }
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// `ghoul-cyber-<version>-<theme>-<res>.zip`.
pub fn package_name(version: &str, theme: &str, res: &str) -> String {
    format!("ghoul-cyber-{version}-{theme}-{res}.zip")
}

/// `refind-theme-ghoul-cyber-<version>.zip`.
pub fn source_archive_name(version: &str) -> String {
    format!("refind-theme-ghoul-cyber-{version}.zip")
}

/// Python truthiness of a JSON value (`bool(value)`).
pub fn truthy(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `str(Path(text))`: no `.` parts, no doubled separators, the platform's separator.
pub fn py_path(path: &Path) -> String {
    use std::path::Component;
    let separator = if cfg!(windows) { '\\' } else { '/' };
    let mut head = String::new();
    let mut parts: Vec<String> = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => head.push_str(&prefix.as_os_str().to_string_lossy()),
            Component::RootDir => head.push(separator),
            Component::CurDir => {}
            Component::ParentDir => parts.push("..".to_string()),
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
        }
    }
    let joined = parts.join(&separator.to_string());
    if joined.is_empty() && head.is_empty() {
        ".".to_string()
    } else {
        format!("{head}{joined}")
    }
}

/// How `sorted()` orders the file names of one folder (`PureWindowsPath` compares case-folded).
pub fn sort_key(name: &str) -> String {
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name.to_string()
    }
}

/// The two text streams of the program; a test reads them back, the real one writes to the
/// console with the newline translation of Python's text streams on Windows.
pub struct Console {
    out: Mutex<Box<dyn Write + Send>>,
    err: Mutex<Box<dyn Write + Send>>,
    translate: bool,
}

impl Console {
    pub fn new(out: Box<dyn Write + Send>, err: Box<dyn Write + Send>, translate: bool) -> Self {
        Console {
            out: Mutex::new(out),
            err: Mutex::new(err),
            translate,
        }
    }

    pub fn stdio() -> Self {
        Console::new(
            Box::new(std::io::stdout()),
            Box::new(std::io::stderr()),
            cfg!(windows),
        )
    }

    fn write(&self, stream: &Mutex<Box<dyn Write + Send>>, text: &str) {
        let bytes = if self.translate {
            text.replace('\n', "\r\n").into_bytes()
        } else {
            text.as_bytes().to_vec()
        };
        if let Ok(mut stream) = stream.lock() {
            // a closed pipe must not turn into a panic: the original would die the same way
            let _ = stream.write_all(&bytes);
            let _ = stream.flush();
        }
    }

    /// `print(text)` to standard output.
    pub fn println(&self, text: &str) {
        self.write(&self.out, &format!("{text}\n"));
    }

    /// `print(text, file=sys.stderr)`.
    pub fn eprintln(&self, text: &str) {
        self.write(&self.err, &format!("{text}\n"));
    }

    /// Text without a newline appended (usage and help texts carry their own).
    pub fn out_text(&self, text: &str) {
        self.write(&self.out, text);
    }

    pub fn err_text(&self, text: &str) {
        self.write(&self.err, text);
    }
}

/// A finished `git` child.
pub struct GitRun {
    pub success: bool,
    pub stdout: String,
}

/// Everything the program does outside itself, so the flow can be run on fakes.
pub trait Host: Sync {
    /// The folder of the original's `REPO` (`tools/..`).
    fn repo(&self) -> &Path;
    /// `b.list_skins()`.
    fn skins(&self) -> Vec<String>;
    /// `git -C <repo> <args>`.
    fn git(&self, args: &[String]) -> std::io::Result<GitRun>;
    /// `os.cpu_count()`.
    fn cpu_count(&self) -> usize;
    /// `build_package`: one theme at one resolution, zipped into `out_dir`; the name and size.
    fn build_package(
        &self,
        console: &Console,
        theme: &str,
        res: &str,
        version: &str,
        out_dir: &Path,
    ) -> Result<(String, u64), String>;
}

fn git_version(host: &dyn Host) -> String {
    let args = ["describe", "--tags", "--always"]
        .map(String::from)
        .to_vec();
    match host.git(&with_repo(host, args)) {
        Ok(run) if run.success => run.stdout.trim().to_string(),
        _ => "dev".to_string(),
    }
}

fn with_repo(host: &dyn Host, rest: Vec<String>) -> Vec<String> {
    let mut args = vec!["-C".to_string(), host.repo().to_string_lossy().into_owned()];
    args.extend(rest);
    args
}

/// `source_archive(version, out_dir)`.
fn source_archive(host: &dyn Host, version: &str, out_dir: &Path) -> Result<PathBuf, String> {
    let target = out_dir.join(source_archive_name(version));
    let rest = vec![
        "archive".to_string(),
        "--format=zip".to_string(),
        format!("--prefix=refind-theme-ghoul-cyber-{version}/"),
        "-o".to_string(),
        target.to_string_lossy().into_owned(),
        "HEAD".to_string(),
    ];
    match host.git(&with_repo(host, rest)) {
        Ok(run) if run.success => Ok(target),
        Ok(_) => Err("CalledProcessError: git archive failed".to_string()),
        Err(error) => Err(format!("cannot run git: {error}")),
    }
}

/// The `ProcessPoolExecutor(max_workers=...)` checks that raise before any package is built.
fn pool_problem(jobs: i64) -> Option<String> {
    if jobs <= 0 {
        Some("max_workers must be greater than 0".to_string())
    } else if cfg!(windows) && jobs > 61 {
        Some("max_workers must be <= 61".to_string())
    } else {
        None
    }
}

type Built = Result<(String, u64), String>;

/// Runs every job on `workers` threads and calls `report(done, job index, result)` in the order
/// the packages finish (`as_completed`).
fn run_pool(
    host: &dyn Host,
    console: &Console,
    jobs: &[(String, String)],
    workers: usize,
    version: &str,
    out_dir: &Path,
    mut report: impl FnMut(usize, usize, Built),
) {
    let next = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel::<(usize, Built)>();
    std::thread::scope(|scope| {
        for _ in 0..workers.min(jobs.len()) {
            let sender = sender.clone();
            let next = &next;
            scope.spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::SeqCst);
                    let Some((theme, res)) = jobs.get(index) else {
                        break;
                    };
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        host.build_package(console, theme, res, version, out_dir)
                    }))
                    .unwrap_or_else(|_| Err("the build panicked".to_string()));
                    if sender.send((index, outcome)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for (done, (index, outcome)) in receiver.iter().enumerate() {
            report(done + 1, index, outcome);
        }
    });
}

/// `main(argv)`: the exit code of the program.
pub fn run(host: &dyn Host, console: &Console, argv: &[String]) -> i32 {
    let args = match argparse::parse(argv) {
        Parse::Run(args) => args,
        Parse::Exit {
            stdout,
            stderr,
            code,
        } => {
            console.out_text(&stdout);
            console.err_text(&stderr);
            return code;
        }
    };
    execute(host, console, args)
}

fn execute(host: &dyn Host, console: &Console, args: Args) -> i32 {
    let mut themes_all = vec![render::types::THEME_NAME.to_string()];
    themes_all.extend(host.skins());
    let themes = args.themes.clone().unwrap_or_else(|| themes_all.clone());
    let resolutions = args
        .resolutions
        .clone()
        .unwrap_or_else(|| RESOLUTION_NAMES.iter().map(ToString::to_string).collect());
    let jobs_count = args.jobs.unwrap_or_else(|| {
        i64::try_from(host.cpu_count().max(2) - 1)
            .unwrap_or(1)
            .max(1)
    });
    let version = args.version.clone().unwrap_or_else(|| git_version(host));

    // `sorted(set(args.themes) - set(themes_all))`
    let mut unknown: Vec<&String> = themes
        .iter()
        .filter(|t| !themes_all.contains(t))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    unknown.sort();
    if !unknown.is_empty() {
        let names: Vec<&str> = unknown.iter().map(|s| s.as_str()).collect();
        if let Parse::Exit { stderr, code, .. } =
            argparse::usage_error(&format!("unknown themes: {}", names.join(", ")))
        {
            console.err_text(&stderr);
            return code;
        }
    }
    let dirty = match host.git(&with_repo(
        host,
        ["status", "--porcelain"].map(String::from).to_vec(),
    )) {
        Ok(run) => !run.stdout.trim().is_empty(),
        Err(error) => {
            console.eprintln(&format!("cannot run git: {error}"));
            return 1;
        }
    };
    if dirty {
        console.println(
            "warning: uncommitted changes are NOT in the source archive (git archive uses HEAD)",
        );
    }

    let base = args
        .out
        .as_deref()
        .map_or_else(|| host.repo().join("release"), PathBuf::from);
    let out_dir = base.join(&version);
    if let Err(error) = std::fs::create_dir_all(&out_dir) {
        console.eprintln(&format!("cannot create {}: {error}", py_path(&out_dir)));
        return 1;
    }
    // `for old in out_dir.glob("*"): old.unlink()`
    match std::fs::read_dir(&out_dir) {
        Ok(entries) => {
            for entry in entries.flatten() {
                if let Err(error) = std::fs::remove_file(entry.path()) {
                    console.eprintln(&format!(
                        "cannot remove {}: {error}",
                        py_path(&entry.path())
                    ));
                    return 1;
                }
            }
        }
        Err(error) => {
            console.eprintln(&format!("cannot read {}: {error}", py_path(&out_dir)));
            return 1;
        }
    }
    match source_archive(host, &version, &out_dir) {
        Ok(target) => console.println(&format!(
            "source archive: {}",
            target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        )),
        Err(message) => {
            console.eprintln(&message);
            return 1;
        }
    }

    let mut failures: Vec<String> = Vec::new();
    if !args.no_prebuilt {
        let jobs: Vec<(String, String)> = themes
            .iter()
            .flat_map(|t| resolutions.iter().map(move |r| (t.clone(), r.clone())))
            .collect();
        console.println(&format!(
            "building {} ready-made packages with {jobs_count} workers...",
            jobs.len()
        ));
        if let Some(problem) = pool_problem(jobs_count) {
            console.eprintln(&format!("ValueError: {problem}"));
            return 1;
        }
        let workers = usize::try_from(jobs_count).unwrap_or(1);
        let total = jobs.len();
        run_pool(
            host,
            console,
            &jobs,
            workers,
            &version,
            &out_dir,
            |done, index, outcome| {
                let (theme, res) = &jobs[index];
                match outcome {
                    Ok((name, size)) => console.println(&format!(
                        "  [{done}/{total}] {name}  {:.1} MB",
                        size as f64 / 1_000_000.0
                    )),
                    Err(message) => {
                        failures.push(format!("{theme} {res}: {message}"));
                        console.println(&format!(
                            "  [{done}/{total}] FAILED {theme} {res}: {message}"
                        ));
                    }
                }
            },
        );
    }

    match summarize(console, &out_dir) {
        Ok(()) => {}
        Err(message) => {
            console.eprintln(&message);
            return 1;
        }
    }
    if !failures.is_empty() {
        console.eprintln(&format!("FAILED:\n  {}", failures.join("\n  ")));
        return 1;
    }
    0
}

/// `SHA256SUMS.txt` and the closing line.
fn summarize(console: &Console, out_dir: &Path) -> Result<(), String> {
    let mut zips: Vec<String> = Vec::new();
    let entries =
        std::fs::read_dir(out_dir).map_err(|e| format!("cannot read {}: {e}", py_path(out_dir)))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if Path::new(&name).extension().is_some_and(|e| e == "zip") {
            zips.push(name);
        }
    }
    zips.sort_by_key(|name| sort_key(name));
    let mut sums = Vec::with_capacity(zips.len());
    for name in &zips {
        let bytes =
            std::fs::read(out_dir.join(name)).map_err(|e| format!("cannot read {name}: {e}"))?;
        sums.push(format!("{:x}  {name}", Sha256::digest(&bytes)));
    }
    let text = format!("{}\n", sums.join("\n"));
    std::fs::write(out_dir.join("SHA256SUMS.txt"), text)
        .map_err(|e| format!("cannot write SHA256SUMS.txt: {e}"))?;
    let mut total: u64 = 0;
    let entries =
        std::fs::read_dir(out_dir).map_err(|e| format!("cannot read {}: {e}", py_path(out_dir)))?;
    for entry in entries.flatten() {
        total += entry.metadata().map_or(0, |m| m.len());
    }
    console.println(&format!(
        "{} archives + SHA256SUMS.txt in {} ({:.0} MB)",
        sums.len(),
        py_path(out_dir),
        total as f64 / 1_000_000.0
    ));
    Ok(())
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;
