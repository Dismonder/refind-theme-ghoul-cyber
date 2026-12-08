//! `pilkit`: a bit-exact Rust port of the Pillow 12.1.1 operations used by
//! `build_and_deploy_theme.py`. Names and semantics mirror Pillow (`Image`, `Draw`,
//! `alpha_composite`, `chops::multiply`, `filter::gaussian_blur`, `enhance::brightness`,
//! `ops::fit`).
#![forbid(unsafe_code)]
// The ports keep Pillow's C loop shapes (index loops, long argument lists, 4-byte chunks) so they can
// be read side by side with `libImaging/*.c`.
#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::chunks_exact_to_as_chunks
)]

pub mod chops;
pub mod codec;
pub mod draw;
pub mod enhance;
pub mod filter;
pub mod font;
pub mod image;
pub mod jpeg;
pub mod ops;
pub mod resize;

pub use image::{Error, Image, Mode, Result, alpha_composite, blend, composite, getink};
pub use resize::Resample;
