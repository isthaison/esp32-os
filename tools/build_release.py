#!/usr/bin/env python3
"""Build merged ESP32-OS release firmware images (.bin) and ESP Web Tools manifests
so users can flash directly from GitHub Pages via WebSerial (Chrome/Edge).

Usage:
  python3 tools/build_release.py --version v0.1.0 --boards all --out build/release
  python3 tools/build_release.py --version v0.1.0 --boards p4-function-ev,waveshare-s3-lcd-4-3,s3-lcd-ev-v1-5
  python3 tools/build_release.py --version v0.1.0 --boards all --publish
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGET_DIR = Path(
    os.environ.get("CARGO_TARGET_DIR", os.path.expanduser("~/.cache/esp32-os-target"))
)

RELEASE_BOARDS: list[dict[str, str]] = [
    {
        "id": "p4-function-ev",
        "name": "ESP32-P4-Function-EV",
        "chip": "esp32p4",
        "chipFamily": "ESP32-P4",
        "target": "riscv32imafc-unknown-none-elf",
        "feature": "board-p4-function-ev",
        "partition_table": "partitions/p4-function-ev.csv",
        "bootloader": "partitions/bootloader-p4-v01.bin",
        "flash_size": "16mb",
        "display": "7\" 1024×600 MIPI-DSI",
        "peripherals": "GT911 Touch, ES8311 Audio, SC2336 Camera, RMII Ethernet, ESP32-C6 Wi-Fi/BLE",
    },
    {
        "id": "waveshare-s3-lcd-4-3",
        "name": "Waveshare ESP32-S3-Touch-LCD-4.3",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-waveshare-s3-lcd-4-3",
        "partition_table": "partitions/waveshare-s3-lcd-4-3.csv",
        "bootloader": "",
        "flash_size": "8mb",
        "display": "4.3\" 800×480 RGB565",
        "peripherals": "GT911 Touch, CH422G, MicroSD, SRAM Bounce Buffer",
    },
    {
        "id": "s3-lcd-ev-v1-5",
        "name": "ESP32-S3-LCD-EV-Board v1.5",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-s3-lcd-ev-v1-5",
        "partition_table": "partitions/s3-lcd-ev-v1-5.csv",
        "bootloader": "",
        "flash_size": "16mb",
        "display": "480×480 RGB565",
        "peripherals": "FT5x06 Touch, TCA9554, ES8311/ES7210, Wi-Fi/BLE",
    },
    {
        "id": "p4-7b",
        "name": "Waveshare ESP32-P4-Module-DEV-KIT 7B",
        "chip": "esp32p4",
        "chipFamily": "ESP32-P4",
        "target": "riscv32imafc-unknown-none-elf",
        "feature": "board-waveshare-p4-7b",
        "partition_table": "partitions/waveshare-p4-7b.csv",
        "bootloader": "partitions/bootloader-p4-v01.bin",
        "flash_size": "16mb",
        "display": "7\" 1024×600 MIPI-DSI",
        "peripherals": "EK79007, GT911 Touch, ES8311 Audio, ESP32-C6 Wi-Fi/BLE",
    },
    {
        "id": "waveshare-p4-nano",
        "name": "Waveshare ESP32-P4-NANO",
        "chip": "esp32p4",
        "chipFamily": "ESP32-P4",
        "target": "riscv32imafc-unknown-none-elf",
        "feature": "board-waveshare-p4-nano",
        "partition_table": "partitions/waveshare-p4-nano.csv",
        "bootloader": "partitions/bootloader-p4-v01.bin",
        "flash_size": "16mb",
        "display": "UART Console (Headless)",
        "peripherals": "RMII Ethernet, C6 Wi-Fi/BLE, ES8311 Audio, PCF85063 RTC, SC2336 CSI",
    },
    {
        "id": "jc1060p470",
        "name": "Guition JC1060P470C",
        "chip": "esp32p4",
        "chipFamily": "ESP32-P4",
        "target": "riscv32imafc-unknown-none-elf",
        "feature": "board-guition-jc1060p470",
        "partition_table": "partitions/guition-jc1060p470.csv",
        "bootloader": "partitions/bootloader-p4-v01.bin",
        "flash_size": "16mb",
        "display": "7\" 1024×600 MIPI-DSI",
        "peripherals": "JD9165BA, GT911 Touch, ES8311 Audio, ESP32-C6 Wi-Fi/BLE",
    },
    {
        "id": "s3-lcd-7",
        "name": "Waveshare ESP32-S3-Touch-LCD-7",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-waveshare-s3-lcd-7",
        "partition_table": "partitions/waveshare-s3-lcd-4-3.csv",
        "bootloader": "",
        "flash_size": "16mb",
        "display": "7\" 800×480 RGB565",
        "peripherals": "GT911 Touch, CH422G, 8MB Octal PSRAM",
    },
    {
        "id": "t-display-s3-touch",
        "name": "LilyGO T-Display-S3 Touch",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-lilygo-t-display-s3-touch",
        "partition_table": "partitions/t-display-s3-touch.csv",
        "bootloader": "",
        "flash_size": "16mb",
        "display": "1.9\" 320×170 I80",
        "peripherals": "CST816S Touch, LiPo Battery ADC, Wi-Fi/BLE",
    },
    {
        "id": "s3-box-3",
        "name": "ESP32-S3-BOX-3",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-esp32-s3-box-3",
        "partition_table": "partitions/s3-box-3.csv",
        "bootloader": "",
        "flash_size": "16mb",
        "display": "2.4\" 320×240 SPI",
        "peripherals": "ILI9342C, GT911 Touch, ES8311/ES7210 Audio, Wi-Fi/BLE",
    },
    {
        "id": "s3-8048s043",
        "name": "Sunton ESP32-8048S043",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-sunton-s3-8048s043",
        "partition_table": "partitions/sunton-s3-8048s043.csv",
        "bootloader": "",
        "flash_size": "16mb",
        "display": "4.3\" 800×480 RGB565",
        "peripherals": "GT911 Touch, 8MB Octal PSRAM",
    },
    {
        "id": "crowpanel-s3-7",
        "name": "Elecrow CrowPanel 7\" ESP32-S3",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-crowpanel-s3-7",
        "partition_table": "partitions/waveshare-s3-lcd-4-3.csv",
        "bootloader": "",
        "flash_size": "16mb",
        "display": "7\" 800×480 RGB565",
        "peripherals": "GT911 Touch, Wi-Fi/BLE",
    },
    {
        "id": "s3-devkitc-1",
        "name": "ESP32-S3-DevKitC-1 (Headless)",
        "chip": "esp32s3",
        "chipFamily": "ESP32-S3",
        "target": "xtensa-esp32s3-none-elf",
        "feature": "board-s3-devkitc-1",
        "partition_table": "partitions/s3-devkitc-1.csv",
        "bootloader": "",
        "flash_size": "8mb",
        "display": "UART Console (Headless)",
        "peripherals": "USB-Serial, Flash /home & /apps",
    },
]


def load_export_esp_env() -> dict[str, str]:
    """Load ~/export-esp.sh environment variables if present (needed for Xtensa S3)."""
    env = os.environ.copy()
    export_sh = Path(os.path.expanduser("~/export-esp.sh"))
    if export_sh.is_file():
        res = subprocess.run(
            ["bash", "-lc", f"source '{export_sh}' && env -0"],
            capture_output=True,
            check=True,
        )
        for item in res.stdout.decode("utf-8", errors="ignore").split("\0"):
            if "=" in item:
                k, v = item.split("=", 1)
                env[k] = v
    return env


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def build_board(
    board: dict[str, str],
    out_dir: Path,
    version: str,
    profile: str,
    target_dir: Path,
    env: dict[str, str],
) -> dict:
    bid = board["id"]
    target = board["target"]
    chip = board["chip"]
    is_xtensa = target.startswith("xtensa-")

    cargo_cmd = ["cargo"]
    if is_xtensa:
        cargo_cmd.append("+esp")
    cargo_cmd += [
        "build",
        "--target",
        target,
        "--no-default-features",
        "--features",
        board["feature"],
    ]
    if profile == "release":
        cargo_cmd.append("--release")

    build_env = env.copy()
    build_env["CARGO_TARGET_DIR"] = str(target_dir)

    print(f"\n==> Building {bid} ({chip}, {profile})...")
    subprocess.run(cargo_cmd, cwd=REPO_ROOT, env=build_env, check=True)

    elf_path = target_dir / target / profile / "esp32-os"
    if not elf_path.is_file():
        raise FileNotFoundError(f"Expected ELF not found: {elf_path}")

    bin_name = f"esp32-os-{bid}.bin"
    bin_path = out_dir / bin_name

    espflash_cmd = [
        "espflash",
        "save-image",
        "--chip",
        chip,
        "--merge",
        "--skip-padding",
        "--flash-size",
        board["flash_size"],
        "--partition-table",
        str(REPO_ROOT / board["partition_table"]),
    ]
    if chip == "esp32p4":
        espflash_cmd += ["--min-chip-rev", "0.0"]
    if board["bootloader"]:
        bl_path = REPO_ROOT / board["bootloader"]
        if bl_path.is_file():
            espflash_cmd += ["--bootloader", str(bl_path)]
    espflash_cmd += [str(elf_path), str(bin_path)]

    print(f"==> Packaging merged image: {bin_name}")
    subprocess.run(espflash_cmd, cwd=REPO_ROOT, env=build_env, check=True)

    size_b = bin_path.stat().st_size
    digest = sha256_file(bin_path)

    manifest_name = f"manifest-{bid}.json"
    manifest = {
        "name": f"ESP32-OS — {board['name']}",
        "version": version.lstrip("v"),
        "new_install_prompt_erase": True,
        "builds": [
            {
                "chipFamily": board["chipFamily"],
                "parts": [
                    {
                        "path": bin_name,
                        "offset": 0,
                    }
                ],
            }
        ],
    }
    (out_dir / manifest_name).write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )

    print(f"    OK: {bin_name} ({size_b / 1024:.1f} KiB, sha256={digest[:12]}...)")
    return {
        "id": bid,
        "name": board["name"],
        "chip": chip,
        "chipFamily": board["chipFamily"],
        "display": board["display"],
        "peripherals": board["peripherals"],
        "flash_size": board["flash_size"],
        "binary": bin_name,
        "manifest": manifest_name,
        "size": size_b,
        "sha256": digest,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Build ESP32-OS release images & Web Flasher manifests")
    parser.add_argument("--version", default="v0.1.0", help="Release tag/version (e.g. v0.1.0)")
    parser.add_argument(
        "--boards",
        default="all",
        help="Comma-separated board IDs or 'all' (default: all)",
    )
    parser.add_argument(
        "--profile",
        choices=("release", "debug"),
        default="release",
        help="Cargo build profile (default: release)",
    )
    parser.add_argument(
        "--out",
        default=str(REPO_ROOT / "build" / "release"),
        help="Output directory for merged .bin & manifest-*.json files",
    )
    parser.add_argument(
        "--target-dir",
        default=str(DEFAULT_TARGET_DIR),
        help="Cargo target directory",
    )
    parser.add_argument(
        "--copy-to-docs",
        action="store_true",
        help="Also copy generated firmware & manifests into docs/firmware/ for local preview",
    )
    args = parser.parse_args()

    out_dir = Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    target_dir = Path(args.target_dir).resolve()

    if args.boards.strip().lower() == "all":
        selected = RELEASE_BOARDS
    else:
        wanted = {b.strip() for b in args.boards.split(",") if b.strip()}
        by_id = {b["id"]: b for b in RELEASE_BOARDS}
        unknown = wanted - set(by_id)
        if unknown:
            print(f"ERROR: unknown board(s): {', '.join(sorted(unknown))}", file=sys.stderr)
            print(f"Valid boards: {', '.join(by_id)}", file=sys.stderr)
            return 1
        selected = [b for b in RELEASE_BOARDS if b["id"] in wanted]

    env = load_export_esp_env()
    entries = []
    for board in selected:
        entries.append(build_board(board, out_dir, args.version, args.profile, target_dir, env))

    catalog = {
        "version": args.version,
        "built_at": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "profile": args.profile,
        "boards": entries,
    }
    (out_dir / "firmware-catalog.json").write_text(
        json.dumps(catalog, indent=2) + "\n", encoding="utf-8"
    )

    sums = "\n".join(f"{e['sha256']}  {e['binary']}" for e in entries) + "\n"
    (out_dir / "SHA256SUMS.txt").write_text(sums, encoding="utf-8")

    if args.copy_to_docs:
        docs_fw = REPO_ROOT / "docs" / "firmware"
        if docs_fw.exists():
            shutil.rmtree(docs_fw)
        shutil.copytree(out_dir, docs_fw)
        print(f"Copied release artifacts -> {docs_fw}")

    print(f"\nRelease {args.version} ready in {out_dir} ({len(entries)} board images).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
