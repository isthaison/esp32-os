import {
  useState,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  DateTime,
  NativeModules,
} from "@esp32-os/react-native";

const PRESETS = [
  { label: "05:00", h: 5, m: 0 },
  { label: "06:00", h: 6, m: 0 },
  { label: "06:30", h: 6, m: 30 },
  { label: "07:00", h: 7, m: 0 },
];

export default function AlarmApp() {
  const [tick, setTick] = useState(0);

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <SafeAreaView title="Voice Alarm" subtitle="{clock}" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Speaking Alarm ({alarm_state}) - {alarm_countdown}</Text>
          <Text style={styles.heroClock}>{alarm_time}</Text>
        </View>
        <View style={styles.actions}>
          {PRESETS.map((p) => (
            <TouchableOpacity
              key={p.label}
              variant="secondary"
              onPress={() => DateTime.setAlarm(p.h, p.m)}
            >
              <Text>{p.label}</Text>
            </TouchableOpacity>
          ))}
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
          <TouchableOpacity variant="secondary" onPress={() => DateTime.alarmMin1Down()}>
            <Text>-1m</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.alarmMin1Up()}>
            <Text>+1m</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => DateTime.toggleAlarm()}>
            <Text>Arm / Off</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.playAlarmVoice()}>
            <Text>Speak</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.snoozeAlarm()}>
            <Text>Snooze 5m</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={() => DateTime.testAlarm()}>
            <Text>Ring Test</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hero: { height: 92, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 18 },
  heroSub: { color: "muted", textAlign: "center" },
  heroClock: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  actions: { flexDirection: "row", gap: 6, height: 40 },
});
