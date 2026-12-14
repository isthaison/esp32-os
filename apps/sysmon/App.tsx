import {
  useState,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  StyleSheet,
} from "@esp32-os/react-native";

export default function SysmonApp() {
  const [tick, setTick] = useState(0);

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <SafeAreaView title="System Monitor" subtitle="{board}" icon="dashboard">
      <ScrollView style={styles.list}>
        <View style={styles.row}>
          <Text style={styles.lbl}>Board</Text>
          <Text style={styles.val}>{board}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Kernel Heap</Text>
          <Text style={styles.val}>{heap}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Active Tasks</Text>
          <Text style={styles.val}>{tasks}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Wi-Fi Network</Text>
          <Text style={styles.val}>{wifi_ssid} ({wifi})</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Internal Flash</Text>
          <Text style={styles.val}>{int_storage}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>External SD</Text>
          <Text style={styles.val}>{sd_storage}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.lbl}>Uptime</Text>
          <Text style={styles.val}>{uptime}s</Text>
        </View>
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
