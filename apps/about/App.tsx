import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function AboutApp() {
  return (
    <SafeAreaView title="About" subtitle="{os_ver}" icon="oslogo">
      <ScrollView style={styles.list}>
        <View style={styles.row}>
          <Text style={styles.label}>OS Version</Text>
          <Text style={styles.val}>{os_ver}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>Model / Board</Text>
          <Text style={styles.val}>{board}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>Wi-Fi Network</Text>
          <Text style={styles.val}>{wifi_ssid} ({wifi})</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>Kernel Heap</Text>
          <Text style={styles.val}>{heap}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>Internal Storage</Text>
          <Text style={styles.val}>{int_storage}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>External SD Card</Text>
          <Text style={styles.val}>{sd_storage}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>Uptime</Text>
          <Text style={styles.val}>{uptime}s</Text>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.openStore()}>
            <Text>App Store</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.openSettings()}>
            <Text>Settings</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 6 },
  row: { flexDirection: "row", height: 40, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 12 },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 240 },
  actions: { flexDirection: "row", gap: 8, height: 38 },
});
