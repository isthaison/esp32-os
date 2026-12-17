import {
  Screen,
  StatRow,
  AppGrid,
  Dock,
} from "@esp32-os/react-native";

export default function App() {
  return (
    <Screen title="" icon="oslogo">
      <StatRow label1="Network" value1="{net_link}" label2="Storage" value2="{int_storage}" />
      <AppGrid />
      <Dock apps="wifi,store,files,settings" />
    </Screen>
  );
}
