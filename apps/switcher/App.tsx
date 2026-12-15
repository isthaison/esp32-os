import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  ProgressBar,
  RecentList,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function SwitcherApp() {
  return (
    <SafeAreaView title="App Switcher" subtitle="{recent_count} recent" icon="dashboard">
      <View style={styles.col}>
        <View style={styles.statusRow}>
          <Text style={styles.lbl}>Recent Apps: {recent_count}</Text>
          <Text style={styles.val}>{ram_free}</Text>
        </View>
        <ProgressBar label="Kernel Heap" state="heap_pct" max={100} />
        <RecentList flex={1} />
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.openTasks()}>
            <Text>Tasks</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Net.openStore()}>
            <Text>Store</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={() => NativeModules.Sys.clearRecent()}>
            <Text>Clear</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  statusRow: { flexDirection: "row", height: 44, padding: 10, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", flex: 1 },
  val: { color: "muted", textAlign: "right", width: 140 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
