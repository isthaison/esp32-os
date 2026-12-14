export default function SysMonApp() {
  return (
    <Screen title="SysMon" subtitle="Live Hardware & Storage Telemetry">
      <Col gap={8} flex={1}>
        <Stat label1="Board" value1="{board}" label2="Uptime" value2="{uptime}s" />
        <Stat label1="Heap" value1="{heap}" label2="Wi-Fi IP" value2="{wifi}" />
        <Stat label1="Flash /home" value1="{fs_files}" label2="Free Flash" value2="{fs_free}" />
        <Row gap={8} height={36}>
          <Button title="Wi-Fi" variant="primary" onPress={() => Native.net.wifi()} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
