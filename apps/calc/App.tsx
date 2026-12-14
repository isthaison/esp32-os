import {
  useState,
  useCallback,
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
  Alert,
} from "@esp32-os/react-native";

export default function CalculatorApp() {
  const [cur, setCur] = useState(0);
  const [prev, setPrev] = useState(0);
  const [op, setOp] = useState("");
  const [fresh, setFresh] = useState(0);

  const handleClear = useCallback(() => {
    setCur(0);
    setPrev(0);
    setOp("");
    setFresh(0);
  }, []);

  const handleDel = useCallback(() => {
    setCur(cur / 10);
  }, [cur]);

  const handleNeg = useCallback(() => {
    setCur(0 - cur);
  }, [cur]);

  const opAdd = useCallback(() => {
    setPrev(cur);
    setOp("+");
    setFresh(1);
  }, [cur]);

  const opSub = useCallback(() => {
    setPrev(cur);
    setOp("-");
    setFresh(1);
  }, [cur]);

  const opMul = useCallback(() => {
    setPrev(cur);
    setOp("x");
    setFresh(1);
  }, [cur]);

  const opDiv = useCallback(() => {
    setPrev(cur);
    setOp("/");
    setFresh(1);
  }, [cur]);

  const opMod = useCallback(() => {
    setPrev(cur);
    setOp("%");
    setFresh(1);
  }, [cur]);

  const handleEquals = useCallback(() => {
    if (op === "+") { setCur(prev + cur); }
    if (op === "-") { setCur(prev - cur); }
    if (op === "x") { setCur(prev * cur); }
    if (op === "/" && cur === 0) { Alert.alert("Cannot divide by 0"); setCur(0); }
    if (op === "/" && cur !== 0) { setCur(prev / cur); }
    if (op === "%" && cur === 0) { Alert.alert("Cannot mod by 0"); setCur(0); }
    if (op === "%" && cur !== 0) { setCur(prev % cur); }
    setOp("");
    setPrev(0);
    setFresh(1);
    NativeModules.Audio.beep(880, 35);
  }, [prev, cur, op]);

  return (
    <SafeAreaView title="Calculator" subtitle="Standard" icon="calc">
      <View style={styles.container}>
        <View style={styles.display}>
          {op !== "" ? (
            <Text style={styles.exprTxt}>{prev} {op}</Text>
          ) : (
            <Text style={styles.exprTxt}>Ready</Text>
          )}
          <Text style={styles.resultTxt}>{cur}</Text>
        </View>
        <View style={styles.row}>
          <TouchableOpacity style={[styles.key, styles.keyUtil]} onPress={handleClear}>
            <Text style={styles.txtDark}>AC</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyUtil]} onPress={handleDel}>
            <Text style={styles.txtDark}>DEL</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyUtil]} onPress={handleNeg}>
            <Text style={styles.txtDark}>+/-</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={opDiv}>
            <Text style={styles.txtWhite}>/</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 7); }
              if (cur >= 0) { setCur(cur * 10 + 7); }
            }}
          >
            <Text style={styles.txtWhite}>7</Text>
          </TouchableOpacity>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 8); }
              if (cur >= 0) { setCur(cur * 10 + 8); }
            }}
          >
            <Text style={styles.txtWhite}>8</Text>
          </TouchableOpacity>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 9); }
              if (cur >= 0) { setCur(cur * 10 + 9); }
            }}
          >
            <Text style={styles.txtWhite}>9</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={opMul}>
            <Text style={styles.txtWhite}>x</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 4); }
              if (cur >= 0) { setCur(cur * 10 + 4); }
            }}
          >
            <Text style={styles.txtWhite}>4</Text>
          </TouchableOpacity>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 5); }
              if (cur >= 0) { setCur(cur * 10 + 5); }
            }}
          >
            <Text style={styles.txtWhite}>5</Text>
          </TouchableOpacity>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 6); }
              if (cur >= 0) { setCur(cur * 10 + 6); }
            }}
          >
            <Text style={styles.txtWhite}>6</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={opSub}>
            <Text style={styles.txtWhite}>-</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 1); }
              if (cur >= 0) { setCur(cur * 10 + 1); }
            }}
          >
            <Text style={styles.txtWhite}>1</Text>
          </TouchableOpacity>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 2); }
              if (cur >= 0) { setCur(cur * 10 + 2); }
            }}
          >
            <Text style={styles.txtWhite}>2</Text>
          </TouchableOpacity>
          <TouchableOpacity
            style={[styles.key, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              if (cur < 0) { setCur(cur * 10 - 3); }
              if (cur >= 0) { setCur(cur * 10 + 3); }
            }}
          >
            <Text style={styles.txtWhite}>3</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={opAdd}>
            <Text style={styles.txtWhite}>+</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.row}>
          <TouchableOpacity
            style={[styles.keyZero, styles.keyNum]}
            onPress={() => {
              if (fresh === 1) { setCur(0); setFresh(0); }
              setCur(cur * 10);
            }}
          >
            <Text style={styles.txtWhite}>0</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyNum]} onPress={opMod}>
            <Text style={styles.txtWhite}>%</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.key, styles.keyOp]} onPress={handleEquals}>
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
  exprTxt: { color: "muted", textAlign: "right" },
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
