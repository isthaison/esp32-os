import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  Switch,
  StyleSheet,
  Alert,
} from "@esp32-os/react-native";

export default function SwitchesApp() {
  const [relayA, setRelayA] = useState(0);
  const [relayB, setRelayB] = useState(0);

  return (
    <SafeAreaView title="Smart Home" subtitle="Relays" icon="control">
      <ScrollView style={styles.col}>
        <Switch label="Living Room Light (Relay A)" state="relayA" value={relayA} />
        <Switch label="Desk Fan (Relay B)" state="relayB" value={relayB} />
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              setRelayA(1);
              setRelayB(1);
              Alert.alert("All relays ON");
            }}
          >
            <Text>All On</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => {
              setRelayA(0);
              setRelayB(0);
              Alert.alert("All relays OFF");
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
  col: { flex: 1, gap: 10 },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
