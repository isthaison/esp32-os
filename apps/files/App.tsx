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

export default function FilesApp() {
  const [fname, setFname] = useState("");

  return (
    <Navigator initial="main" icon="search">
      <Screen name="main" title="Files">
        <ScrollView style={styles.list}>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("internal")}>
            <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeTxt}>F</Text></View>
            <Text style={styles.title}>On My ESP32</Text>
            <Text style={styles.val}>{int_storage}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("sdcard")}>
            <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeTxt}>SD</Text></View>
            <Text style={styles.title}>SD Card (/sd)</Text>
            <Text style={styles.val}>{sd_storage}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => NativeModules.App.open("notes")}>
            <View style={[styles.badge, styles.bgYellow]}><Text style={styles.badgeTxt}>N</Text></View>
            <Text style={styles.title}>Quick Notes</Text>
            <Text style={styles.val}>/home/note.txt</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Fs.mountSd()}>
              <Text>Mount / Refresh SD</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="internal" title="On My ESP32">
        <View style={styles.col}>
          <List source="fs_files" onSelect="fname" flex={1} />
          <TextInput label="Selected File" state="fname" placeholder="Tap a file above" />
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("notes")}>
              <Text>Edit Note</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Fs.remove("fname")}>
              <Text>Delete</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="sdcard" title="SD Card">
        <View style={styles.col}>
          <List source="sd_files" onSelect="fname" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Fs.mountSd()}>
              <Text>Refresh SD Card</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 8 },
  col: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 48, padding: 10, gap: 10, backgroundColor: "card", borderRadius: 16 },
  badge: { width: 28, height: 28, borderRadius: 6 },
  badgeTxt: { color: "white", textAlign: "center", flex: 1 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgYellow: { backgroundColor: "#FFCC00" },
  title: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 170 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
