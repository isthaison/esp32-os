//! Lightweight bare-metal Formant Speech Synthesizer (FOF-style TTS) for ES8311 16 kHz PCM.
//!
//! Works 100% offline in `no_std` with zero floating-point math and zero large buffers:
//! synthesizes Vietnamese/English text into voiced 3-formant vowels, consonant bursts,
//! and natural syllable pitch contours directly into 16-bit mono PCM samples.

use alloc::vec::Vec;

const SAMPLE_RATE: u32 = 16_000;

/// 64-entry quarter-scaled sine LUT (peak ~14000).
const SINE64: [i16; 64] = [
    0, 1372, 2731, 4064, 5357, 6599, 7777, 8881,
    9899, 10823, 11642, 12349, 12938, 13401, 13735, 13936,
    14004, 13936, 13735, 13401, 12938, 12349, 11642, 10823,
    9899, 8881, 7777, 6599, 5357, 4064, 2731, 1372,
    0, -1372, -2731, -4064, -5357, -6599, -7777, -8881,
    -9899, -10823, -11642, -12349, -12938, -13401, -13735, -13936,
    -14004, -13936, -13735, -13401, -12938, -12349, -11642, -10823,
    -9899, -8881, -7777, -6599, -5357, -4064, -2731, -1372,
];

#[derive(Clone, Copy)]
struct Phoneme {
    f1: u16,
    f2: u16,
    f3: u16,
    voiced: bool,
    noise: u8,     // 0..100 fricative/plosive noise level
    dur_ms: u16,
    pitch_off: i16, // Hz offset from base F0
}

impl Phoneme {
    const fn vowel(f1: u16, f2: u16, f3: u16, dur_ms: u16) -> Self {
        Self { f1, f2, f3, voiced: true, noise: 0, dur_ms, pitch_off: 0 }
    }
    const fn voiced_cons(f1: u16, f2: u16, f3: u16, dur_ms: u16) -> Self {
        Self { f1, f2, f3, voiced: true, noise: 18, dur_ms, pitch_off: -10 }
    }
    const fn unvoiced(noise: u8, dur_ms: u16) -> Self {
        Self { f1: 0, f2: 0, f3: 0, voiced: false, noise, dur_ms, pitch_off: 0 }
    }
    const fn pause(dur_ms: u16) -> Self {
        Self { f1: 0, f2: 0, f3: 0, voiced: false, noise: 0, dur_ms, pitch_off: 0 }
    }
}

fn char_to_phoneme(ch: char) -> Phoneme {
    match ch.to_ascii_lowercase() {
        // Vowels (standard human vocal tract formants F1/F2/F3 in Hz)
        'a' => Phoneme::vowel(730, 1090, 2440, 105),
        'e' => Phoneme::vowel(530, 1840, 2480, 95),
        'i' | 'y' => Phoneme::vowel(270, 2290, 3010, 90),
        'o' => Phoneme::vowel(570, 840, 2410, 105),
        'u' => Phoneme::vowel(300, 870, 2240, 100),
        // Voiced consonants & nasals
        'm' | 'n' => Phoneme::voiced_cons(280, 1200, 2200, 60),
        'l' | 'r' => Phoneme::voiced_cons(360, 1350, 2600, 55),
        'b' | 'd' | 'g' | 'v' | 'z' | 'w' => Phoneme::voiced_cons(240, 1500, 2400, 48),
        // Unvoiced fricatives & plosives
        's' | 'x' | 'f' | 'h' => Phoneme::unvoiced(65, 65),
        'c' | 'k' | 'p' | 't' | 'q' | 'j' => Phoneme::unvoiced(50, 45),
        // Digits spoken as short syllables
        '5' => Phoneme::vowel(680, 1150, 2450, 110),
        '0'..='9' => Phoneme::vowel(520, 1400, 2500, 95),
        // Punctuation & word breaks
        ',' | ';' => Phoneme::pause(130),
        '.' | '!' | '?' => Phoneme::pause(200),
        ' ' | '-' | ':' => Phoneme::pause(55),
        _ => Phoneme::pause(20),
    }
}

/// Normalize all lowercase and uppercase Vietnamese UTF-8 letters to their ASCII base.
fn map_vietnamese_char(ch: char) -> char {
    match ch {
        'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ'
        | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
        'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ'
        | 'É' | 'È' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
        'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
        'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ'
        | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
        'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự'
        | 'Ú' | 'Ù' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
        'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
        'đ' | 'Đ' => 'd',
        other => other,
    }
}

/// Synthesize `text` into 16 kHz 16-bit mono PCM (bounded to ~4.5s max to keep RAM compact).
pub fn synthesize(text: &str) -> Vec<i16> {
    let mut phonemes: Vec<Phoneme> = Vec::new();
    for ch in text.chars() {
        if phonemes.len() >= 72 {
            break;
        }
        phonemes.push(char_to_phoneme(map_vietnamese_char(ch)));
    }

    let total_samples: usize = phonemes
        .iter()
        .map(|p| ((SAMPLE_RATE as usize * p.dur_ms as usize) / 1000).max(16))
        .sum::<usize>()
        .min(SAMPLE_RATE as usize * 5);

    let mut out = Vec::with_capacity(total_samples);
    let mut lfsr: u32 = 0xACE1_u32;
    let mut glottal_phase: u32 = 0;
    let mut p1: u32 = 0;
    let mut p2: u32 = 0;
    let mut p3: u32 = 0;
    let mut prev_noise: i32 = 0;
    let n_ph = phonemes.len().max(1);

    for (pi, ph) in phonemes.iter().enumerate() {
        let frames = ((SAMPLE_RATE as usize * ph.dur_ms as usize) / 1000).max(16);
        // Gentle downward intonation across the utterance (168 Hz -> 132 Hz)
        let f0 = (168i32 - ((pi as i32 * 36) / n_ph as i32) + ph.pitch_off as i32).clamp(105, 220) as u32;
        let g_step = (((f0 as u64) << 24) / SAMPLE_RATE as u64) as u32;
        let s1 = (((ph.f1 as u64) << 24) / SAMPLE_RATE as u64) as u32;
        let s2 = (((ph.f2 as u64) << 24) / SAMPLE_RATE as u64) as u32;
        let s3 = (((ph.f3 as u64) << 24) / SAMPLE_RATE as u64) as u32;

        let attack = (frames / 8).max(1);
        let release = (frames / 6).max(1);

        for i in 0..frames {
            if out.len() >= total_samples {
                break;
            }
            // Smooth syllable envelope (0..256)
            let env = if i < attack {
                ((i * 256) / attack) as i32
            } else if i + release > frames {
                (((frames - i) * 256) / release) as i32
            } else {
                256
            };

            let mut sample: i32 = 0;
            if ph.voiced && ph.f1 > 0 {
                let prev_g = glottal_phase;
                glottal_phase = glottal_phase.wrapping_add(g_step);
                // Reset formant phases on each glottal pulse for FOF harmonic alignment
                if glottal_phase < prev_g {
                    p1 = 0;
                    p2 = 0;
                    p3 = 0;
                }
                // Glottal pulse decay window (0..256) within each pitch period
                let g_pos = (glottal_phase >> 16) as i32; // 0..255
                let g_win = (256 - g_pos).max(16);

                let v1 = SINE64[((p1 >> 18) & 63) as usize] as i32;
                let v2 = SINE64[((p2 >> 18) & 63) as usize] as i32;
                let v3 = SINE64[((p3 >> 18) & 63) as usize] as i32;
                p1 = p1.wrapping_add(s1);
                p2 = p2.wrapping_add(s2);
                p3 = p3.wrapping_add(s3);

                let voiced_sig = (v1 * 5 + v2 * 3 + v3 * 2) / 10;
                sample += (voiced_sig * g_win) >> 8;
            }

            if ph.noise > 0 {
                // High-pass filtered LFSR noise for crisp consonants (s, t, ch, k)
                let bit = ((lfsr >> 0) ^ (lfsr >> 2) ^ (lfsr >> 3) ^ (lfsr >> 5)) & 1;
                lfsr = (lfsr >> 1) | (bit << 15);
                let white = ((lfsr & 0x3FFF) as i32) - 8192;
                let hp = white - (prev_noise >> 1);
                prev_noise = white;
                sample += (hp * (ph.noise as i32)) / 140;
            }

            let scaled = ((sample * env) >> 9).clamp(-9000, 9000) as i16;
            out.push(scaled);
        }
    }
    out
}
