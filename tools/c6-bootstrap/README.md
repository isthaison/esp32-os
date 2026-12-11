# C6 SDIO bootstrap (temporary ESP-IDF app)

This project provisions the onboard **ESP32-C6** with ESP-Hosted firmware over
the **SDIO bus that is already wired to the ESP32-P4**, instead of using a
USB-UART adapter on the J2 programming header. It exists only to flash the C6;
afterwards the normal Rust firmware is flashed back to the P4.

It uses Espressif's official
[`esp-serial-flasher`](https://github.com/espressif/esp-serial-flasher)
component (SDIO port, ESP32-C6 supported), so the ROM/stub protocol, chip
detection, block writes and MD5 verification are all handled by Espressif code.

## Why a separate project

`esp-serial-flasher` is a C library for ESP-IDF. The P4 runs the Rust kernel, so
the flasher cannot be linked into it directly. This small ESP-IDF app is used as
a one-shot "bootstrap": build it, flash it with `idf.py`, let it flash the C6,
then restore the Rust firmware.

## Hardware

Only **one extra wire** is needed, because the C6 SDIO lines are already routed
to the P4:

| Signal | C6 side | P4 side |
| ------ | ------- | ------- |
| `C6_IO9` (BOOT) | J2 pin 6 | J1 pin 33 = **GPIO48** |
| `C6_EN` (RESET) | already wired | GPIO54 |
| SDIO CLK/CMD/D0..D3 | already wired | GPIO18 / GPIO19 / GPIO14..17 |

GPIO48 is J1 pin 33 (`CNN_GPIO48`) and is otherwise unused on this board. If you
prefer another free GPIO (e.g. GPIO45/46/47), change `CONFIG_C6_BOOT_GPIO` in
`main/Kconfig.projbuild` or run `idf.py menuconfig`.

The C6 is put into **SDIO download mode** by holding IO9 low while resetting it,
exactly like J2/ESP-Prog would.

## Build and run

The simplest path is the helper at the repository root:

```sh
bash tools/flash-c6-sdio.sh
```

It downloads the ESP-Hosted images if needed, builds and flashes this project,
watches the console for `C6_PROVISION_OK`, then reflashes the Rust firmware with
`tools/flash-all.sh --no-c6`.

Manual flow:

```sh
# 1. ESP-IDF environment (>= 5.5, ESP32-P4 target)
source ~/.espressif/tools/activate_idf_v6.1.1.sh

# 2. ESP-Hosted images (gitignored)
python3 tools/flash-c6.py --download-only

# 3. Build and flash the bootstrap to the P4
idf.py -C tools/c6-bootstrap -p /dev/ttyUSB0 -b 921600 flash

# 4. The app flashes the C6 and prints C6_PROVISION_OK when done.
#    Restore the Rust firmware:
bash tools/flash-all.sh --no-c6
```

## Expected console output

```
I (…) c6-bootstrap: ESP32-C6 SDIO bootstrap
I (…) c6-bootstrap: RESET=GPIO54  BOOT=GPIO48 (wire to J2 pin 6 / C6_IO9)
I (…) c6-bootstrap: Resetting the C6 into SDIO download mode...
I (…) c6-bootstrap: Connected to ESP32-C6
I (…) c6-bootstrap: Flashing bootloader: 22496 bytes at 0x00000
...
I (…) c6-bootstrap: Verified network_adapter
I (…) c6-bootstrap: C6_PROVISION_OK: ESP-Hosted installed on the ESP32-C6
```

After restoring the Rust firmware, `c6 status`, `wifi scan` and `ble scan`
should work. Later C6 updates can use the no-wire SDIO OTA path (`c6 ota`) as
described in `tools/c6-firmware/README.md`.

## Notes and troubleshooting

- This project is preconfigured for the ESP32-P4 **v0.1** silicon on the
  Function-EV board (`CONFIG_ESP32P4_SELECTS_REV_LESS_V3` +
  `CONFIG_ESP32P4_REV_MIN_1`). Do not remove those options or the temporary
  firmware will refuse to boot on this board.
- If connection times out, check the single BOOT wire and that the C6 module is
  seated. A marginal USB supply can brown out the board when the C6 radio
  calibrates; use a stable 5 V source.
- SDIO CMD/D0 may need pull-ups depending on the board revision; the
  Function-EV board normally has them for the ESP-Hosted link.
- To re-run provisioning later, flash this bootstrap again (it is idempotent).
- The embedded images come from `tools/c6-firmware/esp32c6-sdio/` and are copied
  into the build directory by `main/CMakeLists.txt`.
