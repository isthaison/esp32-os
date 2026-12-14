import {
  useState,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  Slider,
  StyleSheet,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

export default function SettingsApp() {
  const [bright, setBright] = useState(80);
  const [vol, setVol] = useState(70);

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
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("language")}>
            <View style={[styles.badge, styles.bgIndigo]}><Text style={styles.badgeText}>L</Text></View>
            <Text style={styles.title}>Language &amp; Region</Text>
            <Text style={styles.value}>{clock}</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("storage")}>
            <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeText}>S</Text></View>
            <Text style={styles.title}>Storage</Text>
            <Text style={styles.value}>{apps_count} apps</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("power")}>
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
          <TouchableOpacity style={styles.row} onPress={() => navigation.navigate("about")}>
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

      <Screen name="language" title="Language & Region">
        <ScrollView style={styles.list}>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Active</Text>
            <Text style={styles.valWide}>{lang}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Clock</Text>
            <Text style={styles.valWide}>{clock}</Text>
          </View>
          <TouchableOpacity style={styles.row} onPress={() => NativeModules.Locale.setLang("en")}>
            <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeText}>EN</Text></View>
            <Text style={styles.title}>English</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => NativeModules.Locale.setLang("vi")}>
            <View style={[styles.badge, styles.bgRed]}><Text style={styles.badgeText}>VI</Text></View>
            <Text style={styles.title}>Tieng Viet</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.row} onPress={() => NativeModules.Locale.setLang("zh")}>
            <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeText}>ZH</Text></View>
            <Text style={styles.title}>Zhongwen</Text>
            <Text style={styles.chev}>&gt;</Text>
          </TouchableOpacity>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.tzDown()}><Text>UTC -1h</Text></TouchableOpacity>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Locale.toggle24h()}><Text>12h / 24h</Text></TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.tzUp()}><Text>UTC +1h</Text></TouchableOpacity>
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

      <Screen name="power" title="Battery & Power">
        <ScrollView style={styles.list}>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Battery</Text>
            <Text style={styles.valWide}>{battery}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Uptime</Text>
            <Text style={styles.valWide}>{uptime}s</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Board</Text>
            <Text style={styles.valWide}>{board}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Power.reboot()}>
              <Text>Restart ESP32-OS</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="about" title="About">
        <ScrollView style={styles.list}>
          <View style={styles.infoRow}>
            <Text style={styles.title}>OS Version</Text>
            <Text style={styles.valWide}>{os_ver}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Board</Text>
            <Text style={styles.valWide}>{board}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Wi-Fi IP</Text>
            <Text style={styles.valWide}>{wifi}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Kernel Heap</Text>
            <Text style={styles.valWide}>{heap}</Text>
          </View>
          <View style={styles.infoRow}>
            <Text style={styles.title}>Uptime</Text>
            <Text style={styles.valWide}>{uptime}s</Text>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 6 },
  row: { flexDirection: "row", height: 44, padding: 8, gap: 10, backgroundColor: "card", borderRadius: 14 },
  infoRow: { flexDirection: "row", height: 40, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 12 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeText: { color: "white", textAlign: "center", flex: 1 },
  title: { flex: 1 },
  value: { color: "muted", textAlign: "right", width: 150 },
  valWide: { color: "muted", textAlign: "right", flex: 1 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  actions: { flexDirection: "row", gap: 8, height: 38 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgGreen: { backgroundColor: "#34C759" },
  bgOrange: { backgroundColor: "#FF9500" },
  bgIndigo: { backgroundColor: "#5856D6" },
  bgPurple: { backgroundColor: "#AF52DE" },
  bgRed: { backgroundColor: "#FF3B30" },
  bgGray: { backgroundColor: "#8E8E93" },
});
