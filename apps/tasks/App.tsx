import {
  useState,
  Navigator,
  Screen,
  View,
  Text,
  TouchableOpacity,
  List,
  ProgressBar,
  StyleSheet,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

export default function TasksApp() {
  const [sel_task, setSelTask] = useState("Tap a task");

  return (
    <Navigator initial="tasks" icon="tasks">
      <Screen name="tasks" title="Activity Monitor">
        <View style={styles.col}>
          <TouchableOpacity style={styles.banner} onPress={() => navigation.navigate("services")}>
            <Text style={styles.lbl}>{tasks}  |  {sel_task}</Text>
            <Text style={styles.val}>Services &gt;</Text>
          </TouchableOpacity>
          <ProgressBar label="Heap Usage ({heap_pct})" state="heap_pct" max={100} />
          <List source="tasks" onSelect="sel_task" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Sys.spawnCounter()}>
              <Text>Spawn</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Sys.killTask("sel_task")}>
              <Text>Kill</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.reapTasks()}>
              <Text>Reap</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("dmesg")}>
              <Text>Log</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="services" title="OS Services">
        <View style={styles.col}>
          <List source="services" flex={1} />
        </View>
      </Screen>

      <Screen name="dmesg" title="Kernel Log (dmesg)">
        <View style={styles.col}>
          <List source="dmesg" flex={1} />
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  banner: { flexDirection: "row", height: 42, padding: 10, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", flex: 1 },
  val: { color: "muted", textAlign: "right", width: 100 },
  actions: { flexDirection: "row", gap: 6, height: 40 },
});
