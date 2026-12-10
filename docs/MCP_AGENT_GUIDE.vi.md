# Hướng dẫn MCP cho agent

Studio cung cấp MCP server để agent điều khiển các board ESP32 đang kết nối qua USB serial. MCP mặc định chỉ lắng nghe trên máy cục bộ.

## Khởi chạy

- Mở `tools/esp32-os-studio.exe` để dùng giao diện Studio và MCP HTTP.
- HTTP MCP dùng địa chỉ `http://127.0.0.1:8765/mcp`.
- Agent hỗ trợ MCP qua stdio có thể chạy `tools/esp32-os-studio.exe --stdio`.
- Chỉ kết nối agent với server cục bộ đáng tin cậy; không expose cổng MCP ra mạng.

### Chạy Studio từ mã nguồn (dev)

Trong PowerShell, chạy ngoài thư mục repo để tránh cấu hình Cargo bare-metal của firmware:

```powershell
Push-Location $env:TEMP
cargo +esp run --manifest-path "E:\git\esp32-os\pc-studio\Cargo.toml" --target x86_64-pc-windows-msvc --target-dir "E:\git\esp32-os\pc-studio\target" --config "build.rustc-wrapper='E:\git\esp32-os\.tools\bin\rustc-wrapper.exe'"
Pop-Location
```

Studio sẽ build incremental ở cấu hình dev và mở giao diện; sau khi sửa mã nguồn, chạy lại lệnh để build và khởi động bản mới.
Thay `E:\git\esp32-os` bằng đường dẫn repo trên máy nếu khác.

## Chọn board

Studio tự quét cổng USB/UART và mở một tab cho mỗi board đã kết nối. Board được nhận diện bằng tên firmware báo về qua lệnh `PING`; khi tên khớp, Studio tự chọn profile firmware tương ứng. Đây là nhận diện theo firmware đang chạy, không xác minh được phần cứng vật lý nếu board đang nạp sai firmware. Nếu không nhận diện được, chọn profile thủ công.

Các lệnh MCP nhận tham số `port` để nhắm chính xác một board; nếu bỏ qua, lệnh dùng board đang active trong Studio. Với các thao tác build/flash, dùng tham số `board` để chọn profile firmware, không dùng số cổng COM làm profile.

Trước khi flash, xác nhận profile phần cứng của board và cổng serial trong Studio. Không đoán profile dựa trên tên cổng hoặc chip USB.

## Công cụ MCP chính

- `list_ports`: liệt kê cổng serial và trạng thái kết nối.
- `device_state`: đọc trạng thái board; hỗ trợ `port`.
- `serial_command`: gửi lệnh shell/remote; hỗ trợ `port`.
- `ui_interact`: chạm, vuốt, đổi màn hình và nhập phím; hỗ trợ `port`.
- `capture_screen`: lấy ảnh hiện tại từ board; hỗ trợ `port`. Ảnh giữ nguyên chiều rộng và chiều cao native của màn hình.
- `build_firmware`: build firmware cho profile `board`.
- `flash_firmware`: flash firmware cho profile `board`; cần xác nhận đúng board/cổng trước khi gọi.

Các tên tool được khai báo bởi MCP server tại runtime; agent nên gọi `tools/list` thay vì giả định schema hoặc tự dựng tên tham số.

## Quy trình remote an toàn

1. Gọi `list_ports`, xác định cổng của board cần thao tác.
2. Dùng `device_state` với `port` cụ thể để kiểm tra kết nối.
3. Gửi lệnh bằng `serial_command` hoặc thao tác giao diện bằng `ui_interact`, luôn chỉ định cùng `port`.
4. Dùng `capture_screen` với cùng `port` để kiểm tra kết quả.
5. Khi cần nạp firmware, xác nhận profile phần cứng trước; build trước rồi mới flash.

Không khởi chạy đồng thời các thao tác serial trên cùng một cổng. Các cổng khác nhau có thể được điều khiển độc lập.

## Địa chỉ và chỉ đường trong Maps

Trên profile S3 đã bật Wi-Fi, kết nối Wi-Fi trên board rồi mở Maps. Vị trí mạng gửi BSSID/RSSI của ít nhất hai AP lân cận tới BeaconDB; AP ẩn và SSID kết thúc bằng `_nomap` được loại trừ. Đây không phải GPS: BeaconDB tự ghi rõ dịch vụ còn thử nghiệm và dữ liệu Wi-Fi có thể thưa; Maps hiển thị bán kính chính xác do dịch vụ trả về và tắt fallback vị trí IP/cell trong yêu cầu đó. Nếu không tìm được vị trí Wi-Fi, Maps chỉ hiển thị vùng gần đúng theo IP; vị trí gần đúng không được dùng làm điểm xuất phát chỉ đường. Nhấn LOC để quét lại.

Nhập địa chỉ rồi chọn tìm kiếm. Chọn phương tiện và yêu cầu chỉ đường để tính tuyến; việc tìm địa chỉ dùng Nominatim qua HTTPS, tuyến ô tô/xe máy dùng OSRM và tuyến đi bộ dùng dịch vụ định tuyến đi bộ của OpenStreetMap. Các dịch vụ này cần Internet và chịu giới hạn sử dụng của nhà cung cấp; với Nominatim chỉ gửi truy vấn khi người dùng yêu cầu, không dùng tự động hoàn thành. Mapbox Directions, HERE Routing và TomTom Routing yêu cầu token/API key; không thể gọi các API chính thức này theo cách ẩn danh. Không đưa khóa vào firmware dùng chung.

P4 và profile không bật Wi-Fi vẫn hỗ trợ remote Studio, nhưng không thể tra cứu địa chỉ hoặc tải tuyến qua mạng cho đến khi firmware của profile đó có driver và cấu hình mạng phù hợp.

## Quét thiết bị BLE

Trình quét đọc cả quảng bá BLE legacy và extended advertising, bao gồm tên local name trong advertising/scan response. Danh sách sắp xếp theo RSSI từ mạnh đến yếu. Chạm một thiết bị để kết nối; chạm lại thiết bị đang kết nối để ngắt. Tên cụ thể chỉ có thể hiển thị nếu thiết bị phát tên đó; nếu không, danh sách dùng tên hãng (nếu nhận diện được) kèm địa chỉ BLE để phân biệt. Kết nối hiện tạo liên kết BLE cơ bản; profile/GATT và pairing chưa được triển khai.
