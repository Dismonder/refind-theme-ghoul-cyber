//! What the program takes from the machine: the `System`, `Runner` and `Downloader` of `deploy`
//! (real ones in the binary, fakes in tests), this executable, the script directory.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use deploy::linux::LinuxPaths;
use deploy::sys::{CommandOutput, Ctx, Stamp, System};

use super::flow::BuildFn;
use super::paths::{is_dir, resolve};

/// Where the program finds its folder (`themes/`, the stock assets, `boot-config.json`).
pub const HOME_ENV: &str = "GHOUL_CYBER_HOME";

/// The "script directory": `GHOUL_CYBER_HOME` if set, else the nearest ancestor of the executable
/// that contains `themes/`, else the current directory.
pub fn script_dir() -> PathBuf {
    let home = std::env::var_os(HOME_ENV).filter(|home| !home.is_empty());
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().unwrap_or_default();
    pick_script_dir(home.map(PathBuf::from), exe.as_deref(), &cwd)
}

fn pick_script_dir(home: Option<PathBuf>, exe: Option<&Path>, cwd: &Path) -> PathBuf {
    if let Some(home) = home {
        return resolve(&home);
    }
    if let Some(exe) = exe
        && let Some(found) = resolve(exe)
            .ancestors()
            .skip(1)
            .find(|dir| is_dir(&dir.join("themes")))
    {
        return found.to_path_buf();
    }
    resolve(cwd)
}

/// A `System` that forwards everything to another one, except that the text it prints goes to two
/// sinks of its own: the console (with Python's newline translation) or the log of an elevated child.
pub struct Redirect<'a> {
    inner: &'a dyn System,
    out: Box<dyn Fn(&str) + 'a>,
    err: Box<dyn Fn(&str) + 'a>,
}

fn write_text(mut stream: impl Write, text: &str) {
    // Python's text streams write "\n" as "\r\n" on Windows
    let bytes = if cfg!(windows) {
        text.replace('\n', "\r\n").into_bytes()
    } else {
        text.as_bytes().to_vec()
    };
    let _ = stream.write_all(&bytes);
    let _ = stream.flush();
}

impl<'a> Redirect<'a> {
    pub fn new(
        inner: &'a dyn System,
        out: Box<dyn Fn(&str) + 'a>,
        err: Box<dyn Fn(&str) + 'a>,
    ) -> Self {
        Redirect { inner, out, err }
    }

    /// The machine with its output on stdout and stderr.
    pub fn console(inner: &'a dyn System) -> Self {
        Redirect::new(
            inner,
            Box::new(|text| write_text(io::stdout(), text)),
            Box::new(|text| write_text(io::stderr(), text)),
        )
    }
}

impl System for Redirect<'_> {
    fn platform(&self) -> String {
        self.inner.platform()
    }
    fn machine(&self) -> String {
        self.inner.machine()
    }
    fn processor(&self) -> String {
        self.inner.processor()
    }
    fn euid(&self) -> Option<u32> {
        self.inner.euid()
    }
    fn uid_gid(&self) -> (Option<u32>, Option<u32>) {
        self.inner.uid_gid()
    }
    fn env(&self, name: &str) -> Option<String> {
        self.inner.env(name)
    }
    fn which(&self, name: &str) -> Option<String> {
        self.inner.which(name)
    }
    fn is_uefi(&self) -> bool {
        self.inner.is_uefi()
    }
    fn os_release_id(&self) -> String {
        self.inner.os_release_id()
    }
    fn is_dir(&self, path: &Path) -> io::Result<bool> {
        self.inner.is_dir(path)
    }
    fn is_file(&self, path: &Path) -> io::Result<bool> {
        self.inner.is_file(path)
    }
    fn path_exists(&self, path: &Path) -> bool {
        self.inner.path_exists(path)
    }
    fn list_dir(&self, path: &Path) -> io::Result<Vec<String>> {
        self.inner.list_dir(path)
    }
    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.inner.read_file(path)
    }
    fn remove_dir_all(&self, path: &Path) -> io::Result<()> {
        self.inner.remove_dir_all(path)
    }
    fn disk_free(&self, path: &Path) -> io::Result<u64> {
        self.inner.disk_free(path)
    }
    fn is_mount(&self, path: &Path) -> bool {
        self.inner.is_mount(path)
    }
    fn mount_root(&self, path: &Path) -> PathBuf {
        self.inner.mount_root(path)
    }
    fn make_temp_file(&self, prefix: &str, suffix: &str) -> io::Result<PathBuf> {
        self.inner.make_temp_file(prefix, suffix)
    }
    fn now(&self) -> Stamp {
        self.inner.now()
    }
    fn subprocess(&self, argv: &[String], capture: bool) -> io::Result<CommandOutput> {
        self.inner.subprocess(argv, capture)
    }
    fn input(&self, prompt: &str) -> io::Result<String> {
        self.inner.input(prompt)
    }
    fn out(&self, text: &str) {
        (self.out)(text);
    }
    fn err(&self, text: &str) {
        (self.err)(text);
    }
    fn windows_is_admin(&self) -> bool {
        self.inner.windows_is_admin()
    }
    fn windows_firmware_is_uefi(&self) -> Option<bool> {
        self.inner.windows_firmware_is_uefi()
    }
    fn registry_secure_boot(&self) -> Option<bool> {
        self.inner.registry_secure_boot()
    }
    fn native_machine(&self) -> Option<u16> {
        self.inner.native_machine()
    }
    fn volume_device(&self, drive: &str) -> Option<String> {
        self.inner.volume_device(drive)
    }
    fn windows_screen_metrics(&self) -> Option<(i64, i64)> {
        self.inner.windows_screen_metrics()
    }
    fn drive_letter_in_use(&self, letter: char) -> bool {
        self.inner.drive_letter_in_use(letter)
    }
    fn esp_root(&self, letter: &str) -> PathBuf {
        self.inner.esp_root(letter)
    }
    fn windows_ui_polish(&self) -> bool {
        self.inner.windows_ui_polish()
    }
}

/// Everything one run needs from outside: the machine behind its traits, this executable (re-run
/// with the hidden options where the original re-ran `sys.executable script.py`), the script
/// directory, the places the Linux flow looks in and the image build.
pub struct Machine<'a> {
    pub ctx: Ctx<'a>,
    pub self_exe: PathBuf,
    pub script_dir: PathBuf,
    pub paths: LinuxPaths,
    pub build: &'a BuildFn<'a>,
    /// The image of the native boot manager, when this build of the program has one.
    pub efi: Option<&'static [u8]>,
}

#[cfg(test)]
mod tests {
    use super::pick_script_dir;
    use crate::units::builder::paths::resolve;

    #[test]
    fn script_directory_rule() {
        let root = tempfile::tempdir().unwrap();
        let base = resolve(root.path());
        std::fs::create_dir_all(base.join("themes")).unwrap();
        std::fs::create_dir_all(base.join("rust/app/target/release")).unwrap();
        let exe = base.join("rust/app/target/release/app.exe");
        std::fs::write(&exe, b"").unwrap();
        let other = tempfile::tempdir().unwrap();
        let cwd = resolve(other.path());
        // 1. the variable wins
        let home = Some(other.path().to_path_buf());
        assert_eq!(pick_script_dir(home, Some(&exe), &base), cwd);
        // 2. else the nearest ancestor of the executable holding themes/
        assert_eq!(pick_script_dir(None, Some(&exe), &cwd), base);
        // 3. else the current directory
        std::fs::create_dir_all(cwd.join("bin")).unwrap();
        let lone = cwd.join("bin/app.exe");
        std::fs::write(&lone, b"").unwrap();
        assert_eq!(pick_script_dir(None, Some(&lone), &cwd), cwd);
        assert_eq!(pick_script_dir(None, None, &cwd), cwd);
    }
}
