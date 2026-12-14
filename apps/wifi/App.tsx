import {
  Screen,
  StatRow,
  List,
  TextInput,
  View,
  TouchableOpacity,
  Text,
  useState,
  NativeModules,
  StyleSheet,
} from "@esp32-os/react-native";

export default function App() {
  const [ssid, setSsid] = useState("");
  const [pass, setPass] = useState("");

  const onScan = () => {
    NativeModules.Net.scan();
  };
  const onConnect = () => {
    NativeModules.Net.connect("ssid", "pass");
  };
  const onDisconnect = () => {
    NativeModules.Net.disconnect();
  };

  return (
    <Screen title="Wi-Fi" icon="wifi">
      <StatRow label1="Status" value1="{wifi_state}" label2="IP" value2="{wifi}" />
      <List source="wifi_aps" onSelect="ssid" />
      <TextInput label="SSID" state="ssid" placeholder="Tap AP above or type SSID" />
      <TextInput label="Password" state="pass" placeholder="Enter Wi-Fi password" />
      <View style={styles.row}>
        <TouchableOpacity variant="primary" onPress={onScan}>
          <Text>Scan APs</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="primary" onPress={onConnect}>
          <Text>Connect</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="danger" onPress={onDisconnect}>
          <Text>Disconnect</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 8 },
});
