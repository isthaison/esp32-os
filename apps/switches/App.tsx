import {
  useState,
  useMemo,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  Switch,
  List,
  ProgressBar,
  StyleSheet,
  NativeModules,
  navigation,
  Alert,
} from "@esp32-os/react-native";

const LED_PRESETS_A: { label: string; id: "warm" | "cool" | "green" }[] = [
  { label: "Warm", id: "warm" },
  { label: "Cool", id: "cool" },
  { label: "Green", id: "green" },
];

const LED_PRESETS_B: { label: string; id: "blue" | "purple" | "off" }[] = [
  { label: "Blue", id: "blue" },
  { label: "Purple", id: "purple" },
  { label: "Off", id: "off" },
];

export default function SwitchesApp() {
  const [relayA, setRelayA] = useState(0);
  const [relayB, setRelayB] = useState(0);
  const [relayC, setRelayC] = useState(0);
  const [relayD, setRelayD] = useState(0);
  const [sel_pin, setSelPin] = useState("Tap a pin");
  const [sel_i2c, setSelI2c] = useState("Tap device");

  const active = useMemo(() => relayA + relayB + relayC + relayD, [relayA, relayB, relayC, relayD]);

  return (
    <Navigator initial="main" icon="control">
      <Screen name="main" title="Smart Home">
        <ScrollView style={styles.col}>
          <TouchableOpacity style={styles.ledCard} onPress={() => navigation.navigate("ports")}>
            <Text style={styles.ledTitle}>Board GPIO &amp; Ports ({gpio_summary})</Text>
            <Text style={styles.ledVal}>Open &gt;</Text>
          </TouchableOpacity>
          <TouchableOpacity style={styles.ledCard} onPress={() => navigation.navigate("i2c")}>
            <Text style={styles.ledTitle}>I2C0 Bus Scanner ({i2c_summary})</Text>
            <Text style={styles.ledVal}>Scan &gt;</Text>
          </TouchableOpacity>
          <View style={styles.ledCard}>
            <Text style={styles.ledTitle}>Onboard RGB LED</Text>
            <Text style={styles.ledVal}>{led_state}</Text>
          </View>
          <View style={styles.actions}>
            {LED_PRESETS_A.map((p) => (
              <TouchableOpacity
                key={p.id}
                variant="secondary"
                onPress={() => NativeModules.Led.setPreset(p.id)}
              >
                <Text>{p.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <View style={styles.actions}>
            {LED_PRESETS_B.map((p) => (
              <TouchableOpacity
                key={p.id}
                variant="secondary"
                onPress={() => NativeModules.Led.setPreset(p.id)}
              >
                <Text>{p.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <ProgressBar label="Active Loads" state="active" max={4} />
          <Switch
            label="Living Room Light (Ch 1)"
            state="relayA"
            value={relayA}
            onValueChange={(v) => {
              if (v) NativeModules.Led.setPreset("warm");
              else NativeModules.Led.off();
            }}
          />
          <Switch label="Desk Fan (Ch 2)" state="relayB" value={relayB} />
          <Switch label="Air Purifier (Ch 3)" state="relayC" value={relayC} />
          <Switch
            label="Night Lamp (Ch 4)"
            state="relayD"
            value={relayD}
            onValueChange={(v) => {
              if (v) NativeModules.Led.setPreset("purple");
              else NativeModules.Led.off();
            }}
          />
          <View style={styles.actions}>
            <TouchableOpacity
              variant="primary"
              onPress={() => {
                setRelayA(1);
                setRelayB(1);
                setRelayC(1);
                setRelayD(1);
                NativeModules.Led.setPreset("warm");
                Alert.alert("All loads ON");
              }}
            >
              <Text>All On</Text>
            </TouchableOpacity>
            <TouchableOpacity
              variant="secondary"
              onPress={() => {
                setRelayA(0);
                setRelayB(0);
                setRelayC(1);
                setRelayD(1);
                NativeModules.Led.setPreset("purple");
                Alert.alert("Night scene active");
              }}
            >
              <Text>Night</Text>
            </TouchableOpacity>
            <TouchableOpacity
              variant="danger"
              onPress={() => {
                setRelayA(0);
                setRelayB(0);
                setRelayC(0);
                setRelayD(0);
                NativeModules.Led.off();
                NativeModules.Gpio.allOff();
                Alert.alert("All loads OFF");
              }}
            >
              <Text>All Off</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="ports" title="Board GPIO & Ports">
        <View style={styles.col}>
          <View style={styles.ledCard}>
            <Text style={styles.ledTitle}>{board} · {gpio_summary}</Text>
            <Text style={styles.ledVal}>{sel_pin}</Text>
          </View>
          <ProgressBar label="Signal: {gpio_reading}" state="gpio_adc_pct" max={100} />
          <List source="gpio_pins" onSelect="sel_pin" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Gpio.toggle("sel_pin")}>
              <Text>Toggle</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Gpio.read("sel_pin")}>
              <Text>Digital</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Gpio.readAnalog("sel_pin")}>
              <Text>Analog</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Gpio.high("sel_pin")}>
              <Text>High</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Gpio.allOff()}>
              <Text>All Low</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="i2c" title="I2C0 Bus Scanner">
        <View style={styles.col}>
          <View style={styles.ledCard}>
            <Text style={styles.ledTitle}>{board} · {i2c_summary}</Text>
            <Text style={styles.ledVal}>{sel_i2c}</Text>
          </View>
          <List source="i2c_devs" onSelect="sel_i2c" flex={1} />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.I2c.scan()}>
              <Text>Scan I2C0 Bus</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("ports")}>
              <Text>GPIO Ports</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  ledCard: { flexDirection: "row", height: 44, padding: 10, backgroundColor: "card", borderRadius: 14 },
  ledTitle: { flex: 1, color: "accent" },
  ledVal: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
