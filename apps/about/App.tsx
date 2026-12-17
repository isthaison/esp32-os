import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

const SPECS = [
  { label: "OS Version", value: "{os_ver}" },
  { label: "Model / Board", value: "{board}" },
  { label: "Wi-Fi Network", value: "{wifi_ssid} ({wifi})" },
  { label: "Ethernet", value: "{eth_state}" },
  { label: "Kernel Heap", value: "{heap}" },
  { label: "Internal Storage", value: "{int_storage}" },
  { label: "External SD Card", value: "{sd_storage}" },
  { label: "Uptime", value: "{uptime}s" },
];

export default function AboutApp() {
  const [armed, setArmed] = useState(false);

  function handleResetConfig() {
    if (armed) {
      NativeModules.Power.resetConfig();
      setArmed(false);
    } else {
      setArmed(true);
      Alert.alert("Tap Reset again to confirm");
    }
  }

  return (
    <SafeAreaView title="About" subtitle="{os_ver}" icon="oslogo">
      <ScrollView style={styles.list}>
        {SPECS.map((item) => (
          <View key={item.label} style={styles.row}>
            <Text style={styles.label}>{item.label}</Text>
            <Text style={styles.val}>{item.value}</Text>
          </View>
        ))}
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.openStore()}>
            <Text>App Store</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.openSettings()}>
            <Text>Settings</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={handleResetConfig}>
            <Text>{armed ? "Confirm Reset" : "Reset Config"}</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
