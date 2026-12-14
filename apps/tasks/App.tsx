import {
  Navigator,
  Screen,
  View,
  Text,
  TouchableOpacity,
  List,
  StyleSheet,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

export default function TasksApp() {
  return (
    <Navigator initial="tasks" icon="tasks">
      <Screen name="tasks" title="Activity Monitor">
        <View style={styles.col}>
          <TouchableOpacity style={styles.banner} onPress={() => navigation.navigate("services")}>
            <Text style={styles.lbl}>Active Tasks: {tasks}</Text>
            <Text style={styles.val}>OS Services &gt;</Text>
          </TouchableOpacity>
          <List source="tasks" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Sys.spawnCounter()}>
              <Text>Spawn</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.reapTasks()}>
              <Text>Reap</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("services")}>
              <Text>Services</Text>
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
  val: { color: "muted", textAlign: "right", width: 130 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
