import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  List,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function BluetoothApp() {
  const [selected, setSelected] = useState("Tap a device below");

  return (
    <SafeAreaView title="Bluetooth" subtitle="{ble_state}" icon="bluetooth">
      <View style={styles.col}>
        <View style={styles.statusRow}>
          <Text style={styles.lbl}>BLE: {ble_state}</Text>
          <Text style={styles.val}>{selected}</Text>
        </View>
        <View style={styles.summaryRow}>
          <Text style={styles.summaryTxt}>{ble_devices}</Text>
        </View>
        <List source="ble_devices" onSelect="selected" flex={1} />
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Ble.scan()}>
            <Text>Scan BLE</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Ble.toggle()}>
            <Text>On / Off</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Ble.toggleAdvertise()}>
            <Text>Advertise</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 6 },
  statusRow: { flexDirection: "row", height: 40, padding: 10, backgroundColor: "card", borderRadius: 14 },
  summaryRow: { height: 32, padding: 8, backgroundColor: "card", borderRadius: 12 },
  summaryTxt: { color: "muted", flex: 1 },
  lbl: { color: "accent", width: 130 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
