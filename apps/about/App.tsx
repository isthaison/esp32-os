import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StatRow,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function AboutApp() {
  return (
    <SafeAreaView title="About ESP32-OS" subtitle="Bare-Metal Rust OS v0.1.0" icon="oslogo">
      <View style={styles.container}>
        <StatRow label1="Board" value1="{board}" label2="Wi-Fi IP" value2="{wifi}" />
        <StatRow label1="Kernel Heap" value1="{heap}" label2="Uptime" value2="{uptime}s" />
        <StatRow label1="Flash /home" value1="{fs_files}" label2="Installed Apps" value2="{apps_count} apps" />
        <View style={styles.row}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Net.openStore()}>
            <Text>App Store</Text>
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
