//! Network & wireless drivers: ESP32-C6 ESP-Hosted SDIO (Wi-Fi/BLE/OTA),
//! ESP32-P4 wired RMII Ethernet, and native ESP32-S3 radio.

#[cfg(any(feature = "drv-net-c6", feature = "drv-eth-p4", feature = "drv-wifi-s3"))]
pub mod http;

#[cfg(feature = "drv-eth-p4")]
pub mod eth_p4;

#[cfg(feature = "chip-esp32p4")]
pub mod c6_link;

#[cfg(feature = "chip-esp32p4")]
pub mod wifi_c6;

#[cfg(feature = "drv-net-c6")]
pub mod net_c6;

#[cfg(feature = "chip-esp32p4")]
pub mod ble_c6;

#[cfg(feature = "drv-wifi-s3")]
pub mod wifi_s3;

#[cfg(feature = "drv-wifi-s3")]
pub mod net_s3;

#[cfg(feature = "drv-ble-s3")]
pub mod ble_s3;
