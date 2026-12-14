export default function LanguageApp() {
  return (
    <Screen title="Language" subtitle="System UI Language">
      <Col gap={8} flex={1}>
        <Card title="Active Language" body="{lang}" />
        <Row gap={8} height={36}>
          <Button title="English" variant="primary" onPress={() => Native.locale.en()} />
          <Button title="Tieng Viet" variant="secondary" onPress={() => Native.locale.vi()} />
          <Button title="Zhongwen" variant="secondary" onPress={() => Native.locale.zh()} />
        </Row>
        <Row gap={8} height={36}>
          <Button title="Home" variant="secondary" onPress={() => Native.home()} />
        </Row>
      </Col>
    </Screen>
  );
}
