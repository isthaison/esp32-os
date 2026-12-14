//! Audio codecs and microphone arrays (ES8311, ES7210, ...).

#[cfg(feature = "drv-audio-es8311")]
pub mod es8311;
#[cfg(feature = "drv-audio-es8311")]
pub mod tts;

#[cfg(feature = "drv-audio-es7210")]
pub mod es7210;

#[cfg(feature = "drv-audio-es8311")]
pub use es8311::*;
