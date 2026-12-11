#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python3 "$ROOT/tools/flash-c6.py" --download-only
cd "$ROOT"
cargo build-p4-ota "$@"
