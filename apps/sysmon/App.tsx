import {
  useState,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  ProgressBar,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

const METRICS = [
  { label: "Board / OS", value: "{board} ({os_ver})" },
  { label: "UI Render", value: "{draw_ms} ({fps})" },
  { label: "RAM Free", value: "{ram_free} ({heap})" },
  { label: "Scheduler", value: "{tasks} / {services}" },
  { label: "Network / IP", value: "{wifi_ssid} ({ip})" },
  { label: "Internal Flash", value: "{int_storage}" },
  { label: "External SD", value: "{sd_storage}" },
  { label: "Clock / Uptime", value: "{clock} - {uptime}s" },
];

export default function SysmonApp() {
  const [tick, setTick] = useState(0);

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <SafeAreaView title="System Monitor" subtitle="{board}" icon="dashboard">
      <ScrollView style={styles.list}>
        <ProgressBar label="Kernel Heap" state="heap_pct" max={100} />
        <ProgressBar label="Battery Level" state="battery" max={100} />
        {METRICS.map((m) => (
          <View key={m.label} style={styles.row}>
            <Text style={styles.lbl}>{m.label}</Text>
            <Text style={styles.val}>{m.value}</Text>
          </View>
        ))}
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Sys.openTasks()}>
            <Text>Tasks &amp; Log</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("files")}>
            <Text>Files</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("power")}>
            <Text>Power</Text>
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
  list: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  lbl: { flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 2 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
