# ESP32-OS Community App Developer Guide

Hướng dẫn nhanh cho cộng đồng xây dựng, kiểm thử và phát hành ứng dụng cho `esp32-os` **không cần biên dịch hay flash lại firmware** (chạy đồng nhất trên cả ESP32-P4 và ESP32-S3).

---

## 1. Cấu trúc kho ứng dụng cộng đồng (`apps/`)

```text
apps/
├── index.json            # Danh mục chính thức (schema esp32-os-repo/v1)
├── counter/
│   ├── manifest.json     # Metadata (id, title, version, author, category, color)
│   └── app.eapp          # Mã giao diện & hành động chuẩn EspApp v1
├── pomodoro/
│   ├── manifest.json
│   └── app.eapp
└── ...
```

---

## 2. Tạo ứng dụng mới trong 1 phút

```bash
# 1. Tạo khung ứng dụng mới
python3 tools/esp32_app_sdk.py new my_app "My App" --category utility --author yourname

# 2. Chỉnh sửa apps/my_app/app.eapp theo chuẩn docs/APP_UI_STANDARD.md

# 3. Kiểm tra hợp lệ (id, kích thước <= 2048 B, cú pháp opcode & action)
python3 tools/esp32_app_sdk.py validate my_app
```

---

## 3. Cài đặt & Chạy thử trên Board

### Cách A: Đẩy trực tiếp qua USB-Serial (không cần Wi-Fi)
```bash
python3 tools/esp32_app_sdk.py push my_app --port /dev/ttyUSB0 --run
```

### Cách B: Tải qua Wi-Fi bằng HTTP App Server cục bộ (kiểu `apt`)
```bash
# Trên máy tính:
python3 tools/esp32_app_sdk.py serve --port 8088

# Trên serial shell của ESP32-OS:
pkg repo <IP_MAY_TINH> 8088 /
pkg update
pkg search
pkg install my_app
pkg run my_app
```

### Cách C: Tải / Mở / Xoá ngay trên màn hình cảm ứng
Mở icon **Store** trên SpringBoard → bấm **SYNC** để cập nhật danh mục từ repo → tab **DISCOVER** bấm **GET** để tải & cài → tab **INSTALLED** bấm **OPEN** hoặc **REMOVE**.

---

## 4. Đóng góp ứng dụng vào hệ sinh thái
1. Chạy `python3 tools/esp32_app_sdk.py validate all` đảm bảo `OK` 100%.
2. Thêm mục ứng dụng vào `apps/index.json`.
3. Mở Pull Request kèm mô tả ngắn và ảnh chụp màn hình (nếu có).

Tham khảo đầy đủ đặc tả widget & opcode tại [APP_UI_STANDARD.md](APP_UI_STANDARD.md).
