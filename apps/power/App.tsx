import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function PowerApp() {
  return (
    <SafeAreaView title="Battery & Power" subtitle="{battery}" icon="power">
      <ScrollView style={styles.list}>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgGreen]}><Text style={styles.badgeTxt}>P</Text></View>
          <Text style={styles.label}>Battery Status</Text>
          <Text style={styles.val}>{battery}</Text>
        </View>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeTxt}>U</Text></View>
          <Text style={styles.label}>System Uptime</Text>
          <Text style={styles.val}>{uptime}s</Text>
        </View>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgGray]}><Text style={styles.badgeTxt}>B</Text></View>
          <Text style={styles.label}>Board</Text>
          <Text style={styles.val}>{board}</Text>
        </View>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeTxt}>F</Text></View>
          <Text style={styles.label}>Internal Flash</Text>
          <Text style={styles.val}>{int_storage}</Text>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="danger" onPress={() => NativeModules.Power.reboot()}>
            <Text>Restart ESP32-OS</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Sys.openSettings()}>
            <Text>Settings</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 6 },
  row: { flexDirection: "row", height: 46, padding: 9, gap: 10, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeTxt: { color: "white", textAlign: "center", flex: 1 },
  bgGreen: { backgroundColor: "#34C759" },
  bgBlue: { backgroundColor: "#007AFF" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgGray: { backgroundColor: "#8E8E93" },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 230 },
  actions: { flexDirection: "row", gap: 8, height: 40 },
});
