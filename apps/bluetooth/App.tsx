import {
  Screen,
  Card,
  StatRow,
  View,
  TouchableOpacity,
  Text,
  NativeModules,
  StyleSheet,
} from "@esp32-os/react-native";

export default function App() {
  const onToggle = () => {
    NativeModules.Ble.toggle();
  };
  const onScan = () => {
    NativeModules.Ble.scan();
  };
  const onAdv = () => {
    NativeModules.Ble.toggleAdvertise();
  };

  return (
    <Screen title="Bluetooth" icon="bluetooth">
      <StatRow label1="BLE Radio" value1="{ble_state}" label2="Board" value2="{board}" />
      <Card title="Nearby BLE Devices" body="{ble_devices}" />
      <View style={styles.row}>
        <TouchableOpacity variant="primary" onPress={onScan}>
          <Text>Scan BLE</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={onToggle}>
          <Text>Toggle On/Off</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={onAdv}>
          <Text>Discoverable</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 8 },
});
