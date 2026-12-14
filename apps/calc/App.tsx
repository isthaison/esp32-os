import {
  useState,
  SafeAreaView,
  View,
  Text,
  Pressable,
  Card,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function CalculatorApp() {
  const [acc, setAcc] = useState(0);
  const [step, setStep] = useState(1);

  const handleAdd = () => {
    setAcc(acc + step);
    if (acc >= 100) { Alert.alert("Reached 100+"); }
  };

  const handleSub = () => {
    setAcc(acc - step);
  };

  const handleMul = () => {
    setAcc(acc * 2);
  };

  const handleClear = () => {
    setAcc(0);
    setStep(1);
    Alert.alert("Cleared");
  };

  return (
    <SafeAreaView title="Calculator" subtitle="React Native Flexbox Keypad" icon="control">
      <View style={styles.container}>
        <Card title="Result" body="Value: {acc}  (Step: {step})" />
        <View style={[styles.row, styles.tall]}>
          <Pressable variant="secondary" onPress={() => setStep(1)}><Text>Step 1</Text></Pressable>
          <Pressable variant="secondary" onPress={() => setStep(5)}><Text>Step 5</Text></Pressable>
          <Pressable variant="secondary" onPress={() => setStep(10)}><Text>Step 10</Text></Pressable>
        </View>
        <View style={[styles.row, styles.tall]}>
          <Pressable variant="primary" onPress={handleAdd}><Text>+ Step</Text></Pressable>
          <Pressable variant="secondary" onPress={handleSub}><Text>- Step</Text></Pressable>
          <Pressable variant="primary" onPress={handleMul}><Text>x2</Text></Pressable>
        </View>
        <View style={styles.row}>
          <Pressable variant="danger" onPress={handleClear}><Text>Clear</Text></Pressable>
          <Pressable variant="secondary" onPress={() => NativeModules.System.goHome()}><Text>Home</Text></Pressable>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  row: { flexDirection: "row", gap: 8, height: 36 },
  tall: { height: 42 },
});
