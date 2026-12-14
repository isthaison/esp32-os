import {
  useState,
  Navigator,
  Screen,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  List,
  StyleSheet,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

export default function StoreApp() {
  const [appid, setAppid] = useState("");

  return (
    <Navigator initial="discover" icon="oslogo">
      <Screen name="discover" title="App Store">
        <View style={styles.col}>
          <TouchableOpacity style={styles.banner} onPress={() => navigation.navigate("installed")}>
            <Text style={styles.title}>Installed Apps ({apps_count})</Text>
            <Text style={styles.val}>{wifi}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <List source="pkg_remote" onSelect="appid" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Pkg.sync()}>
              <Text>Sync Repo</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("installed")}>
              <Text>Manage Installed</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="installed" title="Installed Apps">
        <View style={styles.col}>
          <List source="pkg_installed" onSelect="appid" flex={1} />
          <TextInput label="Selected App ID" state="appid" placeholder="Tap app above" />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Pkg.open("appid")}>
              <Text>Open</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Pkg.remove("appid")}>
              <Text>Remove</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  banner: { flexDirection: "row", height: 42, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  title: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 130 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
