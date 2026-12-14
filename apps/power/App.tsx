import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Card,
  StatRow,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function PowerApp() {
  return (
    <SafeAreaView title="Battery & Power" subtitle="Power Telemetry & Reboot" icon="power">
      <View style={styles.container}>
        <StatRow label1="Battery" value1="{battery}" label2="Uptime" value2="{uptime}s" />
        <Card title="Hardware" body="Board: {board} | Free Flash: {fs_free}" />
        <View style={styles.row}>
          <TouchableOpacity variant="danger" onPress={() => NativeModules.Power.reboot()}>
            <Text>Reboot OS</Text>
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
