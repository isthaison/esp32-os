import {
  useState,
  useMemo,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  Switch,
  ProgressBar,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

const LED_PRESETS: { label: string; id: "warm" | "cool" | "green" | "blue" | "purple" | "off" }[] = [
  { label: "Warm", id: "warm" },
  { label: "Cool", id: "cool" },
  { label: "Green", id: "green" },
  { label: "Blue", id: "blue" },
  { label: "Purple", id: "purple" },
  { label: "Off", id: "off" },
];

export default function SwitchesApp() {
  const [relayA, setRelayA] = useState(0);
  const [relayB, setRelayB] = useState(0);
  const [relayC, setRelayC] = useState(0);
  const [relayD, setRelayD] = useState(0);

  const active = useMemo(() => relayA + relayB + relayC + relayD, [relayA, relayB, relayC, relayD]);

  return (
    <SafeAreaView title="Smart Home" subtitle="{active}/4 · LED {led_state}" icon="control">
      <ScrollView style={styles.col}>
        <View style={styles.ledCard}>
          <Text style={styles.ledTitle}>Onboard RGB LED</Text>
          <Text style={styles.ledVal}>{led_state}</Text>
        </View>
        <View style={styles.actions}>
          {LED_PRESETS.map((p) => (
            <TouchableOpacity
              key={p.id}
              variant="secondary"
              onPress={() => NativeModules.Led.setPreset(p.id)}
            >
              <Text>{p.label}</Text>
            </TouchableOpacity>
          ))}
        </View>
        <ProgressBar label="Active Loads" state="active" max={4} />
        <Switch label="Living Room Light (Ch 1)" state="relayA" value={relayA} />
        <Switch label="Desk Fan (Ch 2)" state="relayB" value={relayB} />
        <Switch label="Air Purifier (Ch 3)" state="relayC" value={relayC} />
        <Switch label="Night Lamp (Ch 4)" state="relayD" value={relayD} />
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              setRelayA(1);
              setRelayB(1);
              setRelayC(1);
              setRelayD(1);
              NativeModules.Led.setPreset("warm");
              Alert.alert("All loads ON");
            }}
          >
            <Text>All On</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => {
              setRelayA(0);
              setRelayB(0);
              setRelayC(1);
              setRelayD(1);
              NativeModules.Led.setPreset("purple");
              Alert.alert("Night scene active");
            }}
          >
            <Text>Night</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="danger"
            onPress={() => {
              setRelayA(0);
              setRelayB(0);
              setRelayC(0);
              setRelayD(0);
              NativeModules.Led.off();
              Alert.alert("All loads OFF");
            }}
          >
            <Text>All Off</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  ledCard: { flexDirection: "row", height: 42, padding: 10, backgroundColor: "card", borderRadius: 14 },
  ledTitle: { flex: 1, color: "accent" },
  ledVal: { color: "muted", textAlign: "right", width: 170 },
  actions: { flexDirection: "row", gap: 6, height: 40 },
});
