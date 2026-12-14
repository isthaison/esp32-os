export default function SwitchesApp() {
  const [relayA, setRelayA] = useState(0);
  const [relayB, setRelayB] = useState(0);

  return (
    <Screen title="Switches" subtitle="IoT Relay & State Panel">
      <Col gap={8} flex={1}>
        <Stat label1="Relay A" value1="{relayA}" label2="Relay B" value2="{relayB}" />
        <Switch label="Living Room Light (Relay A)" state="relayA" />
        <Switch label="Desk Fan (Relay B)" state="relayB" />
        <Row gap={8} height={36}>
          <Button title="All On" variant="primary" onPress={() => { setRelayA(1); setRelayB(1); Native.toast("All relays ON"); }} />
          <Button title="All Off" variant="secondary" onPress={() => { setRelayA(0); setRelayB(0); Native.toast("All relays OFF"); }} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
