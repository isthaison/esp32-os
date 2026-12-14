import {
  Screen,
  StatRow,
  RecentList,
  View,
  TouchableOpacity,
  Text,
  NativeModules,
  StyleSheet,
} from "@esp32-os/react-native";

export default function App() {
  const goHome = () => {
    NativeModules.App.open("launcher");
  };
  const onClear = () => {
    NativeModules.Sys.clearRecent();
  };

  return (
    <Screen title="App Switcher" icon="dashboard">
      <StatRow label1="Recent Apps" value1="{recent_count}" label2="Heap" value2="{heap_pct}" />
      <RecentList />
      <View style={styles.row}>
        <TouchableOpacity variant="primary" onPress={goHome}>
          <Text>Home</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="danger" onPress={onClear}>
          <Text>Clear All</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 8 },
});
