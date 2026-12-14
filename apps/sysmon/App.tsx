import {
  useState,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  StyleSheet,
} from "@esp32-os/react-native";

function MetricRow({ label, value }: { label: string; value: string }) {
  return (
    <View style={styles.row}>
      <Text style={styles.lbl}>{label}</Text>
      <Text style={styles.val}>{value}</Text>
    </View>
  );
}

export default function SysmonApp() {
  const [tick, setTick] = useState(0);

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <SafeAreaView title="System Monitor" subtitle="{board}" icon="dashboard">
      <ScrollView style={styles.list}>
        <MetricRow label="Board" value="{board}" />
        <MetricRow label="Kernel Heap" value="{heap}" />
        <MetricRow label="Active Tasks" value="{tasks}" />
        <MetricRow label="Wi-Fi Network" value="{wifi_ssid} ({wifi})" />
        <MetricRow label="Internal Flash" value="{int_storage}" />
        <MetricRow label="External SD" value="{sd_storage}" />
        <MetricRow label="Uptime" value="{uptime}s" />
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 6 },
  row: { flexDirection: "row", height: 42, padding: 10, backgroundColor: "card", borderRadius: 14 },
  lbl: { flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 1 },
});
