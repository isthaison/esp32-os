import {
  useState,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  ProgressBar,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

const TEMPOS = [
  { label: "60", bpm: 60 },
  { label: "90", bpm: 90 },
  { label: "120", bpm: 120 },
  { label: "150", bpm: 150 },
];

export default function MetronomeApp() {
  const [bpm, setBpm] = useState(120);
  const [running, setRunning] = useState(0);
  const [beat, setBeat] = useState(1);
  const [accum, setAccum] = useState(0);

  useInterval(() => {
    if (running === 1) {
      setAccum(a => a + bpm);
      if (accum >= 600) {
        if (beat === 1) {
          NativeModules.Audio.beep(988, 45);
        } else {
          NativeModules.Audio.beep(659, 35);
        }
        setBeat(b => (b >= 4 ? 1 : b + 1));
        setAccum(a => a - 600);
      }
    }
  }, 100);

  return (
    <SafeAreaView title="Metronome" subtitle="{bpm} BPM · 4/4" icon="volume">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Beat {beat} / 4  ·  {running === 1 ? "Playing" : "Stopped"}</Text>
          <Text style={styles.heroNum}>{bpm} BPM</Text>
        </View>
        <ProgressBar label="Measure Position" state="beat" max={4} />
        <View style={styles.actions}>
          {TEMPOS.map((t) => (
            <TouchableOpacity
              key={t.label}
              variant="secondary"
              onPress={() => setBpm(t.bpm)}
            >
              <Text>{t.label} BPM</Text>
            </TouchableOpacity>
          ))}
        </View>
        <View style={styles.actions}>
          <TouchableOpacity
            variant="secondary"
            onPress={() => setBpm(v => (v > 40 ? v - 5 : 40))}
          >
            <Text>-5 BPM</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => setBpm(v => (v < 220 ? v + 5 : 220))}
          >
            <Text>+5 BPM</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              setRunning(r => (r === 1 ? 0 : 1));
              setAccum(0);
              setBeat(1);
            }}
          >
            <Text>{running === 1 ? "Stop" : "Start"}</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hero: { height: 96, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroNum: { fontSize: 26, color: "accent", textAlign: "center", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
