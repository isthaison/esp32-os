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
  Alert,
  navigation,
} from "@esp32-os/react-native";

export default function FilesApp() {
  const [fname, setFname] = useState("");
  const [content, setContent] = useState("");

  const handleOpen = () => {
    if (fname !== "") {
      NativeModules.Fs.load("fname", "content");
      navigation.navigate("viewer");
    } else {
      Alert.alert("Select a file first");
    }
  };

  const handleOpenSd = () => {
    if (fname !== "") {
      NativeModules.Fs.loadSd("fname", "content");
      navigation.navigate("sdviewer");
    } else {
      Alert.alert("Select an SD file first");
    }
  };

  return (
    <Navigator initial="main" icon="folder">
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
            <View style={[styles.badge, styles.bgIndigo]}><Text style={styles.badgeTxt}>N</Text></View>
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
          <TextInput label="File Name" state="fname" placeholder="Tap file or type new name" />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={handleOpen}>
              <Text>Open / Edit</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Fs.remove("fname")}>
              <Text>Delete</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="viewer" title="File Editor">
        <ScrollView style={styles.col}>
          <View style={styles.previewCard}>
            <Text style={styles.previewHdr}>/home/{fname}</Text>
            <Text style={styles.previewBody}>{content}</Text>
          </View>
          <TextInput label="Content" state="content" placeholder="Tap to edit file contents..." />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Fs.save("fname", "content")}>
              <Text>Save Flash</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.load("fname", "content")}>
              <Text>Reload</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="sdcard" title="SD Card">
        <View style={styles.col}>
          <List source="sd_files" onSelect="fname" flex={1} />
          <View style={styles.row}>
            <Text style={styles.title}>Selected File</Text>
            <Text style={styles.val}>{fname === "" ? "Tap file above" : fname}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={handleOpenSd}>
              <Text>Read</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.playWavState("fname")}>
              <Text>Play WAV</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.importSd("fname")}>
              <Text>Copy</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.installSd("fname")}>
              <Text>Install</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="sdviewer" title="SD File">
        <ScrollView style={styles.col}>
          <View style={styles.previewCard}>
            <Text style={styles.previewHdr}>/sd/{fname}</Text>
            <Text style={styles.previewBody}>{content}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Fs.importSd("fname")}>
              <Text>Copy to Flash</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.playWavState("fname")}>
              <Text>Play WAV</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.loadSd("fname", "content")}>
              <Text>Reload SD</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 8 },
  col: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 46, padding: 10, gap: 10, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeTxt: { color: "white", textAlign: "center", flex: 1 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgIndigo: { backgroundColor: "#5856D6" },
  title: { flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  previewCard: { height: 92, padding: 14, gap: 6, backgroundColor: "card", borderRadius: 16 },
  previewHdr: { color: "accent" },
  previewBody: { flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
