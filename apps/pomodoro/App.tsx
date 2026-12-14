import {
  useState,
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
  const [sessions, setSessions] = useState(0);

  return (
    <SafeAreaView title="Focus" subtitle="Pomodoro" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Completed Focus Sessions</Text>
          <Text style={styles.heroNum}>{sessions} / 8</Text>
        </View>
        <ProgressBar label="Daily Goal" state="sessions" max={8} />
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              setSessions(sessions + 1);
              NativeModules.Audio.beep(880, 140);
              Alert.alert("Session complete!");
            }}
          >
            <Text>+1 Focus Session</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => setSessions(0)}>
            <Text>Reset</Text>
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
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
