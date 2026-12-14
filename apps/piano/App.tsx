export default function PianoApp() {
  const [notes, setNotes] = useState(0);

  return (
    <Screen title="TonePad" subtitle="ES8311 Audio Synthesizer">
      <Col gap={8} flex={1}>
        <Card title="Synth Status" body="Notes played: {notes}" />
        <Row gap={8} height={44}>
          <Button title="C5" variant="primary" onPress={() => { Native.beep(523, 160); setNotes(notes + 1); }} />
          <Button title="D5" variant="primary" onPress={() => { Native.beep(587, 160); setNotes(notes + 1); }} />
          <Button title="E5" variant="primary" onPress={() => { Native.beep(659, 160); setNotes(notes + 1); }} />
          <Button title="G5" variant="primary" onPress={() => { Native.beep(784, 160); setNotes(notes + 1); }} />
        </Row>
        <Row gap={8} height={36}>
          <Button title="A5" variant="secondary" onPress={() => { Native.beep(880, 180); setNotes(notes + 1); }} />
          <Button title="C6" variant="secondary" onPress={() => { Native.beep(1046, 200); setNotes(notes + 1); }} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
