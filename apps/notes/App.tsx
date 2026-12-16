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
  Notifications,
  Alert,
} from "@esp32-os/react-native";

const SLOTS = [
  { id: 1, label: "Quick", file: "note.txt" },
  { id: 2, label: "Tasks", file: "tasks.txt" },
  { id: 3, label: "Ideas", file: "ideas.txt" },
];

export default function NotesApp() {
  const [slot, setSlot] = useState(1);
  const [note, setNote] = useState("Hello ESP32-OS!");

  useEffect(() => {
    NativeModules.Fs.load("note.txt", "note");
  }, []);

  function saveActive() {
    switch (slot) {
      case 1:
        NativeModules.Fs.save("note.txt", "note");
        break;
      case 2:
        NativeModules.Fs.save("tasks.txt", "note");
        break;
      default:
        NativeModules.Fs.save("ideas.txt", "note");
        break;
    }
    Alert.alert("Note saved");
  }

  function loadActive() {
    switch (slot) {
      case 1:
        NativeModules.Fs.load("note.txt", "note");
        break;
      case 2:
        NativeModules.Fs.load("tasks.txt", "note");
        break;
      default:
        NativeModules.Fs.load("ideas.txt", "note");
        break;
    }
  }

  function clearActive() {
    setNote("");
    Alert.alert("Cleared editor");
  }

  return (
    <SafeAreaView title="Notes" subtitle="Flash Notebook" icon="note">
      <ScrollView style={styles.col}>
        <View style={styles.tabs}>
          {SLOTS.map((s) => (
            <TouchableOpacity
              key={s.id}
              variant="secondary"
              onPress={() => {
                setSlot(s.id);
                NativeModules.Fs.load(s.file, "note");
              }}
            >
              <Text>{s.label}</Text>
            </TouchableOpacity>
          ))}
        </View>
        <View style={styles.noteCard}>
          {slot === 1 && <Text style={styles.noteHdr}>Quick - /home/note.txt</Text>}
          {slot === 2 && <Text style={styles.noteHdr}>Tasks - /home/tasks.txt</Text>}
          {slot === 3 && <Text style={styles.noteHdr}>Ideas - /home/ideas.txt</Text>}
          <Text style={styles.noteBody}>{note}</Text>
        </View>
        <TextInput label="Edit Note" state="note" placeholder="Tap to type via keyboard..." />
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={saveActive}>
            <Text>Save</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.speakState("note")}>
            <Text>Speak</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={loadActive}>
            <Text>Reload</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => Notifications.send("Note", note)}>
            <Text>Pin</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={clearActive}>
            <Text>Clear</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  tabs: { flexDirection: "row", gap: 8, height: 44 },
  noteCard: { height: 92, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  noteHdr: { color: "orange" },
  noteBody: { flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
