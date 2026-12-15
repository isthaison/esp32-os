import {
  useState,
  SafeAreaView,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  StyleSheet,
  NativeModules,
  Notifications,
  fetch,
} from "@esp32-os/react-native";

const CITIES = [
  { label: "Hanoi", url: "http://wttr.in/Hanoi?format=3" },
  { label: "Sai Gon", url: "http://wttr.in/HoChiMinh?format=3" },
  { label: "Da Nang", url: "http://wttr.in/DaNang?format=3" },
  { label: "Tokyo", url: "http://wttr.in/Tokyo?format=3" },
];

export default function WeatherApp() {
  const [url, setUrl] = useState("http://wttr.in/Hanoi?format=3");
  const [weather, setWeather] = useState("Tap a city or Fetch to load live weather");

  return (
    <SafeAreaView title="Weather" subtitle="{clock} · {wifi_ssid}" icon="wifi">
      <ScrollView style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Live Forecast ({fetch_status})</Text>
          <Text style={styles.heroVal}>{weather}</Text>
        </View>
        <View style={styles.actions}>
          {CITIES.map((c) => (
            <TouchableOpacity
              key={c.label}
              variant="secondary"
              onPress={() => {
                setUrl(c.url);
                fetch(c.url).then((t) => setWeather(t));
              }}
            >
              <Text>{c.label}</Text>
            </TouchableOpacity>
          ))}
        </View>
        <TextInput label="Custom Weather / API URL" state="url" placeholder="http://wttr.in/Hanoi?format=3" />
        <View style={styles.actions}>
          <TouchableOpacity variant="primary" onPress={() => fetch(url).then((t) => setWeather(t))}>
            <Text>Refresh</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Audio.speakState("weather")}>
            <Text>Speak</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => Notifications.send("Weather", weather)}>
            <Text>Pin Alert</Text>
          </TouchableOpacity>
        </View>
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hero: { height: 96, padding: 14, gap: 6, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroVal: { fontSize: 18, color: "accent", textAlign: "center", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
