export default function TimeApp() {
  return (
    <Screen title="Date & Time" subtitle="Timezone & Clock Format">
      <Col gap={8} flex={1}>
        <Stat label1="Current Clock" value1="{clock}" label2="Zone / Format" value2="{tz} ({24h})" />
        <Row gap={8} height={36}>
          <Button title="TZ -1h" variant="secondary" onPress={() => Native.locale.tz_down()} />
          <Button title="TZ +1h" variant="secondary" onPress={() => Native.locale.tz_up()} />
          <Button title="12H / 24H" variant="primary" onPress={() => Native.locale.clock24()} />
        </Row>
        <Row gap={8} height={36}>
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
