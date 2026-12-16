import {
  useState,
  Navigator,
  Screen,
  View,
  Text,
  TouchableOpacity,
  NativeView,
  StyleSheet,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

export default function CameraApp() {
  const [shots, setShots] = useState(0);

  return (
    <Navigator initial="viewfinder" icon="camera">
      <Screen name="viewfinder" title="Camera" subtitle="{cam_last}">
        <View style={styles.col}>
          <TouchableOpacity style={styles.hud} onPress={() => navigation.navigate("gallery")}>
            <Text style={styles.hudTxt}>{cam}</Text>
            <Text style={styles.chev}>Gallery &gt;</Text>
          </TouchableOpacity>
          <NativeView provider="cam" style={styles.viewfinder} />
          <View style={styles.actions}>
            <TouchableOpacity
              variant="primary"
              onPress={() => {
                NativeModules.Camera.capture();
                NativeModules.Audio.beep(1200, 40);
                setShots(s => s + 1);
              }}
            >
              <Text>Capture ({shots})</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.cycleFilter()}>
              <Text>Filter</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.toggleZoom()}>
              <Text>Zoom</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.evDown()}>
              <Text>EV-</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.evUp()}>
              <Text>EV+</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("gallery")}>
              <Text>Photo</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="gallery" title="Saved Photo" subtitle="{cam_sensor}">
        <View style={styles.col}>
          <View style={styles.hud}>
            <Text style={styles.hudTxt}>{cam_last}</Text>
            <Text style={styles.hudVal}>{int_storage}</Text>
          </View>
          <NativeView provider="photo" style={styles.viewfinder} />
          <View style={styles.actions}>
            <TouchableOpacity
              variant="primary"
              onPress={() => {
                NativeModules.Camera.capture();
                NativeModules.Audio.beep(1200, 40);
                setShots(s => s + 1);
              }}
            >
              <Text>New Shot</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("files")}>
              <Text>Files</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Camera.clear()}>
              <Text>Delete</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hud: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  hudTxt: { color: "muted", flex: 1 },
  hudVal: { color: "accent", textAlign: "right", flex: 1 },
  chev: { color: "accent", textAlign: "right", width: 72 },
  viewfinder: { flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
