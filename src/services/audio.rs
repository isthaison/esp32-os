//! Audio OS service (`beep:<freq>:<ms>`, `beep:vol:<pct>`, `{volume}`).

use core::fmt::Write;

use super::OsService;

/// Play the 5:00 AM speaking alarm through ES8311:
/// 1) If `/sd/alarm.wav` exists on SD card, plays the real human-voice WAV file.
/// 2) Otherwise plays a 3-note morning chime and speaks via the built-in offline Formant TTS.
pub fn speak_alarm_voice() {
    #[cfg(feature = "drv-audio-es8311")]
    {
        if crate::drivers::sdcard::info().mounted {
            let mut wav_buf = alloc::vec![0u8; 131_072];
            if let Ok(n) = crate::drivers::sdcard::read_file("alarm.wav", &mut wav_buf) {
                if n >= 44 && crate::drivers::audio::play_wav(&wav_buf[..n]).is_ok() {
                    return;
                }
            }
        }
        let _ = crate::drivers::audio::play_tone(523, 120);
        let _ = crate::drivers::audio::play_tone(659, 120);
        let _ = crate::drivers::audio::play_tone(784, 160);
        let _ = crate::drivers::audio::speak_text(
            "Chao buoi sang! Da 5 gio sang roi, thuc day thoi!",
        );
    }
}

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
        if let Some(text) = cmd.strip_prefix("say:") {
            #[cfg(feature = "drv-audio-es8311")]
            {
                let _ = crate::drivers::audio::speak_text(text);
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            let _ = text;
            return Some("Spoke message");
        }
        if let Some(wav_file) = cmd.strip_prefix("wav:") {
            #[cfg(feature = "drv-audio-es8311")]
            {
                let mut wav_buf = alloc::vec![0u8; 131_072];
                return match crate::drivers::sdcard::read_file(wav_file.trim(), &mut wav_buf) {
                    Ok(n) => match crate::drivers::audio::play_wav(&wav_buf[..n]) {
                        Ok(()) => Some("Played WAV"),
                        Err(e) => Some(e),
                    },
                    Err(e) => Some(e),
                };
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            {
                let _ = wav_file;
                return Some("No audio driver");
            }
        }
        if cmd == "alarm_voice" {
            speak_alarm_voice();
            return Some("Voice alarm played");
        }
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
