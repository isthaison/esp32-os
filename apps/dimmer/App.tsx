import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StatRow,
  Slider,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function DimmerApp() {
  const [bright, setBright] = useState(50);
  const [vol, setVol] = useState(70);

  return (
    <SafeAreaView title="Smart Mixer" subtitle="Backlight & ES8311 Audio" icon="volume">
      <View style={styles.container}>
        <StatRow label1="Brightness" value1="{brightness}" label2="Volume" value2="{volume}" />
        <Slider label="Backlight %" state="bright" min={10} max={100} onValueChange="display:bright" />
        <Slider label="Speaker %" state="vol" min={0} max={100} onValueChange="beep:vol" />
        <View style={styles.row}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              NativeModules.Audio.beep(880, 160);
              Alert.alert("Audio test");
            }}
          >
            <Text>Test Beep</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.toggleTheme()}>
            <Text>Dark / Light</Text>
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
