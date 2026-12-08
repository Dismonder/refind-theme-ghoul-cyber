//! `cargo xtask proof`: builds the EFI apps, assembles GPT test disks and proves the boot manager
//! in headless QEMU/OVMF (never touches a real disk, a real ESP or the host firmware variables).
//! Evidence: the serial log, screendumps and the exit of the QEMU process.
//!
//! `cargo xtask proof [scenario-name ...]` runs all scenarios (or only the named ones), several
//! QEMU processes at a time (`XTASK_JOBS`, default 4). Every QEMU is killed when its scenario ends
//! or times out.

mod builder;
mod disk;
mod scenarios;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use scenarios::{Fw, Run, Scenario, Step};

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

const QEMU: &str = "C:/Program Files/qemu/qemu-system-x86_64.exe";
const FW_CODE: &str = "C:/Program Files/qemu/share/edk2-x86_64-code.fd";
const FW_SECURE: &str = "C:/Program Files/qemu/share/edk2-x86_64-secure-code.fd";
const FW_VARS: &str = "C:/Program Files/qemu/share/edk2-i386-vars.fd";
const TARGET: &str = "x86_64-unknown-uefi";
/// Hard limit for one run, boot included (4K PNG decoding is slow under TCG).
const RUN_LIMIT: Duration = Duration::from_secs(420);

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn out_dir() -> PathBuf {
    root().join("target")
}

fn artifact_dir() -> PathBuf {
    let base =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root().join("target"), PathBuf::from);
    base.join(TARGET).join("release")
}

pub fn artifact(name: &str) -> PathBuf {
    artifact_dir().join(name)
}

pub fn dist_theme() -> PathBuf {
    root().join("../../dist/ghoul-cyber")
}

fn cargo_build(features: &[&str]) -> Res<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let st = Command::new(cargo)
        .current_dir(root())
        .args([
            "build",
            "--release",
            "-p",
            "bootmgr-efi",
            "-p",
            "dummy-loader",
            "--target",
            TARGET,
        ])
        .args(features)
        .status()?;
    if !st.success() {
        return Err("cargo build for the UEFI target failed".into());
    }
    Ok(())
}

fn build() -> Res<()> {
    // The self-test image (fails an allocation on purpose) is built first, so the build that
    // leaves its output in place last is the real one.
    fs::create_dir_all(out_dir())?;
    cargo_build(&["--features", "panic-selftest"])?;
    fs::copy(artifact("bootmgr-efi.efi"), out_dir().join("PANICTEST.EFI"))?;
    cargo_build(&[])?;
    fs::copy(artifact("bootmgr-efi.efi"), out_dir().join("BOOTX64.EFI"))?;
    // the image the Rust builder embeds (rust/app/build.rs looks for exactly this file)
    fs::copy(artifact("bootmgr-efi.efi"), out_dir().join("ghoulx64.efi"))?;
    Ok(())
}

/// Kills QEMU on every exit path, including panics.
struct Qemu(Child);

impl Drop for Qemu {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Qmp {
    w: TcpStream,
    r: BufReader<TcpStream>,
}

impl Qmp {
    fn connect(port: u16, until: Instant) -> Res<Qmp> {
        loop {
            if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
                s.set_read_timeout(Some(Duration::from_secs(60)))?;
                let mut q = Qmp {
                    w: s.try_clone()?,
                    r: BufReader::new(s),
                };
                let mut greeting = String::new();
                q.r.read_line(&mut greeting)?;
                q.cmd(r#"{"execute":"qmp_capabilities"}"#)?;
                return Ok(q);
            }
            if Instant::now() > until {
                return Err("QMP port never opened".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn cmd(&mut self, json: &str) -> Res<String> {
        writeln!(self.w, "{json}")?;
        loop {
            let mut line = String::new();
            if self.r.read_line(&mut line)? == 0 {
                return Err("QMP closed".into());
            }
            if line.contains("\"return\"") {
                return Ok(line);
            }
            if line.contains("\"error\"") {
                return Err(format!("QMP error for {json}: {line}").into());
            }
        }
    }

    fn key(&mut self, qcode: &str) -> Res<()> {
        self.cmd(&format!(r#"{{"execute":"send-key","arguments":{{"keys":[{{"type":"qcode","data":"{qcode}"}}]}}}}"#))?;
        Ok(())
    }

    fn shot(&mut self, file: &str) -> Res<()> {
        self.cmd(&format!(
            r#"{{"execute":"screendump","arguments":{{"filename":"{file}","format":"png"}}}}"#
        ))?;
        Ok(())
    }
}

fn free_port() -> Res<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn serial_text(path: &Path) -> String {
    fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

fn count_ci(text: &str, needle: &str) -> usize {
    text.to_ascii_lowercase()
        .matches(&needle.to_ascii_lowercase())
        .count()
}

fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// One running QEMU with its serial log, QMP connection and the clock of this run.
struct Vm {
    name: String,
    serial: PathBuf,
    qmp: Qmp,
    qemu: Qemu,
    started: Instant,
    until: Instant,
}

impl Vm {
    fn text(&self) -> String {
        serial_text(&self.serial)
    }

    fn count(&self, needle: &str) -> usize {
        count_ci(&self.text(), needle)
    }

    /// Waits until the serial log holds `needle` `count` times.
    fn wait_for(&mut self, needle: &str, count: usize) -> Res<String> {
        loop {
            let t = self.text();
            if count_ci(&t, needle) >= count {
                return Ok(t);
            }
            if let Some(st) = self.qemu.0.try_wait()? {
                return Err(format!(
                    "QEMU exited early ({st}) while waiting for {needle:?} x{count}; serial:\n{t}"
                )
                .into());
            }
            if Instant::now() > self.until {
                return Err(format!(
                    "timeout waiting for {needle:?} x{count}; serial so far:\n{t}"
                )
                .into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Waits until the serial log has not grown for `quiet`.
    fn settle(&mut self, quiet: Duration) -> Res<()> {
        let mut len = self.text().len();
        let mut since = Instant::now();
        while since.elapsed() < quiet {
            std::thread::sleep(Duration::from_millis(100));
            let now = self.text().len();
            if now != len {
                len = now;
                since = Instant::now();
            }
            if Instant::now() > self.until {
                return Err("timeout while waiting for the log to settle".into());
            }
        }
        Ok(())
    }

    fn step(&mut self, s: &Step) -> Res<()> {
        match s {
            Step::Key(k) => {
                let n = self.count("drawn selection");
                self.qmp.key(k)?;
                self.wait_for("drawn selection", n + 1)?;
            }
            Step::KeyNow(k) => self.qmp.key(k)?,
            Step::Shot(name) | Step::ShotNow(name) => {
                if matches!(s, Step::Shot(_)) {
                    self.settle(Duration::from_millis(1500))?;
                }
                let file = slash(&out_dir().join(format!("{name}.png")));
                self.qmp.shot(&file)?;
                println!("[{}] screendump: {file}", self.name);
            }
            Step::Expect(n) => {
                self.wait_for(n, 1)?;
            }
            Step::ExpectN(n, c) => {
                self.wait_for(n, *c)?;
            }
            Step::Absent(n, secs) => {
                std::thread::sleep(Duration::from_secs(*secs));
                if let Some(l) = self
                    .text()
                    .lines()
                    .find(|l| l.to_ascii_lowercase().contains(&n.to_ascii_lowercase()))
                {
                    return Err(format!("unexpected serial line {l:?}").into());
                }
            }
            Step::Order(a, b) => {
                let text = self.wait_for(b, 1)?;
                let text = text.to_ascii_lowercase();
                let (pa, pb) = (
                    text.find(&a.to_ascii_lowercase()),
                    text.find(&b.to_ascii_lowercase()),
                );
                if !matches!((pa, pb), (Some(x), Some(y)) if x < y) {
                    return Err(format!("expected {a:?} before {b:?} in the log").into());
                }
            }
            Step::Settle => self.settle(Duration::from_millis(2500))?,
            Step::Exit => {
                let limit = Instant::now() + Duration::from_secs(90);
                loop {
                    if self.qemu.0.try_wait()?.is_some() {
                        println!(
                            "[{}] QEMU exited by itself after {:.1} s",
                            self.name,
                            self.started.elapsed().as_secs_f32()
                        );
                        break;
                    }
                    if Instant::now() > limit {
                        return Err("QEMU did not exit".into());
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
        Ok(())
    }
}

/// One QEMU boot: assemble the disk, start QEMU, drive it with the steps, check the log.
fn run_once(sc: &Scenario, idx: usize, run: &Run, vars: &Path) -> Res<()> {
    let name = sc.run_name(idx);
    let started = Instant::now();
    let t = out_dir();
    let img = t.join(format!("disk-{name}.img"));
    scenarios::build_disk(run, &img)?;
    let serial = t.join(format!("serial-{name}.log"));
    let _ = fs::remove_file(&serial);
    let port = free_port()?;

    let (code, machine) = match sc.fw {
        Fw::Normal => (FW_CODE, "q35"),
        Fw::Secure => (FW_SECURE, "q35,smm=on"),
    };
    let mut cmd = Command::new(QEMU);
    cmd.args(["-machine", machine, "-m", "1024", "-display", "none"]);
    if sc.no_gop {
        // No video device at all: the firmware has no Graphics Output Protocol.
        cmd.args(["-vga", "none"]);
    } else {
        cmd.args([
            "-vga",
            "none",
            "-device",
            &format!("VGA,vgamem_mb={}", sc.vga_mb),
        ]);
    }
    if sc.no_reboot {
        cmd.arg("-no-reboot");
    }
    if matches!(sc.fw, Fw::Secure) {
        cmd.args(["-global", "driver=cfi.pflash01,property=secure,value=on"]);
    }
    let child = cmd
        .args([
            "-drive",
            &format!("if=pflash,format=raw,readonly=on,file={code}"),
        ])
        .args([
            "-drive",
            &format!("if=pflash,format=raw,file={}", slash(vars)),
        ])
        .args(["-drive", &format!("format=raw,file={}", slash(&img))])
        .args(["-serial", &format!("file:{}", slash(&serial))])
        .args(["-qmp", &format!("tcp:127.0.0.1:{port},server=on,wait=off")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let until = started + RUN_LIMIT;
    let qemu = Qemu(child);
    let qmp = Qmp::connect(port, until)?;
    let mut vm = Vm {
        name: name.clone(),
        serial: serial.clone(),
        qmp,
        qemu,
        started,
        until,
    };

    // Host-side timeline: when each serial line really appeared (the phase table needs wall time).
    let tl = t.join(format!("timeline-{name}.txt"));
    let stop = Arc::new(AtomicBool::new(false));
    let (sp, stop2) = (serial.clone(), stop.clone());
    let timeline = std::thread::spawn(move || {
        let (mut seen, mut out) = (0usize, String::new());
        while !stop2.load(Ordering::Relaxed) {
            let text = serial_text(&sp);
            let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("bootmgr")).collect();
            for l in lines.iter().skip(seen) {
                out.push_str(&format!("{:8.2} {l}\n", started.elapsed().as_secs_f32()));
            }
            seen = lines.len();
            let _ = fs::write(&tl, &out);
            std::thread::sleep(Duration::from_millis(20));
        }
    });

    let result = (|| -> Res<()> {
        if let Some(until_line) = run.spam_key_until {
            // A key "held" while the manager starts: tap one repeatedly until the log line shows.
            while vm.count(until_line) == 0 {
                vm.qmp.key("spc")?;
                if let Some(st) = vm.qemu.0.try_wait()? {
                    return Err(format!("QEMU exited early ({st})").into());
                }
                if Instant::now() > vm.until {
                    return Err("timeout while holding a key".into());
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        vm.wait_for("] image ", 1)?;
        println!(
            "[{name}] app started after {:.1} s (firmware boot)",
            started.elapsed().as_secs_f32()
        );
        if run.steps.iter().any(|s| matches!(s, Step::Key(_))) {
            vm.wait_for("MENU READY", 1)?;
            println!(
                "[{name}] menu drawn after {:.1} s",
                started.elapsed().as_secs_f32()
            );
        }
        for s in &run.steps {
            vm.step(s)?;
        }
        // Final consistency checks on the whole log.
        vm.settle(Duration::from_millis(1500))?;
        let log = vm.text();
        let loads = log.matches("CHAINLOAD OK").count();
        if loads != run.loads {
            return Err(format!("{loads} loader(s) ran, expected {}:\n{log}", run.loads).into());
        }
        let starts = log.matches("BOOTMGR START").count();
        if starts != run.starts {
            return Err(format!(
                "{starts} boot manager start(s), expected {}:\n{log}",
                run.starts
            )
            .into());
        }
        if let Some(l) = log
            .lines()
            .find(|l| l.contains("fatal:") || (l.contains("panicked") && !run.panic_test))
        {
            return Err(format!("boot manager died: {l}").into());
        }
        Ok(())
    })();
    stop.store(true, Ordering::Relaxed);
    let _ = timeline.join();
    result?;
    println!("[{name}] PASS in {:.1} s", started.elapsed().as_secs_f32());
    drop(vm);
    let _ = fs::remove_file(&img);
    Ok(())
}

fn run_scenario(sc: &Scenario) -> Res<()> {
    let vars = out_dir().join(format!("vars-{}.fd", sc.name));
    fs::copy(FW_VARS, &vars)?;
    for (i, run) in sc.runs.iter().enumerate() {
        run_once(sc, i, run, &vars)?;
    }
    Ok(())
}

/// The per-phase timing table of the first boot of a scenario (host wall time and app time).
fn timing_report(name: &str) {
    let tl = fs::read_to_string(out_dir().join(format!("timeline-{name}.txt"))).unwrap_or_default();
    let ms = |l: &str| -> u64 {
        l.rsplit(": ")
            .next()
            .and_then(|s| s.trim().split(' ').next())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    };
    let lines = |needle: &str| -> Vec<&str> {
        tl.lines()
            .filter(|l| l.contains("TIMING") && l.contains(needle))
            .collect()
    };
    let sum = |needle: &str| -> u64 { lines(needle).into_iter().map(ms).sum() };
    let first = |needle: &str| -> u64 { lines(needle).first().map_or(0, |l| ms(l)) };
    let ready = tl
        .lines()
        .find(|l| l.contains("MENU READY"))
        .and_then(|l| l.split('[').nth(1))
        .and_then(|s| s.split(']').next())
        .unwrap_or("?")
        .trim()
        .to_string();
    let present = lines("present");
    let redraw = present.get(1).map_or(String::new(), |l| {
        l.split("TIMING ").nth(1).unwrap_or("").to_string()
    });
    println!(
        "[{name}] TIMING (ms): file reads {} | PNG decode {} | shrink {} | compose background {} | first draw: compose {} + present {} | app start to MENU READY {ready} s | a later redraw: {redraw}",
        sum(" read "),
        sum(" decode "),
        sum(" shrink "),
        sum("compose background"),
        first("compose:"),
        present.first().map_or(0, |l| ms(l)),
    );
}

fn main() -> Res<()> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| "proof".into());
    match cmd.as_str() {
        "build" => build(),
        "proof" => {
            let t0 = Instant::now();
            let only: Vec<String> = args.collect();
            build()?;
            let all = scenarios::all();
            let todo: Vec<&Scenario> = all
                .iter()
                .filter(|s| only.is_empty() || only.iter().any(|o| o == s.name))
                .collect();
            let jobs: usize = std::env::var("XTASK_JOBS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(4)
                .max(1);
            let next = AtomicUsize::new(0);
            let failed: Mutex<Vec<String>> = Mutex::new(Vec::new());
            std::thread::scope(|scope| {
                for _ in 0..jobs.min(todo.len()) {
                    scope.spawn(|| {
                        loop {
                            let i = next.fetch_add(1, Ordering::SeqCst);
                            let Some(sc) = todo.get(i) else { break };
                            if let Err(e) = run_scenario(sc) {
                                eprintln!("[{}] FAIL: {e}", sc.name);
                                failed.lock().unwrap().push(sc.name.to_string());
                            }
                        }
                    });
                }
            });
            for sc in &todo {
                if sc.timing {
                    timing_report(&sc.run_name(0));
                }
            }
            let failed = failed.into_inner().unwrap();
            println!(
                "QEMU proof finished in {:.0} s: {} scenario(s), {} failed",
                t0.elapsed().as_secs_f32(),
                todo.len(),
                failed.len()
            );
            if failed.is_empty() {
                println!("QEMU proof: all scenarios passed");
                Ok(())
            } else {
                Err(format!("QEMU proof failed: {}", failed.join(", ")).into())
            }
        }
        other => Err(format!("unknown command {other:?} (use: proof [names] | build)").into()),
    }
}
