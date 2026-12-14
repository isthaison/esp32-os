import {
  Screen,
  StatRow,
  AppGrid,
  Dock,
} from "@esp32-os/react-native";

export default function App() {
  return (
    <Screen title="" icon="oslogo">
      <StatRow label1="Wi-Fi" value1="{wifi_ssid}" label2="Storage" value2="{int_storage}" />
      <AppGrid />
      <Dock apps="wifi,store,files,settings" />
    </Screen>
  );
}
