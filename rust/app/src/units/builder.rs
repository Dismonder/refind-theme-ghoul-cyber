//! Glue from the entry point to the whole program: `build_and_deploy_theme.py`'s `main`
//! (`:7242`) in Rust. `argparse` answers `--help` and usage errors, `flow` runs every mode (list,
//! check, build, Linux deploy, Windows install and removal, the elevated children).
//!
//! The Pillow bootstrap (`_ensure_graphics_dependencies`' install and re-run) and the Python
//! version check have no counterpart: there is no Python and no Pillow here. `--help` is laid out
//! for 80 columns whatever the terminal width.

mod argparse;
mod flow;
mod font_text;
mod help_text;
mod machine;
mod native_image;
mod non_printable;
mod paths;
mod pyjson;
mod pyrepr;
mod verify;

use std::ffi::OsString;
use std::process::ExitCode;

use deploy::linux::LinuxPaths;
use deploy::sys::{Ctx, CurlDownloader, RealRunner, RealSystem, SystemExt};

use self::argparse::Parse;
use self::machine::{Machine, Redirect, script_dir};

/// Room for a configuration nested 2997 levels deep: building and dropping such a value recurses
/// once per level, which overflows the 1 MB main-thread stack of a Windows debug build.
const RUN_STACK: usize = 64 << 20;

pub fn run() -> ExitCode {
    match std::thread::Builder::new()
        .stack_size(RUN_STACK)
        .spawn(run_here)
    {
        Ok(handle) => handle.join().unwrap_or(ExitCode::from(101)),
        Err(_) => run_here(),
    }
}

fn run_here() -> ExitCode {
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    let real = RealSystem;
    let console = Redirect::console(&real);
    let words = match utf8_words(&argv) {
        Ok(words) => words,
        Err(message) => {
            console.eprintln(&message);
            return ExitCode::from(2);
        }
    };
    let runner = RealRunner;
    let http = CurlDownloader;
    let machine = Machine {
        ctx: Ctx {
            sys: &console,
            runner: &runner,
            http: &http,
        },
        self_exe: std::env::current_exe().unwrap_or_default(),
        script_dir: script_dir(),
        paths: LinuxPaths::system(),
        build: &flow::render_build,
        efi: native_image::BOOTMGR_EFI,
    };
    let code = main_with(&machine, &words);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// The words as text. The argument parser works on `String`s, so a word that is not valid UTF-8 (a
/// path with other bytes, an unpaired surrogate on Windows) is refused instead of being rewritten to
/// U+FFFD, which would quietly name another file or folder.
fn utf8_words(argv: &[OsString]) -> Result<Vec<String>, String> {
    argv.iter()
        .enumerate()
        .map(|(index, word)| {
            word.to_str().map(str::to_string).ok_or_else(|| {
                format!(
                    "ghoul-cyber: argument {} is not valid UTF-8: {}",
                    index + 1,
                    word.to_string_lossy()
                )
            })
        })
        .collect()
}

/// `main(argv)` on a machine: the exit code, everything printed through the machine's `System`.
fn main_with(machine: &Machine, words: &[String]) -> i32 {
    match argparse::parse(words) {
        Parse::Run(parsed) => flow::run(machine, &parsed, words),
        Parse::Exit {
            stdout,
            stderr,
            code,
        } => {
            machine.ctx.sys.out(&stdout);
            machine.ctx.sys.err(&stderr);
            code
        }
    }
}

#[cfg(test)]
mod tests;
