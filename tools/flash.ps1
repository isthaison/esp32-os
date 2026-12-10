<#
.SYNOPSIS
  Build and flash esp32-os with clear progress and USB/UART port auto-detection.
.EXAMPLE
  .\tools\flash.ps1                  # Auto-detect USB or UART port
  .\tools\flash.ps1 -Mode usb        # Force native USB-Serial-JTAG port
  .\tools\flash.ps1 -Mode uart       # Force UART bridge port (e.g. COM3)
  .\tools\flash.ps1 -Port COM3 -Monitor
#>
param(
    [string]$Port = "",
    [ValidateSet("auto", "usb", "uart")]
    [string]$Mode = "auto",
    [string]$Board = "s3-lcd-ev-v1-5",
    [string]$PartitionTable = "",
    [int]$Baud = 921600,
    [switch]$Release,
    [switch]$SkipBuild,
    [switch]$Monitor
)

$ErrorActionPreference = "Stop"
$sw = [System.Diagnostics.Stopwatch]::StartNew()

$ports = Get-CimInstance Win32_PnPEntity -Filter "PNPClass='Ports'" -ErrorAction SilentlyContinue
$usbPort = $null
$uartPort = $null
foreach ($p in $ports) {
    if ($p.Name -match '\((COM\d+)\)') {
        $com = $Matches[1]
        if ($p.DeviceID -match 'VID_303A') {
            $usbPort = $com
        } elseif ($p.DeviceID -match 'VID_10C4|VID_1A86|VID_0403') {
            $uartPort = $com
        }
    }
}

$usbLabel = if ($usbPort) { $usbPort } else { "<not plugged>" }
$uartLabel = if ($uartPort) { $uartPort } else { "<not plugged>" }
Write-Host "[0/3] Ports -> USB: $usbLabel | UART: $uartLabel" -ForegroundColor DarkCyan

if ([string]::IsNullOrWhiteSpace($Port)) {
    if ($Mode -eq "usb") {
        $Port = $usbPort
    } elseif ($Mode -eq "uart") {
        $Port = $uartPort
    } else {
        $Port = if ($usbPort) { $usbPort } elseif ($uartPort) { $uartPort } else { "COM3" }
    }
}

if ([string]::IsNullOrWhiteSpace($Port)) {
    Write-Host "[ERROR] No matching '$Mode' port found. Plug in USB or UART cable, or pass -Port COMx." -ForegroundColor Red
    exit 1
}

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$exportEsp = Join-Path $env:USERPROFILE "export-esp.ps1"
if (Test-Path $exportEsp) {
    . $exportEsp | Out-Null
}

$targetDir = Join-Path $env:LOCALAPPDATA "esp32-os-target"
$profileDir = if ($Release) { "release" } else { "debug" }
$elfPath = Join-Path $targetDir "xtensa-esp32s3-none-elf\$profileDir\esp32-os"

if (-not $SkipBuild) {
    Write-Host "[1/3] Building esp32-os (board-$Board, $profileDir)..." -ForegroundColor Cyan
    $cargoArgs = @("build-$Board", "--target-dir", $targetDir)
    if ($Release) { $cargoArgs += "--release" }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[ERROR] Build failed with exit code $LASTEXITCODE" -ForegroundColor Red
        exit $LASTEXITCODE
    }
    $elfInfo = Get-Item $elfPath
    Write-Host ("[1/3] Build OK ({0:N1} s) -> {1} ({2:N0} bytes)" -f $sw.Elapsed.TotalSeconds, $elfPath, $elfInfo.Length) -ForegroundColor Green
} else {
    Write-Host "[1/3] Skipping build (-SkipBuild)." -ForegroundColor Yellow
}

$partFile = if (-not [string]::IsNullOrWhiteSpace($PartitionTable)) {
    $PartitionTable
} else {
    $candidate = Join-Path $PSScriptRoot "..\partitions\$Board.csv"
    if (Test-Path $candidate) { (Resolve-Path $candidate).Path } else { "" }
}

$flashStart = $sw.Elapsed.TotalSeconds
$partNote = if ($partFile) { " | part=$(Split-Path $partFile -Leaf)" } else { "" }
Write-Host "[2/3] Flashing to $Port @ $Baud baud$partNote..." -ForegroundColor Cyan
$espflash = Join-Path $env:USERPROFILE ".cargo\bin\espflash.exe"
$flashArgs = @("flash", "--chip", "esp32s3", "--port", $Port, "--baud", "$Baud")
if ($partFile) {
    $flashArgs += @("--partition-table", $partFile)
}
if ($Monitor) {
    $flashArgs += "--monitor"
} else {
    $flashArgs += "--non-interactive"
}
$flashArgs += $elfPath

& $espflash @flashArgs
if ($LASTEXITCODE -ne 0) {
    Write-Host "[ERROR] Flash failed with exit code $LASTEXITCODE" -ForegroundColor Red
    exit $LASTEXITCODE
}

$sw.Stop()
$flashSec = $sw.Elapsed.TotalSeconds - $flashStart
Write-Host ("[3/3] Done! Flash: {0:N1} s | Total: {1:N1} s on {2}." -f $flashSec, $sw.Elapsed.TotalSeconds, $Port) -ForegroundColor Green
