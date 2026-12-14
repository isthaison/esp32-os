import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Switch,
  StatRow,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function SwitchesApp() {
  const [relayA, setRelayA] = useState(0);
  const [relayB, setRelayB] = useState(0);

  return (
    <SafeAreaView title="Switches" subtitle="IoT Relay & State Panel" icon="control">
      <View style={styles.container}>
        <StatRow label1="Relay A" value1="{relayA}" label2="Relay B" value2="{relayB}" />
        <Switch label="Living Room Light (Relay A)" state="relayA" value={relayA} />
        <Switch label="Desk Fan (Relay B)" state="relayB" value={relayB} />
        <View style={styles.row}>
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
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
