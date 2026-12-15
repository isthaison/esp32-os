import {
  useState,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  List,
  StyleSheet,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

const BLE_INFO = [
  { label: "Local Address", value: "{ble_addr}" },
  { label: "Radio State", value: "{ble_state}" },
  { label: "Connection", value: "{ble_conn}" },
  { label: "GATT / HCI", value: "{ble_gatt}" },
  { label: "Discovered", value: "{ble_devices}" },
];

export default function BluetoothApp() {
  const [selected, setSelected] = useState("Tap a device below");

  return (
    <Navigator initial="scan" icon="bluetooth">
      <Screen name="scan" title="Bluetooth">
        <View style={styles.col}>
          <TouchableOpacity style={styles.statusRow} onPress={() => navigation.navigate("gatt")}>
            <Text style={styles.lbl}>{ble_state}</Text>
            <Text style={styles.val}>{selected}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <List source="ble_devices" onSelect="selected" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Ble.scan()}>
              <Text>Scan</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Ble.connect("selected")}>
              <Text>Connect</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Ble.toggle()}>
              <Text>On / Off</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("gatt")}>
              <Text>GATT</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="gatt" title="BLE & GATT">
        <ScrollView style={styles.col}>
          {BLE_INFO.map((item) => (
            <View key={item.label} style={styles.infoRow}>
              <Text style={styles.infoLbl}>{item.label}</Text>
              <Text style={styles.infoVal}>{item.value}</Text>
            </View>
          ))}
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Ble.probeInfo()}>
              <Text>Probe ID</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Ble.toggleAdvertise()}>
              <Text>Advertise</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Ble.disconnect()}>
              <Text>Disconnect</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  statusRow: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  infoRow: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", width: 110 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  infoLbl: { width: 130 },
  infoVal: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
