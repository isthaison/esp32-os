import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  Slider,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function DimmerApp() {
  const [bright, setBright] = useState(80);
  const [vol, setVol] = useState(70);

  return (
    <SafeAreaView title="Display & Sound" subtitle="{theme} {brightness}" icon="brightness">
      <ScrollView style={styles.list}>
        <View style={styles.row}>
          <Text style={styles.label}>Appearance</Text>
          <Text style={styles.val}>{theme} - {accent}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>Audio / Backlight</Text>
          <Text style={styles.val}>{volume} / {brightness}</Text>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Display.toggleTheme()}>
            <Text>Toggle Light / Dark</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.cycleAccent()}>
            <Text>Cycle Accent Color</Text>
          </TouchableOpacity>
        </View>
        <Slider label="Brightness %" state="bright" min={10} max={100} onValueChange="display:bright" />
        <Slider label="Speaker Volume %" state="vol" min={0} max={100} onValueChange="beep:vol" />
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              NativeModules.Audio.beep(880, 160);
              Alert.alert("Audio test");
            }}
          >
            <Text>Test Beep</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.toggleMute()}>
            <Text>Mute / Unmute</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 180 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
