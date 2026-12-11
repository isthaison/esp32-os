#!/usr/bin/env bash
# Flash the whole ESP32-P4-Function-EV board in one command:
#   1. ESP32-C6 co-processor (ESP-Hosted firmware). By default this uses
#      Espressif's official esp-serial-flasher over the existing SDIO link
#      (tools/c6-bootstrap, temporary ESP-IDF app). The J2/UART esptool path
#      is available as a fallback.
#   2. ESP32-P4 application (through its USB Serial/JTAG or UART port)
#
# The default SDIO path needs exactly one jumper wire:
#   J2 pin 6 (C6_IO9 / BOOT)  ->  J1 pin 33 (GPIO48)
#
# In combined mode the C6 bootstrap is flashed first, then the Rust firmware is
# flashed over it, so the P4 never drives C6_CHIP_PU while the flasher owns it.
#
# Usage:
#   bash tools/flash-all.sh                          # C6 via SDIO + P4
#   bash tools/flash-all.sh --c6-mode uart --c6-port /dev/ttyUSB1
#   bash tools/flash-all.sh --no-c6                  # P4 only
#   bash tools/flash-all.sh --no-p4                  # C6 only
#
# Environment defaults:
#   P4_PORT     P4 serial port          (default /dev/ttyUSB0)
#   C6_MODE     sdio or uart            (default sdio)
#   C6_PORT     C6 USB-UART port        (uart mode; default: esptool auto)
#   C6_TIMEOUT  SDIO provisioning limit (default 180 s)
#   P4_ELF      application ELF path    (default: cargo debug output)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

P4_PORT="${P4_PORT:-/dev/ttyUSB0}"
C6_MODE="${C6_MODE:-sdio}"
C6_PORT="${C6_PORT:-auto}"
C6_TIMEOUT="${C6_TIMEOUT:-180}"
P4_BAUD=921600
C6_BAUD=460800
P4_ELF="${P4_ELF:-$HOME/.cache/esp32-os-target/riscv32imafc-unknown-none-elf/debug/esp32-os}"
BOOTLOADER="${P4_BOOTLOADER:-$HOME/.cache/esp32-os-target/bootloader-p4-v01.bin}"
PARTITION_TABLE="$ROOT/partitions/p4-function-ev.csv"

BUILD=1
DO_P4=1
DO_C6=1

usage() {
    cat <<'EOF'
Flash the ESP32-C6 and the ESP32-P4 in one command.

The C6 is provisioned first, by default through Espressif's official
esp-serial-flasher over SDIO (needs one wire: J2.6 C6_IO9 -> J1.33 GPIO48).
Use --c6-mode uart for the J2/USB-UART + esptool fallback.

Usage:
  bash tools/flash-all.sh
  bash tools/flash-all.sh --c6-mode uart --c6-port /dev/ttyUSB1
  bash tools/flash-all.sh --p4-port /dev/ttyUSB0
  bash tools/flash-all.sh --no-c6          # P4 only
  bash tools/flash-all.sh --no-p4          # C6 only

Environment defaults:
  P4_PORT     P4 serial port          (default /dev/ttyUSB0)
  C6_MODE     sdio or uart            (default sdio)
  C6_PORT     C6 USB-UART port        (uart mode; default: esptool auto)
  C6_TIMEOUT  SDIO provisioning limit (default 180 s)
  P4_ELF      application ELF path    (default: cargo debug output)

Options:
  --p4-port PORT    P4 serial port              (default: $P4_PORT)
  --p4-baud N       P4 flash baud rate          (default: 921600)
  --c6-mode MODE    C6 path: sdio or uart       (default: $C6_MODE)
  --c6-port PORT    C6 USB-UART port (implies --c6-mode uart)
  --c6-baud N       C6 UART flash baud rate     (default: 460800)
  --c6-timeout N    SDIO provisioning timeout   (default: $C6_TIMEOUT)
  --elf PATH        P4 application ELF
  --no-build        Do not run `cargo build-p4` before flashing the P4
  --no-p4           Skip the P4
  --no-c6           Skip the C6
  -h, --help        Show this help
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --p4-port)    P4_PORT="${2:?missing value}"; shift 2 ;;
        --p4-baud)    P4_BAUD="${2:?missing value}"; shift 2 ;;
        --c6-mode)    C6_MODE="${2:?missing value}"; shift 2 ;;
        --c6-port)    C6_PORT="${2:?missing value}"; C6_MODE=uart; shift 2 ;;
        --c6-baud)    C6_BAUD="${2:?missing value}"; shift 2 ;;
        --c6-timeout) C6_TIMEOUT="${2:?missing value}"; shift 2 ;;
        --elf)        P4_ELF="${2:?missing value}"; shift 2 ;;
        --no-build)   BUILD=0; shift ;;
        --no-p4)      DO_P4=0; shift ;;
        --no-c6)      DO_C6=0; shift ;;
        -h|--help)    usage; exit 0 ;;
        *) echo "error: unknown option '$1' (try --help)" >&2; exit 2 ;;
    esac
done

if [ "$DO_P4" -eq 0 ] && [ "$DO_C6" -eq 0 ]; then
    echo "error: --no-p4 and --no-c6 leave nothing to do" >&2
    exit 2
fi

case "$C6_MODE" in
    sdio|uart) ;;
    *) echo "error: --c6-mode must be 'sdio' or 'uart', got '$C6_MODE'" >&2; exit 2 ;;
esac

if [ "$DO_C6" -eq 1 ] && [ "$C6_MODE" = "uart" ]; then
    if [ "$C6_PORT" != "auto" ] && [ "$C6_PORT" = "$P4_PORT" ]; then
        echo "error: P4 and C6 cannot share the same port ($P4_PORT)" >&2
        echo "       --c6-port must point at the USB-UART adapter wired to J2" >&2
        exit 2
    fi
fi

require_port() {
    if [ ! -e "$1" ]; then
        echo "error: serial port '$1' does not exist" >&2
        echo "       connected ports:" >&2
        ls /dev/ttyUSB* /dev/ttyACM* 2>/dev/null | sed 's/^/         /' >&2 || true
        exit 1
    fi
}

if [ "$DO_C6" -eq 1 ] && [ "$C6_MODE" = "uart" ] && [ "$C6_PORT" != "auto" ]; then
    require_port "$C6_PORT"
fi

# 1. C6 first (its bootstrap firmware temporarily replaces the P4 image).
C6_STATUS=0
STEP=0
TOTAL=$((DO_P4 + DO_C6))
if [ "$DO_C6" -eq 1 ]; then
    STEP=$((STEP + 1))
    if [ "$C6_MODE" = "sdio" ]; then
        echo "==> [$STEP/$TOTAL] Flashing ESP32-C6 via SDIO (esp-serial-flasher)"
        require_port "$P4_PORT"
        if [ "$DO_P4" -eq 1 ]; then
            bash "$ROOT/tools/flash-c6-sdio.sh" --no-restore \
                --p4-port "$P4_PORT" --p4-baud "$P4_BAUD" --timeout "$C6_TIMEOUT" \
                || C6_STATUS=$?
        else
            # C6-only: let the helper restore the Rust firmware when it is done.
            bash "$ROOT/tools/flash-c6-sdio.sh" \
                --p4-port "$P4_PORT" --p4-baud "$P4_BAUD" --timeout "$C6_TIMEOUT" \
                || C6_STATUS=$?
        fi
    else
        echo "==> [$STEP/$TOTAL] Flashing ESP32-C6 via J2 (esptool)"
        if [ "$C6_PORT" = "auto" ]; then
            python3 "$ROOT/tools/flash-c6.py" --baud "$C6_BAUD" || C6_STATUS=$?
        else
            python3 "$ROOT/tools/flash-c6.py" "$C6_PORT" --baud "$C6_BAUD" || C6_STATUS=$?
        fi
    fi
fi

# 2. Build and flash the P4. This also restores the Rust image after a failed
#    SDIO attempt, so the board is never left running the bootstrap firmware.
if [ "$DO_P4" -eq 1 ]; then
    STEP=$((STEP + 1))
    echo "==> [$STEP/$TOTAL] Flashing ESP32-P4 application"
    require_port "$P4_PORT"

    if [ "$BUILD" -eq 1 ]; then
        ( cd "$ROOT" && cargo build-p4 )
    fi

    [ -f "$P4_ELF" ] || { echo "error: ELF not found: $P4_ELF" >&2; exit 1; }
    [ -f "$BOOTLOADER" ] || { echo "error: bootloader not found: $BOOTLOADER" >&2; exit 1; }
    [ -f "$PARTITION_TABLE" ] || { echo "error: partition table not found: $PARTITION_TABLE" >&2; exit 1; }

    espflash flash \
        --chip esp32p4 \
        --port "$P4_PORT" \
        --baud "$P4_BAUD" \
        --min-chip-rev 0.0 \
        --bootloader "$BOOTLOADER" \
        --partition-table "$PARTITION_TABLE" \
        --non-interactive \
        "$P4_ELF"
fi

echo
if [ "$C6_STATUS" -ne 0 ]; then
    echo "Finished with C6 provisioning errors (exit $C6_STATUS)." >&2
    echo "If the SDIO path failed, fit the BOOT wire (J2.6 -> J1.33) or use:" >&2
    echo "  bash tools/flash-all.sh --c6-mode uart --c6-port /dev/ttyUSB1" >&2
    exit "$C6_STATUS"
fi

echo "Done. Reset the board if needed, then on the P4 console run:"
echo "  c6 status"
echo "  wifi scan"
