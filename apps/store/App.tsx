import {
  Screen,
  StatRow,
  List,
  TextInput,
  View,
  TouchableOpacity,
  Text,
  useState,
  NativeModules,
  StyleSheet,
} from "@esp32-os/react-native";

export default function App() {
  const [appId, setAppId] = useState("");

  const onSync = () => {
    NativeModules.Pkg.sync();
  };
  const onInstall = () => {
    NativeModules.Pkg.install("appId");
  };
  const onOpen = () => {
    NativeModules.Pkg.open("appId");
  };
  const onRemove = () => {
    NativeModules.Pkg.remove("appId");
  };

  return (
    <Screen title="App Store" icon="oslogo">
      <StatRow label1="Installed" value1="{pkg_count}" label2="Wi-Fi" value2="{wifi}" />
      <List source="pkg_remote" onSelect="appId" />
      <TextInput label="App ID" state="appId" placeholder="Tap app above or type ID" />
      <View style={styles.row}>
        <TouchableOpacity variant="primary" onPress={onSync}>
          <Text>Sync Repo</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="primary" onPress={onInstall}>
          <Text>Install</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={onOpen}>
          <Text>Open</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="danger" onPress={onRemove}>
          <Text>Remove</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 8 },
});
