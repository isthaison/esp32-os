# Bo mạch được hỗ trợ

Tài liệu này liệt kê các profile bo mạch trong `src/boards/`, cách build/flash và
những điểm còn cần kiểm chứng trên phần cứng thật.

## Ma trận hỗ trợ

| Board feature | Chip | Màn hình | Touch | Audio | Wi-Fi/BLE |
| --- | --- | --- | --- | --- | --- |
| `board-p4-function-ev` | ESP32-P4 | 7" 1024x600 MIPI-DSI (EK79007) | GT911 | ES8311 | ESP32-C6 SDIO |
| `board-waveshare-p4-7b` | ESP32-P4 | 7" 1024x600 MIPI-DSI (EK79007) | GT911 | ES8311 | ESP32-C6 SDIO |
| `board-guition-jc1060p470` | ESP32-P4 | 7" 1024x600 MIPI-DSI (JD9165BA) | GT911 | ES8311 | ESP32-C6 SDIO |
| `board-sunton-s3-8048s043` | ESP32-S3 | 4.3" 800x480 RGB565 (ST7262) | GT911 | - | Wi-Fi/BLE nội bộ |
| `board-waveshare-s3-lcd-4-3` | ESP32-S3 | 4.3" 800x480 RGB565 | GT911 | - | Wi-Fi/BLE nội bộ |
| `board-s3-lcd-ev-v1-5` | ESP32-S3 | 4.3" 480x480 RGB565 | GT911/FT5x06 | ES8311 | Wi-Fi/BLE nội bộ |
| `board-lilygo-t-display-s3-touch` | ESP32-S3 | 1.9" 320x170 ST7789V i80 | CST816S | - | Wi-Fi/BLE nội bộ |
| `board-esp32-s3-box-3` | ESP32-S3 | 2.4" 320x240 ILI9342C/ST7789 SPI | GT911 | ES8311 + ES7210 | Wi-Fi/BLE nội bộ |
| `board-s3-devkitc-1` | ESP32-S3 | - | - | - | Wi-Fi/BLE nội bộ |

## Build và flash

```bash
# ESP32-P4 Function-EV
cargo build-p4
cargo flash-p4

# Waveshare ESP32-P4-WIFI6-Touch-LCD-7B
cargo build-p4-7b
cargo flash-p4-7b

# Guition JC1060P470C_I_W
cargo build-jc1060p470
cargo flash-jc1060p470

# Sunton ESP32-8048S043C
cargo build-s3-8048s043
cargo flash-s3-8048s043

# Espressif ESP32-S3-BOX-3
cargo build-s3-box-3
cargo flash-s3-box-3
```

Trên Windows, dùng `tools\flash.ps1 -Board <tên-board>` với các tên:
`p4-function-ev`, `waveshare-p4-7b`, `guition-jc1060p470`,
`sunton-s3-8048s043`, `s3-box-3`, ...

Partition table tương ứng nằm trong `partitions/<tên-board>.csv`.

> **Lưu ý toolchain Xtensa:** các profile ESP32-S3 cần toolchain Xtensa chính
> thức của Espressif (`espup install`). Trên máy Linux hiện tại, chạy
> `source ~/export-esp.sh` trước khi build để `xtensa-esp32s3-elf-gcc` có
> trong `PATH`; nếu thiếu bước này, bước compile vẫn qua nhưng linker báo
> `xtensa-esp32s3-elf-gcc not found`. Các profile ESP32-P4 chỉ cần target
> RISC-V có sẵn.

## Pinout các board mới

### Waveshare ESP32-P4-WIFI6-Touch-LCD-7B

Nguồn: component `waveshare_boards` (Espressif `esp_board_manager`) phiên bản
0.3.9, thư mục `boards/esp32_p4_wifi6_touch_lcd_7b`.

- MIPI-DSI EK79007 1024x600, 2 lane, DPI 52 MHz
- Reset màn hình GPIO33; backlight GPIO32 (PWM, tích cực mức thấp)
- GT911: I2C0 SDA GPIO7 / SCL GPIO8, reset GPIO23, địa chỉ 0x5D hoặc 0x14
- ES8311: I2C0 0x18; I2S MCLK13 / BCLK12 / WS10 / DOUT9 / DIN11; PA GPIO53
- ESP32-C6 qua SDIO: CLK18 / CMD19 / D0-D3 = 14-17, reset GPIO54

### Guition JC1060P470C_I_W

Nguồn: repository demo công khai
`JC1060P470C_I_W-GUITION-ESP32-P4_ESP32-C6` (Arduino và ESP-IDF examples).

- MIPI-DSI JD9165BA 1024x600, 2 lane, DPI 56 MHz
- Timing: HSW 40 / HBP 160 / HFP 160, VSW 10 / VBP 23 / VFP 12
- Reset màn hình GPIO27; backlight GPIO23 (tích cực mức cao)
- GT911: I2C0 SDA GPIO7 / SCL GPIO8 (không có chân reset riêng)
- ES8311: I2C0 0x18; I2S MCLK13 / BCLK12 / WS10 / DOUT9 / DIN11; PA GPIO20
- Nút BOOT GPIO35, LED đơn GPIO26
- ESP32-C6 qua SDIO: dùng pin tham chiếu của Espressif P4 (18/19/14-17,
  reset 54) — **cần xác nhận lại bằng schematic của board**

### Sunton ESP32-8048S043C

Nguồn: board definition PlatformIO `esp32-8048S043C.json`.

- RGB565 800x480, PCLK 42 / HSYNC 39 / VSYNC 41 / DE 40, 12 MHz
- Data: B0..B4 = 45,48,47,21,14; G0..G5 = 5,6,7,15,16,4;
  R0..R4 = 8,3,46,9,1
- Backlight GPIO2; GT911 SDA19 / SCL20, reset GPIO38, địa chỉ 0x5D
- 16 MB flash, 8 MB octal PSRAM

### Espressif ESP32-S3-BOX-3

Nguồn: BSP header công khai `esp-box-3` (`bsp/esp-box-3.h`).

- LCD SPI 4 dây: SCLK GPIO7 / MOSI GPIO6 / CS GPIO5 / DC GPIO4,
  reset GPIO48 (tích cực mức cao), backlight GPIO47 (LEDC PWM 20 kHz)
- Panel 2.4" 320x240 RGB565, ILI9342C (một số lô dùng ST7789 — đổi
  `SpiPanelKind` trong `src/boards/esp32_s3_box_3.rs` nếu màn hình trắng)
- GT911: I2C SDA GPIO8 / SCL GPIO18, INT GPIO3, địa chỉ 0x5D. Một số lô
  BOX-3 cũ dùng TT21100 trên cùng bus — profile hiện chỉ hỗ trợ GT911.
  Chân reset màn hình dùng chung với touch nên display được khởi tạo trước.
- ES8311 loa + ES7210 mic: I2S MCLK2 / BCLK17 / WS45 / DOUT15 / DIN16,
  PA enable GPIO46
- Nút BOOT GPIO0; 16 MB flash, 8 MB octal PSRAM; Wi-Fi/BLE nội bộ

## Giới hạn đã biết

- **Elecrow CrowPanel 7" (ESP32-P4, RGB 800x480)**: esp-hal 1.2.3 không có
  driver `LCD_CAM` cho ESP32-P4 (chỉ ESP32-S3), nên profile này chưa thể thêm.
  Cần một driver RGB riêng ở mức register hoặc chờ esp-hal hỗ trợ.
- **Elecrow CrowPanel 9"/10" (ESP32-P4, MIPI-DSI 1024x600)**: có thể dùng lại
  driver DSI hiện tại, nhưng tài liệu công khai chưa đủ pin MCLK/codec để cấu
  hình audio, và cần xác nhận panel có phải EK79007 hay không. Chưa thêm
  profile cho tới khi có schematic.
- **ESP32-S3-BOX-3**: driver SPI mới (`drv-st7789-spi`) đã build được cho
  target Xtensa nhưng chưa chạy trên phần cứng thật. Nếu panel trắng, kiểm
  tra lại biến thể ILI9342C/ST7789 và thử đổi `SpiPanelKind`; nếu touch không
  nhận, kiểm tra board có dùng TT21100 thay vì GT911 hay không.
- **Guition JC1060P470C**: chưa có schematic chính thức cho phần ESP32-C6;
  pin SDIO đang dùng theo thiết kế tham chiếu. Nếu Wi-Fi không lên, kiểm tra
  lại CLK/CMD/D0-D3/reset.
- Các board mới chưa được kiểm chứng trên phần cứng thật. Phần display/touch/
  audio dùng lại driver đã chạy trên Function-EV và Waveshare S3-LCD-4.3,
  nhưng thứ tự khởi tạo panel và địa chỉ GT911 vẫn có thể cần chỉnh.

## Trạng thái kiểm chứng trên phần cứng

Board **ESP32-P4-Function-EV** đã được nạp và kiểm tra với firmware hiện tại:

- Màn hình 1024x600 MIPI-DSI: khởi tạo OK, backlight PWM GPIO26 hoạt động
- GT911 touch: nhận trên I2C GPIO7/8
- ES8311 audio: 16 kHz, volume 70%
- Camera SC2336 MIPI-CSI: id `0xcb3a`, 1024x600
- ESP32-C6 SDIO: 4-bit 20 MHz, Wi-Fi scan thấy 12 AP, BLE scan thấy 4 thiết bị
- `c6 status`, `wifi status`, `ble status` đều trả về dữ liệu hợp lệ

## Port & Chân GPIO mở rộng (`GpioService` / `I2cService`)

Mỗi board khai báo danh sách chân mở rộng an toàn trong `BOARD.expansion_pins` (đã loại trừ toàn bộ chân màn hình, touch, audio, PSRAM, SDIO) để điều khiển Digital Output, đọc Digital Input, và đo Analog ADC1 (`0..4095` / `0..3300 mV`):

| Board | Port / Header | Chân GPIO mở rộng | Chân hỗ trợ ADC1 |
| --- | --- | --- | --- |
| `p4-function-ev` | `J1` (40-pin) | `2, 3, 4, 5, 6, 20, 21, 22, 23, 32, 33` | `20, 21, 22, 23` |
| `waveshare-p4-7b` | `Header` | `2, 3, 4, 5, 6, 20, 21, 22` *(loại 23/32/33 của LCD/Touch)* | `20, 21, 22` |
| `waveshare-p4-nano` | `Header` | `2, 3, 4, 5, 6, 20, 21, 22, 23, 32, 33` | `20, 21, 22, 23` |
| `guition-jc1060p470` | `J1` | `2, 3, 4, 5, 6, 21, 22, 32, 33` *(loại 20 PA, 23 BL)* | `21, 22` |
| `s3-lcd-ev-v1-5` | `Header`, `USB/IO` | `4, 19, 20` | `4` |
| `s3-devkitc-1` | `J1`, `J3` | `4, 5, 6, 7, 15, 16, 17, 18` | `4, 5, 6, 7` |
| `esp32-s3-box-3` | `Pmod` | `10, 11, 12, 13, 14, 21` | `10` |
| `lilygo-t-display-s3-touch` | `Header`, `Qwiic` | `1, 2, 3, 10, 11, 12, 13, 16` | `1, 2, 3, 10` |
| `sunton-s3-8048s043` | `P4` | `11, 12, 13, 17, 18` | - |
| `crowpanel-s3-7` | `GPIO_D`, `UART1` | `17, 18, 38` | - |
| `waveshare-s3-lcd-4-3` / `7` | `Sensor`, `CAN/IO` | `6, 15, 16` | `6` |

## Nạp firmware ESP32-C6

Board P4 dùng ESP32-C6 làm coprocessor Wi-Fi/BLE. Xem
`tools/c6-firmware/README.md` để biết hai cách nạp:

- **SDIO** (mặc định, cần thêm dây `J2 pin 6 → J1 pin 33` trên Function-EV
  khi C6 chưa có firmware hoặc cần nạp lại bootloader):
  `bash tools/flash-all.sh`
- **UART qua giắc J2** (dự phòng, cần USB-TTL 3.3 V):
  `bash tools/flash-all.sh --c6-mode uart --c6-port /dev/ttyUSB1`

Sau khi C6 đã có firmware, các lần cập nhật sau có thể dùng OTA qua SDIO:
`c6 ota` trong shell. Trên board Function-EV đang dùng, C6 đã được nạp sẵn và
SDIO hoạt động (Wi-Fi scan và BLE scan đã kiểm tra thành công); không cần dây
thêm cho tới khi phải nạp lại C6.
