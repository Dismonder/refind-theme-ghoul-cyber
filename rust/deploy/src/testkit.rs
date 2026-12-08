//! Fakes for the tests. Nothing here starts a process, elevates, downloads, or looks at a real ESP:
//! `Fake::subprocess` panics unless a test installed a handler, and the filesystem is only ever a
//! temporary directory (or a virtual overlay).

use crate::sys::{CommandOutput, Downloader, Runner, Stamp, System};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

pub type PathPredicate = Box<dyn Fn(&Path) -> bool>;
pub type PathMapper = Box<dyn Fn(&Path) -> PathBuf>;
pub type HttpAnswer = Box<dyn Fn(&str) -> io::Result<Vec<u8>>>;
pub type CommandAnswer = Box<dyn Fn(&[String]) -> io::Result<CommandOutput>>;
pub type SubHandler = Box<dyn FnMut(&[String], bool) -> io::Result<CommandOutput>>;

pub struct Fake {
    pub platform: RefCell<String>,
    pub euid: Cell<Option<u32>>,
    pub env: RefCell<HashMap<String, String>>,
    pub on_path: RefCell<HashSet<String>>,
    pub uefi: Cell<bool>,
    pub os_id: RefCell<String>,
    /// virtual files returned by `read_file` before the real filesystem is asked
    pub files: RefCell<HashMap<PathBuf, Vec<u8>>>,
    /// read errors for virtual paths (`/proc/...` that cannot be read)
    pub unreadable: RefCell<HashSet<PathBuf>>,
    /// `is_file` answers `true` where this says so (for `/usr/share/...` and friends)
    pub file_hook: RefCell<Option<PathPredicate>>,
    /// a root-only directory: everything strictly inside fails with PermissionDenied
    pub denied: RefCell<Vec<PathBuf>>,
    pub mounts: RefCell<HashSet<PathBuf>>,
    pub mount_root_hook: RefCell<Option<PathMapper>>,
    pub out: RefCell<String>,
    pub err: RefCell<String>,
    pub sub: RefCell<Option<SubHandler>>,
    pub sub_calls: RefCell<Vec<Vec<String>>>,
    pub inputs: RefCell<VecDeque<io::Result<String>>>,
    pub free: Cell<u64>,
    pub keep_dirs: Cell<bool>,
    pub temp_file: RefCell<Option<PathBuf>>,
    pub admin: Cell<bool>,
    pub fw_uefi: Cell<Option<bool>>,
    pub reg_sb: Cell<Option<bool>>,
    pub reg_calls: Cell<u32>,
    pub native: Cell<Option<u16>>,
    pub volume: RefCell<Option<String>>,
    pub metrics: Cell<Option<(i64, i64)>>,
    pub used_letters: RefCell<HashSet<char>>,
    pub esp_roots: RefCell<HashMap<String, PathBuf>>,
    pub machine: RefCell<String>,
    pub processor: RefCell<String>,
    pub ui_polish: Cell<bool>,
    pub scratch: RefCell<Vec<crate::util::TempDir>>,
}

impl Fake {
    pub fn new(platform: &str) -> Self {
        Self {
            platform: RefCell::new(platform.into()),
            euid: Cell::new(if platform == "Windows" {
                None
            } else {
                Some(1000)
            }),
            env: RefCell::new(HashMap::new()),
            on_path: RefCell::new(HashSet::new()),
            uefi: Cell::new(true),
            os_id: RefCell::new(String::new()),
            files: RefCell::new(HashMap::new()),
            unreadable: RefCell::new(HashSet::new()),
            file_hook: RefCell::new(None),
            denied: RefCell::new(Vec::new()),
            mounts: RefCell::new(HashSet::new()),
            mount_root_hook: RefCell::new(None),
            out: RefCell::new(String::new()),
            err: RefCell::new(String::new()),
            sub: RefCell::new(None),
            sub_calls: RefCell::new(Vec::new()),
            inputs: RefCell::new(VecDeque::new()),
            free: Cell::new(u64::MAX),
            keep_dirs: Cell::new(false),
            temp_file: RefCell::new(None),
            admin: Cell::new(false),
            fw_uefi: Cell::new(None),
            reg_sb: Cell::new(None),
            reg_calls: Cell::new(0),
            native: Cell::new(None),
            volume: RefCell::new(None),
            metrics: Cell::new(None),
            used_letters: RefCell::new(HashSet::new()),
            esp_roots: RefCell::new(HashMap::new()),
            machine: RefCell::new("AMD64".into()),
            processor: RefCell::new(String::new()),
            ui_polish: Cell::new(false),
            scratch: RefCell::new(Vec::new()),
        }
    }

    pub fn linux() -> Self {
        let fake = Self::new("Linux");
        fake.on_path
            .borrow_mut()
            .extend(["efibootmgr".to_string(), "lsblk".into()]);
        fake
    }

    pub fn windows() -> Self {
        let fake = Self::new("Windows");
        fake.env
            .borrow_mut()
            .insert("SystemRoot".into(), r"Z:\FakeWindows".into());
        fake
    }

    pub fn set_env(&self, key: &str, value: &str) {
        self.env.borrow_mut().insert(key.into(), value.into());
    }

    pub fn deny(&self, root: &Path) {
        self.denied.borrow_mut().push(crate::util::resolve(root));
    }

    pub fn on_subprocess(
        &self,
        handler: impl FnMut(&[String], bool) -> io::Result<CommandOutput> + 'static,
    ) {
        *self.sub.borrow_mut() = Some(Box::new(handler));
    }

    pub fn printed(&self) -> String {
        self.out.borrow().clone()
    }

    fn guard(&self, path: &Path) -> io::Result<()> {
        let resolved = crate::util::resolve(path);
        for root in self.denied.borrow().iter() {
            if resolved.starts_with(root) && resolved != *root {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Permission denied",
                ));
            }
        }
        Ok(())
    }
}

impl System for Fake {
    fn platform(&self) -> String {
        self.platform.borrow().clone()
    }
    fn machine(&self) -> String {
        self.machine.borrow().clone()
    }
    fn processor(&self) -> String {
        self.processor.borrow().clone()
    }
    fn euid(&self) -> Option<u32> {
        self.euid.get()
    }
    fn uid_gid(&self) -> (Option<u32>, Option<u32>) {
        (self.euid.get(), self.euid.get())
    }
    fn env(&self, name: &str) -> Option<String> {
        self.env.borrow().get(name).cloned()
    }
    fn which(&self, name: &str) -> Option<String> {
        self.on_path
            .borrow()
            .contains(name)
            .then(|| format!("/usr/bin/{name}"))
    }
    fn is_uefi(&self) -> bool {
        self.uefi.get()
    }
    fn os_release_id(&self) -> String {
        self.os_id.borrow().clone()
    }
    fn is_dir(&self, path: &Path) -> io::Result<bool> {
        self.guard(path)?;
        std::fs::metadata(path)
            .map(|m| m.is_dir())
            .or_else(|e| match e.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Ok(false),
                _ => Err(e),
            })
    }
    fn is_file(&self, path: &Path) -> io::Result<bool> {
        self.guard(path)?;
        if self
            .file_hook
            .borrow()
            .as_ref()
            .is_some_and(|hook| hook(path))
        {
            return Ok(true);
        }
        std::fs::metadata(path)
            .map(|m| m.is_file())
            .or_else(|e| match e.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Ok(false),
                _ => Err(e),
            })
    }
    fn list_dir(&self, path: &Path) -> io::Result<Vec<String>> {
        self.guard(path)?;
        if machine_state(path) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not in the fake"));
        }
        let mut names = Vec::new();
        for entry in std::fs::read_dir(path)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    }
    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.guard(path)?;
        if self.unreadable.borrow().contains(path) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        }
        if let Some(data) = self.files.borrow().get(path) {
            return Ok(data.clone());
        }
        if machine_state(path) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not in the fake"));
        }
        std::fs::read(path)
    }
    fn remove_dir_all(&self, path: &Path) -> io::Result<()> {
        if self.keep_dirs.get() {
            return Ok(());
        }
        std::fs::remove_dir_all(path)
    }
    fn disk_free(&self, _path: &Path) -> io::Result<u64> {
        Ok(self.free.get())
    }
    fn is_mount(&self, path: &Path) -> bool {
        self.mounts.borrow().contains(path)
    }
    fn mount_root(&self, path: &Path) -> PathBuf {
        match self.mount_root_hook.borrow().as_ref() {
            Some(hook) => hook(path),
            None => crate::refind::default_mount_root(self, path),
        }
    }
    fn make_temp_file(&self, prefix: &str, suffix: &str) -> io::Result<PathBuf> {
        if let Some(fixed) = self.temp_file.borrow().clone() {
            std::fs::write(&fixed, b"")?;
            return Ok(fixed);
        }
        let dir = crate::util::TempDir::new("deploy-test-")?;
        let path = dir.path().join(format!("{prefix}x{suffix}"));
        self.scratch.borrow_mut().push(dir);
        std::fs::write(&path, b"")?;
        Ok(path)
    }
    fn now(&self) -> Stamp {
        (2026, 12, 7, 10, 20, 30)
    }
    fn subprocess(&self, argv: &[String], capture: bool) -> io::Result<CommandOutput> {
        self.sub_calls.borrow_mut().push(argv.to_vec());
        match self.sub.borrow_mut().as_mut() {
            Some(handler) => handler(argv, capture),
            None => panic!("a test must not start a process: {argv:?}"),
        }
    }
    fn input(&self, prompt: &str) -> io::Result<String> {
        self.out.borrow_mut().push_str(prompt);
        self.inputs
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Err(io::ErrorKind::UnexpectedEof.into()))
    }
    fn out(&self, text: &str) {
        self.out.borrow_mut().push_str(text);
    }
    fn err(&self, text: &str) {
        self.err.borrow_mut().push_str(text);
    }
    fn windows_is_admin(&self) -> bool {
        self.admin.get()
    }
    fn windows_firmware_is_uefi(&self) -> Option<bool> {
        self.fw_uefi.get()
    }
    fn registry_secure_boot(&self) -> Option<bool> {
        self.reg_calls.set(self.reg_calls.get() + 1);
        self.reg_sb.get()
    }
    fn native_machine(&self) -> Option<u16> {
        self.native.get()
    }
    fn volume_device(&self, _drive: &str) -> Option<String> {
        self.volume.borrow().clone()
    }
    fn windows_screen_metrics(&self) -> Option<(i64, i64)> {
        self.metrics.get()
    }
    fn drive_letter_in_use(&self, letter: char) -> bool {
        self.used_letters.borrow().contains(&letter)
    }
    fn esp_root(&self, letter: &str) -> PathBuf {
        self.esp_roots
            .borrow()
            .get(letter)
            .cloned()
            .unwrap_or_else(|| PathBuf::from(format!("{letter}:\\")))
    }
    fn windows_ui_polish(&self) -> bool {
        self.ui_polish.get()
    }
}

/// A downloader that answers from a closure and records the URLs.
pub struct FakeHttp {
    pub calls: RefCell<Vec<String>>,
    pub answer: HttpAnswer,
}

impl FakeHttp {
    pub fn new(answer: impl Fn(&str) -> io::Result<Vec<u8>> + 'static) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            answer: Box::new(answer),
        }
    }
    pub fn offline() -> Self {
        Self::new(|_| Err(io::Error::other("offline")))
    }
}

impl Downloader for FakeHttp {
    fn get(&self, url: &str, _timeout: u32, _limit: usize) -> io::Result<Vec<u8>> {
        self.calls.borrow_mut().push(url.to_string());
        (self.answer)(url)
    }
}

pub fn done(code: i32, out: &str, err: &str) -> io::Result<CommandOutput> {
    Ok(CommandOutput::fail(code, out, err))
}

pub fn argv(command: &[&str]) -> Vec<String> {
    command.iter().map(|s| (*s).to_string()).collect()
}

/// A runner that must never be called.
pub fn no_runner() -> impl Fn(&[String]) -> io::Result<CommandOutput> {
    |command: &[String]| -> io::Result<CommandOutput> {
        panic!("must not run a command: {command:?}")
    }
}

/// Records every command and answers with `answer`.
pub struct Recorder {
    pub calls: RefCell<Vec<Vec<String>>>,
    answer: CommandAnswer,
}

impl Recorder {
    pub fn new(answer: impl Fn(&[String]) -> io::Result<CommandOutput> + 'static) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            answer: Box::new(answer),
        }
    }
    pub fn calls(&self) -> Vec<Vec<String>> {
        self.calls.borrow().clone()
    }
}

impl Runner for Recorder {
    fn run(&self, command: &[String]) -> io::Result<CommandOutput> {
        self.calls.borrow_mut().push(command.to_vec());
        (self.answer)(command)
    }
}

/// The host's own `/proc` and `/sys`: a fake never falls through to them, so a test sees the same
/// machine on Windows and on a Linux CI runner.
fn machine_state(path: &Path) -> bool {
    path.starts_with("/proc") || path.starts_with("/sys")
}
