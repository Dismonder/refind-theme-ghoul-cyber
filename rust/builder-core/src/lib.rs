//! The ported logic of `build_and_deploy_theme.py` as a plain Rust library.
//!
//! The code lives in `../builder-rs/src/port.rs`, the file `rust-anything` reads and checks (its
//! `refresh`, `build`, `diff` and `gate` rewrite the rest of builder-rs: `Cargo.toml`, `lib.rs`,
//! the PyO3 glue). This crate includes that one file, so the program, `render`, `deploy` and
//! `release` use the very code the recorded cases (`rust-anything diff rust/builder-rs`) verify,
//! and none of them links PyO3.

#[path = "../../builder-rs/src/port.rs"]
pub mod port;
