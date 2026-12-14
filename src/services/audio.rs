//! Audio OS service (`beep:<freq>:<ms>`, `beep:vol:<pct>`, `beep:say:<text>`, `beep:wav:<file>`, `{volume}`, `{alarm_voice_src}`).

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use crate::kernel::{app_vm, config, storage};

use super::OsService;

static MIC_SAMPLED: AtomicBool = AtomicBool::new(false);
static MIC_PEAK: AtomicU16 = AtomicU16::new(0);
static MIC_RMS: AtomicU16 = AtomicU16::new(0);

/// Check if `/sd/alarm.wav` is present on a mounted SD card (header probe only).
fn has_sd_alarm_wav() -> bool {
    if !crate::drivers::sdcard::info().mounted {
        return false;
    }
    let mut hdr = [0u8; 44];
    matches!(crate::drivers::sdcard::read_file("alarm.wav", &mut hdr), Ok(n) if n >= 44)
}

/// Play the speaking alarm through ES8311:
/// 1) If `/sd/alarm.wav` exists on SD card, plays the real human-voice WAV file.
/// 2) Otherwise plays a 3-note morning chime, then speaks `/home/alarm.txt` if saved
///    or a dynamic Vietnamese wake-up phrase matching the configured alarm time.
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

        let mut custom = [0u8; 128];
        if let Ok(n) = storage::read("alarm.txt", &mut custom) {
            if let Ok(text) = core::str::from_utf8(&custom[..n]) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let _ = crate::drivers::audio::speak_text(trimmed);
                    return;
                }
            }
        }

        let cfg = config::current();
        let mut phrase = alloc::string::String::new();
        let (h, m) = (cfg.alarm_hour % 24, cfg.alarm_min % 60);
        if h < 11 {
            if m == 0 {
                let _ = write!(phrase, "Chao buoi sang! Da {} gio sang roi, thuc day thoi!", h);
            } else {
                let _ = write!(
                    phrase,
                    "Chao buoi sang! Da {} gio {} phut roi, thuc day thoi!",
                    h, m
                );
            }
        } else if m == 0 {
            let _ = write!(phrase, "Den gio bao thuc! Da {} gio roi!", h);
        } else {
            let _ = write!(phrase, "Den gio bao thuc! Da {} gio {} phut roi!", h, m);
        }
        let _ = crate::drivers::audio::speak_text(&phrase);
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
        "ES8311 audio, WAV & TTS synth"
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
        match tag {
            "volume" => {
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
            "alarm_voice_src" => {
                if has_sd_alarm_wav() {
                    let _ = out.write_str("SD: /sd/alarm.wav");
                } else {
                    let mut buf = [0u8; 64];
                    let has_custom = storage::read("alarm.txt", &mut buf)
                        .ok()
                        .and_then(|n| core::str::from_utf8(&buf[..n]).ok())
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false);
                    if has_custom {
                        let _ = out.write_str("Custom: /home/alarm.txt");
                    } else {
                        let cfg = config::current();
                        let _ = write!(
                            out,
                            "Offline TTS ({:02}:{:02})",
                            cfg.alarm_hour % 24,
                            cfg.alarm_min % 60
                        );
                    }
                }
                true
            }
            "mic_level" => {
                if MIC_SAMPLED.load(Ordering::Relaxed) {
                    let _ = write!(
                        out,
                        "Peak {} · RMS {}",
                        MIC_PEAK.load(Ordering::Relaxed),
                        MIC_RMS.load(Ordering::Relaxed)
                    );
                } else {
                    let _ = out.write_str("Tap Mic Test");
                }
                true
            }
            "mic_pct" => {
                let peak = MIC_PEAK.load(Ordering::Relaxed) as u32;
                let pct = ((peak * 100) / 16_384).min(100);
                let _ = write!(out, "{}%", pct);
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(key) = cmd.strip_prefix("say_state:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let len = app_vm::read_str(key.trim(), &mut buf).unwrap_or(0);
            let text = core::str::from_utf8(&buf[..len]).unwrap_or("").trim();
            if text.is_empty() {
                return Some("Enter a message first");
            }
            #[cfg(feature = "drv-audio-es8311")]
            {
                let _ = crate::drivers::audio::speak_text(text);
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            let _ = text;
            return Some("Spoke custom message");
        }
        if let Some(text) = cmd.strip_prefix("say:") {
            #[cfg(feature = "drv-audio-es8311")]
            {
                let _ = crate::drivers::audio::speak_text(text);
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            let _ = text;
            return Some("Spoke message");
        }
        if let Some(key) = cmd.strip_prefix("wav_state:") {
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let fname = match app_vm::read_str(key.trim(), &mut buf) {
                Some(n) => core::str::from_utf8(&buf[..n]).unwrap_or("").trim(),
                None => key.trim(),
            };
            if fname.is_empty() {
                return Some("Select a .wav file first");
            }
            #[cfg(feature = "drv-audio-es8311")]
            {
                let mut wav_buf = alloc::vec![0u8; 131_072];
                return match crate::drivers::sdcard::read_file(fname, &mut wav_buf) {
                    Ok(n) => match crate::drivers::audio::play_wav(&wav_buf[..n]) {
                        Ok(()) => Some("Played WAV"),
                        Err(e) => Some(e),
                    },
                    Err(e) => Some(e),
                };
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            {
                let _ = fname;
                return Some("No audio driver");
            }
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
        if cmd == "mic" {
            #[cfg(feature = "drv-audio-es8311")]
            {
                return match crate::drivers::audio::record_stats(350) {
                    Ok(st) => {
                        MIC_PEAK.store(st.peak.unsigned_abs(), Ordering::Relaxed);
                        MIC_RMS.store(st.rms, Ordering::Relaxed);
                        MIC_SAMPLED.store(true, Ordering::Relaxed);
                        Some("Mic sampled")
                    }
                    Err(e) => Some(e),
                };
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            return Some("No audio driver");
        }
        if cmd == "echo" {
            #[cfg(feature = "drv-audio-es8311")]
            {
                return match crate::drivers::audio::echo(800) {
                    Ok(st) => {
                        MIC_PEAK.store(st.peak.unsigned_abs(), Ordering::Relaxed);
                        MIC_RMS.store(st.rms, Ordering::Relaxed);
                        MIC_SAMPLED.store(true, Ordering::Relaxed);
                        Some("Mic echo played")
                    }
                    Err(e) => Some(e),
                };
            }
            #[cfg(not(feature = "drv-audio-es8311"))]
            return Some("No audio driver");
        }
        if let Some(vol_str) = cmd.strip_prefix("vol:") {
            if let Ok(v) = vol_str.parse::<u8>() {
                let clamped = v.min(100);
                #[cfg(feature = "has-display")]
                crate::gui::set_volume_live(clamped);
                #[cfg(not(feature = "has-display"))]
                {
                    #[cfg(feature = "drv-audio-es8311")]
                    let _ = crate::drivers::audio::set_volume(clamped);
                    config::set_volume(clamped);
                }
            }
            return None;
        }
        match cmd {
            "vol+" => {
                #[cfg(feature = "drv-audio-es8311")]
                let cur = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(config::current().volume);
                #[cfg(not(feature = "drv-audio-es8311"))]
                let cur = config::current().volume;
                let next = cur.saturating_add(10).min(100);
                #[cfg(feature = "has-display")]
                crate::gui::set_volume_live(next);
                #[cfg(not(feature = "has-display"))]
                {
                    #[cfg(feature = "drv-audio-es8311")]
                    let _ = crate::drivers::audio::set_volume(next);
                    config::set_volume(next);
                }
                return Some("Volume +");
            }
            "vol-" => {
                #[cfg(feature = "drv-audio-es8311")]
                let cur = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(config::current().volume);
                #[cfg(not(feature = "drv-audio-es8311"))]
                let cur = config::current().volume;
                let next = cur.saturating_sub(10);
                #[cfg(feature = "has-display")]
                crate::gui::set_volume_live(next);
                #[cfg(not(feature = "has-display"))]
                {
                    #[cfg(feature = "drv-audio-es8311")]
                    let _ = crate::drivers::audio::set_volume(next);
                    config::set_volume(next);
                }
                return Some("Volume -");
            }
            "mute" => {
                #[cfg(feature = "drv-audio-es8311")]
                let cur = crate::drivers::audio::info().map(|i| i.volume).unwrap_or(config::current().volume);
                #[cfg(not(feature = "drv-audio-es8311"))]
                let cur = config::current().volume;
                let next = if cur == 0 { 70 } else { 0 };
                #[cfg(feature = "has-display")]
                crate::gui::set_volume_live(next);
                #[cfg(not(feature = "has-display"))]
                {
                    #[cfg(feature = "drv-audio-es8311")]
                    let _ = crate::drivers::audio::set_volume(next);
                    config::set_volume(next);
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
