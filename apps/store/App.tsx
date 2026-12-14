import {
  Screen,
  Card,
  StatRow,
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
      <Card title="Flash /apps" body="{pkg_installed}" />
      <Card title="Remote Repo ({pkg_repo})" body="{pkg_remote}" />
      <TextInput label="App ID" state="appId" placeholder="e.g. camera, settings, notes" />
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
