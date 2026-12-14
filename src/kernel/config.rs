//! Persistent OS configuration stored in internal Flash (last 4 KiB sector of NVS partition).

use crate::kernel::sync::Mutex;

const MAGIC: u32 = 0x4553_5033; // "ESP3"
const VERSION: u16 = 2;
#[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
const FLASH_OFFSET: u32 = 0x0000_E000;

#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct OsConfigV1 {
    magic: u32,
    version: u16,
    wifi_enabled: u8,
    wifi_auto: u8,
    wifi_ssid_len: u8,
    wifi_pass_len: u8,
    ble_enabled: u8,
    ble_discoverable: u8,
    theme_mode: u8,
    accent: u8,
    brightness: u8,
    lang: u8,
    wifi_ssid: [u8; 32],
    wifi_pass: [u8; 64],
    checksum: u32,
}

#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub struct OsConfig {
    pub magic: u32,
    pub version: u16,
    pub wifi_enabled: u8,
    pub wifi_auto: u8,
    pub wifi_ssid_len: u8,
    pub wifi_pass_len: u8,
    pub ble_enabled: u8,
    pub ble_discoverable: u8,
    pub theme_mode: u8,
    pub accent: u8,
    pub brightness: u8,
    pub lang: u8,
    pub wifi_ssid: [u8; 32],
    pub wifi_pass: [u8; 64],
    pub tz_offset_hours: i8,
    pub use_24h: u8,
    pub alarm_enabled: u8,
    pub alarm_hour: u8,
    pub alarm_min: u8,
    pub _pad: [u8; 3],
    pub checksum: u32,
}

impl OsConfig {
    pub const fn default_cfg() -> Self {
        Self {
            magic: MAGIC,
            version: VERSION,
            wifi_enabled: 1,
            wifi_auto: 1,
            wifi_ssid_len: 0,
            wifi_pass_len: 0,
            ble_enabled: 1,
            ble_discoverable: 0,
            theme_mode: 0,
            accent: 0,
            brightness: if cfg!(feature = "chip-esp32p4") { 50 } else { 90 },
            lang: 0,
            wifi_ssid: [0; 32],
            wifi_pass: [0; 64],
            tz_offset_hours: 7, // UTC+7 (Vietnam)
            use_24h: 1,         // 24h default
            alarm_enabled: 0,
            alarm_hour: 7,
            alarm_min: 0,
            _pad: [0; 3],
            checksum: 0,
        }
    }

    pub fn ssid_str(&self) -> &str {
        let n = (self.wifi_ssid_len as usize).min(self.wifi_ssid.len());
        core::str::from_utf8(&self.wifi_ssid[..n]).unwrap_or("")
    }

    pub fn pass_str(&self) -> &str {
        let n = (self.wifi_pass_len as usize).min(self.wifi_pass.len());
        core::str::from_utf8(&self.wifi_pass[..n]).unwrap_or("")
    }

    fn compute_checksum(&self) -> u32 {
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (self as *const Self) as *const u8,
                core::mem::size_of::<Self>() - 4,
            )
        };
        let mut h: u32 = 0x811C_9DC5;
        for &b in bytes {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        h
    }
}

static CONFIG: Mutex<OsConfig> = Mutex::new(OsConfig::default_cfg());
#[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
static FLASH_DEV: Mutex<Option<esp_storage::FlashStorage<'static>>> = Mutex::new(None);

/// Execute `f` with the shared `FlashStorage` handle (lazily initialized).
#[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
pub fn with_flash<R>(f: impl FnOnce(&mut esp_storage::FlashStorage<'static>) -> R) -> R {
    FLASH_DEV.with(|slot| {
        if slot.is_none() {
            let flash = unsafe {
                esp_storage::FlashStorage::new(esp_hal::peripherals::FLASH::steal())
                    .multicore_ignore()
            };
            *slot = Some(flash);
        }
        f(slot.as_mut().unwrap())
    })
}

pub fn current() -> OsConfig {
    CONFIG.with(|c| *c)
}

pub fn load() -> OsConfig {
    #[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
    {
        use esp_hal::peripherals::FLASH;
        use esp_storage::FlashStorage;

        let mut raw = [0u8; core::mem::size_of::<OsConfig>()];
        let mut flash = unsafe { FlashStorage::new(FLASH::steal()).multicore_ignore() };
        let res = flash.read(FLASH_OFFSET, &mut raw);
        FLASH_DEV.with(|slot| *slot = Some(flash));
        if res.is_ok() {
            let cfg = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const OsConfig) };
            if cfg.magic == MAGIC && cfg.version == VERSION && cfg.checksum == cfg.compute_checksum() {
                crate::kernel::time::set_tz_offset_hours(cfg.tz_offset_hours);
                crate::kernel::time::set_use_24h(cfg.use_24h != 0);
                CONFIG.with(|c| *c = cfg);
                return cfg;
            }
            // Migrate v1 config cleanly without losing saved Wi-Fi / BLE / Theme settings.
            let v1 = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const OsConfigV1) };
            if v1.magic == MAGIC && v1.version == 1 {
                let mut migrated = OsConfig::default_cfg();
                migrated.wifi_enabled = v1.wifi_enabled;
                migrated.wifi_auto = v1.wifi_auto;
                migrated.wifi_ssid_len = v1.wifi_ssid_len;
                migrated.wifi_pass_len = v1.wifi_pass_len;
                migrated.ble_enabled = v1.ble_enabled;
                migrated.ble_discoverable = v1.ble_discoverable;
                migrated.theme_mode = v1.theme_mode;
                migrated.accent = v1.accent;
                migrated.brightness = v1.brightness;
                migrated.lang = v1.lang;
                migrated.wifi_ssid = v1.wifi_ssid;
                migrated.wifi_pass = v1.wifi_pass;
                save_inner(&mut migrated);
                crate::kernel::time::set_tz_offset_hours(migrated.tz_offset_hours);
                crate::kernel::time::set_use_24h(migrated.use_24h != 0);
                CONFIG.with(|c| *c = migrated);
                return migrated;
            }
        }
    }
    let def = OsConfig::default_cfg();
    CONFIG.with(|c| *c = def);
    def
}

fn save_inner(cfg: &mut OsConfig) {
    cfg.magic = MAGIC;
    cfg.version = VERSION;
    cfg.checksum = cfg.compute_checksum();
    #[cfg(any(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
    {
        let raw = unsafe {
            core::slice::from_raw_parts(
                (cfg as *const OsConfig) as *const u8,
                core::mem::size_of::<OsConfig>(),
            )
        };
        FLASH_DEV.with(|slot| {
            if let Some(flash) = slot.as_mut() {
                if let Err(e) = flash.write(FLASH_OFFSET, raw) {
                    crate::kprintln!("config: write err {:?}", e);
                }
            }
        });
    }
    crate::kernel::events::publish(crate::kernel::events::KernelEvent::ConfigSaved);
}

pub fn set_wifi_credentials(ssid: &str, pass: &str) {
    CONFIG.with(|c| {
        c.wifi_enabled = 1;
        c.wifi_auto = 1;
        c.wifi_ssid = [0; 32];
        let slen = ssid.len().min(32);
        c.wifi_ssid[..slen].copy_from_slice(&ssid.as_bytes()[..slen]);
        c.wifi_ssid_len = slen as u8;

        c.wifi_pass = [0; 64];
        let plen = pass.len().min(64);
        c.wifi_pass[..plen].copy_from_slice(&pass.as_bytes()[..plen]);
        c.wifi_pass_len = plen as u8;
        save_inner(c);
    });
}

pub fn set_wifi_enabled(enabled: bool) {
    CONFIG.with(|c| {
        c.wifi_enabled = if enabled { 1 } else { 0 };
        save_inner(c);
    });
}

pub fn set_ble(enabled: bool, discoverable: bool) {
    CONFIG.with(|c| {
        c.ble_enabled = if enabled { 1 } else { 0 };
        c.ble_discoverable = if discoverable { 1 } else { 0 };
        save_inner(c);
    });
}

pub fn set_theme(mode: u8, accent: u8) {
    CONFIG.with(|c| {
        c.theme_mode = mode;
        c.accent = accent;
        save_inner(c);
    });
}

pub fn set_brightness(brightness: u8) {
    CONFIG.with(|c| {
        c.brightness = brightness;
        save_inner(c);
    });
}

pub fn set_lang(lang: u8) {
    CONFIG.with(|c| {
        c.lang = lang;
        save_inner(c);
    });
}

pub fn set_clock_prefs(tz_offset_hours: i8, use_24h: bool) {
    let tz = tz_offset_hours.clamp(-12, 14);
    crate::kernel::time::set_tz_offset_hours(tz);
    crate::kernel::time::set_use_24h(use_24h);
    CONFIG.with(|c| {
        c.tz_offset_hours = tz;
        c.use_24h = if use_24h { 1 } else { 0 };
        save_inner(c);
    });
}

pub fn set_alarm(enabled: bool, hour: u8, min: u8) {
    CONFIG.with(|c| {
        c.alarm_enabled = if enabled { 1 } else { 0 };
        c.alarm_hour = hour % 24;
        c.alarm_min = min % 60;
        save_inner(c);
    });
}

pub fn reset() {
    CONFIG.with(|c| {
        *c = OsConfig::default_cfg();
        save_inner(c);
    });
}
