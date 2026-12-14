import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Card,
  ProgressBar,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function PomodoroApp() {
  const [sessions, setSessions] = useState(0);

  return (
    <SafeAreaView title="Pomodoro" subtitle="Focus Session Tracker" icon="bell">
      <View style={styles.container}>
        <Card title="Focus Progress" body="Completed sessions: {sessions} / 8" />
        <ProgressBar label="Daily Target (8)" state="sessions" max={8} />
        <View style={styles.row}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              setSessions(sessions + 1);
              NativeModules.Audio.beep(880, 140);
              Alert.alert("Session complete!");
            }}
          >
            <Text>+1 Focus</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => setSessions(0)}>
            <Text>Reset</Text>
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
