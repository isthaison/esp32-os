import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  List,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function BluetoothApp() {
  return (
    <SafeAreaView title="Bluetooth" subtitle="{ble_state}" icon="bluetooth">
      <View style={styles.col}>
        <View style={styles.statusRow}>
          <Text style={styles.lbl}>BLE Radio: {ble_state}</Text>
          <Text style={styles.val}>{board}</Text>
        </View>
        <List source="ble_devices" flex={1} />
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
  col: { flex: 1, gap: 8 },
  statusRow: { flexDirection: "row", height: 40, padding: 10, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", flex: 1 },
  val: { color: "muted", textAlign: "right", width: 140 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
