# ESP32-C6 co-processor firmware (ESP32-P4-Function-EV)

The ESP32-P4 has **no Wi-Fi or Bluetooth radio**. On this board both are
provided by the onboard **ESP32-C6-MINI-1**, connected to the P4 through
SDIO (slot 1: CLK `GPIO18`, CMD `GPIO19`, D0..D3 `GPIO14..17`, EN `GPIO54`,
wakeup `GPIO6`).

For the P4 to use the C6, the C6 must run **ESP-Hosted-MCU co-processor
firmware**. The P4 kernel (`src/drivers/c6_link.rs`) talks to it over SDIO and
speaks the ESP-Hosted RPC/HCI protocols (`src/drivers/wifi.rs`,
`src/drivers/ble.rs`).

A blank C6, or one running AT/other firmware, does not implement the SDIO
slave and never answers `CMD5`, which shows up at boot as:

```
c6: SDIO unavailable (ESP32-C6 did not respond to SDIO CMD5)
wifi: C6 SDIO link is not ready (try 'c6 reset')
```

## Flash it

The C6 can be provisioned in two ways. The **SDIO bootstrap** uses Espressif's
official [`esp-serial-flasher`](https://github.com/espressif/esp-serial-flasher)
library running on the P4 and needs only **one jumper wire**. The **J2
USB-UART** method is the fallback: it works even when the C6 does not answer
SDIO (blank chip, AT firmware, damaged link), but needs its own adapter because
the C6 UART is not routed to the P4's USB bridge.

### Option A: SDIO bootstrap with esp-serial-flasher (recommended)

The C6 SDIO bus is already wired to the P4, and `esp-serial-flasher` supports
the ESP32-C6 over SDIO. A temporary ESP-IDF app in `tools/c6-bootstrap/` uses it
to provision the C6, then the Rust firmware is flashed back.

Only **one jumper wire** is required, to put the C6 in download mode:

```
J2 pin 6 (C6_IO9 / BOOT)  ->  J1 pin 33 (GPIO48)
```

Then run:

```sh
bash tools/flash-c6-sdio.sh
```

The script builds/flashes the bootstrap with `idf.py`, watches the console for
`C6_PROVISION_OK`, and finally rebuilds and flashes the Rust firmware. Use
`--no-restore` to keep the bootstrap running, or `--help` for the other options.
If you wire a different P4 GPIO, change `CONFIG_C6_BOOT_GPIO` in
`tools/c6-bootstrap/main/Kconfig.projbuild` (or `idf.py menuconfig`).

> Power note: bringing the C6 out of reset draws a large inrush current while
> it calibrates its radio. On a marginal USB port this can brown out the whole
> board. Use a stable 5 V supply when flashing/resetting the C6.

After flashing, reset the board and check on the P4 console:

```
c6 status
wifi scan
ble scan
```

### Option B: USB-UART adapter on J2 (fallback)

J2 pinout (2x3 header):

| J2 pin | Signal | Connect to |
| ------ | ------ | ---------- |
| 1 | `C6_CHIP_PU` (EN) | USB-UART RTS (optional) |
| 2 | NC | – |
| 3 | `C6_U0TXD` | USB-UART **RX** |
| 4 | GND | USB-UART **GND** |
| 5 | `C6_U0RXD` | USB-UART **TX** |
| 6 | `C6_IO9` (BOOT) | USB-UART DTR (optional) |

Then run:

```sh
bash tools/flash-c6.sh
```

The script uses the Espressif-generated `flash_cmd` layout and invokes
`python -m esptool` with the C6 chip target and all four firmware images in one
`write_flash` operation. With no port argument, esptool selects the serial port
using the same automatic workflow as ESP-IDF. The `esp32c6` target prevents
writing these images to the P4. If more than one serial device is connected,
specify the C6 port:

```sh
bash tools/flash-c6.sh /dev/ttyUSB1
```

The script downloads the prebuilt ESP-Hosted `ng-1.0.6` firmware for
`esp32c6/sdio_only` on first use (into this directory; `*.bin` is gitignored).
Run it from an ESP-IDF environment, or use a Python environment with esptool
installed.

If RTS/DTR are not wired, hold `IO9` low, pulse `EN` low→high to enter download
mode, and run the same command.

### Flash the C6 and the P4 in one command

`tools/flash-all.sh` provisions the C6 first and then flashes the P4
(`cargo build-p4` + `espflash`):

```sh
bash tools/flash-all.sh
```

By default the C6 goes through the SDIO bootstrap (official
`esp-serial-flasher`), so the same single BOOT wire as Option A is required.
Use the J2 fallback explicitly when no wire is fitted:

```sh
bash tools/flash-all.sh --c6-mode uart --c6-port /dev/ttyUSB1
```

The P4 image is always flashed last, so even a failed C6 attempt leaves the
board running the Rust firmware. Use `--no-c6` or `--no-p4` to run only one
side, and `--help` for all options.

## Update the C6 over SDIO

Once ESP-Hosted `ng-1.0.6` is already running and `c6 status` reports an
available link, the P4 can install the same `network_adapter.bin` over SDIO.
Build a P4 image with the C6 firmware embedded, flash that image to the P4 as
usual, then run `c6 ota` from its console:

```sh
bash tools/build-p4-ota.sh
```

The build helper downloads the ignored C6 firmware asset if needed but does not
flash the C6. The OTA command accepts only the expected v1.0.6 coprocessor
version and a valid ESP32-C6 image that fits the OTA partition. It reports
transfer progress; the C6 validates the image and reboots about five seconds
after `ota_end` succeeds. Do not interrupt power during the update. After the
reboot, check `c6 status`, `wifi scan`, and `ble scan` again.

This SDIO OTA path cannot provision a blank C6, replace AT/other firmware, or
repair a C6 that does not bring up the SDIO link. Use the J2 serial flashing
procedure above for initial provisioning or recovery.
