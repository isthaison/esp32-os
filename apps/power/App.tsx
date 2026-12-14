export default function PowerApp() {
  return (
    <Screen title="Battery & Power" subtitle="Power Telemetry & Reboot">
      <Col gap={8} flex={1}>
        <Stat label1="Battery" value1="{battery}" label2="Uptime" value2="{uptime}s" />
        <Card title="Hardware" body="Board: {board} | Free Flash: {fs_free}" />
        <Row gap={8} height={36}>
          <Button title="Reboot OS" variant="danger" onPress={() => Native.power.reboot()} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
