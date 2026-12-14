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

  return (
    <SafeAreaView title="TonePad" subtitle="ES8311 Synth" icon="volume">
      <View style={styles.container}>
        <View style={styles.banner}>
          <Text style={styles.bannerLbl}>Notes Played</Text>
          <Text style={styles.bannerVal}>{notes}</Text>
        </View>
        <View style={styles.padsRow}>
          <TouchableOpacity style={[styles.pad, styles.p1]} onPress={() => { NativeModules.Audio.beep(523, 180); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>C5</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.pad, styles.p2]} onPress={() => { NativeModules.Audio.beep(587, 180); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>D5</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.pad, styles.p3]} onPress={() => { NativeModules.Audio.beep(659, 180); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>E5</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.pad, styles.p4]} onPress={() => { NativeModules.Audio.beep(698, 180); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>F5</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.padsRow}>
          <TouchableOpacity style={[styles.pad, styles.p5]} onPress={() => { NativeModules.Audio.beep(784, 180); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>G5</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.pad, styles.p6]} onPress={() => { NativeModules.Audio.beep(880, 180); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>A5</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.pad, styles.p7]} onPress={() => { NativeModules.Audio.beep(988, 180); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>B5</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.pad, styles.p8]} onPress={() => { NativeModules.Audio.beep(1046, 220); setNotes(notes + 1); }}>
            <Text style={styles.padTxt}>C6</Text>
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
  p1: { backgroundColor: "#FF3B30" },
  p2: { backgroundColor: "#FF9500" },
  p3: { backgroundColor: "#FFCC00" },
  p4: { backgroundColor: "#34C759" },
  p5: { backgroundColor: "#30B0C7" },
  p6: { backgroundColor: "#007AFF" },
  p7: { backgroundColor: "#5856D6" },
  p8: { backgroundColor: "#AF52DE" },
});
