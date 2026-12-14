export default function AlarmApp() {
  const [armed, setArmed] = useState(0);
  const [rings, setRings] = useState(0);

  return (
    <Screen title="Alarm & Clock" subtitle="Wall Clock & Chime Alerts">
      <Col gap={8} flex={1}>
        <Stat label1="Clock" value1="{clock}" label2="Zone" value2="{tz} ({24h})" />
        <Switch label="Alarm Armed" state="armed" />
        <Card title="Chime Counter" body="Triggered {rings} times" />
        <Row gap={8} height={36}>
          <Button
            title="Test Chime"
            variant="primary"
            onPress={() => {
              Native.beep(880, 180);
              setRings(rings + 1);
              Native.toast("Alarm chimed");
            }}
          />
          <Button title="Reset" variant="secondary" onPress={() => setRings(0)} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
