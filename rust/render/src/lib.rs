//! The image rendering half of `build_and_deploy_theme.py`, on top of `pilkit`.
//!
//! `build_theme` mirrors the Python function of the same name: it writes the theme (backgrounds,
//! icons, `theme.conf`, `install-state.json`) into `output_dir`. The option/theme.conf logic is the
//! `builder-core` port, called through its JSON adapters (tuples are `{"$tuple": [...]}`).
#![forbid(unsafe_code)]
// The ports keep the original's long argument lists and loop shapes so they read side by side.
#![allow(clippy::too_many_arguments)]

pub mod assets;
pub mod background;
pub mod build;
pub mod error;
pub mod fonts;
pub mod icons;
pub mod numbers;
pub mod options;
pub mod preview;
pub mod pyjson;
pub mod pyrandom;
pub mod types;
pub mod util;

pub use build::{build_theme, build_theme_with_progress, list_skins, load_skin, validate_theme};
pub use error::ThemeError;
pub use preview::render_preview;
pub use types::{HardwareInfo, Resolution, Skin, ThemeBuild};
