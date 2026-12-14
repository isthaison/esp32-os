import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Card,
  ProgressBar,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function CounterApp() {
  const [count, setCount] = useState(0);

  return (
    <SafeAreaView title="Counter" subtitle="React Native for ESP32-OS" icon="tasks">
      <View style={styles.container}>
        <Card title="Value" body="Current count: {count}" />
        <ProgressBar label="Goal (20)" state="count" max={20} />
        <View style={styles.row}>
          <TouchableOpacity variant="secondary" onPress={() => setCount(count - 1)}>
            <Text>-1</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="primary" onPress={() => setCount(count + 1)}>
            <Text>+1</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => setCount(0)}>
            <Text>Reset</Text>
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
