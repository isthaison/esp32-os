#!/usr/bin/env bash
# Automatically locate and flash ESP-Hosted-MCU firmware onto the
# ESP32-C6 co-processor of ESP32-P4-Function-EV through ESP-Prog J2.
#
# Usage:
#   bash tools/flash-c6.sh
#   bash tools/flash-c6.sh /dev/ttyUSB1 [baud]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 "$ROOT/tools/flash-c6.py" "$@"
