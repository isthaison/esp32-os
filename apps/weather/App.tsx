import {
  useState,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  StyleSheet,
  NativeModules,
  Notifications,
  fetch,
  navigation,
} from "@esp32-os/react-native";

const CITIES = [
  { label: "Hanoi", q: "Hanoi" },
  { label: "Sai Gon", q: "Ho Chi Minh" },
  { label: "Da Nang", q: "Da Nang" },
  { label: "Tokyo", q: "Tokyo" },
];

export default function WeatherApp() {
  const [city, setCity] = useState("Hanoi");
  const [url, setUrl] = useState("http://wttr.in/Hanoi?format=3");
  const [weather, setWeather] = useState("Tap a city or Fetch to load live weather");

  const selectCity = (q: string) => {
    setCity(q);
    fetch(`http://wttr.in/${q}?format=3`).then((t) => setWeather(t));
  };

  return (
    <Navigator initial="main" icon="wifi">
      <Screen name="main" title="Weather" subtitle="{clock} · {net_link}">
        <ScrollView style={styles.col}>
          <View style={styles.hero}>
            <Text style={styles.heroSub}>{city} · Forecast ({fetch_status})</Text>
            <Text style={styles.heroVal}>{weather}</Text>
          </View>
          <View style={styles.actions}>
            {CITIES.map((c) => (
              <TouchableOpacity
                key={c.label}
                variant="secondary"
                onPress={() => selectCity(c.q)}
              >
                <Text>{c.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <TextInput label="Any City or Airport" state="city" placeholder="Hue, Da Nang, New York, Paris..." />
          <View style={styles.actions}>
            <TouchableOpacity
              variant="primary"
              onPress={() => fetch(`http://wttr.in/${city}?format=3`).then((t) => setWeather(t))}
            >
              <Text>Fetch City</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.speakState("weather")}>
              <Text>Speak</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.send("Weather", weather)}>
              <Text>Pin Alert</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("api")}>
              <Text>API</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="api" title="Weather API" subtitle="{net_link} · {fetch_status}">
        <ScrollView style={styles.col}>
          <View style={styles.hero}>
            <Text style={styles.heroSub}>Response ({fetch_status})</Text>
            <Text style={styles.heroVal}>{weather}</Text>
          </View>
          <TextInput label="Custom HTTP / API URL" state="url" placeholder="http://wttr.in/Hanoi?format=3" />
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => fetch(url).then((t) => setWeather(t))}>
              <Text>Fetch URL</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => Notifications.send("Weather", weather)}>
              <Text>Pin Alert</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hero: { height: 96, padding: 14, gap: 6, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroVal: { fontSize: 18, color: "accent", textAlign: "center", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
