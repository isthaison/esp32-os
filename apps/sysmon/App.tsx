import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StatRow,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function SysMonApp() {
  return (
    <SafeAreaView title="SysMon" subtitle="Live Hardware & Storage Telemetry" icon="dashboard">
      <View style={styles.container}>
        <StatRow label1="Board" value1="{board}" label2="Uptime" value2="{uptime}s" />
        <StatRow label1="Heap" value1="{heap}" label2="Wi-Fi IP" value2="{wifi}" />
        <StatRow label1="Flash /home" value1="{fs_files}" label2="Free Flash" value2="{fs_free}" />
        <View style={styles.row}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.openWifi()}>
            <Text>Wi-Fi</Text>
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
