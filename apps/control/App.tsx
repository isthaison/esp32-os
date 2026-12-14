import {
  Screen,
  StatRow,
  Slider,
  View,
  TouchableOpacity,
  Text,
  useState,
  NativeModules,
  StyleSheet,
} from "@esp32-os/react-native";

export default function App() {
  const [bri, setBri] = useState(70);
  const [vol, setVol] = useState(70);

  const openWifi = () => {
    NativeModules.App.open("wifi");
  };
  const toggleBle = () => {
    NativeModules.Ble.toggle();
  };
  const toggleTheme = () => {
    NativeModules.Display.toggleTheme();
  };
  const cycleAccent = () => {
    NativeModules.Display.cycleAccent();
  };
  const toggleMute = () => {
    NativeModules.Audio.toggleMute();
  };
  const beep = () => {
    NativeModules.Audio.beep(880, 180);
  };

  return (
    <Screen title="Control Center" icon="control">
      <StatRow label1="Wi-Fi" value1="{wifi_ssid}" label2="Battery" value2="{battery}" />
      <View style={styles.row}>
        <TouchableOpacity variant="primary" onPress={openWifi}>
          <Text>Wi-Fi</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={toggleBle}>
          <Text>BLE: {ble_state}</Text>
        </TouchableOpacity>
      </View>
      <View style={styles.row}>
        <TouchableOpacity variant="secondary" onPress={toggleTheme}>
          <Text>Theme: {theme}</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={cycleAccent}>
          <Text>Accent Color</Text>
        </TouchableOpacity>
      </View>
      <Slider label="Brightness" state="bri" min={10} max={100} onValueChange="display:bright" />
      <Slider label="Volume" state="vol" min={0} max={100} onValueChange="beep:vol" />
      <View style={styles.row}>
        <TouchableOpacity variant="secondary" onPress={toggleMute}>
          <Text>Mute / Unmute</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="primary" onPress={beep}>
          <Text>Test Beep</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 8 },
});
