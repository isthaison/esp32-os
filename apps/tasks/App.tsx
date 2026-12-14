import {
  SafeAreaView,
  View,
  Text,
  Pressable,
  StatRow,
  List,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function TaskMonitorApp() {
  return (
    <SafeAreaView title="Task Monitor" subtitle="Scheduler & Kernel Services" icon="dashboard">
      <View style={styles.container}>
        <StatRow label1="Tasks / Heap" value1="{tasks} ({heap_pct})" label2="Services / Up" value2="{services} ({uptime}s)" />
        <List source="tasks" flex={1} />
        <List source="services" flex={1} />
        <View style={styles.row}>
          <Pressable variant="primary" onPress={() => NativeModules.Sys.spawnCounter()}>
            <Text>Spawn Task</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Sys.reapTasks()}>
            <Text>Reap Done</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </Pressable>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
