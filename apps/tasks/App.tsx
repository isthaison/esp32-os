import {
  useState,
  useInterval,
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
  const [sel_svc, setSelSvc] = useState("Tap a service");
  const [sel_log, setSelLog] = useState("Tap a log line");
  const [tick, setTick] = useState(0);

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <Navigator initial="tasks" icon="tasks">
      <Screen name="tasks" title="Activity Monitor" subtitle="{ram_free}">
        <View style={styles.col}>
          <TouchableOpacity style={styles.banner} onPress={() => navigation.navigate("services")}>
            <Text style={styles.lbl}>{tasks} · {sel_task}</Text>
            <Text style={styles.val}>Services &gt;</Text>
          </TouchableOpacity>
          <ProgressBar label="Heap Usage ({ram_free})" state="heap_pct" max={100} />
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

      <Screen name="services" title="OS Services" subtitle="{services}">
        <View style={styles.col}>
          <View style={styles.banner}>
            <Text style={styles.lbl}>{sel_svc}</Text>
          </View>
          <List source="services" onSelect="sel_svc" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => navigation.navigate("dmesg")}>
              <Text>Kernel Log</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("diag")}>
              <Text>Diagnostics</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="dmesg" title="Kernel Log" subtitle="{dmesg_used}">
        <View style={styles.col}>
          <View style={styles.banner}>
            <Text style={styles.lbl}>{sel_log}</Text>
          </View>
          <ProgressBar label="Log Buffer ({dmesg_used})" state="dmesg_pct" max={100} />
          <List source="dmesg" onSelect="sel_log" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Audio.speakState("sel_log")}>
              <Text>Speak</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.saveDmesg()}>
              <Text>Save</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Sys.clearDmesg()}>
              <Text>Clear</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("files")}>
              <Text>Files</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  banner: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", flex: 2 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
