import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function PianoApp() {
  const [notes, setNotes] = useState(0);
  const octaveRows = [
    [
      { note: "C5", freq: 523, ms: 180, style: styles.p1 },
      { note: "D5", freq: 587, ms: 180, style: styles.p2 },
      { note: "E5", freq: 659, ms: 180, style: styles.p3 },
      { note: "F5", freq: 698, ms: 180, style: styles.p4 },
    ],
    [
      { note: "G5", freq: 784, ms: 180, style: styles.p5 },
      { note: "A5", freq: 880, ms: 180, style: styles.p6 },
      { note: "B5", freq: 988, ms: 180, style: styles.p7 },
      { note: "C6", freq: 1046, ms: 220, style: styles.p8 },
    ],
  ];

  function playScale() {
    octaveRows.flatMap((r) => r).forEach(({ freq }) => {
      NativeModules.Audio.beep(freq, 90);
    });
    setNotes(notes + 8);
  }

  function playChord() {
    octaveRows
      .flatMap((r) => r)
      .filter(({ note }) => note === "C5" || note === "E5" || note === "G5" || note === "C6")
      .forEach(({ freq }) => {
        NativeModules.Audio.beep(freq, 120);
      });
    setNotes(notes + 4);
  }

  return (
    <SafeAreaView title="TonePad" subtitle="ES8311 Synth" icon="volume">
      <View style={styles.container}>
        <View style={styles.banner}>
          <Text style={styles.bannerLbl}>Notes Played</Text>
          <Text style={styles.bannerVal}>{notes}</Text>
        </View>
        {octaveRows.map((row, rowIdx) => (
          <View key={rowIdx} style={styles.padsRow}>
            {row.map(({ note, freq, ms, style }) => (
              <TouchableOpacity
                key={note}
                style={[styles.pad, style]}
                onPress={() => {
                  NativeModules.Audio.beep(freq, ms);
                  setNotes(notes + 1);
                }}
              >
                <Text style={styles.padTxt}>{note}</Text>
              </TouchableOpacity>
            ))}
          </View>
        ))}
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={playScale}>
            <Text>Play Scale</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={playChord}>
            <Text>C-Maj Arp</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => setNotes(0)}>
            <Text>Reset</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 10 },
  banner: { flexDirection: "row", height: 42, padding: 10, backgroundColor: "card", borderRadius: 14 },
  bannerLbl: { flex: 1 },
  bannerVal: { color: "accent", textAlign: "right", width: 80 },
  padsRow: { flexDirection: "row", gap: 10, flex: 1 },
  pad: { flex: 1, borderRadius: 18, padding: 12 },
  padTxt: { color: "white", textAlign: "center", flex: 1, fontSize: 22 },
  actions: { flexDirection: "row", gap: 8, height: 38 },
  p1: { backgroundColor: "#FF3B30" },
  p2: { backgroundColor: "#FF9500" },
  p3: { backgroundColor: "#FFCC00" },
  p4: { backgroundColor: "#34C759" },
  p5: { backgroundColor: "#30B0C7" },
  p6: { backgroundColor: "#007AFF" },
  p7: { backgroundColor: "#5856D6" },
  p8: { backgroundColor: "#AF52DE" },
});
