import {
  useState,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  Slider,
  StyleSheet,
  NativeModules,
  Notifications,
  DateTime,
  navigation,
} from "@esp32-os/react-native";

export default function SettingsApp() {
  const [bright, setBright] = useState(80);
  const [vol, setVol] = useState(70);
  const [pin, setPin] = useState("");

  return (
    <Navigator initial="main" icon="control">
      <Screen name="main" title="Settings">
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
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("display")}>
            <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeText}>D</Text></View>
            <Text style={styles.title}>Display &amp; Sound</Text>
            <Text style={styles.value}>{theme} {brightness}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("security")}>
            <View style={[styles.badge, styles.bgRed]}><Text style={styles.badgeText}>P</Text></View>
            <Text style={styles.title}>Security &amp; Alerts</Text>
            <Text style={styles.value}>{lock_state} · {notif_count}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("language")}>
            <View style={[styles.badge, styles.bgIndigo]}><Text style={styles.badgeText}>L</Text></View>
            <Text style={styles.title}>Language &amp; Time</Text>
            <Text style={styles.value}>{clock}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("storage")}>
            <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeText}>S</Text></View>
            <Text style={styles.title}>Storage</Text>
            <Text style={styles.value}>{apps_count} apps</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => NativeModules.App.open("power")}>
            <View style={[styles.badge, styles.bgGreen]}><Text style={styles.badgeText}>E</Text></View>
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
      </Screen>

      <Screen name="display" title="Display & Sound">
        <ScrollView style={styles.list}>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Appearance</Text>
            <Text style={styles.valWide}>{theme}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Display.toggleTheme()}>
              <Text>Light / Dark</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.cycleAccent()}>
              <Text>Accent Color</Text>
            </TouchableOpacity>
          </View>
          <Slider label="Brightness %" state="bright" min={10} max={100} onValueChange="display:bright" />
          <Slider label="Speaker Volume %" state="vol" min={0} max={100} onValueChange="beep:vol" />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Audio.beep(880, 160)}>
              <Text>Test Beep</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.toggleMute()}>
              <Text>Mute / Unmute</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="security" title="Security & Alerts">
        <ScrollView style={styles.list}>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Boot Passcode</Text>
            <Text style={styles.valWide}>{lock_state}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Auto-Lock Timeout</Text>
            <Text style={styles.valWide}>{auto_lock}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Alerts / DND</Text>
            <Text style={styles.valWide}>{notif_count} ({notif_unread} new) - DND {dnd_state}</Text>
          </View>
          <TextInput label="4-Digit Lock PIN" state="pin" placeholder="Default 1234" secureTextEntry />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Power.setPin("pin")}>
              <Text>Save PIN</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.cycleAutoLock()}>
              <Text>Auto-Lock</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Power.toggleBootLock()}>
              <Text>Boot Lock</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Power.lock()}>
              <Text>Lock Now</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => Notifications.open()}>
              <Text>Open Alerts</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.toggleDnd()}>
              <Text>Toggle DND</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.clear()}>
              <Text>Clear</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="language" title="Language & Time">
        <ScrollView style={styles.list}>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Language</Text>
            <Text style={styles.valWide}>{lang}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Date &amp; Sync</Text>
            <Text style={styles.valWide}>{date} · {time_synced}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Clock</Text>
            <Text style={styles.valWide}>{clock} ({tz})</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.setLang("en")}><Text>English</Text></TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.setLang("vi")}><Text>Tieng Viet</Text></TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.setLang("zh")}><Text>Zhongwen</Text></TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => DateTime.tzDown()}><Text>UTC -1h</Text></TouchableOpacity>
            <TouchableOpacity variant="primary" onPress={() => DateTime.sync()}><Text>Sync Net</Text></TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => DateTime.toggle24h()}><Text>12h / 24h</Text></TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => DateTime.tzUp()}><Text>UTC +1h</Text></TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="storage" title="Storage">
        <ScrollView style={styles.list}>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Internal Flash</Text>
            <Text style={styles.valWide}>{int_storage}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>External SD</Text>
            <Text style={styles.valWide}>{sd_storage}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Kernel Heap</Text>
            <Text style={styles.valWide}>{heap}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.App.open("files")}>
              <Text>Open Files</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Net.openStore()}>
              <Text>App Store</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

    </Navigator>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 6 },
  row: { flexDirection: "row", height: 44, padding: 8, gap: 10, backgroundColor: "card", borderRadius: 14 },
  infoRow: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeText: { color: "white", textAlign: "center", flex: 1 },
  title: { flex: 1 },
  value: { color: "muted", textAlign: "right", flex: 1 },
  valWide: { color: "muted", textAlign: "right", flex: 1 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgGreen: { backgroundColor: "#34C759" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgIndigo: { backgroundColor: "#5856D6" },
  bgPurple: { backgroundColor: "#AF52DE" },
  bgRed: { backgroundColor: "#FF3B30" },
  bgGray: { backgroundColor: "#8E8E93" },
});
