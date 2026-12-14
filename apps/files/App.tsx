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

  const onDelete = () => {
    NativeModules.Fs.remove("file");
  };
  const openNotes = () => {
    NativeModules.App.open("notes");
  };

  return (
    <Screen title="Files" icon="search">
      <StatRow label1="Storage" value1="{fs_files}" label2="Free" value2="{fs_free}" />
      <List source="fs_files" onSelect="file" />
      <TextInput label="Selected File" state="file" placeholder="Tap file above or type name" />
      <View style={styles.row}>
        <TouchableOpacity variant="primary" onPress={openNotes}>
          <Text>Open Notes</Text>
        </TouchableOpacity>
        <TouchableOpacity variant="danger" onPress={onDelete}>
          <Text>Delete File</Text>
        </TouchableOpacity>
      </View>
    </Screen>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", gap: 8 },
});
