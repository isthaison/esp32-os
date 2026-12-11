//! Capacitive touch controllers (GT911, CST816, FT5x06, ...).

#[cfg(feature = "drv-touch-goodix")]
pub mod gt911;

#[cfg(feature = "drv-touch-cst816")]
pub mod cst816;

#[cfg(feature = "drv-touch-ft5x06")]
pub mod ft5x06;

#[cfg(feature = "drv-touch-goodix")]
pub use gt911::*;
