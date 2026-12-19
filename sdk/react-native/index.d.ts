// @esp32-os/react-native — TypeScript declarations for ESP32-OS React Native apps.
// Compiled by `tools/esp32_app_sdk.py build` into compact `.eapp` packages for
// the Mini-Yoga Flexbox + Mini-Fabric + Per-App Mini-VM runtime on ESP32-P4/S3.

export type ViewStyle = {
  flex?: number;
  flexDirection?: "row" | "column";
  gap?: number;
  padding?: number;
  width?: number;
  height?: number;
  backgroundColor?: string;
  borderRadius?: number;
};

export type TextStyle = {
  fontSize?: number;
  fontWeight?: "normal" | "bold";
  color?: string;
  textAlign?: "left" | "center" | "right";
  flex?: number;
  width?: number;
};

export type ButtonVariant = "primary" | "secondary" | "danger";

export type StyleProp = ViewStyle | TextStyle | (ViewStyle & TextStyle);
export type StyleAttr = StyleProp | StyleProp[];

export declare const StyleSheet: {
  create<T extends Record<string, StyleProp>>(styles: T): T;
};

export type SetStateAction<T> = T | ((prev: T) => T);

export declare function useState(initial: number): [number, (next: SetStateAction<number>) => void];
export declare function useState(initial: string): [string, (next: SetStateAction<string>) => void];
export declare function useState(initial: boolean): [boolean, (next: SetStateAction<boolean>) => void];
export declare function useState<T extends number | string | boolean>(
  initial: T,
): [T, (next: SetStateAction<T>) => void];

export declare function useEffect(effect: () => void | (() => void), deps?: readonly any[]): void;
export declare function useMemo<T>(factory: () => T, deps: readonly any[]): T;
export declare function useCallback<T extends (...args: any[]) => any>(callback: T, deps: readonly any[]): T;
export declare function useRef<T>(initial: T): { current: T };
export declare function useInterval(callback: () => void, delayMs: number): void;
export declare function useReducer<S extends number | string | boolean, A extends string = string>(
  reducer: (state: S, action: A) => S,
  initial: S,
): [S, (action: A) => void];

export declare function fetch(
  urlOrStateKey: string,
  targetStateKey?: string,
): {
  then(onFulfilled: (text: string) => void): void;
};

export declare const DateTime: {
  sync(): void;
  nextDay(): void;
  prevDay(): void;
  tzUp(): void;
  tzDown(): void;
  toggle24h(): void;
  setTime(hour: number, minute: number): void;
  setDate(year: number, month: number, day: number): void;
  toggleAlarm(): void;
  setAlarm(hour: number, minute: number): void;
  snoozeAlarm(): void;
  dismissAlarm(): void;
  testAlarm(): void;
  alarmHourUp(): void;
  alarmHourDown(): void;
  alarmMinUp(): void;
  alarmMinDown(): void;
  alarmMin1Up(): void;
  alarmMin1Down(): void;
};

export declare const Notifications: {
  send(title: string, bodyOrStateKey: string | number): void;
  dismiss(targetOrIdx: string | number): void;
  markRead(): void;
  clear(): void;
  open(): void;
  toggleDnd(): void;
  speakLatest(): void;
};

export declare const Alert: {
  alert(message: string | number): void;
};

export declare const navigation: {
  navigate(screen: string): void;
  goBack(): void;
};

export declare const NativeModules: {
  System: {
    goHome(): void;
  };
  Camera: {
    capture(): void;
    clear(): void;
    cycleFilter(): void;
    toggleZoom(): void;
    evUp(): void;
    evDown(): void;
  };
  Audio: {
    beep(freqHz: number, durationMs: number): void;
    speak(text: string | number): void;
    speakState(stateKey: string): void;
    playWav(file: string): void;
    playWavState(stateKey: string): void;
    playAlarmVoice(): void;
    testMic(): void;
    echoTest(): void;
    volumeUp(): void;
    volumeDown(): void;
    toggleMute(): void;
  };
  Display: {
    toggleTheme(): void;
    cycleAccent(): void;
    setAccent(preset: "teal" | "blue" | "violet" | "green" | "amber"): void;
    brightnessUp(): void;
    brightnessDown(): void;
  };
  Led: {
    on(): void;
    off(): void;
    toggle(): void;
    setRgb(r: number, g: number, b: number): void;
    setPreset(preset: "warm" | "cool" | "red" | "green" | "blue" | "purple" | "off"): void;
  };
  Gpio: {
    high(pinOrStateKey: string | number): void;
    low(pinOrStateKey: string | number): void;
    toggle(pinOrStateKey: string | number): void;
    read(pinOrStateKey: string | number): void;
    readAnalog(pinOrStateKey: string | number): void;
    setPwm(pinOrStateKey: string | number, dutyPct: number): void;
    allOff(): void;
  };
  I2c: {
    scan(): void;
    readReg(addrOrStateKey: string | number, reg: number): void;
    writeReg(addrOrStateKey: string | number, reg: number, val: number): void;
  };
  Locale: {
    setLang(lang: "en" | "vi" | "zh"): void;
    tzUp(): void;
    tzDown(): void;
    toggle24h(): void;
    sync(): void;
    nextDay(): void;
    prevDay(): void;
    setTime(hour: number, minute: number): void;
    setDate(year: number, month: number, day: number): void;
  };
  Fs: {
    save(filename: string, stateKey: string): void;
    append(filename: string, templateOrStateKey: string): void;
    load(filename: string, stateKey: string): void;
    loadSd(filename: string, stateKey: string): void;
    importSd(filenameOrStateKey: string): void;
    installSd(filenameOrStateKey: string): void;
    remove(filename: string): void;
    mountSd(): void;
  };
  Ble: {
    toggle(): void;
    scan(): void;
    toggleAdvertise(): void;
    connect(addrOrKey: string): void;
    disconnect(): void;
    probeInfo(): void;
  };
  Pkg: {
    sync(): void;
    setRepo(hostOrUrlKeyOrValue: string, portKeyOrValue?: string): void;
    install(appIdOrKey: string): void;
    remove(appIdOrKey: string): void;
    open(appIdOrKey: string): void;
  };
  Net: {
    scan(): void;
    connect(ssidKey: string, passKey: string): void;
    disconnect(): void;
    reconnect(): void;
    refresh(): void;
    forget(): void;
    fetch(urlOrStateKey: string, targetStateKey: string): void;
    openWifi(): void;
    openBle(): void;
    openStore(): void;
  };
  Power: {
    reboot(): void;
    lock(): void;
    toggleBootLock(): void;
    cycleAutoLock(): void;
    setAutoLock(secs: number): void;
    resetConfig(): void;
    setPin(pinOrStateKey: string): void;
    togglePowerSave(): void;
    sampleBattery(): void;
  };
  Sys: {
    openTasks(): void;
    openDashboard(): void;
    openSettings(): void;
    spawnCounter(): void;
    reapTasks(): void;
    killTask(stateKey: string): void;
    clearRecent(): void;
    clearDmesg(): void;
    saveDmesg(): void;
  };
  App: {
    open(appId: string): void;
  };
  Map: {
    zoomIn(): void;
    zoomOut(): void;
    pan(dir: "north" | "south" | "east" | "west"): void;
    cycleLayer(): void;
    center(): void;
    go(placeOrStateKey: string): void;
    route(destOrStateKey: string): void;
    clearRoute(): void;
    refresh(): void;
  };
};

export type IconName =
  | "camera"
  | "volume"
  | "bell"
  | "brightness"
  | "lock"
  | "chip"
  | "play"
  | "stop"
  | "info"
  | "trash"
  | "check"
  | "globe"
  | "power"
  | "control"
  | "map"
  | "search"
  | "oslogo"
  | "dashboard"
  | "wifi"
  | "bluetooth"
  | "tasks"
  | "folder"
  | "gear"
  | "calc"
  | "note";

export declare function SafeAreaView(props: {
  title?: string;
  subtitle?: string;
  icon?: IconName;
  style?: ViewStyle;
  children?: any;
}): any;

export declare function Navigator(props: {
  initial?: string;
  icon?: IconName;
  children?: any;
}): any;

export declare function Screen(props: {
  name?: string;
  title?: string;
  subtitle?: string;
  icon?: IconName;
  style?: ViewStyle;
  children?: any;
}): any;

export declare function View(props: { key?: string | number; style?: StyleAttr; children?: any }): any;
export declare function ScrollView(props: { key?: string | number; style?: StyleAttr; children?: any }): any;
export declare function Text(props: { key?: string | number; style?: StyleAttr; children?: any }): any;
export declare function Spacer(props: { key?: string | number; flex?: number }): any;

export declare function TouchableOpacity(props: {
  key?: string | number;
  style?: StyleAttr;
  variant?: ButtonVariant;
  onPress?: () => void;
  children?: any;
}): any;

export declare function Pressable(props: {
  key?: string | number;
  style?: StyleAttr;
  variant?: ButtonVariant;
  onPress?: () => void;
  children?: any;
}): any;

export declare function Switch(props: {
  key?: string | number;
  label: string;
  state: string;
  value?: number | boolean;
  onValueChange?: (v: number) => void;
}): any;

export declare function NativeView(props: {
  key?: string | number;
  provider: "cam" | "photo" | "map";
  style?: ViewStyle;
  flex?: number;
}): any;

export declare function Card(props: {
  key?: string | number;
  title: string;
  body: string;
  style?: ViewStyle;
}): any;

export declare function StatRow(props: {
  key?: string | number;
  label1: string;
  value1: string;
  label2: string;
  value2: string;
}): any;

export declare function ProgressBar(props: {
  key?: string | number;
  label: string;
  state: string;
  max: number;
}): any;

export declare function Slider(props: {
  key?: string | number;
  label: string;
  state: string;
  min?: number;
  max?: number;
  onValueChange?: string | ((v: number) => void);
}): any;

export declare function TextInput(props: {
  key?: string | number;
  label: string;
  state: string;
  placeholder?: string;
  secureTextEntry?: boolean;
}): any;

export declare function AppGrid(props?: { flex?: number }): any;

export declare function Dock(props: { apps: string }): any;

export declare function RecentList(props?: { flex?: number }): any;

export type ListSource =
  | "wifi_aps"
  | "ble_devices"
  | "pkg_remote"
  | "pkg_installed"
  | "fs_files"
  | "sd_files"
  | "tasks"
  | "services"
  | "dmesg"
  | "notifs"
  | "gpio_pins"
  | "i2c_devs";

export declare function List(props: {
  key?: string | number;
  source: ListSource;
  onSelect?: string;
  flex?: number;
}): any;

export declare function FlatList<T = any>(props: {
  key?: string | number;
  data?: readonly T[];
  renderItem?: (info: { item: T; index: number }) => any;
  keyExtractor?: (item: T, index: number) => string | number;
  source?: ListSource;
  onSelect?: string;
  flex?: number;
  style?: StyleAttr;
}): any;

declare global {
  // OS Service template variables resolved at runtime by src/services/*.rs
  const cam: string;
  const cam_sensor: string;
  const cam_last: string;
  const volume: string;
  const ble: string;
  const ble_state: string;
  const ble_devices: string;
  const ble_addr: string;
  const ble_conn: string;
  const ble_gatt: string;
  const theme: string;
  const accent: string;
  const brightness: string;
  const draw_ms: string;
  const fps: string;
  const led: string;
  const led_state: string;
  const gpio_count: string;
  const gpio_summary: string;
  const gpio_reading: string;
  const gpio_adc_pct: string;
  const mic_level: string;
  const mic_pct: string;
  const i2c_count: string;
  const i2c_summary: string;
  const i2c_last: string;
  const fs_files: string;
  const fs_free: string;
  const int_storage: string;
  const ext_storage: string;
  const sd_storage: string;
  const apps_count: string;
  const fs_list: string;
  const lang: string;
  const clock: string;
  const date: string;
  const datetime: string;
  const iso_date: string;
  const weekday: string;
  const year: string;
  const month: string;
  const day: string;
  const hour: string;
  const minute: string;
  const second: string;
  const time_synced: string;
  const alarm_time: string;
  const alarm_state: string;
  const alarm_countdown: string;
  const alarm_ringing: string;
  const alarm_voice_src: string;
  const tz: string;
  const h24: string;
  const wifi: string;
  const wifi_state: string;
  const wifi_ssid: string;
  const wifi_aps: string;
  const wifi_rssi: string;
  const eth: string;
  const eth_state: string;
  const eth_mac: string;
  const net_stats: string;
  const net_link: string;
  const wifi_saved: string;
  const fetch_status: string;
  const fetch_body: string;
  const pkg_count: string;
  const pkg_installed: string;
  const pkg_remote: string;
  const pkg_repo: string;
  const pkg_status: string;
  const battery: string;
  const battery_mv: string;
  const power_mode: string;
  const lock_state: string;
  const auto_lock: string;
  const notif_count: string;
  const notif_unread: string;
  const notif_latest: string;
  const dnd_state: string;
  const board: string;
  const uptime: string;
  const heap: string;
  const ip: string;
  const tasks: string;
  const services: string;
  const heap_pct: string;
  const recent_count: string;
  const ram_free: string;
  const os_ver: string;
  const dmesg_used: string;
  const dmesg_pct: string;
  const map_place: string;
  const map_coords: string;
  const map_zoom: string;
  const map_layer: string;
  const map_route: string;
  const map_dist: string;
  const map_eta: string;
  const map_tile: string;
  const map_search: string;

  namespace JSX {
    interface IntrinsicElements {}
    type Element = any;
  }
}
