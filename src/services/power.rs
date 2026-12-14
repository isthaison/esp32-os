//! Power & board telemetry OS service (`power:*`, `{battery}`, `{board}`, `{uptime}`, `{heap}`, `{ip}`).

use core::fmt::Write;

use crate::kernel::{heap, time};

use super::OsService;

pub struct PowerService;

impl OsService for PowerService {
    fn name(&self) -> &'static str {
        "power"
    }

    fn kind(&self) -> &'static str {
        "system"
    }

    fn detail(&self) -> &'static str {
        "Battery, uptime & reboot"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "battery" => {
                let st = crate::drivers::power::status();
                let _ = write!(
                    out,
                    "{}% ({})",
                    st.battery_pct,
                    if st.charging { "Charging" } else { "Battery/USB" }
                );
                true
            }
            "board" => {
                let _ = out.write_str(crate::board::BOARD.short_name);
                true
            }
            "uptime" => {
                let _ = write!(out, "{}", time::seconds());
                true
            }
            "heap" => {
                let st = heap::stats();
                let _ = write!(out, "{} / {} B", st.used, st.total);
                true
            }
            "ip" => {
                #[cfg(feature = "drv-net-c6")]
                let ip = crate::drivers::net_c6::ip_addr();
                #[cfg(all(not(feature = "drv-net-c6"), feature = "drv-wifi-s3"))]
                let ip = crate::drivers::net_s3::ip_addr();
                #[cfg(not(any(feature = "drv-net-c6", feature = "drv-wifi-s3")))]
                let ip: Option<[u8; 4]> = None;
                if let Some([a, b, c, d]) = ip {
                    let _ = write!(out, "{}.{}.{}.{}", a, b, c, d);
                } else {
                    let _ = out.write_str("offline");
                }
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        match cmd {
            "reboot" => crate::platform::reboot(),
            _ => None,
        }
    }
}
