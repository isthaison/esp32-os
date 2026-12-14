import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  Slider,
  StyleSheet,
  NativeModules,
  Notifications,
} from "@esp32-os/react-native";

export default function ControlApp() {
  const [bri, setBri] = useState(80);
  const [vol, setVol] = useState(70);

  return (
    <SafeAreaView title="Control Center" subtitle="{battery}" icon="brightness">
      <ScrollView style={styles.col}>
        <View style={styles.tilesRow}>
          <TouchableOpacity style={[styles.tile, styles.bgBlue]} onPress={() => NativeModules.App.open("wifi")}>
            <Text style={styles.tileTitle}>Wi-Fi</Text>
            <Text style={styles.tileSub}>{wifi_ssid}</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.tile, styles.bgIndigo]} onPress={() => NativeModules.Ble.toggle()}>
            <Text style={styles.tileTitle}>Bluetooth</Text>
            <Text style={styles.tileSub}>{ble_state}</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.tilesRow}>
          <TouchableOpacity style={[styles.tile, styles.bgOrange]} onPress={() => NativeModules.Display.toggleTheme()}>
            <Text style={styles.tileTitle}>Appearance</Text>
            <Text style={styles.tileSub}>{theme} - {accent}</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.tile, styles.bgPurple]} onPress={() => Notifications.toggleDnd()}>
            <Text style={styles.tileTitle}>Focus / DND</Text>
            <Text style={styles.tileSub}>{dnd_state}</Text>
          </TouchableOpacity>
        </View>
        <Slider label="Brightness %" state="bri" min={10} max={100} onValueChange="display:bright" />
        <Slider label="Volume %" state="vol" min={0} max={100} onValueChange="beep:vol" />
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.toggleMute()}>
            <Text>Mute</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.togglePowerSave()}>
            <Text>Low Pwr</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.lock()}>
            <Text>Lock</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Sys.openSettings()}>
            <Text>Settings</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  tilesRow: { flexDirection: "row", gap: 10, height: 74 },
  tile: { flex: 1, borderRadius: 20, padding: 12, gap: 4 },
  tileTitle: { color: "white", fontSize: 20 },
  tileSub: { color: "white" },
  bgBlue: { backgroundColor: "#007AFF" },
  bgIndigo: { backgroundColor: "#5856D6" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgPurple: { backgroundColor: "#AF52DE" },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
