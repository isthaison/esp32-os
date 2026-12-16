import {
  useState,
  useInterval,
  Navigator,
  Screen,
  View,
  Text,
  TouchableOpacity,
  List,
  ProgressBar,
  Slider,
  StyleSheet,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

const RGB_BUTTONS: { label: string; id: "red" | "green" | "blue" | "warm" }[] = [
  { label: "Red", id: "red" },
  { label: "Green", id: "green" },
  { label: "Blue", id: "blue" },
  { label: "Warm", id: "warm" },
];

export default function HwLabApp() {
  const [pin, setPin] = useState("Tap a pin");
  const [dev, setDev] = useState("Tap Scan");
  const [poll, setPoll] = useState(0);
  const [duty, setDuty] = useState(50);

  useInterval(() => {
    if (poll === 1) {
      NativeModules.Gpio.readAnalog("pin");
    }
    if (poll === 2) {
      NativeModules.Gpio.read("pin");
    }
  }, 1000);

  return (
    <Navigator initial="gpio" icon="control">
      <Screen name="gpio" title="HW Lab · GPIO">
        <View style={styles.col}>
          <View style={styles.card}>
            <Text style={styles.title}>{board} · {gpio_summary}</Text>
            <Text style={styles.val}>{pin}</Text>
          </View>
          <ProgressBar label="Signal: {gpio_reading}" state="gpio_adc_pct" max={100} />
          <List source="gpio_pins" onSelect="pin" flex={1} />
          <Slider label="PWM 1kHz Duty %" state="duty" min={0} max={100} onValueChange={(v) => NativeModules.Gpio.setPwm("pin", v)} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Gpio.readAnalog("pin")}>
              <Text>ADC Read</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Gpio.read("pin")}>
              <Text>Digital In</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Gpio.toggle("pin")}>
              <Text>Toggle Out</Text>
            </TouchableOpacity>
            <TouchableOpacity
              variant="secondary"
              onPress={() => setPoll(p => (p === 1 ? 0 : 1))}
            >
              <Text>{poll === 1 ? "Stop ADC" : "Auto ADC"}</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity
              variant="secondary"
              onPress={() => {
                setDuty(50);
                NativeModules.Gpio.setPwm("pin", 50);
              }}
            >
              <Text>PWM 50%</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("i2c")}>
              <Text>I2C0 ({i2c_count})</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("led")}>
              <Text>LED</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Gpio.allOff()}>
              <Text>All Low</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="i2c" title="HW Lab · I2C0 Bus">
        <View style={styles.col}>
          <View style={styles.card}>
            <Text style={styles.title}>I2C0 ({i2c_summary})</Text>
            <Text style={styles.val}>{dev}</Text>
          </View>
          <View style={styles.card}>
            <Text style={styles.title}>Reg Readout</Text>
            <Text style={styles.val}>{i2c_last}</Text>
          </View>
          <List source="i2c_devs" onSelect="dev" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.I2c.scan()}>
              <Text>Scan Bus</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.I2c.readReg("dev", 0x00)}>
              <Text>Reg 0x00</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.I2c.readReg("dev", 0xFD)}>
              <Text>ID 0xFD</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.goBack()}>
              <Text>GPIO</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="led" title="HW Lab · RGB LED">
        <View style={styles.col}>
          <View style={styles.hero}>
            <Text style={styles.heroSub}>Onboard Status LED ({board})</Text>
            <Text style={styles.heroVal}>{led_state}</Text>
          </View>
          <View style={styles.actions}>
            {RGB_BUTTONS.map((b) => (
              <TouchableOpacity
                key={b.id}
                variant="secondary"
                onPress={() => NativeModules.Led.setPreset(b.id)}
              >
                <Text>{b.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Led.toggle()}>
              <Text>Toggle LED</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Led.setRgb(48, 36, 4)}>
              <Text>Amber</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Led.setRgb(4, 40, 48)}>
              <Text>Cyan</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Led.off()}>
              <Text>Off</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  card: { flexDirection: "row", height: 44, padding: 10, backgroundColor: "card", borderRadius: 14 },
  title: { flex: 1, color: "accent" },
  val: { color: "muted", textAlign: "right", flex: 1 },
  hero: { height: 96, padding: 14, gap: 6, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroVal: { fontSize: 22, color: "accent", textAlign: "center", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
