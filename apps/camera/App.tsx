import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  NativeView,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function CameraApp() {
  const [shots, setShots] = useState(0);

  return (
    <SafeAreaView title="Camera" subtitle="{shots} shots" icon="camera">
      <View style={styles.col}>
        <View style={styles.hud}>
          <Text style={styles.hudTxt}>{cam}</Text>
        </View>
        <NativeView provider="cam" style={styles.viewfinder} />
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              NativeModules.Camera.capture();
              NativeModules.Audio.beep(1200, 40);
              setShots(shots + 1);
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
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.evDown()}>
            <Text>EV -</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.evUp()}>
            <Text>EV +</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 6 },
  hud: { height: 32, padding: 8, backgroundColor: "card", borderRadius: 12 },
  hudTxt: { color: "muted", textAlign: "center", flex: 1 },
  viewfinder: { flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
