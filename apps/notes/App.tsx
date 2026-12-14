import {
  useState,
  useEffect,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function NotesApp() {
  const [note, setNote] = useState("Hello ESP32-OS!");

  useEffect(() => {
    NativeModules.Fs.load("note.txt", "note");
  }, []);

  return (
    <SafeAreaView title="Notes" subtitle="/home/note.txt" icon="note">
      <ScrollView style={styles.col}>
        <View style={styles.noteCard}>
          <Text style={styles.noteHdr}>Quick Note</Text>
          <Text style={styles.noteBody}>{note}</Text>
        </View>
        <TextInput label="Edit Note" state="note" placeholder="Tap to type via keyboard..." />
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Fs.save("note.txt", "note")}>
            <Text>Save to Flash</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.load("note.txt", "note")}>
            <Text>Load</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={() => setNote("")}>
            <Text>Clear</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  noteCard: { height: 92, padding: 14, gap: 6, backgroundColor: "card", borderRadius: 18 },
  noteHdr: { color: "orange" },
  noteBody: { flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
