import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  Card,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

export default function LanguageApp() {
  return (
    <SafeAreaView title="Language" subtitle="System UI Language" icon="globe">
      <View style={styles.container}>
        <Card title="Active Language" body="{lang}" />
        <View style={styles.row}>
          <TouchableOpacity variant="primary" onPress={() => NativeModules.Locale.setLang("en")}>
            <Text>English</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.setLang("vi")}>
            <Text>Tieng Viet</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="secondary" onPress={() => NativeModules.Locale.setLang("zh")}>
            <Text>Zhongwen</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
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
