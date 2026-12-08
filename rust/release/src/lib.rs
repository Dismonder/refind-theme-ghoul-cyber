//! `tools/make_release.py` in Rust: `make_release` builds every release asset of Ghoul Cyber
//! (the source archive, one ready-made zip per theme and resolution, `SHA256SUMS.txt`).
//! Packages are built by the Rust builder (`render`), in this process.

#![forbid(unsafe_code)]

pub mod argparse;
pub mod real;
pub mod release;

// Python's `repr()` of a string, shared with the builder's argparse port.
#[path = "../../app/src/units/builder/non_printable.rs"]
mod non_printable;
#[path = "../../app/src/units/builder/pyrepr.rs"]
mod pyrepr;
