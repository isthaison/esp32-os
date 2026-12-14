import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  Pressable,
  StatRow,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function TaskMonitorApp() {
  return (
    <SafeAreaView title="Task Monitor" subtitle="Scheduler & Kernel Services" icon="dashboard">
      <ScrollView style={styles.container}>
        <StatRow label1="Scheduler" value1="{tasks}" label2="Services" value2="{services}" />
        <StatRow label1="Heap Usage" value1="{heap_pct}" label2="Uptime" value2="{uptime}s" />
        <StatRow label1="Board" value1="{board}" label2="Installed" value2="{apps_count} apps" />
        <View style={styles.row}>
          <Pressable variant="primary" onPress={() => NativeModules.Sys.spawnCounter()}>
            <Text>Spawn Task</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.Sys.openTasks()}>
            <Text>Native List</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </Pressable>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
