export default function PomodoroApp() {
  const [sessions, setSessions] = useState(0);

  return (
    <Screen title="Pomodoro" subtitle="Focus Session Tracker">
      <Col gap={8} flex={1}>
        <Card title="Focus Progress" body="Completed sessions: {sessions} / 8" />
        <Progress label="Daily Target (8)" state="sessions" max={8} />
        <Row gap={8} height={36}>
          <Button title="+1 Focus" variant="primary" onPress={() => { setSessions(sessions + 1); Native.beep(880, 140); Native.toast("Session complete!"); }} />
          <Button title="Reset" variant="secondary" onPress={() => setSessions(0)} />
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
