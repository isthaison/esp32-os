import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Card,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function PianoApp() {
  const [notes, setNotes] = useState(0);

  return (
    <SafeAreaView title="TonePad" subtitle="ES8311 Audio Synthesizer" icon="volume">
      <View style={styles.container}>
        <Card title="Synth Status" body="Notes played: {notes}" />
        <View style={styles.keysRow}>
          <TouchableOpacity variant="primary" onPress={() => { NativeModules.Audio.beep(523, 160); setNotes(notes + 1); }}>
            <Text>C5</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => { NativeModules.Audio.beep(587, 160); setNotes(notes + 1); }}>
            <Text>D5</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => { NativeModules.Audio.beep(659, 160); setNotes(notes + 1); }}>
            <Text>E5</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => { NativeModules.Audio.beep(784, 160); setNotes(notes + 1); }}>
            <Text>G5</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity variant="secondary" onPress={() => { NativeModules.Audio.beep(880, 180); setNotes(notes + 1); }}>
            <Text>A5</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => { NativeModules.Audio.beep(1046, 200); setNotes(notes + 1); }}>
            <Text>C6</Text>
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
  keysRow: { flexDirection: "row", gap: 8, height: 44 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
