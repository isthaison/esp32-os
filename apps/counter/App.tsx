export default function CounterApp() {
  const [count, setCount] = useState(0);

  return (
    <Screen title="Counter" subtitle="React-Native-Style EspApp">
      <Col gap={8} flex={1}>
        <Card title="Value" body="Current count: {count}" />
        <Progress label="Goal (20)" state="count" max={20} />
        <Row gap={8} height={36}>
          <Button title="-1" variant="secondary" onPress={() => setCount(count - 1)} />
          <Button title="+1" variant="primary" onPress={() => setCount(count + 1)} />
          <Button title="Reset" variant="secondary" onPress={() => setCount(0)} />
        </Row>
        <Row gap={8} height={36}>
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
