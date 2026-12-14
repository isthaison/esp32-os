import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function TimeApp() {
  return (
    <SafeAreaView title="Clock" subtitle="{tz}" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>{tz} ({24h})</Text>
          <Text style={styles.heroClock}>{clock}</Text>
        </View>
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
  col: { flex: 1, gap: 10 },
  hero: { height: 96, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 20 },
  heroSub: { color: "muted", textAlign: "center" },
  heroClock: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
