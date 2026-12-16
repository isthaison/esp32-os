import {
  useState,
  useInterval,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  ProgressBar,
  StyleSheet,
  DateTime,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

const PRESETS = [
  { label: "05:00", h: 5, m: 0 },
  { label: "06:00", h: 6, m: 0 },
  { label: "06:30", h: 6, m: 30 },
  { label: "07:00", h: 7, m: 0 },
];

const QUICK_PHRASES = [
  { label: "5h Sang", text: "Chao buoi sang! Da 5 gio sang roi, thuc day thoi!" },
  { label: "Tap The Duc", text: "Day tap the duc buoi sang nao! Co len!" },
  { label: "Uong Nuoc", text: "Nho uong mot coc nuoc am buoi sang nhe!" },
  { label: "Good Morning", text: "Good morning! Time to wake up and shine!" },
];

export default function AlarmApp() {
  const [tick, setTick] = useState(0);
  const [msg, setMsg] = useState("");

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <Navigator initial="main" icon="bell">
      <Screen name="main" title="Voice Alarm">
        <ScrollView style={styles.col}>
          <View style={styles.hero}>
            <Text style={styles.heroSub}>Alarm ({alarm_state}) - {alarm_countdown}</Text>
            <Text style={styles.heroClock}>{alarm_time}</Text>
            <Text style={styles.heroSrc}>{alarm_voice_src}  |  Now {clock}</Text>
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
          </View>
          <View style={styles.actions}>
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
          <ProgressBar label="Speaker Volume ({volume})" state="volume" max={100} />
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.volumeDown()}>
              <Text>Vol -</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.volumeUp()}>
              <Text>Vol +</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.toggleMute()}>
              <Text>Mute</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("voice")}>
              <Text>Voice Studio</Text>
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
      </Screen>

      <Screen name="voice" title="Voice Studio">
        <ScrollView style={styles.col}>
          <View style={styles.infoCard}>
            <Text style={styles.infoTitle}>Active Voice Source</Text>
            <Text style={styles.infoVal}>{alarm_voice_src}</Text>
            <Text style={styles.infoHint}>Priority: /sd/alarm.wav &gt; /home/alarm.txt &gt; Offline TTS</Text>
          </View>
          <TextInput
            label="Custom Wake-up Phrase"
            state="msg"
            placeholder="Chao buoi sang! Thuc day thoi!"
          />
          <View style={styles.actions}>
            {QUICK_PHRASES.map((q) => (
              <TouchableOpacity
                key={q.label}
                variant="secondary"
                onPress={() => NativeModules.Audio.speak(q.text)}
              >
                <Text>{q.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Audio.speakState("msg")}>
              <Text>Speak Now</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Fs.save("alarm.txt", "msg")}>
              <Text>Save Alarm</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Fs.remove("alarm.txt")}>
              <Text>Reset</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hero: { height: 106, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroClock: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  heroSrc: { color: "faint", textAlign: "center" },
  infoCard: { height: 84, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  infoTitle: { color: "muted" },
  infoVal: { color: "accent" },
  infoHint: { color: "faint" },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
