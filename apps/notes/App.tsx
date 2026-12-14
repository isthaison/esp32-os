import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Card,
  TextInput,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function NotesApp() {
  const [note, setNote] = useState("Hello ESP32-OS!");

  return (
    <SafeAreaView title="Notes" subtitle="Persistent Flash /home/note.txt" icon="search">
      <View style={styles.container}>
        <TextInput label="Quick Note" state="note" placeholder="Tap & type via kbd/BLE..." />
        <Card title="Preview" body="{note}" />
        <View style={styles.row}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Fs.save("note.txt", "note")}>
            <Text>Save Flash</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.load("note.txt", "note")}>
            <Text>Load Flash</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
