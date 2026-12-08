//! Rust port of the deployment half of `build_and_deploy_theme.py`: hardware, screen and input
//! detection, boot entries and roles, finding rEFInd, the Linux and Windows installers and the
//! elevated re-runs. Every command, probe, download and privilege check goes through the traits of
//! [`sys`], so tests run on fakes and temporary directories only.
//!
//! Pure parsing stays in `builder-core` (see [`adapt`]); the executable re-invokes itself with the
//! hidden arguments `--_apply-plan`, `--_windows-install`, `--_windows-remove` and `--_log`, taking
//! its own path as a parameter (`self_exe`).

#![deny(unsafe_code)]

pub mod adapt;
pub mod codepage;
mod cp_tables;
pub mod detect;
pub mod files;
pub mod linux;
pub mod native;
pub mod plan;
pub mod refind;
pub mod sys;
pub mod util;
/// The only unsafe code: four read-only Win32 queries (see its header).
#[cfg(windows)]
#[allow(unsafe_code)]
mod win;
pub mod windows;

#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
