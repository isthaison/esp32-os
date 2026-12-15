import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  ProgressBar,
  StyleSheet,
  NativeModules,
  Notifications,
} from "@esp32-os/react-native";

export default function DiagApp() {
  return (
    <SafeAreaView title="Diagnostics" subtitle="{board} · {os_ver}" icon="tasks">
      <ScrollView style={styles.col}>
        <ProgressBar label="Heap Usage ({heap_pct} · {ram_free})" state="heap_pct" max={100} />
        <View style={styles.row}>
          <Text style={styles.lbl}>Display / UI</Text>
          <Text style={styles.val}>{draw_ms} ({fps}) · {theme} {brightness}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Wireless</Text>
          <Text style={styles.val}>{wifi_ssid} ({ip}) · BLE {ble_state}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Storage</Text>
          <Text style={styles.val}>{int_storage} · {sd_storage}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>GPIO / I2C</Text>
          <Text style={styles.val}>{gpio_summary} · {i2c_summary}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Audio / LED</Text>
          <Text style={styles.val}>Vol {volume} · Mic {mic_level} · LED {led_state}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Alarm / Clock</Text>
          <Text style={styles.val}>{clock} · Alarm {alarm_time} ({alarm_state})</Text>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              NativeModules.Audio.beep(880, 120);
              NativeModules.Audio.speak("Hardware diagnostics passed.");
            }}
          >
            <Text>Test Audio</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.testMic()}>
            <Text>Test Mic</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.I2c.scan()}>
            <Text>Scan I2C</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Led.toggle()}>
            <Text>Test LED</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => Notifications.send("Diag", "Self-test OK")}
          >
            <Text>Test Alert</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("hwlab")}>
            <Text>Open HW Lab</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("voice")}>
            <Text>Open Voice Lab</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.openTasks()}>
            <Text>Task Monitor</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 44, padding: 10, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", width: 110 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
