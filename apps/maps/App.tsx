import {
  useState,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  TextInput,
  NativeView,
  StyleSheet,
  NativeModules,
  Notifications,
  navigation,
} from "@esp32-os/react-native";

const VN_ROW_1 = [
  { label: "Hanoi", key: "hanoi" },
  { label: "Saigon", key: "saigon" },
  { label: "Da Nang", key: "danang" },
  { label: "Hue", key: "hue" },
];

const VN_ROW_2 = [
  { label: "Hoi An", key: "hoian" },
  { label: "Nha Trang", key: "nhatrang" },
  { label: "Da Lat", key: "dalat" },
  { label: "Phu Quoc", key: "phuquoc" },
];

const GLOBAL_ROW = [
  { label: "Tokyo", key: "tokyo" },
  { label: "Singapore", key: "singapore" },
  { label: "San Francisco", key: "sf" },
];

export default function MapsApp() {
  const [query, setQuery] = useState("danang");
  const [dest, setDest] = useState("saigon");

  return (
    <Navigator initial="map" icon="map">
      <Screen name="map" title="Google Maps" subtitle="{map_place} · {map_layer} ({map_tile})">
        <View style={styles.col}>
          <NativeView provider="map" flex={1} />
          <View style={styles.statusRow}>
            <Text style={styles.lbl}>{map_coords}</Text>
            <Text style={styles.val}>{map_eta}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => NativeModules.Map.zoomIn()}>
              <Text>Zoom +</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.zoomOut()}>
              <Text>Zoom -</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.cycleLayer()}>
              <Text>Layer</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.center()}>
              <Text>Center</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="primary" onPress={() => navigation.navigate("places")}>
              <Text>Places</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="primary" onPress={() => navigation.navigate("route")}>
              <Text>Route</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.pan("west")}>
              <Text>West</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.pan("north")}>
              <Text>North</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.pan("south")}>
              <Text>South</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.pan("east")}>
              <Text>East</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.Map.refresh()}>
              <Text>Tiles</Text>
            </TouchableOpacity>
          </View>
        </View>
      </Screen>

      <Screen name="places" title="Search Places" subtitle="{map_search} · {map_place}">
        <ScrollView style={styles.col}>
          <View style={styles.statusRow}>
            <Text style={styles.lbl}>Online Search</Text>
            <Text style={styles.val}>{map_search} · {map_coords}</Text>
          </View>
          <TextInput label="Address, POI or City" state="query" placeholder="Ben Thanh, Bitexco, Ho Guom, Eiffel Tower..." />
          <View style={styles.actions}>
            <TouchableOpacity
              variant="primary"
              onPress={() => {
                NativeModules.Map.go(query);
                navigation.goBack();
              }}
            >
              <Text>Search</Text>
            </TouchableOpacity>
            <TouchableOpacity
              variant="secondary"
              onPress={() => {
                NativeModules.Map.route(query);
                navigation.goBack();
              }}
            >
              <Text>Directions</Text>
            </TouchableOpacity>
            <TouchableOpacity
              variant="secondary"
              onPress={() => Notifications.send("Google Maps", "{map_place} ({map_coords})")}
            >
              <Text>Pin Alert</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            {VN_ROW_1.map((p) => (
              <TouchableOpacity
                key={p.key}
                variant="secondary"
                onPress={() => {
                  NativeModules.Map.go(p.key);
                  navigation.goBack();
                }}
              >
                <Text>{p.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <View style={styles.actions}>
            {VN_ROW_2.map((p) => (
              <TouchableOpacity
                key={p.key}
                variant="secondary"
                onPress={() => {
                  NativeModules.Map.go(p.key);
                  navigation.goBack();
                }}
              >
                <Text>{p.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <View style={styles.actions}>
            {GLOBAL_ROW.map((p) => (
              <TouchableOpacity
                key={p.key}
                variant="secondary"
                onPress={() => {
                  NativeModules.Map.go(p.key);
                  navigation.goBack();
                }}
              >
                <Text>{p.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
        </ScrollView>
      </Screen>

      <Screen name="route" title="Directions" subtitle="{map_dist}">
        <ScrollView style={styles.col}>
          <View style={styles.hero}>
            <Text style={styles.heroSub}>{map_route}</Text>
            <Text style={styles.heroVal}>{map_eta}</Text>
          </View>
          <View style={styles.statusRow}>
            <Text style={styles.lbl}>Origin Pin</Text>
            <Text style={styles.val}>{map_place}</Text>
          </View>
          <TextInput label="Destination (Online Search)" state="dest" placeholder="Any address, landmark, or city..." />
          <View style={styles.actions}>
            {VN_ROW_1.map((p) => (
              <TouchableOpacity
                key={p.key}
                variant="secondary"
                onPress={() => {
                  NativeModules.Map.route(p.key);
                  navigation.goBack();
                }}
              >
                <Text>{p.label}</Text>
              </TouchableOpacity>
            ))}
          </View>
          <View style={styles.actions}>
            <TouchableOpacity
              variant="primary"
              onPress={() => {
                NativeModules.Map.route(dest);
                navigation.goBack();
              }}
            >
              <Text>Start Route</Text>
            </TouchableOpacity>
            <TouchableOpacity
              variant="secondary"
              onPress={() => NativeModules.Audio.speak("Starting navigation on Google Maps.")}
            >
              <Text>Voice</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={() => NativeModules.Map.clearRoute()}>
              <Text>Clear</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 8 },
  hero: { height: 88, padding: 14, gap: 6, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroVal: { fontSize: 18, color: "accent", textAlign: "center", flex: 1 },
  statusRow: { flexDirection: "row", height: 44, padding: 10, gap: 8, backgroundColor: "card", borderRadius: 14 },
  lbl: { color: "accent", flex: 1 },
  val: { color: "muted", textAlign: "right", flex: 1 },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
