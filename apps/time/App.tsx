import {
  useState,
  useInterval,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  DateTime,
} from "@esp32-os/react-native";

export default function TimeApp() {
  const [tick, setTick] = useState(0);

  useInterval(() => {
    setTick(t => t + 1);
  }, 1000);

  return (
    <SafeAreaView title="Clock" subtitle="{tz}" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroDate}>{date}</Text>
          <Text style={styles.heroClock}>{clock}</Text>
          <Text style={styles.heroSub}>{tz} ({h24}) · {time_synced}</Text>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.tzDown()}>
            <Text>UTC -1h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => DateTime.toggle24h()}>
            <Text>12h / 24h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.tzUp()}>
            <Text>UTC +1h</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.prevDay()}>
            <Text>-1 Day</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => DateTime.sync()}>
            <Text>Sync Net</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => DateTime.nextDay()}>
            <Text>+1 Day</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  hero: { height: 112, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 20 },
  heroDate: { color: "text", textAlign: "center" },
  heroClock: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  heroSub: { color: "muted", textAlign: "center" },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
