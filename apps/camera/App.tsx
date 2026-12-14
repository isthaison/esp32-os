export default function CameraApp() {
  const [shots, setShots] = useState(0);

  return (
    <Screen title="Camera" subtitle="MIPI-CSI Live Viewfinder">
      <Col gap={8} flex={1}>
        <NativeView provider="cam" flex={1} />
        <Card title="Sensor" body="{cam} | Session: {shots}" />
        <Row gap={8} height={36}>
          <Button
            title="Capture"
            variant="primary"
            onPress={() => {
              Native.cam.capture();
              Native.beep(1200, 40);
              setShots(shots + 1);
            }}
          />
          <Button title="Filter" variant="secondary" onPress={() => Native.cam.filter()} />
          <Button title="Zoom" variant="secondary" onPress={() => Native.cam.zoom()} />
        </Row>
        <Row gap={8} height={36}>
          <Button title="EV -" variant="secondary" onPress={() => Native.cam.ev_down()} />
          <Button title="EV +" variant="secondary" onPress={() => Native.cam.ev_up()} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
