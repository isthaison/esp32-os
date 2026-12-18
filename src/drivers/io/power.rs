//! Battery & Power Management driver.
//!
//! On LilyGO T-Display-S3 Touch (`drv-battery-adc`):
//! - Reads real LiPo battery voltage on GPIO4 (ADC1_CH3) via 100k/100k (1:2) divider.
//! - Maps 3300..4200 mV to 0..100% and detects USB charging (>= 4220 mV).
//! On USB-powered boards without battery ADC: reports USB 5.0V cleanly.

use crate::kernel::sync::Mutex;

#[derive(Clone, Copy)]
pub struct PowerStatus {
    pub battery_mv: u16,
    pub battery_pct: u8,
    pub charging: bool,
    #[allow(dead_code)]
    pub usb_powered: bool,
    pub has_battery_adc: bool,
    pub power_save: bool,
}

static PRE_SAVE_BRIGHTNESS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(
    if cfg!(feature = "chip-esp32p4") { 50 } else { 90 },
);

impl PowerStatus {
    const fn default_usb() -> Self {
        Self {
            battery_mv: 5000,
            battery_pct: 100,
            charging: false,
            usb_powered: true,
            has_battery_adc: false,
            power_save: false,
        }
    }
}

static POWER: Mutex<PowerStatus> = Mutex::new(PowerStatus::default_usb());

#[cfg(feature = "drv-battery-adc")]
struct AdcHandle {
    adc: esp_hal::analog::adc::Adc<'static, esp_hal::peripherals::ADC1<'static>, esp_hal::Blocking>,
    pin: esp_hal::analog::adc::AdcPin<
        esp_hal::peripherals::GPIO4<'static>,
        esp_hal::peripherals::ADC1<'static>,
    >,
}

#[cfg(feature = "drv-battery-adc")]
static ADC_DEV: Mutex<Option<AdcHandle>> = Mutex::new(None);

/// Initialise real battery ADC on GPIO4 (LilyGO T-Display-S3 Touch: 1:2 voltage divider).
#[cfg(feature = "drv-battery-adc")]
pub fn init_t_display_battery(
    adc1: esp_hal::peripherals::ADC1<'static>,
    gpio4: esp_hal::peripherals::GPIO4<'static>,
) -> PowerStatus {
    use esp_hal::analog::adc::{Adc, AdcConfig, Attenuation};

    let mut cfg = AdcConfig::new();
    let pin = cfg.enable_pin(gpio4, Attenuation::_11dB);
    let adc = Adc::new(adc1, cfg);
    ADC_DEV.with(|slot| *slot = Some(AdcHandle { adc, pin }));
    POWER.with(|p| p.has_battery_adc = true);
    sample()
}

/// Sample battery voltage (if ADC is present) and return the latest [`PowerStatus`].
pub fn sample() -> PowerStatus {
    #[cfg(feature = "drv-battery-adc")]
    {
        let raw_opt = ADC_DEV.with(|slot| {
            let h = slot.as_mut()?;
            // Average 4 samples for clean voltage stability.
            let mut sum = 0u32;
            let mut ok = 0u32;
            for _ in 0..4 {
                if let Ok(v) = h.adc.read_oneshot(&mut h.pin) {
                    sum += v as u32;
                    ok += 1;
                }
            }
            if ok > 0 {
                Some((sum / ok) as u16)
            } else {
                None
            }
        });

        if let Some(raw) = raw_opt {
            // ESP32-S3 12-bit ADC at 11dB attenuation (~3100 mV full scale) * 2 (100k/100k divider).
            let pin_mv = (raw as u32 * 3100) / 4095;
            let bat_mv = (pin_mv * 2).min(5200) as u16;
            let charging = bat_mv >= 4220;
            let usb_powered = bat_mv >= 4220;
            let pct = mv_to_lipo_pct(bat_mv);
            POWER.with(|p| {
                p.battery_mv = bat_mv;
                p.battery_pct = pct;
                p.charging = charging;
                p.usb_powered = usb_powered;
                p.has_battery_adc = true;
            });
        }
    }
    POWER.with(|p| *p)
}

#[cfg(feature = "drv-battery-adc")]
fn mv_to_lipo_pct(mv: u16) -> u8 {
    if mv <= 3300 {
        0
    } else if mv >= 4200 {
        100
    } else {
        (((mv - 3300) as u32 * 100) / 900) as u8
    }
}

pub fn status() -> PowerStatus {
    POWER.with(|p| *p)
}

pub fn toggle_power_save() -> bool {
    let next = POWER.with(|p| {
        p.power_save = !p.power_save;
        p.power_save
    });
    #[cfg(feature = "has-display")]
    {
        if next {
            let cur = crate::gui::brightness().clamp(10, 100);
            if cur > 30 {
                PRE_SAVE_BRIGHTNESS.store(cur, core::sync::atomic::Ordering::Relaxed);
            }
            crate::gui::set_brightness(30);
        } else {
            let restore = PRE_SAVE_BRIGHTNESS
                .load(core::sync::atomic::Ordering::Relaxed)
                .clamp(10, 100);
            crate::gui::set_brightness(restore);
        }
    }
    next
}

pub fn reboot() {
    #[cfg(feature = "baremetal")]
    esp_hal::system::software_reset();
}
