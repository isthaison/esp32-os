import {
  useState,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  List,
  ProgressBar,
  StyleSheet,
  NativeModules,
  Notifications,
  navigation,
} from "@esp32-os/react-native";

export default function PowerApp() {
  const [sel_notif, setSelNotif] = useState("");

  return (
    <Navigator initial="main" icon="power">
      <Screen name="main" title="Battery & Security" subtitle="{power_mode}">
        <ScrollView style={styles.list}>
          <ProgressBar label="Battery ({battery} · {battery_mv})" state="battery" max={100} />
          <View style={styles.row}>
            <View style={[styles.badge, styles.bgGreen]}><Text style={styles.badgeTxt}>P</Text></View>
            <Text style={styles.label}>Power / Voltage</Text>
            <Text style={styles.val}>{power_mode} · {battery_mv}</Text>
          </View>
          <View style={styles.row}>
            <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeTxt}>L</Text></View>
            <Text style={styles.label}>Lock / Auto-Lock</Text>
            <Text style={styles.val}>{lock_state} / {auto_lock}</Text>
          </View>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("alerts")}>
            <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeTxt}>N</Text></View>
            <Text style={styles.label}>Notifications (DND: {dnd_state})</Text>
            <Text style={styles.val}>{notif_count} ({notif_unread} new) &gt;</Text>
          </TouchableOpacity>
          <View style={styles.row}>
            <View style={[styles.badge, styles.bgGray]}><Text style={styles.badgeTxt}>U</Text></View>
            <Text style={styles.label}>Uptime / Board</Text>
            <Text style={styles.val}>{uptime}s - {board}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Power.togglePowerSave()}>
              <Text>Low Power</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.sampleBattery()}>
              <Text>Sample ADC</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.lock()}>
              <Text>Lock Now</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.cycleAutoLock()}>
              <Text>Auto-Lock</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.toggleBootLock()}>
              <Text>Boot Lock</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("alerts")}>
              <Text>Alerts ({notif_count})</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.speakLatest()}>
              <Text>Read Alert</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Power.reboot()}>
              <Text>Restart</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="alerts" title="Notifications">
        <View style={styles.list}>
          <List source="notifs" onSelect="sel_notif" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Audio.speakState("sel_notif")}>
              <Text>Speak</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.dismiss("sel_notif")}>
              <Text>Dismiss</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.markRead()}>
              <Text>Read ({notif_unread})</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.toggleDnd()}>
              <Text>DND: {dnd_state}</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => Notifications.clear()}>
              <Text>Clear</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 8 },
  row: { flexDirection: "row", height: 46, padding: 9, gap: 10, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeTxt: { color: "white", textAlign: "center", flex: 1 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgGreen: { backgroundColor: "#34C759" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgGray: { backgroundColor: "#8E8E93" },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
