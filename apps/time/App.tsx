import {
  useState,
  useMemo,
  useCallback,
  useInterval,
  Navigator,
  Screen,
  ScrollView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  DateTime,
  NativeModules,
  navigation,
} from "@esp32-os/react-native";

export default function TimeApp() {
  const [clkTick, setClkTick] = useState(0);
  const [swTicks, setSwTicks] = useState(0);
  const [swRun, setSwRun] = useState(false);
  const [laps, setLaps] = useState(0);
  const [lastLapSec, setLastLapSec] = useState(0);

  const swMin = useMemo(() => Math.floor(swTicks / 600), [swTicks]);
  const swSec = useMemo(() => Math.floor(swTicks / 10) % 60, [swTicks]);
  const swTenth = useMemo(() => swTicks % 10, [swTicks]);

  useInterval(() => {
    setClkTick(t => t + 1);
  }, 1000);

  useInterval(() => {
    if (swRun) {
      setSwTicks(t => t + 1);
    }
  }, 100);

  const toggleSw = useCallback(() => {
    setSwRun(r => !r);
  }, [swRun]);

  const recordLap = useCallback(() => {
    setLaps(l => l + 1);
    setLastLapSec(Math.floor(swTicks / 10));
    NativeModules.Audio.beep(1046, 50);
  }, [swTicks, laps]);

  const resetSw = useCallback(() => {
    setSwRun(false);
    setSwTicks(0);
    setLaps(0);
    setLastLapSec(0);
  }, []);

  return (
    <Navigator initial="clock" icon="bell">
      <Screen name="clock" title="Clock">
        <ScrollView style={styles.col}>
          <View style={styles.hero}>
            <Text style={styles.heroDate}>{date}</Text>
            <Text style={styles.heroClock}>{clock}</Text>
            <Text style={styles.heroSub}>{tz} ({h24}) - {time_synced}</Text>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="secondary" onPress={() => DateTime.tzDown()}>
              <Text>UTC -1h</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="primary" onPress={() => DateTime.toggle24h()}>
              <Text>12h / 24h</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => DateTime.tzUp()}>
              <Text>UTC +1h</Text>
            </TouchableOpacity>
          </View>
          <View style={styles.actions}>
            <TouchableOpacity variant="primary" onPress={() => DateTime.sync()}>
              <Text>Sync Net</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => navigation.navigate("stopwatch")}>
              <Text>Stopwatch</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="secondary" onPress={() => NativeModules.App.open("alarm")}>
              <Text>Alarm</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>

      <Screen name="stopwatch" title="Stopwatch">
        <ScrollView style={styles.col}>
          <View style={styles.hero}>
            <Text style={styles.heroDate}>{swRun ? "Running" : "Stopped"}</Text>
            <Text style={styles.heroClock}>{swMin}m {swSec}.{swTenth}s</Text>
            <Text style={styles.heroSub}>Laps: {laps} (Last: {lastLapSec}s)</Text>
          </View>
          <View style={styles.actions}>
            {swRun ? (
              <TouchableOpacity variant="secondary" onPress={toggleSw}>
                <Text>Pause</Text>
              </TouchableOpacity>
            ) : (
              <TouchableOpacity variant="primary" onPress={toggleSw}>
                <Text>Start</Text>
              </TouchableOpacity>
            )}
            <TouchableOpacity variant="secondary" onPress={recordLap}>
              <Text>Lap</Text>
            </TouchableOpacity>
            <TouchableOpacity variant="danger" onPress={resetSw}>
              <Text>Reset</Text>
            </TouchableOpacity>
          </View>
        </ScrollView>
      </Screen>
    </Navigator>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  hero: { height: 112, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  heroDate: { color: "text", textAlign: "center" },
  heroClock: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  heroSub: { color: "muted", textAlign: "center" },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
