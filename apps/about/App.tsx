export default function AboutApp() {
  return (
    <Screen title="About ESP32-OS" subtitle="Bare-Metal Rust OS v0.1.0">
      <Col gap={8} flex={1}>
        <Stat label1="Board" value1="{board}" label2="Wi-Fi IP" value2="{wifi}" />
        <Stat label1="Kernel Heap" value1="{heap}" label2="Uptime" value2="{uptime}s" />
        <Stat label1="Flash /home" value1="{fs_files}" label2="Installed Apps" value2="{apps_count} apps" />
        <Row gap={8} height={36}>
          <Button title="App Store" variant="primary" onPress={() => Native.net.store()} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
