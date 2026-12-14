# ESP32-OS Community App SDK (`App.tsx` → `.eapp`)

Build and publish dynamic apps for ESP32-OS without modifying or reflashing the OS firmware.

## Quick Start

```bash
# 1. Scaffold a new React-style app under apps/my_app/
python3 tools/esp32_app_sdk.py new my_app "My App" --category utility

# 2. Edit apps/my_app/App.tsx, then compile & validate
python3 tools/esp32_app_sdk.py build my_app
python3 tools/esp32_app_sdk.py validate all

# 3. Serve locally over HTTP for Wi-Fi `pkg fetch` / Store SYNC
python3 tools/esp32_app_sdk.py serve --port 8088

# 4. Or push directly over USB serial to a connected board
python3 tools/esp32_app_sdk.py push my_app --port /dev/ttyUSB0 --run
```

## Example `App.tsx`

```tsx
export default function CameraApp() {
  const [shots, setShots] = useState(0);

  return (
    <Screen title="Camera" subtitle="MIPI-CSI Live Viewfinder">
      <Col gap={8} flex={1}>
        <NativeView provider="cam" flex={1} />
        <Card title="Sensor" body="{cam} | Session: {shots}" />
        <Row gap={8} height={36}>
          <Button
            title="Capture"
            variant="primary"
            onPress={() => {
              Native.cam.capture();
              Native.beep(1200, 40);
              setShots(shots + 1);
            }}
          />
          <Button title="Filter" variant="secondary" onPress={() => Native.cam.filter()} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
```

## Submitting a Community App (PR Checklist)

1. Create `apps/<id>/manifest.json` + `apps/<id>/App.tsx`.
2. Run `python3 tools/esp32_app_sdk.py build <id>` to generate `apps/<id>/app.eapp`.
3. Register the app in `apps/index.json`.
4. Verify `python3 tools/esp32_app_sdk.py validate all` passes (also checked automatically by `.github/workflows/validate-apps.yml`).
