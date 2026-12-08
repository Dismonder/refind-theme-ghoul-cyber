use std::process::ExitCode;

use make_release::real::{RealHost, repo_dir};
use make_release::release::{Console, run};

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let host = RealHost { repo: repo_dir() };
    let code = run(&host, &Console::stdio(), &argv);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
