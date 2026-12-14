# ESP32-OS Community App SDK (`@esp32-os/react-native` → `.eapp`)

Build and publish dynamic React Native apps for ESP32-OS without modifying or reflashing the OS firmware.

## Quick Start

```bash
# 1. Scaffold a new React Native app under apps/my_app/
python3 tools/esp32_app_sdk.py new my_app "My App" --category utility

# 2. Edit apps/my_app/App.tsx, then compile & validate
python3 tools/esp32_app_sdk.py build my_app
python3 tools/esp32_app_sdk.py validate all

# 3. Fast Refresh: watch App.tsx & auto-push live to a connected board
python3 tools/esp32_app_sdk.py watch my_app --port /dev/ttyUSB0

# 4. Serve apps/ over HTTP for Wi-Fi `pkg fetch` / Store SYNC
python3 tools/esp32_app_sdk.py serve --port 8088
```

## Example `App.tsx` (100% React Native Syntax)

```tsx
import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  NativeView,
  Card,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function CameraApp() {
  const [shots, setShots] = useState(0);

  return (
    <SafeAreaView title="Camera" subtitle="MIPI-CSI Live Viewfinder">
      <View style={styles.container}>
        <NativeView provider="cam" style={styles.viewfinder} />
        <Card title="Sensor" body="{cam} | Session: {shots}" />
        <View style={styles.row}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              NativeModules.Camera.capture();
              NativeModules.Audio.beep(1200, 40);
              setShots(shots + 1);
            }}
          >
            <Text>Capture</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.cycleFilter()}>
            <Text>Filter</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  viewfinder: { flex: 1 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
```

## Submitting a Community App (PR Checklist)

1. Create `apps/<id>/manifest.json` + `apps/<id>/App.tsx`.
2. Run `python3 tools/esp32_app_sdk.py build <id>` to generate `apps/<id>/app.eapp`.
3. Register the app in `apps/index.json`.
4. Verify `python3 tools/esp32_app_sdk.py validate all` passes (checked automatically by `.github/workflows/validate-apps.yml`).
