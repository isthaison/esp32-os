import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  ProgressBar,
  Slider,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function ThemeApp() {
  const [bri, setBri] = useState(80);
  const accents = [
    { id: "teal" as const, label: "Teal", bg: styles.swTeal },
    { id: "blue" as const, label: "Blue", bg: styles.swBlue },
    { id: "violet" as const, label: "Violet", bg: styles.swViolet },
    { id: "green" as const, label: "Green", bg: styles.swGreen },
    { id: "amber" as const, label: "Amber", bg: styles.swAmber },
  ];

  return (
    <SafeAreaView title="Appearance" subtitle="{theme} - {accent}" icon="brightness">
      <ScrollView style={styles.list}>
        <View style={styles.row}>
          <Text style={styles.label}>Mode / Accent</Text>
          <Text style={styles.val}>{theme} - {accent}</Text>
        </View>
        <ProgressBar label="Backlight ({brightness})" state="brightness" max={100} />
        <Slider label="Brightness %" state="bri" min={10} max={100} onValueChange="display:bright" />
        <View style={styles.swatchRow}>
          {accents.map((a) => (
            <TouchableOpacity
              key={a.id}
              style={[styles.swatch, a.bg]}
              onPress={() => NativeModules.Display.setAccent(a.id)}
            >
              <Text style={styles.swTxt}>{a.label}</Text>
            </TouchableOpacity>
          ))}
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Display.toggleTheme()}>
            <Text>Light / Dark</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.brightnessDown()}>
            <Text>Dimmer -</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.brightnessUp()}>
            <Text>Brighter +</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 44, padding: 10, backgroundColor: "card", borderRadius: 14 },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 180 },
  swatchRow: { flexDirection: "row", gap: 8, height: 56 },
  swatch: { flex: 1, borderRadius: 16, padding: 10 },
  swTeal: { backgroundColor: "#30B0C7" },
  swBlue: { backgroundColor: "#007AFF" },
  swViolet: { backgroundColor: "#AF52DE" },
  swGreen: { backgroundColor: "#34C759" },
  swAmber: { backgroundColor: "#FF9500" },
  swTxt: { color: "white", textAlign: "center", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
