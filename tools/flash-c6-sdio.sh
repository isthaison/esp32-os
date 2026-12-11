#!/usr/bin/env bash
# Provision the onboard ESP32-C6 with ESP-Hosted firmware over SDIO, using the
# temporary ESP-IDF "bootstrap" firmware in tools/c6-bootstrap.
#
# Flow:
#   1. make sure the ESP-Hosted images are present
#   2. build + flash the bootstrap firmware to the P4 (idf.py)
#   3. watch the P4 console until the C6 is flashed and verified
#   4. rebuild + flash the normal Rust firmware back to the P4
#
# Hardware: only ONE extra wire is required, from C6 IO9 (J2 pin 6) to a free
# P4 GPIO (default GPIO48 = J1 pin 33). The C6 SDIO bus is already wired.
#
# Usage:
#   bash tools/flash-c6-sdio.sh
#   bash tools/flash-c6-sdio.sh --p4-port /dev/ttyUSB0
#   bash tools/flash-c6-sdio.sh --no-restore     # keep the bootstrap firmware
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
P4_PORT="${P4_PORT:-/dev/ttyUSB0}"
P4_BAUD="${P4_BAUD:-921600}"
RESTORE=1
WATCH_TIMEOUT="${WATCH_TIMEOUT:-300}"

usage() {
    cat <<'EOF'
Provision the ESP32-C6 over SDIO through a temporary ESP-IDF bootstrap app.

Usage:
  bash tools/flash-c6-sdio.sh [options]

Options:
  --p4-port PORT     P4 serial port           (default: $P4_PORT)
  --p4-baud N        P4 flash baud rate       (default: 921600)
  --no-restore       Do not reflash the Rust firmware afterwards
  --timeout N        Seconds to wait for the C6 (default: 300)
  -h, --help         Show this help

One jumper wire is required: J2 pin 6 (C6_IO9) -> J1 pin 33 (GPIO48).
If you used another P4 GPIO, change CONFIG_C6_BOOT_GPIO in
tools/c6-bootstrap/main/Kconfig.projbuild (or `idf.py menuconfig`).
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --p4-port)  P4_PORT="${2:?missing value}"; shift 2 ;;
        --p4-baud)  P4_BAUD="${2:?missing value}"; shift 2 ;;
        --no-restore) RESTORE=0; shift ;;
        --timeout)  WATCH_TIMEOUT="${2:?missing value}"; shift 2 ;;
        -h|--help)  usage; exit 0 ;;
        *) echo "error: unknown option '$1' (try --help)" >&2; exit 2 ;;
    esac
done

if [ ! -e "$P4_PORT" ]; then
    echo "error: serial port '$P4_PORT' does not exist" >&2
    ls /dev/ttyUSB* /dev/ttyACM* 2>/dev/null | sed 's/^/       /' >&2 || true
    exit 1
fi

echo "==> [1/3] Checking ESP-Hosted images"
python3 "$ROOT/tools/flash-c6.py" --download-only

echo "==> [2/3] Building and flashing the C6 bootstrap firmware"
if ! command -v idf.py >/dev/null 2>&1; then
    activation="${IDF_ACTIVATE:-}"
    if [ -z "$activation" ]; then
        # Newest EIM-installed ESP-IDF activation script, if any.
        activation="$(ls -1t "$HOME"/.espressif/tools/activate_idf_*.sh 2>/dev/null | head -n1 || true)"
    fi
    if [ -z "$activation" ] || [ ! -f "$activation" ]; then
        echo "error: idf.py not found and no ESP-IDF activation script located." >&2
        echo "       Install ESP-IDF (>= 5.5) or set IDF_ACTIVATE=/path/to/activate_idf_*.sh" >&2
        exit 1
    fi
    echo "    using ESP-IDF from $activation"
    set +u
    # shellcheck disable=SC1090
    source "$activation"
    set -u
fi

idf.py -C "$ROOT/tools/c6-bootstrap" -p "$P4_PORT" -b "$P4_BAUD" flash

echo "==> [3/3] Waiting for the C6 provisioning result on $P4_PORT"
set +e
python3 - "$P4_PORT" "$WATCH_TIMEOUT" <<'PY'
import sys
import time

import serial

port, timeout = sys.argv[1], float(sys.argv[2])
ser = serial.Serial(port, 115200, timeout=1)
deadline = time.time() + timeout
status = None
interesting = (
    "Flashing ",
    "Verified ",
    "Connected to ESP32-C6",
    "Resetting the C6",
    "C6_PROVISION_",
    "E (",
    "ESP-ROM",
)

try:
    while time.time() < deadline:
        line = ser.readline().decode("utf-8", "replace").rstrip()
        if not line:
            continue
        if "C6_PROVISION_OK" in line:
            print(line)
            status = 0
            break
        if "C6_PROVISION_FAIL" in line:
            print(line)
            status = 1
            break
        if any(marker in line for marker in interesting):
            print(line)
finally:
    ser.close()

if status is None:
    print("error: timed out waiting for C6_PROVISION_* on the console", file=sys.stderr)
    sys.exit(2)
sys.exit(status)
PY
WATCH_STATUS=$?
set -e

if [ "$WATCH_STATUS" -ne 0 ]; then
    echo
    echo "C6 provisioning failed (exit $WATCH_STATUS). Check:" >&2
    echo "  - jumper J2 pin 6 (C6_IO9) -> J1 pin 33 (GPIO48), or CONFIG_C6_BOOT_GPIO" >&2
    echo "  - the board is powered from a stable 5 V supply" >&2
    echo "  - SDIO pull-ups / the C6 module is seated" >&2
fi

if [ "$RESTORE" -eq 1 ]; then
    echo "==> Restoring the Rust firmware on the P4"
    bash "$ROOT/tools/flash-all.sh" --no-c6 --p4-port "$P4_PORT" --p4-baud "$P4_BAUD"
else
    echo
    echo "Bootstrap firmware left running. Restore the Rust firmware with:"
    echo "  bash tools/flash-all.sh --no-c6 --p4-port $P4_PORT"
fi

if [ "$WATCH_STATUS" -ne 0 ]; then
    exit "$WATCH_STATUS"
fi
