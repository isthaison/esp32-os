import {
  useState,
  Navigator,
  Screen,
  ScrollView,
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
  const [appid, setAppid] = useState("Tap app below");
  const [host, setHost] = useState("isthaison.github.io");
  const [port, setPort] = useState("");

  const handleSaveRepo = () => {
    NativeModules.Pkg.setRepo("host", "port");
    NativeModules.Pkg.sync();
    navigation.goBack();
  };

  const handleUseOfficial = () => {
    NativeModules.Pkg.setRepo("official");
    NativeModules.Pkg.sync();
    navigation.goBack();
  };

  return (
    <Navigator initial="discover" icon="oslogo">
      <Screen name="discover" title="App Store" subtitle="{net_link} · {pkg_status}">
        <View style={styles.col}>
          <TouchableOpacity style={styles.banner} onPress={() => navigation.navigate("repo")}>
            <Text style={styles.title}>Repo Server</Text>
            <Text style={styles.val}>{pkg_repo}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <List source="pkg_remote" onSelect="appid" flex={1} />
          <TouchableOpacity style={styles.banner} onPress={() => NativeModules.Pkg.open("appid")}>
            <Text style={styles.title}>Selected App</Text>
            <Text style={styles.val}>{appid}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Pkg.sync()}>
              <Text>Sync</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Pkg.install("appid")}>
              <Text>Install</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("installed")}>
              <Text>Apps ({apps_count})</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("sd")}>
              <Text>SD</Text>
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

      <Screen name="repo" title="Repo Server">
        <ScrollView style={styles.col}>
          <View style={styles.banner}>
            <Text style={styles.title}>Active Repo</Text>
            <Text style={styles.valWide}>{pkg_repo}</Text>
          </View>
          <View style={styles.banner}>
            <Text style={styles.title}>Network</Text>
            <Text style={styles.valWide}>{net_link} ({ip})</Text>
          </View>
          <TextInput label="Host / URL" state="host" placeholder="host, ip, or https://url/path" />
          <TextInput label="Port (optional)" state="port" placeholder="Auto (443 HTTPS / 8088 LAN)" />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={handleSaveRepo}>
              <Text>Save &amp; Sync</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={handleUseOfficial}>
              <Text>Official</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.goBack()}>
              <Text>Cancel</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="sd" title="SD Sideload">
        <View style={styles.col}>
          <View style={styles.banner}>
            <Text style={styles.title}>SD Card</Text>
            <Text style={styles.valWide}>{sd_storage}</Text>
          </View>
          <List source="sd_files" onSelect="appid" flex={1} />
          <View style={styles.banner}>
            <Text style={styles.title}>Selected File</Text>
            <Text style={styles.valWide}>{appid}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Fs.installSd("appid")}>
              <Text>Install .eapp</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.mountSd()}>
              <Text>Refresh SD</Text>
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
  title: { flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  valWide: { color: "muted", textAlign: "right", flex: 1 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
