import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  List,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function WifiApp() {
  const [ssid, setSsid] = useState("");
  const [pass, setPass] = useState("");

  return (
    <SafeAreaView title="Wi-Fi" subtitle="{wifi_state}" icon="wifi">
      <View style={styles.col}>
        <View style={styles.statusRow}>
          <Text style={styles.lbl}>{wifi_state}</Text>
          <Text style={styles.val}>{wifi_ssid} ({wifi})</Text>
        </View>
        <List source="wifi_aps" onSelect="ssid" flex={1} />
        <TextInput label="Network SSID" state="ssid" placeholder="Tap a network above or type SSID" />
        <TextInput label="Password" state="pass" placeholder="Enter Wi-Fi password" />
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.scan()}>
            <Text>Scan</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.connect("ssid", "pass")}>
            <Text>Connect</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={() => NativeModules.Net.disconnect()}>
            <Text>Disconnect</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  statusRow: { flexDirection: "row", height: 40, padding: 10, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", width: 110 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
