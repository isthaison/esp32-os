import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StatRow,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function ThemeApp() {
  return (
    <SafeAreaView title="Theme & Display" subtitle="Appearance & Backlight" icon="brightness">
      <View style={styles.container}>
        <StatRow label1="Mode" value1="{theme}" label2="Brightness" value2="{brightness}" />
        <View style={styles.row}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Display.toggleTheme()}>
            <Text>Dark / Light</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.cycleAccent()}>
            <Text>Accent Color</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Display.brightnessDown()}>
            <Text>Bright -</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Display.brightnessUp()}>
            <Text>Bright +</Text>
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
