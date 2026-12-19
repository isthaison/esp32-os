//! Board expansion port & safe GPIO driver (`BOARD.expansion_pins`).
//!
//! Only GPIO numbers explicitly listed in the active board's `expansion_pins`
//! table are permitted, preventing apps or shell commands from accidentally
//! colliding with Flash, PSRAM, LCD, Touch, Audio, or Wi-Fi SDIO pins.
//!
//! Supports push-pull Digital Output, pull-up Digital Input, and 12-bit SAR
//! ADC1 Analog voltage sampling (`0..=4095`, `0..=3300 mV`).

use esp_hal::analog::adc::{Adc, AdcConfig, Attenuation};
#[cfg(feature = "chip-esp32s3")]
use esp_hal::gpio::DriveMode;
use esp_hal::gpio::{AnyPin, Input, InputConfig, Level, Output, OutputConfig, Pull};
#[cfg(feature = "chip-esp32s3")]
use esp_hal::ledc::channel::{self as ledc_ch, ChannelIFace};
#[cfg(feature = "chip-esp32s3")]
use esp_hal::ledc::timer::{self as ledc_tmr, TimerIFace};
#[cfg(feature = "chip-esp32s3")]
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::peripherals;
#[cfg(feature = "chip-esp32s3")]
use esp_hal::time::Rate;

use crate::board::{ExpansionPin, BOARD};
use crate::kernel::sync::Mutex;

pub const MAX_EXPANSION_PINS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinMode {
    Unused,
    Input,
    Output,
    Analog,
    Pwm,
}

#[derive(Clone, Copy)]
pub struct PinState {
    pub mode: PinMode,
    pub high: bool,
    pub adc_raw: u16,
    pub adc_mv: u16,
    pub pwm_duty: u8,
}

impl PinState {
    const fn unused() -> Self {
        Self {
            mode: PinMode::Unused,
            high: false,
            adc_raw: 0,
            adc_mv: 0,
            pwm_duty: 0,
        }
    }
}

struct GpioStore {
    states: [PinState; MAX_EXPANSION_PINS],
    last_pin: Option<u8>,
}

static STORE: Mutex<GpioStore> = Mutex::new(GpioStore {
    states: [PinState::unused(); MAX_EXPANSION_PINS],
    last_pin: None,
});

#[cfg(feature = "chip-esp32s3")]
struct S3PwmCache {
    timer: Option<&'static ledc_tmr::Timer<'static, LowSpeed>>,
    channel: Option<(u8, ledc_ch::Channel<'static, LowSpeed>)>,
}

// Access to LEDC registers inside `S3PwmCache` is serialized by the interrupt-free `Mutex`.
#[cfg(feature = "chip-esp32s3")]
unsafe impl Send for S3PwmCache {}

#[cfg(feature = "chip-esp32s3")]
static S3_PWM: Mutex<S3PwmCache> = Mutex::new(S3PwmCache {
    timer: None,
    channel: None,
});

#[cfg(feature = "chip-esp32p4")]
struct P4PwmCache {
    initialized: bool,
    active_pin: Option<u8>,
}

#[cfg(feature = "chip-esp32p4")]
static P4_PWM: Mutex<P4PwmCache> = Mutex::new(P4PwmCache {
    initialized: false,
    active_pin: None,
});

/// Release cached PWM ownership if `gpio` is reconfigured for digital I/O or ADC.
fn invalidate_pwm_pin(gpio: u8) {
    #[cfg(feature = "chip-esp32s3")]
    S3_PWM.with(|pwm| {
        if matches!(pwm.channel, Some((p, _)) if p == gpio) {
            pwm.channel = None;
        }
    });
    #[cfg(feature = "chip-esp32p4")]
    P4_PWM.with(|pwm| {
        if pwm.active_pin == Some(gpio) {
            pwm.active_pin = None;
        }
    });
    #[cfg(not(any(feature = "chip-esp32s3", feature = "chip-esp32p4")))]
    let _ = gpio;
}

/// Detach a previously active PWM pin back to GPIO LOW and clear stale `PinMode::Pwm` state.
fn release_pwm_pin(prev: u8) {
    #[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
    {
        // Reconfiguring as a LOW GPIO output detaches any LEDC/MCPWM matrix output on `prev`.
        let out = Output::new(
            unsafe { AnyPin::steal(prev) },
            Level::Low,
            OutputConfig::default(),
        );
        core::mem::forget(out);
    }
    STORE.with(|s| {
        if let Some(prev_idx) = slot_of(prev) {
            if s.states[prev_idx].mode == PinMode::Pwm {
                s.states[prev_idx] = PinState::unused();
            }
        }
    });
}

/// All expansion pins declared by the active board.
pub fn list() -> &'static [ExpansionPin] {
    BOARD.expansion_pins
}

/// Find the slot index of `gpio` in `BOARD.expansion_pins`.
fn slot_of(gpio: u8) -> Option<usize> {
    BOARD
        .expansion_pins
        .iter()
        .take(MAX_EXPANSION_PINS)
        .position(|p| p.gpio == gpio)
}

/// Return the tracked state for an expansion pin.
pub fn state(gpio: u8) -> Option<PinState> {
    let idx = slot_of(gpio)?;
    STORE.with(|s| Some(s.states[idx]))
}

/// Return the most recently sampled or updated expansion pin `(gpio, PinState)`.
pub fn last_reading() -> Option<(u8, PinState)> {
    STORE.with(|s| {
        let gpio = s.last_pin?;
        let idx = slot_of(gpio)?;
        Some((gpio, s.states[idx]))
    })
}

/// Return `(total_pins, active_high_outputs)` for status summaries.
pub fn summary() -> (usize, usize) {
    let total = BOARD.expansion_pins.len().min(MAX_EXPANSION_PINS);
    let high = STORE.with(|s| {
        s.states[..total]
            .iter()
            .filter(|st| st.mode == PinMode::Output && st.high)
            .count()
    });
    (total, high)
}

/// Drive an allowed expansion pin as push-pull digital output (`HIGH` or `LOW`).
pub fn write(gpio: u8, high: bool) -> Result<bool, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    invalidate_pwm_pin(gpio);
    let level = if high { Level::High } else { Level::Low };
    let mut out = Output::new(unsafe { AnyPin::steal(gpio) }, level, OutputConfig::default());
    if high {
        out.set_high();
    } else {
        out.set_low();
    }
    // Keep the configured output latch active after returning.
    core::mem::forget(out);
    STORE.with(|s| {
        s.states[idx] = PinState {
            mode: PinMode::Output,
            high,
            adc_raw: 0,
            adc_mv: if high { 3300 } else { 0 },
            pwm_duty: if high { 100 } else { 0 },
        };
        s.last_pin = Some(gpio);
    });
    Ok(high)
}

/// Toggle an allowed expansion pin output (`LOW` -> `HIGH` or `HIGH` -> `LOW`).
pub fn toggle(gpio: u8) -> Result<bool, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    let next = STORE.with(|s| !(s.states[idx].mode == PinMode::Output && s.states[idx].high));
    write(gpio, next)
}

/// Configure an allowed expansion pin as digital input (pull-up) and sample its level.
pub fn read(gpio: u8) -> Result<bool, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    invalidate_pwm_pin(gpio);
    let inp = Input::new(
        unsafe { AnyPin::steal(gpio) },
        InputConfig::default().with_pull(Pull::Up),
    );
    let high = inp.is_high();
    core::mem::forget(inp);
    STORE.with(|s| {
        s.states[idx] = PinState {
            mode: PinMode::Input,
            high,
            adc_raw: if high { 4095 } else { 0 },
            adc_mv: if high { 3300 } else { 0 },
            pwm_duty: 0,
        };
        s.last_pin = Some(gpio);
    });
    Ok(high)
}

macro_rules! sample_adc1_pin {
    ($pin_ty:ident) => {{
        let mut cfg = AdcConfig::new();
        let mut pin = cfg.enable_pin(unsafe { peripherals::$pin_ty::steal() }, Attenuation::_11dB);
        let mut adc = Adc::new(unsafe { peripherals::ADC1::steal() }, cfg);
        let mut sum = 0u32;
        let mut ok = 0u32;
        for _ in 0..8 {
            for _ in 0..1024 {
                if let Ok(v) = adc.read_oneshot(&mut pin) {
                    sum += v as u32;
                    ok += 1;
                    break;
                }
            }
        }
        if ok > 0 {
            Ok((sum / ok) as u16)
        } else {
            Err("ADC1 read failed")
        }
    }};
}

/// Sample a 12-bit analog voltage on an ADC1-capable expansion pin.
/// Returns `(raw_12bit 0..=4095, approx_millivolts 0..=3300)`.
pub fn read_analog(gpio: u8) -> Result<(u16, u16), &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    invalidate_pwm_pin(gpio);

    #[cfg(feature = "chip-esp32p4")]
    let raw = match gpio {
        16 => sample_adc1_pin!(GPIO16),
        17 => sample_adc1_pin!(GPIO17),
        18 => sample_adc1_pin!(GPIO18),
        19 => sample_adc1_pin!(GPIO19),
        20 => sample_adc1_pin!(GPIO20),
        21 => sample_adc1_pin!(GPIO21),
        22 => sample_adc1_pin!(GPIO22),
        23 => sample_adc1_pin!(GPIO23),
        _ => Err("Pin has no ADC1 channel"),
    }?;

    #[cfg(feature = "chip-esp32s3")]
    let raw = match gpio {
        1 => sample_adc1_pin!(GPIO1),
        2 => sample_adc1_pin!(GPIO2),
        3 => sample_adc1_pin!(GPIO3),
        4 => sample_adc1_pin!(GPIO4),
        5 => sample_adc1_pin!(GPIO5),
        6 => sample_adc1_pin!(GPIO6),
        7 => sample_adc1_pin!(GPIO7),
        8 => sample_adc1_pin!(GPIO8),
        9 => sample_adc1_pin!(GPIO9),
        10 => sample_adc1_pin!(GPIO10),
        _ => Err("Pin has no ADC1 channel"),
    }?;

    #[cfg(not(any(feature = "chip-esp32p4", feature = "chip-esp32s3")))]
    let raw: u16 = {
        let _ = idx;
        return Err("ADC1 unsupported on chip");
    };

    let clamped = raw.min(4095);
    let mv = ((clamped as u32) * 3300 / 4095) as u16;
    STORE.with(|s| {
        s.states[idx] = PinState {
            mode: PinMode::Analog,
            high: clamped >= 2048,
            adc_raw: clamped,
            adc_mv: mv,
            pwm_duty: 0,
        };
        s.last_pin = Some(gpio);
    });
    Ok((clamped, mv))
}

/// Drive a 1 kHz hardware PWM signal (`0..=100%` duty cycle) on an allowed expansion pin.
/// Uses `MCPWM1` on ESP32-P4 and `LEDC` Timer1/Channel1 on ESP32-S3.
pub fn set_pwm(gpio: u8, duty_pct: u8) -> Result<u8, &'static str> {
    let idx = slot_of(gpio).ok_or("GPIO not in board expansion ports")?;
    let duty = duty_pct.min(100);

    #[cfg(feature = "chip-esp32s3")]
    {
        let prev_pin = S3_PWM.with(|pwm| {
            let timer_ref = match pwm.timer {
                Some(t) => t,
                None => {
                    let mut ledc = Ledc::new(unsafe { peripherals::LEDC::steal() });
                    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
                    let mut timer = ledc.timer::<LowSpeed>(ledc_tmr::Number::Timer1);
                    timer
                        .configure(ledc_tmr::config::Config {
                            duty: ledc_tmr::config::Duty::Duty10Bit,
                            clock_source: ledc_tmr::LSClockSource::APBClk,
                            frequency: Rate::from_khz(1),
                        })
                        .map_err(|_| "LEDC PWM timer init failed")?;
                    let leaked: &'static ledc_tmr::Timer<'static, LowSpeed> =
                        alloc::boxed::Box::leak(alloc::boxed::Box::new(timer));
                    core::mem::forget(ledc);
                    pwm.timer = Some(leaked);
                    leaked
                }
            };
            let mut prev_pin = None;
            if let Some((cur_pin, ref mut ch)) = pwm.channel {
                if cur_pin == gpio {
                    return ch
                        .set_duty(duty)
                        .map(|()| None)
                        .map_err(|_| "LEDC PWM duty update failed");
                }
                prev_pin = Some(cur_pin);
            }
            pwm.channel = None;
            let ledc = Ledc::new(unsafe { peripherals::LEDC::steal() });
            let mut ch =
                ledc.channel::<LowSpeed>(ledc_ch::Number::Channel1, unsafe { AnyPin::steal(gpio) });
            ch.configure(ledc_ch::config::Config {
                timer: timer_ref,
                duty_pct: duty,
                drive_mode: DriveMode::PushPull,
            })
            .map_err(|_| "LEDC PWM channel init failed")?;
            core::mem::forget(ledc);
            pwm.channel = Some((gpio, ch));
            Ok(prev_pin)
        })?;
        if let Some(prev) = prev_pin {
            release_pwm_pin(prev);
        }
    }

    #[cfg(feature = "chip-esp32p4")]
    {
        let prev_pin = P4_PWM.with(|p4| {
            // ESP32-P4 GPIO matrix output signal for MCPWM1 Channel 0 A.
            const SIG_PWM1_CH0_A: u16 = 95;
            const PWM_PERIOD: u16 = 1000;

            if !p4.initialized {
                let clkrst = peripherals::HP_SYS_CLKRST::regs();
                clkrst
                    .soc_clk_ctrl2()
                    .modify(|_, w| w.mcpwm1_apb_clk_en().set_bit());
                clkrst.peri_clk_ctrl20().modify(|_, w| unsafe {
                    w.mcpwm1_clk_src_sel()
                        .bits(0)
                        .mcpwm1_clk_div_num()
                        .bits(0)
                        .mcpwm1_clk_en()
                        .set_bit()
                });
                clkrst.hp_rst_en1().modify(|_, w| w.rst_en_pwm1().set_bit());
                clkrst
                    .hp_rst_en1()
                    .modify(|_, w| w.rst_en_pwm1().clear_bit());

                let pwm = peripherals::MCPWM1::regs();
                // Prescale down to ~1 MHz / 1000 ticks = 1 kHz PWM.
                pwm.clk_cfg()
                    .write(|w| unsafe { w.clk_prescale().bits(159) });
                pwm.clk().write(|w| w.en().set_bit());
                pwm.timer(0).cfg0().write(|w| unsafe {
                    w.prescale()
                        .bits(0)
                        .period()
                        .bits(PWM_PERIOD)
                        .period_upmethod()
                        .bits(0)
                });
                pwm.operator_timersel()
                    .write(|w| unsafe { w.operator0_timersel().bits(0) });
                pwm.timer(0)
                    .cfg1()
                    .write(|w| unsafe { w.start().bits(2).mod_().bits(1) });
                p4.initialized = true;
            }

            let pwm = peripherals::MCPWM1::regs();
            let cmp = ((duty as u32) * (PWM_PERIOD as u32) / 100) as u16;
            if duty == 0 {
                pwm.ch(0)
                    .gen_(0)
                    .write(|w| unsafe { w.utez().bits(1).utea().bits(1) });
                pwm.ch(0).gen_tstmp_a().write(|w| unsafe { w.a().bits(0) });
            } else if duty >= 100 {
                pwm.ch(0)
                    .gen_(0)
                    .write(|w| unsafe { w.utez().bits(2).utea().bits(2) });
                pwm.ch(0)
                    .gen_tstmp_a()
                    .write(|w| unsafe { w.a().bits(PWM_PERIOD) });
            } else {
                // High at timer=0 (utez=2), Low at timer=cmp (utea=1).
                pwm.ch(0)
                    .gen_(0)
                    .write(|w| unsafe { w.utez().bits(2).utea().bits(1) });
                pwm.ch(0)
                    .gen_tstmp_a()
                    .write(|w| unsafe { w.a().bits(cmp) });
            }

            let mut prev_pin = None;
            if p4.active_pin != Some(gpio) {
                prev_pin = p4.active_pin;
                let out = Output::new(unsafe { AnyPin::steal(gpio) }, Level::Low, OutputConfig::default());
                core::mem::forget(out);
                let gpio_regs = peripherals::GPIO::regs();
                gpio_regs
                    .func_out_sel_cfg(gpio as usize)
                    .modify(|_, w| unsafe { w.out_sel().bits(SIG_PWM1_CH0_A) });
                p4.active_pin = Some(gpio);
            }
            prev_pin
        });
        if let Some(prev) = prev_pin {
            release_pwm_pin(prev);
        }
    }

    STORE.with(|s| {
        s.states[idx] = PinState {
            mode: PinMode::Pwm,
            high: duty > 0,
            adc_raw: ((duty as u32) * 4095 / 100) as u16,
            adc_mv: ((duty as u32) * 3300 / 100) as u16,
            pwm_duty: duty,
        };
        s.last_pin = Some(gpio);
    });
    Ok(duty)
}

/// Drive all currently-output or PWM expansion pins LOW.
pub fn all_off() {
    let pins = BOARD.expansion_pins;
    for (idx, p) in pins.iter().take(MAX_EXPANSION_PINS).enumerate() {
        let was_active = STORE.with(|s| matches!(s.states[idx].mode, PinMode::Output | PinMode::Pwm));
        if was_active {
            let _ = write(p.gpio, false);
        }
    }
}
