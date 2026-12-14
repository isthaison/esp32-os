//! Network & radio capability provider (`net:*`, `{wifi}`, `{ble}`).

use core::fmt::Write;

use super::AppProvider;
use super::super::canvas::FmtBuf;
use super::super::{Screen, set_screen};

pub struct NetProvider;

impl AppProvider for NetProvider {
    fn namespace(&self) -> &'static str {
        "net"
    }

    fn resolve_var(&self, tag: &str, out: &mut FmtBuf<96>) -> bool {
        match tag {
            "wifi" => {
                #[cfg(feature = "drv-net-c6")]
                let ip = crate::drivers::net_c6::ip_addr();
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let ip = crate::drivers::net_s3::ip_addr();
                #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
                let ip: Option<[u8; 4]> = None;
                if let Some([a, b, c, d]) = ip {
                    let _ = write!(out, "{}.{}.{}.{}", a, b, c, d);
                } else {
                    let _ = out.write_str("Disconnected");
                }
                true
            }
            "ble" => {
                let _ = out.write_str("Ready");
                true
            }
            _ => false,
        }
    }

    fn handle_action(&self, cmd: &str) -> Option<&'static str> {
        match cmd {
            "wifi" => {
                set_screen(Screen::Wifi);
                None
            }
            "ble" => {
                set_screen(Screen::Bluetooth);
                None
            }
            "store" => {
                set_screen(Screen::Store);
                None
            }
            _ => None,
        }
    }
}
