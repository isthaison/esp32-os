import {
  useState,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  List,
  StyleSheet,
  NativeModules,
  DateTime,
  fetch,
  navigation,
} from "@esp32-os/react-native";

export default function WifiApp() {
  const [ssid, setSsid] = useState("");
  const [pass, setPass] = useState("");
  const [url, setUrl] = useState("http://example.com/");
  const [resp, setResp] = useState("Tap Fetch GET to test HTTP");

  return (
    <Navigator initial="wifi" icon="wifi">
      <Screen name="wifi" title="Wi-Fi" subtitle="{wifi_rssi}">
        <View style={styles.col}>
          <TouchableOpacity style={styles.statusRow} onPress={() => navigation.navigate("http")}>
            <Text style={styles.lbl}>{wifi_state}</Text>
            <Text style={styles.val}>{wifi_ssid} ({wifi})</Text>
          </TouchableOpacity>
          <List source="wifi_aps" onSelect="ssid" flex={1} />
          <TextInput label="Network SSID" state="ssid" placeholder="Tap a network above or type SSID" />
          <TextInput label="Password" state="pass" placeholder="Enter Wi-Fi password" secureTextEntry />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.scan()}>
              <Text>Scan</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.connect("ssid", "pass")}>
              <Text>Connect</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("http")}>
              <Text>HTTP</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Net.disconnect()}>
              <Text>Off</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="http" title="HTTP & Link" subtitle="{wifi_rssi}">
        <ScrollView style={styles.col}>
          <View style={styles.statusRow}>
            <Text style={styles.lbl}>IP / Status</Text>
            <Text style={styles.val}>{ip} - {fetch_status}</Text>
          </View>
          <View style={styles.statusRow}>
            <Text style={styles.lbl}>Ethernet</Text>
            <Text style={styles.val}>{eth_state}</Text>
          </View>
          <View style={styles.statusRow}>
            <Text style={styles.lbl}>Signal / Saved</Text>
            <Text style={styles.val}>{wifi_rssi} · {wifi_saved}</Text>
          </View>
          <View style={styles.statusRow}>
            <Text style={styles.lbl}>Traffic / Link</Text>
            <Text style={styles.val}>{net_stats}</Text>
          </View>
          <TextInput label="GET URL" state="url" placeholder="http://host/path" />
          <View style={styles.respCard}>
            <Text style={styles.respHdr}>Response Body</Text>
            <Text style={styles.respBody}>{resp}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => fetch(url).then((t) => setResp(t))}>
              <Text>Fetch GET</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Net.refresh()}>
              <Text>Refresh</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => DateTime.sync()}>
              <Text>Sync Clock</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Net.forget()}>
              <Text>Forget</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  statusRow: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 2 },
  respCard: { height: 96, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  respHdr: { color: "accent" },
  respBody: { flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
