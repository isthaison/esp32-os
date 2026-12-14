//! Audio capability provider (`beep:<freq>:<ms>`, `beep:vol:<pct>`, `{volume}`).

use core::fmt::Write;

use super::AppProvider;
use super::super::canvas::FmtBuf;

pub struct AudioProvider;

impl AppProvider for AudioProvider {
    fn namespace(&self) -> &'static str {
        "beep"
    }

    fn resolve_var(&self, tag: &str, out: &mut FmtBuf<96>) -> bool {
        if tag != "volume" {
            return false;
        }
        #[cfg(feature = "drv-audio-es8311")]
        {
            let vol = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(0);
            let _ = write!(out, "{}%", vol);
        }
        #[cfg(not(feature = "drv-audio-es8311"))]
        {
            let _ = out.write_str("N/A");
        }
        true
    }

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
        if let Some(vol_str) = cmd.strip_prefix("vol:") {
            #[cfg(feature = "drv-audio-es8311")]
            if let Ok(v) = vol_str.parse::<u8>() {
                let _ = crate::drivers::audio::set_volume(v.min(100));
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            let _ = vol_str;
            return None;
        }
        #[cfg(feature = "drv-audio-es8311")]
        {
            let mut p = cmd.split(':');
            let freq = p.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(880);
            let ms = p.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(180);
            let _ = crate::drivers::audio::play_tone(freq, ms);
        }
        #[cfg(not(feature = "drv-audio-es8311"))]
        let _ = cmd;
        None
    }
}
