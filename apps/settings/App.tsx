import {
  SafeAreaView,
  ScrollView,
  View,
  Text,
  Pressable,
  StatRow,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function SettingsApp() {
  return (
    <SafeAreaView title="Settings" subtitle="React Native Control Hub" icon="control">
      <ScrollView style={styles.container}>
        <StatRow label1="Wi-Fi" value1="{wifi}" label2="Theme / Bright" value2="{theme} {brightness}" />
        <View style={styles.row}>
          <Pressable variant="primary" onPress={() => NativeModules.Net.openWifi()}>
            <Text>Wi-Fi</Text>
          </Pressable>
          <Pressable variant="primary" onPress={() => NativeModules.Net.openBle()}>
            <Text>Bluetooth</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.App.open("dimmer")}>
            <Text>Audio/Bright</Text>
          </Pressable>
        </View>
        <View style={styles.row}>
          <Pressable variant="secondary" onPress={() => NativeModules.App.open("theme")}>
            <Text>Theme</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.App.open("language")}>
            <Text>Language</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.App.open("time")}>
            <Text>Date & Time</Text>
          </Pressable>
        </View>
        <View style={styles.row}>
          <Pressable variant="secondary" onPress={() => NativeModules.App.open("power")}>
            <Text>Power</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.App.open("tasks")}>
            <Text>Tasks</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.App.open("about")}>
            <Text>About</Text>
          </Pressable>
        </View>
        <View style={styles.row}>
          <Pressable variant="primary" onPress={() => NativeModules.Net.openStore()}>
            <Text>App Store</Text>
          </Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.System.goHome()}>
            <Text>Home</Text>
          </Pressable>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8, height: 36 },
});
