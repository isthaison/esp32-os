//! ES8311 audio codec (speaker DAC + microphone ADC) over I2C0 + I2S0.

use alloc::vec;

use esp_hal::delay::Delay;
use esp_hal::dma::{DmaRxBuf, DmaTxBuf};
use esp_hal::gpio::{AnyPin, Level, Output, OutputConfig};
use esp_hal::i2s::master::{I2s, I2sRx, I2sTx, TdmConfig};
#[cfg(feature = "chip-esp32p4")]
use esp_hal::peripherals::{DMA_CH0 as AudioDma, GPIO, I2S0};
#[cfg(feature = "chip-esp32s3")]
use esp_hal::peripherals::{DMA_CH1 as AudioDma, I2S0};
use esp_hal::time::Rate;

use crate::board::AudioProfile;
use crate::drivers::i2c_bus;
use crate::kernel::sync::Mutex;

pub const SAMPLE_RATE_HZ: u32 = 16_000;
const CHUNK_BYTES: usize = 4096; // 1024 stereo 16-bit frames = 64 ms at 16 kHz

// ESP32-P4 GPIO matrix output signal indices for I2S0 BCK/WS.
const SIG_I2S0_O_BCK: u16 = 25;
const SIG_I2S0_O_WS: u16 = 27;
const SIG_I2S0_I_BCK: u16 = 29;
const SIG_I2S0_I_WS: u16 = 30;

struct AudioState {
    profile: AudioProfile,
    chip_id: [u8; 2],
    volume: u8,
    pa: Option<Output<'static>>,
    tx: Option<I2sTx<'static, esp_hal::Blocking>>,
    rx: Option<I2sRx<'static, esp_hal::Blocking>>,
    tx_buf: Option<DmaTxBuf>,
    rx_buf: Option<DmaRxBuf>,
}

// SAFETY: accessed only through the Mutex from the cooperative kernel.
unsafe impl Send for AudioState {}

static AUDIO: Mutex<Option<AudioState>> = Mutex::new(None);

#[derive(Clone, Copy)]
pub struct AudioInfo {
    pub chip_id: [u8; 2],
    pub sample_rate: u32,
    pub volume: u8,
    pub pa_pin: Option<u8>,
}

#[derive(Clone, Copy)]
pub struct MicStats {
    pub samples: usize,
    pub peak: i16,
    pub rms: u16,
    pub dc_offset: i32,
}

fn es8311_write(addr: u8, reg: u8, val: u8) -> Result<(), &'static str> {
    i2c_bus::write(addr, &[reg, val]).map_err(|_| "ES8311 I2C write failed")
}

fn es8311_read(addr: u8, reg: u8) -> Result<u8, &'static str> {
    let mut out = [0u8; 1];
    i2c_bus::write_read(addr, &[reg], &mut out).map_err(|_| "ES8311 I2C read failed")?;
    Ok(out[0])
}

#[cfg(feature = "chip-esp32p4")]
fn route_bclk_ws(profile: AudioProfile, bck_sig: u16, ws_sig: u16) {
    let gpio = GPIO::regs();
    gpio.func_out_sel_cfg(profile.bclk as usize)
        .modify(|_, w| unsafe { w.out_sel().bits(bck_sig) });
    gpio.func_out_sel_cfg(profile.ws as usize)
        .modify(|_, w| unsafe { w.out_sel().bits(ws_sig) });
}

#[cfg(not(feature = "chip-esp32p4"))]
fn route_bclk_ws(_profile: AudioProfile, _bck_sig: u16, _ws_sig: u16) {}

fn set_pa(on: bool) {
    AUDIO.with(|slot| {
        if let Some(state) = slot.as_mut() {
            if let Some(pa) = state.pa.as_mut() {
                if on {
                    pa.set_high();
                } else {
                    pa.set_low();
                }
            }
        }
    });
    #[cfg(feature = "drv-tca9554")]
    let _ = crate::drivers::tca9554::set_power_amp(on);
}

/// Initialise I2S0 (MCLK/BCLK/WS/DOUT/DIN), probe and configure the ES8311 codec.
pub fn init(
    i2s0: I2S0<'static>,
    dma_ch: AudioDma<'static>,
    profile: AudioProfile,
) -> Result<AudioInfo, &'static str> {
    let delay = Delay::new();

    // Keep speaker amplifier muted during codec bring-up to avoid pop.
    let pa = profile.pa_ctrl.map(|pin| {
        Output::new(
            unsafe { AnyPin::steal(pin) },
            Level::Low,
            OutputConfig::default(),
        )
    });

    // Probe ES8311 chip ID (0xFD = 0x83, 0xFE = 0x11).
    let id1 = es8311_read(profile.codec_addr, 0xFD)?;
    let id2 = es8311_read(profile.codec_addr, 0xFE)?;
    if id1 != 0x83 || id2 != 0x11 {
        return Err("unexpected ES8311 chip ID");
    }

    // Configure I2S0 in standard 16-bit stereo Philips mode at 16 kHz.
    // MCLK = 256 * 16 kHz = 4.096 MHz.
    let i2s_cfg = TdmConfig::new_tdm_philips().with_sample_rate(Rate::from_hz(SAMPLE_RATE_HZ));
    let i2s = I2s::new(i2s0, dma_ch, i2s_cfg)
        .map_err(|_| "I2S0 init failed")?
        .with_mclk(unsafe { AnyPin::steal(profile.mclk) });

    let tx = i2s
        .i2s_tx
        .with_bclk(unsafe { AnyPin::steal(profile.bclk) })
        .with_ws(unsafe { AnyPin::steal(profile.ws) })
        .with_dout(unsafe { AnyPin::steal(profile.dout) })
        .build();
    let rx = i2s
        .i2s_rx
        .with_din(unsafe { AnyPin::steal(profile.din) })
        .build();

    let (rx_buffer, rx_descriptors, tx_buffer, tx_descriptors) =
        esp_hal::dma_buffers_impl!(CHUNK_BYTES, CHUNK_BYTES, esp_hal::dma::CHUNK_SIZE);
    let tx_buf =
        DmaTxBuf::new(tx_descriptors, tx_buffer).map_err(|_| "I2S TX DMA buffer failed")?;
    let rx_buf =
        DmaRxBuf::new(rx_descriptors, rx_buffer).map_err(|_| "I2S RX DMA buffer failed")?;

    // Configure ES8311 registers (slave mode, 16-bit I2S, MCLK = 256 * Fs = 4.096 MHz).
    let a = profile.codec_addr;
    es8311_write(a, 0x00, 0x1F)?; // soft reset
    delay.delay_millis(20);
    es8311_write(a, 0x00, 0x80)?; // power on, slave mode

    // Clocks: MCLK pin, div=1, ADC/DAC OSR=0x10, BCLK/LRCK for 256*Fs.
    es8311_write(a, 0x01, 0x3F)?;
    es8311_write(a, 0x02, 0x00)?;
    es8311_write(a, 0x03, 0x10)?;
    es8311_write(a, 0x04, 0x10)?;
    es8311_write(a, 0x05, 0x00)?;
    es8311_write(a, 0x06, 0x03)?;
    es8311_write(a, 0x07, 0x00)?;
    es8311_write(a, 0x08, 0xFF)?;

    // Serial data port: 16-bit I2S Philips for both DAC (0x09) and ADC (0x0A).
    es8311_write(a, 0x09, 0x0C)?;
    es8311_write(a, 0x0A, 0x0C)?;

    // Power up analog, PGA, ADC, and DAC output stage.
    es8311_write(a, 0x0D, 0x01)?;
    es8311_write(a, 0x0E, 0x02)?;
    es8311_write(a, 0x12, 0x00)?;
    es8311_write(a, 0x13, 0x10)?;
    es8311_write(a, 0x1C, 0x6A)?; // ADC DC offset cancel + EQ bypass
    es8311_write(a, 0x37, 0x08)?; // DAC EQ bypass

    // Mic path: analog MIC1P/1N, +18 dB PGA, 0 dB ADC digital volume.
    es8311_write(a, 0x14, 0x1A)?;
    es8311_write(a, 0x16, 0x24)?;
    es8311_write(a, 0x17, 0xBF)?;

    // Speaker path: unmute DAC and restore saved volume from NVS config.
    let default_vol = crate::kernel::config::current().volume.min(100);
    es8311_write(a, 0x31, 0x00)?;
    es8311_write(a, 0x32, volume_to_reg(default_vol))?;

    let info = AudioInfo {
        chip_id: [id1, id2],
        sample_rate: SAMPLE_RATE_HZ,
        volume: default_vol,
        pa_pin: profile.pa_ctrl,
    };

    AUDIO.with(|slot| {
        *slot = Some(AudioState {
            profile,
            chip_id: [id1, id2],
            volume: default_vol,
            pa,
            tx: Some(tx),
            rx: Some(rx),
            tx_buf: Some(tx_buf),
            rx_buf: Some(rx_buf),
        });
    });

    Ok(info)
}

pub fn info() -> Option<AudioInfo> {
    AUDIO.with(|slot| {
        slot.as_ref().map(|s| AudioInfo {
            chip_id: s.chip_id,
            sample_rate: SAMPLE_RATE_HZ,
            volume: s.volume,
            pa_pin: s.profile.pa_ctrl,
        })
    })
}

fn volume_to_reg(percent: u8) -> u8 {
    let p = percent.min(100) as u32;
    if p == 0 {
        0x00
    } else {
        (0x60 + (p * (0xC8 - 0x60)) / 100) as u8
    }
}

/// Set speaker DAC volume (0..=100%).
pub fn set_volume(percent: u8) -> Result<u8, &'static str> {
    let p = percent.min(100);
    let addr = AUDIO.with(|slot| slot.as_ref().map(|s| s.profile.codec_addr));
    let addr = addr.ok_or("audio not initialised")?;
    es8311_write(addr, 0x32, volume_to_reg(p))?;
    AUDIO.with(|slot| {
        if let Some(s) = slot.as_mut() {
            s.volume = p;
        }
    });
    Ok(p)
}

/// 64-entry sine table (16-bit signed, amplitude ~14000).
const SINE64: [i16; 64] = [
    0, 1372, 2731, 4064, 5358, 6600, 7778, 8881, 9899, 10821, 11640, 12346, 12934, 13397, 13731,
    13932, 14000, 13932, 13731, 13397, 12934, 12346, 11640, 10821, 9899, 8881, 7778, 6600, 5358,
    4064, 2731, 1372, 0, -1372, -2731, -4064, -5358, -6600, -7778, -8881, -9899, -10821, -11640,
    -12346, -12934, -13397, -13731, -13932, -14000, -13932, -13731, -13397, -12934, -12346, -11640,
    -10821, -9899, -8881, -7778, -6600, -5358, -4064, -2731, -1372,
];

fn take_tx() -> Result<(AudioProfile, I2sTx<'static, esp_hal::Blocking>, DmaTxBuf), &'static str> {
    AUDIO.with(|slot| {
        let state = slot.as_mut().ok_or("audio not initialised")?;
        let tx = state.tx.take().ok_or("I2S TX busy")?;
        let buf = state.tx_buf.take().ok_or("I2S TX buffer busy")?;
        Ok((state.profile, tx, buf))
    })
}

fn return_tx(tx: I2sTx<'static, esp_hal::Blocking>, buf: DmaTxBuf) {
    AUDIO.with(|slot| {
        if let Some(state) = slot.as_mut() {
            state.tx = Some(tx);
            state.tx_buf = Some(buf);
        }
    });
}

fn take_rx() -> Result<(AudioProfile, I2sRx<'static, esp_hal::Blocking>, DmaRxBuf), &'static str> {
    AUDIO.with(|slot| {
        let state = slot.as_mut().ok_or("audio not initialised")?;
        let rx = state.rx.take().ok_or("I2S RX busy")?;
        let buf = state.rx_buf.take().ok_or("I2S RX buffer busy")?;
        Ok((state.profile, rx, buf))
    })
}

fn return_rx(rx: I2sRx<'static, esp_hal::Blocking>, buf: DmaRxBuf) {
    AUDIO.with(|slot| {
        if let Some(state) = slot.as_mut() {
            state.rx = Some(rx);
            state.rx_buf = Some(buf);
        }
    });
}

/// Play a sine-wave tone through the ES8311 speaker.
pub fn play_tone(freq_hz: u32, duration_ms: u32) -> Result<(), &'static str> {
    let freq = freq_hz.clamp(100, 6000);
    let ms = duration_ms.clamp(20, 5000);
    let total_frames = ((SAMPLE_RATE_HZ as u64 * ms as u64) / 1000) as usize;
    let phase_step: u32 = (((freq as u64) << 24) / SAMPLE_RATE_HZ as u64) as u32;

    let (profile, mut tx, mut tx_buf) = take_tx()?;
    route_bclk_ws(profile, SIG_I2S0_O_BCK, SIG_I2S0_O_WS);
    set_pa(true);
    Delay::new().delay_millis(20);

    let mut phase: u32 = 0;
    let mut remaining = total_frames;
    let mut result = Ok(());

    while remaining > 0 {
        let chunk_frames = remaining.min(CHUNK_BYTES / 4);
        let slice = tx_buf.as_mut_slice();
        for i in 0..chunk_frames {
            let idx = ((phase >> 18) & 63) as usize;
            // Half-scale sine (~7000 peak) keeps NS4150B speaker current well within
            // single-USB power budgets while the 7" MIPI-DSI backlight is on.
            let sample = SINE64[idx] >> 1;
            let bytes = sample.to_le_bytes();
            let off = i * 4;
            slice[off] = bytes[0];
            slice[off + 1] = bytes[1];
            slice[off + 2] = bytes[0];
            slice[off + 3] = bytes[1];
            phase = phase.wrapping_add(phase_step);
        }
        tx_buf.set_length(chunk_frames * 4);

        match tx.write(tx_buf) {
            Ok(xfer) => {
                let (res, next_tx, next_buf) = xfer.wait();
                tx = next_tx;
                tx_buf = next_buf;
                if res.is_err() {
                    result = Err("I2S TX DMA error");
                    break;
                }
            }
            Err((_, next_tx, next_buf)) => {
                tx = next_tx;
                tx_buf = next_buf;
                result = Err("I2S TX start failed");
                break;
            }
        }
        remaining -= chunk_frames;
    }

    Delay::new().delay_millis(10);
    set_pa(false);
    return_tx(tx, tx_buf);
    result
}

/// Play a 16-bit mono PCM buffer through the ES8311 speaker with fixed-point resampling to 16 kHz.
pub fn play_pcm_mono(samples: &[i16], src_rate_hz: u32) -> Result<(), &'static str> {
    if samples.is_empty() {
        return Ok(());
    }
    let src_rate = src_rate_hz.clamp(4_000, 48_000) as u64;
    let total_out = ((samples.len() as u64 * SAMPLE_RATE_HZ as u64) / src_rate) as usize;
    if total_out == 0 {
        return Ok(());
    }
    let step_q16 = (src_rate << 16) / SAMPLE_RATE_HZ as u64;

    let (profile, mut tx, mut tx_buf) = take_tx()?;
    route_bclk_ws(profile, SIG_I2S0_O_BCK, SIG_I2S0_O_WS);
    set_pa(true);
    Delay::new().delay_millis(15);

    let mut pos_q16: u64 = 0;
    let mut remaining = total_out;
    let mut result = Ok(());

    while remaining > 0 {
        let chunk_frames = remaining.min(CHUNK_BYTES / 4);
        let slice = tx_buf.as_mut_slice();
        for i in 0..chunk_frames {
            let idx = (pos_q16 >> 16) as usize;
            let s = if idx + 1 < samples.len() {
                let frac = (pos_q16 & 0xFFFF) as i32;
                let a = samples[idx] as i32;
                let b = samples[idx + 1] as i32;
                (a + (((b - a) * frac) >> 16)).clamp(-10_000, 10_000) as i16
            } else {
                samples[samples.len() - 1].clamp(-10_000, 10_000)
            };
            let bytes = s.to_le_bytes();
            let off = i * 4;
            slice[off] = bytes[0];
            slice[off + 1] = bytes[1];
            slice[off + 2] = bytes[0];
            slice[off + 3] = bytes[1];
            pos_q16 = pos_q16.saturating_add(step_q16);
        }
        tx_buf.set_length(chunk_frames * 4);

        match tx.write(tx_buf) {
            Ok(xfer) => {
                let (res, next_tx, next_buf) = xfer.wait();
                tx = next_tx;
                tx_buf = next_buf;
                if res.is_err() {
                    result = Err("I2S TX DMA error");
                    break;
                }
            }
            Err((_, next_tx, next_buf)) => {
                tx = next_tx;
                tx_buf = next_buf;
                result = Err("I2S TX start failed");
                break;
            }
        }
        remaining -= chunk_frames;
    }

    Delay::new().delay_millis(10);
    set_pa(false);
    return_tx(tx, tx_buf);
    result
}

/// Decode and play a standard uncompressed PCM WAV file (8-bit or 16-bit, mono or stereo).
pub fn play_wav(wav: &[u8]) -> Result<(), &'static str> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("Not a valid RIFF/WAVE file");
    }
    let mut pos = 12usize;
    let mut channels = 1u16;
    let mut sample_rate = SAMPLE_RATE_HZ;
    let mut bits_per_sample = 16u16;
    let mut audio_fmt = 1u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let sz = u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        pos += 8;
        let end = pos.saturating_add(sz).min(wav.len());
        if id == b"fmt " && end >= pos + 16 {
            audio_fmt = u16::from_le_bytes([wav[pos], wav[pos + 1]]);
            channels = u16::from_le_bytes([wav[pos + 2], wav[pos + 3]]).max(1);
            sample_rate = u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]);
            bits_per_sample = u16::from_le_bytes([wav[pos + 14], wav[pos + 15]]);
        } else if id == b"data" {
            data_slice = Some(&wav[pos..end]);
            break;
        }
        pos = end + (sz & 1);
    }

    if audio_fmt != 1 {
        return Err("Only uncompressed PCM WAV supported");
    }
    let data = data_slice.ok_or("WAV missing data chunk")?;
    let ch = channels as usize;
    let mut mono = alloc::vec::Vec::new();
    match bits_per_sample {
        8 => {
            let frames = data.len() / ch;
            mono.reserve(frames);
            for f in 0..frames {
                let mut acc = 0i32;
                for c in 0..ch {
                    acc += ((data[f * ch + c] as i32) - 128) * 64;
                }
                mono.push((acc / ch as i32).clamp(-10_000, 10_000) as i16);
            }
        }
        16 => {
            let frames = data.len() / (2 * ch);
            mono.reserve(frames);
            for f in 0..frames {
                let mut acc = 0i32;
                for c in 0..ch {
                    let o = (f * ch + c) * 2;
                    acc += i16::from_le_bytes([data[o], data[o + 1]]) as i32;
                }
                // Scale gently for NS4150B speaker + USB power budget
                mono.push(((acc / ch as i32) >> 1).clamp(-10_000, 10_000) as i16);
            }
        }
        _ => return Err("WAV must be 8-bit or 16-bit PCM"),
    }
    play_pcm_mono(&mono, sample_rate)
}

/// Speak arbitrary text out loud through the ES8311 speaker using the built-in offline Formant TTS.
pub fn speak_text(text: &str) -> Result<(), &'static str> {
    let pcm = super::tts::synthesize(text);
    play_pcm_mono(&pcm, SAMPLE_RATE_HZ)
}

/// Record from the ES8311 microphone and compute peak / RMS amplitude statistics.
pub fn record_stats(duration_ms: u32) -> Result<MicStats, &'static str> {
    let ms = duration_ms.clamp(50, 3000);
    let total_frames = ((SAMPLE_RATE_HZ as u64 * ms as u64) / 1000) as usize;

    let (profile, mut rx, mut rx_buf) = take_rx()?;
    route_bclk_ws(profile, SIG_I2S0_I_BCK, SIG_I2S0_I_WS);

    let mut sum: i64 = 0;
    let mut chunk_mean_sum: u32 = 0;
    let mut chunk_count: u32 = 0;
    let mut peak: i32 = 0;
    let mut count: usize = 0;
    let mut remaining = total_frames;
    let mut result = Ok(());

    while remaining > 0 {
        let chunk_frames = remaining.min(CHUNK_BYTES / 4);
        rx_buf.set_length(chunk_frames * 4);
        match rx.read(rx_buf) {
            Ok(xfer) => {
                let (res, next_rx, next_buf) = xfer.wait();
                rx = next_rx;
                rx_buf = next_buf;
                if res.is_err() {
                    result = Err("I2S RX DMA error");
                    break;
                }
                let data = rx_buf.as_slice();
                let mut chunk_sq: u64 = 0;
                for i in 0..chunk_frames {
                    let off = i * 4;
                    let s = i16::from_le_bytes([data[off], data[off + 1]]) as i32;
                    let abs = s.unsigned_abs();
                    sum += s as i64;
                    chunk_sq += (abs as u64) * (abs as u64);
                    if abs as i32 > peak {
                        peak = abs as i32;
                    }
                    count += 1;
                }
                if chunk_frames > 0 {
                    // chunk_frames <= 256, chunk_sq <= 256 * 2^30 = 2^38;
                    // use shift-divide when chunk_frames == 256, else u32 scaled division.
                    let cm = if chunk_frames == 256 {
                        (chunk_sq >> 8) as u32
                    } else {
                        ((chunk_sq >> 8) as u32).saturating_mul(256) / (chunk_frames as u32)
                    };
                    chunk_mean_sum = chunk_mean_sum.saturating_add(cm);
                    chunk_count += 1;
                }
            }
            Err((_, next_rx, next_buf)) => {
                rx = next_rx;
                rx_buf = next_buf;
                result = Err("I2S RX start failed");
                break;
            }
        }
        remaining -= chunk_frames;
    }

    route_bclk_ws(profile, SIG_I2S0_O_BCK, SIG_I2S0_O_WS);
    return_rx(rx, rx_buf);
    result?;

    let dc = if count > 0 {
        (sum as i32) / (count as i32)
    } else {
        0
    };
    let mean_sq = if chunk_count > 0 {
        (chunk_mean_sum / chunk_count) as u64
    } else {
        0
    };
    Ok(MicStats {
        samples: count,
        peak: peak.min(i16::MAX as i32) as i16,
        rms: isqrt_u64(mean_sq) as u16,
        dc_offset: dc,
    })
}

/// Record a short mono clip from the mic (up to 1000 ms) into heap and play it back on the speaker.
pub fn echo(duration_ms: u32) -> Result<MicStats, &'static str> {
    let ms = duration_ms.clamp(100, 1000);
    let total_frames = ((SAMPLE_RATE_HZ as u64 * ms as u64) / 1000) as usize;
    let mut mono = vec![0i16; total_frames];

    let (profile, mut rx, mut rx_buf) = take_rx()?;
    route_bclk_ws(profile, SIG_I2S0_I_BCK, SIG_I2S0_I_WS);

    let mut sum: i64 = 0;
    let mut sum_sq: u64 = 0;
    let mut peak: i32 = 0;
    let mut pos = 0usize;
    let mut result = Ok(());

    while pos < total_frames {
        let chunk_frames = (total_frames - pos).min(CHUNK_BYTES / 4);
        rx_buf.set_length(chunk_frames * 4);
        match rx.read(rx_buf) {
            Ok(xfer) => {
                let (res, next_rx, next_buf) = xfer.wait();
                rx = next_rx;
                rx_buf = next_buf;
                if res.is_err() {
                    result = Err("I2S RX DMA error");
                    break;
                }
                let data = rx_buf.as_slice();
                for i in 0..chunk_frames {
                    let off = i * 4;
                    let s = i16::from_le_bytes([data[off], data[off + 1]]);
                    mono[pos + i] = s;
                    let si = s as i32;
                    sum += si as i64;
                    sum_sq += (si * si) as u64;
                    let abs = si.abs();
                    if abs > peak {
                        peak = abs;
                    }
                }
                pos += chunk_frames;
            }
            Err((_, next_rx, next_buf)) => {
                rx = next_rx;
                rx_buf = next_buf;
                result = Err("I2S RX start failed");
                break;
            }
        }
    }

    route_bclk_ws(profile, SIG_I2S0_O_BCK, SIG_I2S0_O_WS);
    return_rx(rx, rx_buf);
    result?;

    let (profile, mut tx, mut tx_buf) = take_tx()?;
    route_bclk_ws(profile, SIG_I2S0_O_BCK, SIG_I2S0_O_WS);
    set_pa(true);
    Delay::new().delay_millis(20);

    let mut play_pos = 0usize;
    while play_pos < pos {
        let chunk_frames = (pos - play_pos).min(CHUNK_BYTES / 4);
        let slice = tx_buf.as_mut_slice();
        for i in 0..chunk_frames {
            let bytes = mono[play_pos + i].to_le_bytes();
            let off = i * 4;
            slice[off] = bytes[0];
            slice[off + 1] = bytes[1];
            slice[off + 2] = bytes[0];
            slice[off + 3] = bytes[1];
        }
        tx_buf.set_length(chunk_frames * 4);
        match tx.write(tx_buf) {
            Ok(xfer) => {
                let (res, next_tx, next_buf) = xfer.wait();
                tx = next_tx;
                tx_buf = next_buf;
                if res.is_err() {
                    result = Err("I2S TX DMA error");
                    break;
                }
            }
            Err((_, next_tx, next_buf)) => {
                tx = next_tx;
                tx_buf = next_buf;
                result = Err("I2S TX start failed");
                break;
            }
        }
        play_pos += chunk_frames;
    }

    Delay::new().delay_millis(10);
    set_pa(false);
    return_tx(tx, tx_buf);
    result?;

    let dc = if pos > 0 {
        (sum / pos as i64) as i32
    } else {
        0
    };
    let mean_sq = if pos > 0 { sum_sq / pos as u64 } else { 0 };
    Ok(MicStats {
        samples: pos,
        peak: peak.min(i16::MAX as i32) as i16,
        rms: isqrt_u64(mean_sq) as u16,
        dc_offset: dc,
    })
}

fn isqrt_u64(n: u64) -> u64 {
    // Mean-square of i16 samples is always <= 32768^2 = 0x4000_0000.
    // Binary search avoids any target-specific 64-bit isqrt/div quirks.
    let mut lo: u64 = 0;
    let mut hi: u64 = 32768;
    while lo < hi {
        let mid = lo + ((hi - lo + 1) >> 1);
        if mid * mid <= n {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}
