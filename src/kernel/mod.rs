//! Kernel core: synchronisation, heap, time, tasks and the scheduler.

pub mod app_vm;
pub mod config;
pub mod dmesg;
pub mod events;
pub mod executor;
pub mod heap;
pub mod input;
pub mod pkg;
pub mod service;
pub mod storage;
pub mod sync;
pub mod task;
pub mod time;
pub mod vfs;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const NAME: &str = "esp32-os";
