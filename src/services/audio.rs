//! Audio OS service (`beep:<freq>:<ms>`, `beep:vol:<pct>`, `{volume}`).

use core::fmt::Write;

use super::OsService;

pub struct AudioService;

impl OsService for AudioService {
    fn name(&self) -> &'static str {
        "beep"
    }

    fn kind(&self) -> &'static str {
        "media"
    }

    fn detail(&self) -> &'static str {
        "ES8311 audio & tone synth"
    }

    fn is_available(&self) -> bool {
        #[cfg(feature = "drv-audio-es8311")]
        {
            true
        }
        #[cfg(not(feature = "drv-audio-es8311"))]
        {
            false
        }
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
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

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(vol_str) = cmd.strip_prefix("vol:") {
            #[cfg(feature = "drv-audio-es8311")]
            if let Ok(v) = vol_str.parse::<u8>() {
                let _ = crate::drivers::audio::set_volume(v.min(100));
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            let _ = vol_str;
            return None;
        }
        match cmd {
            "vol+" => {
                #[cfg(feature = "drv-audio-es8311")]
                {
                    let v = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(50);
                    let _ = crate::drivers::audio::set_volume(v.saturating_add(10).min(100));
                }
                return Some("Volume +");
            }
            "vol-" => {
                #[cfg(feature = "drv-audio-es8311")]
                {
                    let v = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(50);
                    let _ = crate::drivers::audio::set_volume(v.saturating_sub(10));
                }
                return Some("Volume -");
            }
            "mute" => {
                #[cfg(feature = "drv-audio-es8311")]
                {
                    let v = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(0);
                    let _ = crate::drivers::audio::set_volume(if v == 0 { 70 } else { 0 });
                }
                return Some("Audio mute toggled");
            }
            _ => {}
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
