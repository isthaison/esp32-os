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
    [ValidateSet(
        "s3-devkitc-1",
        "waveshare-s3-lcd-4-3",
        "s3-lcd-ev-v1-5",
        "t-display-s3-touch",
        "p4-function-ev",
        "waveshare-p4-7b",
        "guition-jc1060p470",
        "sunton-s3-8048s043",
        "s3-box-3"
    )]
    [string]$Board = "s3-lcd-ev-v1-5",
    [string]$PartitionTable = "",
    [int]$Baud = 921600,
    [switch]$Release,
    [switch]$SkipBuild,
    [switch]$Monitor
)

$ErrorActionPreference = "Stop"
$sw = [System.Diagnostics.Stopwatch]::StartNew()

$boardConfig = switch ($Board) {
    "s3-devkitc-1" {
        @{ Chip = "esp32s3"; Target = "xtensa-esp32s3-none-elf"; Feature = "board-s3-devkitc-1" }
    }
    "waveshare-s3-lcd-4-3" {
        @{ Chip = "esp32s3"; Target = "xtensa-esp32s3-none-elf"; Feature = "board-waveshare-s3-lcd-4-3" }
    }
    "s3-lcd-ev-v1-5" {
        @{ Chip = "esp32s3"; Target = "xtensa-esp32s3-none-elf"; Feature = "board-s3-lcd-ev-v1-5" }
    }
    "t-display-s3-touch" {
        @{ Chip = "esp32s3"; Target = "xtensa-esp32s3-none-elf"; Feature = "board-lilygo-t-display-s3-touch" }
    }
    "p4-function-ev" {
        @{ Chip = "esp32p4"; Target = "riscv32imafc-unknown-none-elf"; Feature = "board-p4-function-ev" }
    }
    "waveshare-p4-7b" {
        @{ Chip = "esp32p4"; Target = "riscv32imafc-unknown-none-elf"; Feature = "board-waveshare-p4-7b" }
    }
    "guition-jc1060p470" {
        @{ Chip = "esp32p4"; Target = "riscv32imafc-unknown-none-elf"; Feature = "board-guition-jc1060p470" }
    }
    "sunton-s3-8048s043" {
        @{ Chip = "esp32s3"; Target = "xtensa-esp32s3-none-elf"; Feature = "board-sunton-s3-8048s043" }
    }
    "s3-box-3" {
        @{ Chip = "esp32s3"; Target = "xtensa-esp32s3-none-elf"; Feature = "board-esp32-s3-box-3" }
    }
}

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
$elfPath = Join-Path $targetDir "$($boardConfig.Target)\$profileDir\esp32-os"

if (-not $SkipBuild) {
    Write-Host "[1/3] Building esp32-os (board-$Board, $profileDir)..." -ForegroundColor Cyan
    $cargoArgs = @(
        "build",
        "--target", $boardConfig.Target,
        "--no-default-features",
        "--features", $boardConfig.Feature,
        "--target-dir", $targetDir
    )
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
$flashArgs = @("flash", "--chip", $boardConfig.Chip, "--port", $Port, "--baud", "$Baud")
if ($partFile) {
    $flashArgs += @("--partition-table", $partFile)
}
if ($Monitor) {
    $flashArgs += "--monitor"
} else {
    $flashArgs += "--non-interactive"
}
$flashArgs += $elfPath

$imageBytes = (Get-Item $elfPath).Length
Write-Host ("[2/3] Firmware image: {0} ({1:N2} MiB)" -f (Split-Path $elfPath -Leaf), ($imageBytes / 1MB)) -ForegroundColor DarkCyan

$flashExitCode = $null
if ($Monitor) {
    & $espflash @flashArgs
    $flashExitCode = $LASTEXITCODE
} else {
    $flashTimer = [System.Diagnostics.Stopwatch]::StartNew()
    $lastHeartbeat = Get-Date
    $flashJob = Start-Job -ArgumentList $espflash, (,$flashArgs) -ScriptBlock {
        param($Executable, $Arguments)
        $ErrorActionPreference = "Continue"
        & $Executable @Arguments 2>&1
        $exitCode = $LASTEXITCODE
        Write-Output ("__ESPFLASH_EXIT_CODE__={0}" -f $exitCode)
    }

    while ($flashJob.State -eq "Running" -or $flashJob.State -eq "NotStarted") {
        $messages = @(Receive-Job -Job $flashJob -ErrorAction Continue)
        foreach ($message in $messages) {
            $line = [string]$message
            if ($line -match '^__ESPFLASH_EXIT_CODE__=(-?\d+)$') {
                $flashExitCode = [int]$Matches[1]
                continue
            }

            $timestamp = Get-Date -Format "HH:mm:ss"
            if ($line -match 'Connecting\.\.\.') {
                Write-Host "[$timestamp] [2/3] Connecting and synchronizing with $Port..." -ForegroundColor Cyan
            } elseif ($line -match '^Chip type:') {
                Write-Host "[$timestamp] [2/3] Target detected; checking firmware compatibility..." -ForegroundColor Cyan
            } elseif ($line -match '^App/part\. size:') {
                Write-Host "[$timestamp] [2/3] Image fits the target partition; transfer starting..." -ForegroundColor Cyan
            } elseif ($line -match 'Flashing has completed!') {
                Write-Host "[$timestamp] [2/3] Transfer and flash verification complete." -ForegroundColor Green
            }
            Write-Host "[$timestamp] [espflash] $line"
        }

        if ($flashJob.State -eq "Running" -and ((Get-Date) - $lastHeartbeat).TotalSeconds -ge 5) {
            Write-Host ("[{0}] [2/3] Flash still in progress on {1} ({2:N0}s elapsed)..." -f (Get-Date -Format "HH:mm:ss"), $Port, $flashTimer.Elapsed.TotalSeconds) -ForegroundColor DarkCyan
            $lastHeartbeat = Get-Date
        }
        if ($flashJob.State -eq "Running" -or $flashJob.State -eq "NotStarted") {
            Start-Sleep -Seconds 1
        }
    }

    $messages = @(Receive-Job -Job $flashJob -ErrorAction Continue)
    foreach ($message in $messages) {
        $line = [string]$message
        if ($line -match '^__ESPFLASH_EXIT_CODE__=(-?\d+)$') {
            $flashExitCode = [int]$Matches[1]
        } else {
            Write-Host "[$(Get-Date -Format 'HH:mm:ss')] [espflash] $line"
        }
    }
    Remove-Job -Job $flashJob -Force -ErrorAction SilentlyContinue
}

if ($null -eq $flashExitCode) {
    Write-Host "[ERROR] espflash ended without reporting an exit code." -ForegroundColor Red
    exit 1
}
if ($flashExitCode -ne 0) {
    Write-Host "[ERROR] Flash failed with exit code $flashExitCode" -ForegroundColor Red
    exit $flashExitCode
}

$sw.Stop()
$flashSec = $sw.Elapsed.TotalSeconds - $flashStart
Write-Host ("[3/3] Flash completed successfully in {0:N1} s | Total: {1:N1} s on {2}." -f $flashSec, $sw.Elapsed.TotalSeconds, $Port) -ForegroundColor Green
