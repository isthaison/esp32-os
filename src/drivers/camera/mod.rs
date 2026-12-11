//! Camera sensors and MIPI-CSI receivers.

pub mod sc2336;

#[cfg(feature = "drv-camera-p4")]
pub mod csi;

pub use sc2336::*;
