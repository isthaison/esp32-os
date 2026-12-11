#!/usr/bin/env python3
import argparse
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path


URL = "https://github.com/espressif/esp-hosted/releases/download/release/ng-1.0.6/release.ng-1.0.6.tgz"


def ensure_firmware(directory):
    required = (
        "bootloader.bin",
        "partition-table.bin",
        "network_adapter.bin",
        "ota_data_initial.bin",
    )
    if all((directory / name).is_file() for name in required):
        return

    directory.mkdir(parents=True, exist_ok=True)
    print("Downloading ESP-Hosted C6 firmware...")
    with tempfile.TemporaryDirectory() as tmp:
        archive = Path(tmp) / "hosted.tgz"
        urllib.request.urlretrieve(URL, archive)
        with tarfile.open(archive, "r:gz") as tar:
            for member in tar.getmembers():
                normalized = member.name.replace(":", "/")
                marker = "release/ng-1.0.6/esp32c6/sdio_only/"
                if not normalized.startswith(marker):
                    continue
                relative = normalized.removeprefix(marker)
                source = tar.extractfile(member)
                if source is None or not relative:
                    continue
                target = directory / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                with source, target.open("wb") as out:
                    shutil.copyfileobj(source, out)

    missing = [name for name in required if not (directory / name).is_file()]
    if missing:
        raise RuntimeError(f"ESP-Hosted archive is missing: {', '.join(missing)}")


def find_esptool_python():
    candidates = []
    idf_python_env = Path(os.environ.get("IDF_PYTHON_ENV_PATH", ""))
    if str(idf_python_env) != ".":
        candidates.extend((
            idf_python_env / "python.exe",
            idf_python_env / "Scripts" / "python.exe",
            idf_python_env / "bin" / "python",
        ))
    for executable in ("python", "python3"):
        path = shutil.which(executable)
        if path:
            candidates.append(Path(path))
    candidates.append(Path(sys.executable))

    checked = set()
    for candidate in candidates:
        path = str(candidate)
        if path in checked or not candidate.is_file():
            continue
        checked.add(path)
        result = subprocess.run(
            [path, "-m", "esptool", "version"],
            capture_output=True,
            text=True,
        )
        if result.returncode == 0:
            return path
    raise RuntimeError(
        "esptool is unavailable; activate the ESP-IDF environment or install "
        "esptool in its Python environment"
    )


def build_flash_command(port, baud, directory, python_executable=sys.executable):
    command = [
        python_executable,
        "-m",
        "esptool",
        "--chip",
        "esp32c6",
    ]
    if port:
        command.extend(["--port", port])
    command.extend([
        "--baud",
        str(baud),
        "--before",
        "default_reset",
        "--after",
        "hard_reset",
        "write_flash",
        "--flash_mode",
        "dio",
        "--flash_size",
        "4MB",
        "--flash_freq",
        "80m",
        "0x0",
        str(directory / "bootloader.bin"),
        "0x8000",
        str(directory / "partition-table.bin"),
        "0xd000",
        str(directory / "ota_data_initial.bin"),
        "0x10000",
        str(directory / "network_adapter.bin"),
    ])
    return command


def main():
    parser = argparse.ArgumentParser(
        description="Flash Espressif ESP-Hosted firmware to the board's ESP32-C6."
    )
    parser.add_argument(
        "port",
        nargs="?",
        help="optional C6 serial port; omitted to let esptool auto-select it",
    )
    parser.add_argument("baud_pos", nargs="?", type=int, help=argparse.SUPPRESS)
    parser.add_argument("--baud", default=460800, type=int)
    parser.add_argument(
        "--download-only",
        action="store_true",
        help="download the C6 firmware assets without flashing a device",
    )
    args = parser.parse_args()
    baud = args.baud_pos if args.baud_pos is not None else args.baud

    root = Path(__file__).resolve().parent.parent
    directory = root / "tools" / "c6-firmware" / "esp32c6-sdio"
    try:
        if args.download_only:
            ensure_firmware(directory)
            print(f"ESP-Hosted C6 firmware is ready in {directory}")
            return 0

        python_executable = find_esptool_python()
        ensure_firmware(directory)
        command = build_flash_command(args.port, baud, directory, python_executable)
        print("Flashing ESP32-C6 using Espressif's ESP-IDF esptool command...")
        if not args.port:
            print("Serial port: auto-detected by esptool")
        subprocess.run(command, cwd=directory, check=True)
        print("ESP32-C6 flash complete. Reset/power-cycle P4, then run: c6 status")
        return 0
    except (RuntimeError, subprocess.CalledProcessError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
