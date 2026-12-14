import {
  useState,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
  DateTime,
  Alert,
} from "@esp32-os/react-native";

export default function AlarmApp() {
  const [tick, setTick] = useState(0);

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <SafeAreaView title="Alarm" subtitle="{clock}" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Daily Alarm ({alarm_state}) · Now {clock}</Text>
          <Text style={styles.heroClock}>{alarm_time}</Text>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.alarmHourDown()}>
            <Text>-1h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.alarmHourUp()}>
            <Text>+1h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.alarmMinDown()}>
            <Text>-5m</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.alarmMinUp()}>
            <Text>+5m</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => DateTime.toggleAlarm()}>
            <Text>Arm / Disarm</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => {
              NativeModules.Audio.beep(880, 200);
              Alert.alert("Alarm chimed");
            }}
          >
            <Text>Test Chime</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  hero: { height: 92, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 18 },
  heroSub: { color: "muted", textAlign: "center" },
  heroClock: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
