export default function ThemeApp() {
  return (
    <Screen title="Theme & Display" subtitle="Appearance & Backlight">
      <Col gap={8} flex={1}>
        <Stat label1="Mode" value1="{theme}" label2="Brightness" value2="{brightness}" />
        <Row gap={8} height={36}>
          <Button title="Dark / Light" variant="primary" onPress={() => Native.display.theme()} />
          <Button title="Accent Color" variant="secondary" onPress={() => Native.display.accent()} />
        </Row>
        <Row gap={8} height={36}>
          <Button title="Bright -" variant="secondary" onPress={() => Native.display.bright_down()} />
          <Button title="Bright +" variant="primary" onPress={() => Native.display.bright_up()} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
