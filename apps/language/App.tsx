import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function LanguageApp() {
  return (
    <SafeAreaView title="Language & Region" subtitle="{lang}" icon="globe">
      <ScrollView style={styles.list}>
        <View style={styles.infoRow}>
          <Text style={styles.label}>Active Language</Text>
          <Text style={styles.val}>{lang}</Text>
        </View>
        <View style={styles.infoRow}>
          <Text style={styles.label}>Local Clock</Text>
          <Text style={styles.val}>{clock}</Text>
        </View>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.Locale.setLang("en")}>
          <View style={[styles.badge, styles.bgBlue]}><Text style={styles.badgeTxt}>EN</Text></View>
          <Text style={styles.label}>English (United States)</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.Locale.setLang("vi")}>
          <View style={[styles.badge, styles.bgRed]}><Text style={styles.badgeTxt}>VI</Text></View>
          <Text style={styles.label}>Tieng Viet (Vietnam)</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <TouchableOpacity style={styles.row} onPress={() => NativeModules.Locale.setLang("zh")}>
          <View style={[styles.badge, styles.bgOrange]}><Text style={styles.badgeTxt}>ZH</Text></View>
          <Text style={styles.label}>Zhongwen (Chinese)</Text>
          <Text style={styles.chev}>&gt;</Text>
        </TouchableOpacity>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.tzDown()}>
            <Text>UTC -1h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Locale.toggle24h()}>
            <Text>12h / 24h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.tzUp()}>
            <Text>UTC +1h</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, gap: 6 },
  infoRow: { flexDirection: "row", height: 40, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 12 },
  row: { flexDirection: "row", height: 46, padding: 9, gap: 10, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeTxt: { color: "white", textAlign: "center", flex: 1 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgRed: { backgroundColor: "#FF3B30" },
  bgOrange: { backgroundColor: "#FF9500" },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 220 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  actions: { flexDirection: "row", gap: 8, height: 38 },
});
