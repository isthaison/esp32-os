//! Audio capability provider (`beep:<freq>:<ms>`).

use super::AppProvider;

pub struct AudioProvider;

impl AppProvider for AudioProvider {
    fn namespace(&self) -> &'static str {
        "beep"
    }

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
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
