# ESP32-OS App Package & UI Kit Standard (`EspPkg v1` + `UiKit v1`)

Tài liệu quy chuẩn chung cho việc phát triển ứng dụng (built-in & cài đặt ngoài firmware) và thành phần giao diện trên `esp32-os` (ESP32-P4 & ESP32-S3).

---

## 1. Tiêu chuẩn Gói Ứng Dụng Ngoài Firmware (`EspPkg v1` / `/apps`)

Các ứng dụng bên ngoài được lưu bền vững trên phân vùng Flash `storage` (offset `+0x20000`, tách biệt khỏi `/home`), tối đa **16 gói**, mỗi gói tối đa **2048 bytes**, kiểm tra toàn vẹn bằng FNV-1a checksum.

### 1.1. Manifest (`PkgEntry`)
| Trường | Kiểu | Mô tả |
|---|---|---|
| `id` | ASCII `[a-zA-Z0-9_-]{1..24}` | Định danh duy nhất trong `/apps/<id>` |
| `title` | UTF-8 `1..24 B` | Tên hiển thị trên SpringBoard & App Store |
| `color` | `u16` (RGB565) | Màu nền icon squircle trên màn hình chính |
| `code` | UTF-8 `1..2048 B` | Script giao diện & hành động `EspApp v1` |

### 1.2. Ngôn ngữ khai báo UI `EspApp v1`
Mỗi dòng khai báo 1 widget chuẩn (dòng trống hoặc bắt đầu bằng `#` bị bỏ qua):

| Cú pháp | Widget chuẩn tương ứng | Ghi chú |
|---|---|---|
| `H\|<title>\|<subtitle>` | `components::screen_header` | Tiêu đề màn hình |
| `C\|<title>\|<body>` | `components::card` | Hỗ trợ biến động `{var0}`, `{var1}`, `{uptime}`, `{heap}`, `{board}`, `{ip}` |
| `P\|<label>\|<var_idx>\|<max>` | Progress bar chuẩn | Hiển thị thanh tiến độ theo `vars[var_idx]` (`0..=max`) |
| `T\|<label>\|<var_idx>` | `components::toggle_switch` | Công tắc bật/tắt 2 trạng thái (`vars[var_idx]`) |
| `B\|<label>\|<action>` | `components::button` | Nút hành động (tự động chia lưới 2–4 cột theo độ rộng màn hình) |

### 1.3. Hành động chuẩn (`<action>`)
- `inc0` / `dec0` / `reset0` / `inc1` / `dec1` — thay đổi biến trạng thái `vars[0..1]`
- `toggle0` / `toggle1` — đảo trạng thái công tắc `vars[0..1]`
- `toast:<message>` — hiển thị thông báo nổi trên thanh trên cùng
- `beep:<freq_hz>:<duration_ms>` — phát âm thanh qua codec ES8311 (nếu board hỗ trợ)
- `home` — quay về SpringBoard (`Screen::Apps`)

### 1.4. Vòng đời Cài đặt / Tải về / Gỡ bỏ (0% code app nhúng trong firmware)
- **Trên màn hình (GUI)**: Mở icon **Store** (`Screen::Store`) trên SpringBoard:
  - Tab **INSTALLED**: mở (`OPEN`) hoặc gỡ (`REMOVE`) các app đang nằm trong Flash `/apps`.
  - Nút **SYNC** + Tab **DISCOVER**: tải danh mục `index.json` từ HTTP Repo và bấm **GET** để tải & cài `.eapp` qua Wi-Fi.
- **Qua Serial Shell (`pkg` kiểu `apt`)**:
  - `pkg repo <host> <port> [base]` — cấu hình máy chủ kho ứng dụng HTTP
  - `pkg update` — tải `index.json` từ repo về RAM
  - `pkg search` — xem các app có sẵn trên repo
  - `pkg install <id>` — tải và cài app từ repo qua HTTP vào Flash `/apps/<id>`
  - `pkg fetch <id> <title> <host> <port> <path>` — tải trực tiếp từ URL bất kỳ
  - `pkg list` / `ls /apps` — liệt kê app đã cài trong Flash
  - `pkg run <id>` — mở chạy app trong `Screen::AppHost`
  - `pkg remove <id>` / `rm /apps/<id>` — gỡ cài đặt khỏi Flash

---

## 2. Tiêu chuẩn Bộ UI & Tương Tác Input (`UiKit v1`)

### 2.1. Luồng sự kiện Input chuẩn
```text
[GT911 / FT5x06 / CST816 / GPIO Button / UART kbd / USB-BLE HID]
                          │
                          ▼
             kernel::input::push(InputEvent)
                          │
                          ▼
       gui::touch_task (100Hz) + gui::drain_input_events()
                          │
                          ▼
          UiEvent / KeyboardEvent / GestureTracker
```

### 2.2. Breakpoint bố cục đa màn hình
- **Compact** (`height < 240`, ví dụ LilyGO T-Display-S3 320x170): ẩn subtitle/footer thừa, giảm `row_h` và `title_y`.
- **Narrow** (`width < 640`, ví dụ S3-LCD-EV 480x480): tối đa 2 cột nút, rút gọn mô tả.
- **Wide** (`width >= 640`, ví dụ P4 1024x600 / S3 RGB 800x480): đầy đủ subtitle, mô tả, tối đa 4 cột nút.
- Mọi màn hình phải tôn trọng vùng an toàn: `top_bar_h(height)` phía trên, `FOOTER` phía dưới, và lề ngang `MARGIN`.

### 2.3. Bộ Widget Chuẩn (`src/gui/components.rs`)
Mọi app built-in và `AppHost` **phải** dùng widget và hit-test chuẩn trong `components.rs`:
- `screen_header(canvas, x, y, title, subtitle)`
- `card(canvas, x, y, w, h, title, accent, pressed)`
- `button(canvas, rect, label, ButtonStyle, pressed)`
- `chip(canvas, rect, label, selected, pressed)`
- `toggle_switch(canvas, rect, on, pressed)`
- `text_field(canvas, rect, value, placeholder, focused, masked)` + `TextInputState<N>`
- `scroll_list(...)` & `keyboard(...)` / `keyboard_touch(...)`
- `hit_rect(x, y, rect, pad)` & `is_pressed(press_pos, rect, pad)` (padding chuẩn `4 px`).

### 2.4. Khai báo App Built-in (`APP_TABLE`)
Mọi màn hình built-in phải khai báo tập trung trong `APP_TABLE` tại `src/gui/apps/mod.rs` gồm: `screen`, `id`, `is_scrollable`, `parent` (dùng thống nhất cho shell, back-swipe, và scroll).
