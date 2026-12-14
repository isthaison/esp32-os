import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Switch,
  Card,
  StatRow,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function AlarmApp() {
  const [armed, setArmed] = useState(0);
  const [rings, setRings] = useState(0);

  return (
    <SafeAreaView title="Alarm & Clock" subtitle="Wall Clock & Chime Alerts" icon="bell">
      <View style={styles.container}>
        <StatRow label1="Clock" value1="{clock}" label2="Zone" value2="{tz} ({24h})" />
        <Switch label="Alarm Armed" state="armed" value={armed} />
        <Card title="Chime Counter" body="Triggered {rings} times" />
        <View style={styles.row}>
          <TouchableOpacity
            variant="primary"
            onPress={() => {
              NativeModules.Audio.beep(880, 180);
              setRings(rings + 1);
              Alert.alert("Alarm chimed");
            }}
          >
            <Text>Test Chime</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => setRings(0)}>
            <Text>Reset</Text>
          </TouchableOpacity>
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
