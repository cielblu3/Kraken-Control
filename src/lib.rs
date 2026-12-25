//! Halcyon Control, Kraken Control before 4.0: pumps, fans, lights and screens of PC coolers, and the lights of other devices.
//! Uses nothing but Windows itself and the Rust standard library.

pub mod area;
pub mod audio;
pub mod commander;
pub mod cpu;
pub mod curve;
pub mod deepcool;
pub mod device;
pub mod devices;
pub mod diag;
pub mod glow;
pub mod gpu;
pub mod handoff;
pub mod hid;
pub mod install;
pub mod keychron;
pub mod kraken_x2;
pub mod layout;
pub mod lianli;
pub mod light;
pub mod media;
pub mod paint;
pub mod rgb;
pub mod sapphire;
pub mod sensor;
pub mod service;
pub mod settings;
pub mod sim;
pub mod ui;
pub mod usb;
pub mod util;
pub mod video;
pub mod win;
pub mod worker;

#[cfg(test)]
mod tests;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");