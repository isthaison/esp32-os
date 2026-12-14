import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  Pressable,
  Card,
  StatRow,
  TextInput,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function WifiApp() {
  const [ssid, setSsid] = useState("");
  const [pass, setPass] = useState("");

  return (
    <SafeAreaView title="Wi-Fi Manager" subtitle="Scan & Connect via C6 / S3 Radio" icon="wifi">
      <ScrollView style={styles.container}>
        <StatRow label1="Status" value1="{wifi_state}" label2="IP Address" value2="{wifi}" />
        <Card title="Nearby Networks" body="{wifi_aps}" />
        <TextInput label="SSID" state="ssid" placeholder="Network name (via kbd/BLE)" />
        <TextInput label="Password" state="pass" placeholder="Wi-Fi password" />
        <View style={styles.row}>
          <Pressable variant="primary" onPress={() => NativeModules.Net.scan()}>
            <Text>Scan APs</Text>
          </Pressable>
          <Pressable variant="primary" onPress={() => NativeModules.Net.connect("ssid", "pass")}>
            <Text>Connect</Text>
          </Pressable>
          <Pressable variant="danger" onPress={() => NativeModules.Net.disconnect()}>
            <Text>Disconnect</Text>
          </Pressable>
        </View>
        <View style={styles.row}>
          <Pressable variant="secondary" onPress={() => NativeModules.Net.openWifi()}>
            <Text>Full AP List</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </Pressable>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
