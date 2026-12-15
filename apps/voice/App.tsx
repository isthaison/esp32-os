import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  ProgressBar,
  StyleSheet,
  NativeModules,
  Notifications,
} from "@esp32-os/react-native";

const PHRASES = [
  { label: "Xin Chao", text: "Xin chao! Toi la ESP32 OS." },
  { label: "Bao Thuc", text: "Chao buoi sang! Da 5 gio sang roi, thuc day thoi!" },
  { label: "Hello", text: "Hello! Welcome to ESP32 OS on bare metal Rust." },
  { label: "Status", text: "System online. All hardware services are ready." },
];

export default function VoiceLabApp() {
  const [text, setText] = useState("Xin chao ESP32 OS!");

  return (
    <SafeAreaView title="Voice Lab" subtitle="ES8311 TTS · {volume}" icon="volume">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Offline Formant Speech Engine (16 kHz)</Text>
          <Text style={styles.heroText}>{text}</Text>
        </View>
        <ProgressBar label="Speaker Volume ({volume})" state="volume" max={100} />
        <ProgressBar label="Mic: {mic_level}" state="mic_pct" max={100} />
        <TextInput
          label="Type Message to Speak"
          state="text"
          placeholder="Enter Vietnamese or English text..."
        />
        <View style={styles.actions}>
          {PHRASES.map((p) => (
            <TouchableOpacity
              key={p.label}
              variant="secondary"
              onPress={() => NativeModules.Audio.speak(p.text)}
            >
              <Text>{p.label}</Text>
            </TouchableOpacity>
          ))}
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Audio.speakState("text")}>
            <Text>Speak Text</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.playAlarmVoice()}>
            <Text>Alarm Voice</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => Notifications.speakLatest()}>
            <Text>Read Alert</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.volumeDown()}>
            <Text>Vol -10%</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.volumeUp()}>
            <Text>Vol +10%</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.toggleMute()}>
            <Text>Mute</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.beep(880, 140)}>
            <Text>Chime</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.testMic()}>
            <Text>Mic Test</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Audio.echoTest()}>
            <Text>Echo 1s</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hero: { height: 84, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroText: { color: "accent", textAlign: "center", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
