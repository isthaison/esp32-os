import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  Switch,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function AlarmApp() {
  const [armed, setArmed] = useState(0);
  const [rings, setRings] = useState(0);

  return (
    <SafeAreaView title="Alarm" subtitle="{clock}" icon="bell">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>{tz} ({h24})</Text>
          <Text style={styles.heroClock}>{clock}</Text>
        </View>
        <Switch label="Daily Alarm Armed" state="armed" value={armed} />
        <View style={styles.row}>
          <Text style={styles.lbl}>Status</Text>
          <Text style={styles.val}>{armed ? "Armed" : "Off"}</Text>
        </View>
        {armed && (
          <View style={styles.row}>
            <Text style={styles.lbl}>Chime Count</Text>
            <Text style={styles.val}>{rings} rings</Text>
          </View>
        )}
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              NativeModules.Audio.beep(880, 180);
              setRings(rings + 1);
              Alert.alert("Alarm chimed");
            }}
          >
            <Text>Test Chime</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => setRings(0)}>
            <Text>Reset</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  hero: { height: 84, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 18 },
  heroSub: { color: "muted", textAlign: "center" },
  heroClock: { fontSize: 24, textAlign: "center", flex: 1, color: "accent" },
  row: { flexDirection: "row", height: 44, padding: 10, backgroundColor: "card", borderRadius: 14 },
  lbl: { flex: 1 },
  val: { color: "muted", textAlign: "right", width: 120 },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
