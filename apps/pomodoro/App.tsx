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
  Alert,
} from "@esp32-os/react-native";

export default function PomodoroApp() {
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
      setSessions(s => s + 1);
      NativeModules.Audio.beep(880, 200);
      Alert.alert("Focus session complete!");
      setSecs(1500);
    }
  }, [secs]);

  const toggleTimer = useCallback(() => {
    setRunning(r => !r);
  }, [running]);

  const resetTimer = useCallback(() => {
    setRunning(false);
    setSecs(1500);
  }, []);

  const completeNow = useCallback(() => {
    setRunning(false);
    setSecs(1500);
    setSessions(s => s + 1);
    NativeModules.Audio.beep(880, 140);
    Alert.alert("Session complete!");
  }, [sessions]);

  return (
    <SafeAreaView title="Focus" subtitle="Pomodoro" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>{running ? "Focusing..." : "Paused"} ({sessions} / 8)</Text>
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
            <Text>Reset 25m</Text>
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
  col: { flex: 1, gap: 10 },
  hero: { height: 88, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 18 },
  heroSub: { color: "muted", textAlign: "center" },
  heroNum: { fontSize: 24, textAlign: "center", flex: 1, color: "accent" },
  banner: { height: 36, padding: 8, backgroundColor: "surface_hi", borderRadius: 12 },
  bannerText: { color: "green", textAlign: "center" },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
