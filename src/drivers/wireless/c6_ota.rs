//! Build-time embedded ESP-Hosted firmware update for the ESP32-C6 coprocessor.

use crate::drivers::wifi;

const C6_FIRMWARE_IMAGE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tools/c6-firmware/esp32c6-sdio/network_adapter.bin"
));

/// Update only the ESP-Hosted `ng-1.0.6` firmware this image was built for.
pub fn update<F>(progress: F) -> Result<(), &'static str>
where
    F: FnMut(usize, usize),
{
    if wifi::is_scanning() || crate::drivers::ble::is_scanning() {
        return Err("stop Wi-Fi and BLE scans before C6 OTA");
    }
    let version = wifi::get_fw_version()?;
    if (version.major, version.minor, version.patch) != (1, 0, 6) {
        return Err("C6 OTA requires ESP-Hosted firmware v1.0.6");
    }
    wifi::ota_update(C6_FIRMWARE_IMAGE, progress)
}
