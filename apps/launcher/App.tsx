import {
  Screen,
  StatRow,
  AppGrid,
  View,
  TouchableOpacity,
  Text,
  NativeModules,
  StyleSheet,
} from "@esp32-os/react-native";

export default function App() {
  const openWifi = () => {
    NativeModules.App.open("wifi");
  };
  const openBle = () => {
    NativeModules.App.open("bluetooth");
  };
  const openStore = () => {
    NativeModules.App.open("store");
  };
  const openSettings = () => {
    NativeModules.App.open("settings");
  };

  return (
    <Screen title="ESP32-OS" icon="oslogo">
      <StatRow label1="Wi-Fi" value1="{wifi_ssid}" label2="Clock" value2="{clock}" />
      <AppGrid />
      <View style={styles.dock}>
        <TouchableOpacity variant="primary" onPress={openWifi}>
          <Text>Wi-Fi</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={openBle}>
          <Text>BLE</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="primary" onPress={openStore}>
          <Text>Store</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={openSettings}>
          <Text>Settings</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  dock: { flexDirection: "row", gap: 8 },
});
