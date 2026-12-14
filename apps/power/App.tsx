import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
  Notifications,
} from "@esp32-os/react-native";

export default function PowerApp() {
  return (
    <SafeAreaView title="Battery & Security" subtitle="{battery}" icon="power">
      <ScrollView style={styles.list}>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgGreen]}><Text style={styles.badgeTxt}>P</Text></View>
          <Text style={styles.label}>Battery Status</Text>
          <Text style={styles.val}>{battery}</Text>
        </View>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeTxt}>L</Text></View>
          <Text style={styles.label}>Boot Passcode Lock</Text>
          <Text style={styles.val}>{lock_state}</Text>
        </View>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeTxt}>N</Text></View>
          <Text style={styles.label}>Notifications</Text>
          <Text style={styles.val}>{notif_count} ({notif_unread} new)</Text>
        </View>
        <View style={styles.row}>
          <View style={[styles.badge, styles.bgGray]}><Text style={styles.badgeTxt}>U</Text></View>
          <Text style={styles.label}>Uptime / Board</Text>
          <Text style={styles.val}>{uptime}s · {board}</Text>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Power.lock()}>
            <Text>Lock Screen</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.toggleBootLock()}>
            <Text>Boot Lock</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => Notifications.send("Security", "Test alert from Power app")}
          >
            <Text>Test Alert</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="danger" onPress={() => NativeModules.Power.reboot()}>
            <Text>Restart ESP32-OS</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => Notifications.open()}>
            <Text>Alerts</Text>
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
