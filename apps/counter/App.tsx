import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function CounterApp() {
  const [count, setCount] = useState(0);

  return (
    <SafeAreaView title="Counter" subtitle="Tally" icon="control">
      <View style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Current Tally</Text>
          <Text style={styles.heroNum}>{count}</Text>
        </View>
        <View style={styles.tiles}>
          <TouchableOpacity
            style={[styles.tile, styles.bgOrange]}
            onPress={() => {
              setCount(count - 1);
              NativeModules.Audio.beep(520, 40);
            }}
          >
            <Text style={styles.tileTxt}>- 1</Text>
          </TouchableOpacity>
          <TouchableOpacity
            style={[styles.tile, styles.bgBlue]}
            onPress={() => {
              setCount(count + 1);
              NativeModules.Audio.beep(880, 40);
            }}
          >
            <Text style={styles.tileTxt}>+ 1</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => setCount(count + 10)}>
            <Text>+ 10</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={() => setCount(0)}>
            <Text>Reset</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  hero: { height: 96, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 20 },
  heroSub: { color: "muted", textAlign: "center" },
  heroNum: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  tiles: { flexDirection: "row", gap: 10, flex: 1 },
  tile: { flex: 1, borderRadius: 20, padding: 14 },
  tileTxt: { color: "white", textAlign: "center", flex: 1, fontSize: 24 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgOrange: { backgroundColor: "#FF9500" },
  actions: { flexDirection: "row", gap: 8, height: 42 },
});
