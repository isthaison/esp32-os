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
  const [file, setFile] = useState("");

  const onMountSd = () => {
    NativeModules.Fs.mountSd();
  };
  const onDelete = () => {
    NativeModules.Fs.remove("file");
  };
  const openNotes = () => {
    NativeModules.App.open("notes");
  };

  return (
    <Screen title="Files" icon="search">
      <StatRow label1="On My ESP32" value1="{int_storage}" label2="SD Card" value2="{ext_storage}" />
      <List source="fs_files" onSelect="file" />
      <List source="sd_files" onSelect="file" />
      <TextInput label="Selected File" state="file" placeholder="Tap internal or SD file" />
      <View style={styles.row}>
        <TouchableOpacity variant="primary" onPress={onMountSd}>
          <Text>Refresh SD</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="secondary" onPress={openNotes}>
          <Text>Notes</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="danger" onPress={onDelete}>
          <Text>Delete</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 8 },
});
