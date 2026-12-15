import {
  useState,
  useInterval,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  List,
  ProgressBar,
  StyleSheet,
  NativeModules,
  Notifications,
} from "@esp32-os/react-native";

export default function SensorLogApp() {
  const [pin, setPin] = useState("Tap a pin");
  const [mode, setMode] = useState(0);
  const [samples, setSamples] = useState(0);

  useInterval(() => {
    if (mode === 1) {
      NativeModules.Gpio.readAnalog("pin");
      setSamples(n => n + 1);
    }
    if (mode === 2) {
      NativeModules.Gpio.read("pin");
      setSamples(n => n + 1);
    }
  }, 1000);

  return (
    <SafeAreaView title="Sensor Log" subtitle="{board} · #{samples}" icon="tasks">
      <View style={styles.col}>
        <View style={styles.card}>
          <Text style={styles.title}>{pin} · {gpio_reading}</Text>
          <Text style={styles.val}>{mode === 0 ? "Paused" : mode === 1 ? "ADC 1Hz" : "DIG 1Hz"}</Text>
        </View>
        <ProgressBar label="Level ({gpio_adc_pct})" state="gpio_adc_pct" max={100} />
        <List source="gpio_pins" onSelect="pin" flex={1} />
        <View style={styles.actions}>
          <TouchableOpacity
            variant="primary"
            onPress={() => setMode(m => (m === 1 ? 0 : 1))}
          >
            <Text>{mode === 1 ? "Stop ADC" : "Log ADC"}</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => setMode(m => (m === 2 ? 0 : 2))}
          >
            <Text>{mode === 2 ? "Stop Dig" : "Log Dig"}</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => NativeModules.Fs.append("sensor.csv", "{clock},{gpio_reading}")}
          >
            <Text>Save CSV</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="secondary"
            onPress={() => Notifications.send("Sensor", pin)}
          >
            <Text>Alert</Text>
          </TouchableOpacity>
          <TouchableOpacity
            variant="danger"
            onPress={() => {
              setMode(0);
              setSamples(0);
            }}
          >
            <Text>Reset</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  card: { flexDirection: "row", height: 44, padding: 10, backgroundColor: "card", borderRadius: 14 },
  title: { flex: 1, color: "accent" },
  val: { color: "muted", textAlign: "right", width: 96 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
