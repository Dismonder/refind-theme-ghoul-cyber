//! Platform-independent part of the Ghoul Cyber boot manager: theme parser, menu
//! model, layout, screen/mode choice, boot decisions and software compositor.
//! No UEFI dependency; tested on the host.
#![no_std]

extern crate alloc;

pub mod boot;
pub mod conf;
pub mod gfx;
pub mod layout;
pub mod menu;
pub mod screen;
