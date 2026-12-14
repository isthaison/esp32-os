import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function SettingsApp() {
  return (
    <SafeAreaView title="Settings" subtitle="{os_ver}" icon="control">
      <ScrollView style={styles.list}>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.Net.openWifi()}>
          <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeText}>W</Text></View>
          <Text style={styles.title}>Wi-Fi</Text>
          <Text style={styles.value}>{wifi_ssid}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.Net.openBle()}>
          <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeText}>B</Text></View>
          <Text style={styles.title}>Bluetooth</Text>
          <Text style={styles.value}>{ble_state}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.App.open("dimmer")}>
          <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeText}>D</Text></View>
          <Text style={styles.title}>Display &amp; Brightness</Text>
          <Text style={styles.value}>{theme} {brightness}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.App.open("language")}>
          <View style={[styles.badge, styles.bgIndigo]}><Text style={styles.badgeText}>L</Text></View>
          <Text style={styles.title}>Language &amp; Region</Text>
          <Text style={styles.value}>{lang} {clock}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.App.open("files")}>
          <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeText}>S</Text></View>
          <Text style={styles.title}>Storage</Text>
          <Text style={styles.value}>{int_storage}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.App.open("power")}>
          <View style={[styles.badge, styles.bgGreen]}><Text style={styles.badgeText}>P</Text></View>
          <Text style={styles.title}>Battery &amp; Power</Text>
          <Text style={styles.value}>{battery}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.Sys.openTasks()}>
          <View style={[styles.badge, styles.bgPurple]}><Text style={styles.badgeText}>T</Text></View>
          <Text style={styles.title}>Activity &amp; Tasks</Text>
          <Text style={styles.value}>{tasks}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.App.open("about")}>
          <View style={[styles.badge, styles.bgGray]}><Text style={styles.badgeText}>i</Text></View>
          <Text style={styles.title}>About</Text>
          <Text style={styles.value}>{os_ver}</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 6 },
  row: { flexDirection: "row", height: 44, padding: 8, gap: 10, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeText: { color: "white", textAlign: "center", flex: 1 },
  title: { flex: 1 },
  value: { color: "muted", textAlign: "right", width: 210 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgGreen: { backgroundColor: "#34C759" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgIndigo: { backgroundColor: "#5856D6" },
  bgPurple: { backgroundColor: "#AF52DE" },
  bgGray: { backgroundColor: "#8E8E93" },
});
