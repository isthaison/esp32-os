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
    <SafeAreaView title="Camera" subtitle="MIPI-CSI Live Viewfinder" icon="camera">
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
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.toggleZoom()}>
            <Text>Zoom</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.evDown()}>
            <Text>EV -</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Camera.evUp()}>
            <Text>EV +</Text>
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
