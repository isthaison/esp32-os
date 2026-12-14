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
  Alert,
} from "@esp32-os/react-native";

export default function SwitchesApp() {
  const [relayA, setRelayA] = useState(0);
  const [relayB, setRelayB] = useState(0);
  const [relayC, setRelayC] = useState(0);
  const [relayD, setRelayD] = useState(0);

  const active = useMemo(() => relayA + relayB + relayC + relayD, [relayA, relayB, relayC, relayD]);

  return (
    <SafeAreaView title="Smart Home" subtitle="{active} / 4 ON" icon="control">
      <ScrollView style={styles.col}>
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
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
