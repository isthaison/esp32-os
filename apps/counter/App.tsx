import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import {
  SafeAreaView,
  View,
  Text,
  TouchableOpacity,
  StyleSheet,
  NativeModules,
} from "@esp32-os/react-native";

interface CounterState {
  count: number;
  dec: () => void;
  inc: () => void;
  add: (n: number) => void;
  reset: () => void;
}

const useCounterStore = create<CounterState>()((set) => ({
  count: 0,
  dec: () => {
    set((s) => ({ count: s.count - 1 }));
    NativeModules.Audio.beep(520, 40);
  },
  inc: () => {
    set((s) => ({ count: s.count + 1 }));
    NativeModules.Audio.beep(880, 40);
  },
  add: (n: number) => set((s) => ({ count: s.count + n })),
  reset: () => set({ count: 0 }),
}));

export default function CounterApp() {
  const { count, dec, inc, add, reset } = useCounterStore(
    useShallow((s) => ({
      count: s.count,
      dec: s.dec,
      inc: s.inc,
      add: s.add,
      reset: s.reset,
    })),
  );

  return (
    <SafeAreaView title="Counter" subtitle="Zustand Tally" icon="control">
      <View style={styles.col}>
        <View style={styles.hero}>
          <Text style={styles.heroSub}>Current Tally</Text>
          <Text style={styles.heroNum}>{count}</Text>
        </View>
        <View style={styles.tiles}>
          <TouchableOpacity style={[styles.tile, styles.bgOrange]} onPress={dec}>
            <Text style={styles.tileTxt}>- 1</Text>
          </TouchableOpacity>
          <TouchableOpacity style={[styles.tile, styles.bgBlue]} onPress={inc}>
            <Text style={styles.tileTxt}>+ 1</Text>
          </TouchableOpacity>
        </View>
        <View style={styles.actions}>
          <TouchableOpacity variant="secondary" onPress={() => add(10)}>
            <Text>+ 10</Text>
          </TouchableOpacity>
          <TouchableOpacity variant="danger" onPress={reset}>
            <Text>Reset</Text>
          </TouchableOpacity>
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  col: { flex: 1, gap: 10 },
  hero: { height: 96, padding: 14, gap: 4, backgroundColor: "card", borderRadius: 16 },
  heroSub: { color: "muted", textAlign: "center" },
  heroNum: { fontSize: 26, textAlign: "center", flex: 1, color: "accent" },
  tiles: { flexDirection: "row", gap: 10, flex: 1 },
  tile: { flex: 1, borderRadius: 16, padding: 14 },
  tileTxt: { color: "white", textAlign: "center", flex: 1, fontSize: 24 },
  bgBlue: { backgroundColor: "#007AFF" },
  bgOrange: { backgroundColor: "#FF9500" },
  actions: { flexDirection: "row", gap: 8, height: 44 },
});
