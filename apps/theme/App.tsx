import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function ThemeApp() {
  return (
    <SafeAreaView title="Appearance" subtitle="{theme}" icon="brightness">
      <ScrollView style={styles.list}>
        <View style={styles.row}>
          <Text style={styles.label}>Current Mode</Text>
          <Text style={styles.val}>{theme}</Text>
        </View>
        <View style={styles.row}>
          <Text style={styles.label}>Backlight</Text>
          <Text style={styles.val}>{brightness}</Text>
        </View>
        <View style={styles.previewRow}>
          <TouchableOpacity style={[styles.tile, styles.tileLight]} onPress={() => NativeModules.Display.toggleTheme()}>
            <Text style={styles.txtDark}>Light / Dark</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.tile, styles.tileBlue]} onPress={() => NativeModules.Display.cycleAccent()}>
            <Text style={styles.txtWhite}>Cycle Accent</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.brightnessDown()}>
            <Text>Dimmer -</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Display.brightnessUp()}>
            <Text>Brighter +</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 42, padding: 10, backgroundColor: "card", borderRadius: 12 },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 160 },
  previewRow: { flexDirection: "row", gap: 10, height: 84 },
  tile: { flex: 1, borderRadius: 18, padding: 14 },
  tileLight: { backgroundColor: "#E5E5EA" },
  tileBlue: { backgroundColor: "#007AFF" },
  txtDark: { color: "black", textAlign: "center", flex: 1, fontSize: 20 },
  txtWhite: { color: "white", textAlign: "center", flex: 1, fontSize: 20 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
