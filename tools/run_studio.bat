@echo off
cd /d "%~dp0\.."
python "tools\esp32_os_studio.py"
if %errorlevel% neq 0 (
    echo.
    echo [ERROR] ESP32-OS Studio exited with code %errorlevel%.
    pause
)
