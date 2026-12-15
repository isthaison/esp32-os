import {
  SafeAreaView,
  ScrollView,
  FlatList,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function LanguageApp() {
  const languages = [
    { code: "en" as const, badge: "EN", name: "English (United States)", bg: styles.bgBlue },
    { code: "vi" as const, badge: "VI", name: "Tieng Viet (Vietnam)", bg: styles.bgRed },
    { code: "zh" as const, badge: "ZH", name: "Zhongwen (Chinese)", bg: styles.bgOrange },
  ];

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
        <FlatList
          data={languages}
          renderItem={({ item }) => (
            <TouchableOpacity key={item.code} style={styles.row} onPress={() => NativeModules.Locale.setLang(item.code)}>
              <View style={[styles.badge, item.bg]}><Text style={styles.badgeTxt}>{item.badge}</Text></View>
              <Text style={styles.label}>{item.name}</Text>
              <Text style={styles.chev}>&gt;</Text>
            </TouchableOpacity>
          )}
        />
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
  list: { flex: 1, gap: 8 },
  infoRow: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  row: { flexDirection: "row", height: 46, padding: 9, gap: 10, backgroundColor: "card", borderRadius: 14 },
  badge: { width: 28, height: 28, borderRadius: 7 },
  badgeTxt: { color: "white", textAlign: "center", flex: 1 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgRed: { backgroundColor: "#FF3B30" },
  bgOrange: { backgroundColor: "#FF9500" },
  label: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 220 },
  chev: { color: "faint", textAlign: "center", width: 14 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
