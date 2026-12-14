import {
  useState,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  Alert,
} from "@esp32-os/react-native";

export default function CalculatorApp() {
  const [acc, setAcc] = useState(0);
  const [step, setStep] = useState(1);

  const handleAdd = () => {
    setAcc(acc + step);
  };
  const handleSub = () => {
    setAcc(acc - step);
  };
  const handleMul = () => {
    setAcc(acc * 2);
  };
  const handleHalf = () => {
    setAcc(acc / 2);
  };
  const handleNeg = () => {
    setAcc(0 - acc);
  };
  const handleClear = () => {
    setAcc(0);
    setStep(1);
    Alert.alert("Cleared");
  };

  return (
    <SafeAreaView title="Calculator" subtitle="iOS Keypad" icon="control">
      <View style={styles.container}>
        <View style={styles.display}>
          <Text style={styles.stepTxt}>Step: {step}</Text>
          <Text style={styles.resultTxt}>{acc}</Text>
        </View>
        <View style={styles.row}>
          <TouchableOpacity style={[styles.key, styles.keyUtil]} onPress={handleClear}>
            <Text style={styles.txtDark}>AC</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyUtil]} onPress={handleNeg}>
            <Text style={styles.txtDark}>+/-</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyUtil]} onPress={handleHalf}>
            <Text style={styles.txtDark}>/2</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={handleMul}>
            <Text style={styles.txtWhite}>x2</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 7)}>
            <Text style={styles.txtWhite}>7</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 8)}>
            <Text style={styles.txtWhite}>8</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 9)}>
            <Text style={styles.txtWhite}>9</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={handleSub}>
            <Text style={styles.txtWhite}>- {step}</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 4)}>
            <Text style={styles.txtWhite}>4</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 5)}>
            <Text style={styles.txtWhite}>5</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 6)}>
            <Text style={styles.txtWhite}>6</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={handleAdd}>
            <Text style={styles.txtWhite}>+ {step}</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 1)}>
            <Text style={styles.txtWhite}>1</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 2)}>
            <Text style={styles.txtWhite}>2</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setAcc(acc * 10 + 3)}>
            <Text style={styles.txtWhite}>3</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={() => setStep(step * 10)}>
            <Text style={styles.txtWhite}>Step x10</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity style={[styles.keyZero, styles.keyNum]} onPress={() => setAcc(acc * 10)}>
            <Text style={styles.txtWhite}>0</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={() => setStep(1)}>
            <Text style={styles.txtWhite}>Step 1</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={() => Alert.alert("Result = {acc}")}>
            <Text style={styles.txtWhite}>=</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, flexDirection: "column", gap: 8 },
  display: { height: 78, padding: 12, gap: 4, backgroundColor: "card", borderRadius: 16 },
  stepTxt: { color: "muted", textAlign: "right" },
  resultTxt: { fontSize: 24, textAlign: "right", flex: 1 },
  row: { flexDirection: "row", gap: 8, flex: 1 },
  key: { flex: 1, borderRadius: 18, padding: 8 },
  keyZero: { flex: 2, borderRadius: 18, padding: 8 },
  keyUtil: { backgroundColor: "#A5A5A5" },
  keyNum: { backgroundColor: "#333333" },
  keyOp: { backgroundColor: "#FF9500" },
  txtWhite: { color: "white", textAlign: "center", flex: 1, fontSize: 20 },
  txtDark: { color: "black", textAlign: "center", flex: 1, fontSize: 20 },
});
