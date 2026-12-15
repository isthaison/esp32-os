import {
  useState,
  useEffect,
  useMemo,
  useCallback,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  ProgressBar,
  StyleSheet,
  NativeModules,
  Notifications,
  Alert,
} from "@esp32-os/react-native";

const MODES = [
  { id: 0, label: "Focus 25m", secs: 1500 },
  { id: 1, label: "Short 5m", secs: 300 },
  { id: 2, label: "Long 15m", secs: 900 },
];

export default function PomodoroApp() {
  const [mode, setMode] = useState(0);
  const [secs, setSecs] = useState(1500);
  const [running, setRunning] = useState(false);
  const [sessions, setSessions] = useState(0);

  const mins = useMemo(() => Math.floor(secs / 60), [secs]);
  const rem = useMemo(() => secs % 60, [secs]);

  useInterval(() => {
    if (running) {
      setSecs(s => s - 1);
    }
  }, 1000);

  useEffect(() => {
    if (secs <= 0) {
      setRunning(false);
      NativeModules.Audio.beep(880, 200);
      if (mode === 0) {
        setSessions(s => s + 1);
        NativeModules.Audio.speak("Focus complete! Time for a 5 minute break.");
        Notifications.send("Focus", "Focus complete! Take a 5m break.");
        Alert.alert("Focus complete! Starting 5m break");
        setMode(1);
        setSecs(300);
      } else {
        NativeModules.Audio.speak("Break finished! Ready to focus.");
        Notifications.send("Focus", "Break finished! Ready to focus.");
        Alert.alert("Break finished! Ready to focus");
        setMode(0);
        setSecs(1500);
      }
    }
  }, [secs]);

  const toggleTimer = useCallback(() => {
    setRunning(r => !r);
  }, [running]);

  function resetTimer() {
    setRunning(false);
    switch (mode) {
      case 1:
        setSecs(300);
        break;
      case 2:
        setSecs(900);
        break;
      default:
        setSecs(1500);
        break;
    }
  }

  const completeNow = useCallback(() => {
    setRunning(false);
    setSecs(1500);
    setMode(0);
    setSessions(s => s + 1);
    NativeModules.Audio.beep(880, 140);
    Notifications.send("Focus", "Session logged!");
    Alert.alert("Session complete!");
  }, [sessions]);

  return (
    <SafeAreaView title="Focus" subtitle="Pomodoro" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.modes}>
          {MODES.map((m) => (
            <TouchableOpacity
              key={m.id}
              variant="secondary"
              onPress={() => {
                setRunning(false);
                setMode(m.id);
                setSecs(m.secs);
              }}
            >
              <Text>{m.label}</Text>
            </TouchableOpacity>
          ))}
        </View>
        <View style={styles.hero}>
          {mode === 0 && (
            <Text style={styles.heroSub}>Focus 25m - {running ? "Running" : "Paused"} ({sessions}/8)</Text>
          )}
          {mode === 1 && (
            <Text style={styles.heroSub}>Short 5m - {running ? "Running" : "Paused"} ({sessions}/8)</Text>
          )}
          {mode === 2 && (
            <Text style={styles.heroSub}>Long 15m - {running ? "Running" : "Paused"} ({sessions}/8)</Text>
          )}
          <Text style={styles.heroNum}>{mins}m {rem}s</Text>
        </View>
        {sessions >= 8 && (
          <View style={styles.banner}>
            <Text style={styles.bannerText}>Daily goal reached! Great work.</Text>
          </View>
        )}
        <ProgressBar label="Daily Goal" state="sessions" max={8} />
        <View style={styles.actions}>
          {running ? (
            <TouchableOpacity variant="secondary" onPress={toggleTimer}>
              <Text>Pause</Text>
            </TouchableOpacity>
          ) : (
            <TouchableOpacity variant="primary" onPress={toggleTimer}>
              <Text>Start</Text>
            </TouchableOpacity>
          )}
          <TouchableOpacity variant="secondary" onPress={resetTimer}>
            <Text>Reset</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={completeNow}>
            <Text>+1 Done</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  modes: { flexDirection: "row", gap: 8, height: 44 },
  hero: { height: 84, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroNum: { fontSize: 24, textAlign: "center", flex: 1, color: "accent" },
  banner: { height: 44, padding: 10, backgroundColor: "surface_hi", borderRadius: 14 },
  bannerText: { color: "green", textAlign: "center" },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
