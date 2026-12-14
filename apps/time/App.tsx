import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StatRow,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function TimeApp() {
  return (
    <SafeAreaView title="Date & Time" subtitle="Timezone & Clock Format" icon="bell">
      <View style={styles.container}>
        <StatRow label1="Current Clock" value1="{clock}" label2="Zone / Format" value2="{tz} ({24h})" />
        <View style={styles.row}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.tzDown()}>
            <Text>TZ -1h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.tzUp()}>
            <Text>TZ +1h</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Locale.toggle24h()}>
            <Text>12H / 24H</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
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
