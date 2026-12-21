import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/harness_logo.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_art.dart';

Pane _agent(String id, String harness, {String? slug, String status = 'idle'}) => Pane(
  id: id,
  name: '',
  title: '',
  status: status,
  window: 0,
  cwd: '/w',
  slug: slug,
  harness: harness,
);

double _wrap(double d) => (d + 180) % 360 - 180;

void main() {
  test('하네스 이름에서 로고로 — 데스크톱과 같은 짝, 학생 그림이 있거나 셸이면 로고가 아니다', () {
    expect(harnessLogo('claude'), 'claude');
    expect(harnessLogo('codex'), 'codex');
    expect(harnessLogo('agy'), 'antigravity');
    expect(harnessLogo('zsh'), isNull);
    expect(showsHarnessLogo(_agent('%1', 'claude')), isTrue);
    expect(showsHarnessLogo(_agent('%1', 'claude', slug: 'kasa_ame')), isFalse);
    expect(showsHarnessLogo(_agent('%1', '')), isFalse);
  });

  test('claude 스파크는 90ms 한 장, 여덟 장에 한 바퀴', () {
    Duration ms(int v) => Duration(milliseconds: v);
    expect(claudeSparkAt(Duration.zero), (0, ms(90)));
    expect(claudeSparkAt(ms(89)), (0, ms(1)));
    expect(claudeSparkAt(ms(90)), (1, ms(90)));
    expect(claudeSparkAt(ms(8 * 90 + 45)), (0, ms(45)));
  });

  test('움츠러든 자리의 빛살만 60% 남짓으로 줄고 반대쪽은 제 길이 — 원본은 열두 빛살', () {
    final tips = claudeSparkTips;
    expect(tips.map((t) => t.round()).toSet(), hasLength(12));
    const dip = 71.0;
    final near = tips.reduce((a, b) => _wrap(a - dip).abs() <= _wrap(b - dip).abs() ? a : b);
    final far = tips.reduce((a, b) => _wrap(a - dip).abs() >= _wrap(b - dip).abs() ? a : b);
    double ratio(double tip) => claudeSparkReach(0, tip) / claudeSparkReach(null, tip);
    expect(ratio(near), inInclusiveRange(0.55, 0.72));
    expect(ratio(far), inInclusiveRange(0.98, 1.02));
  });

  test('codex 빛줄기는 2초에 한 번, 한 글자(74ms)씩 — 띠가 로고 밖이면 다음 쓸기까지 잔다', () {
    Duration at(int step) => Duration(microseconds: (step * 2000000 + 26) ~/ 27);
    expect(codexShineAt(at(5)).$1, 0);
    expect(codexShineAt(at(6)).$1, 1);
    expect(codexShineAt(at(21)).$1, 16);
    expect(codexShineAt(const Duration(seconds: 2) + at(5)).$1, 0);
    expect(codexShineAt(at(5)).$2.inMicroseconds, inInclusiveRange(73000, 74100));
    expect(codexShineAt(Duration.zero), (null, at(5)));
    final after = at(22);
    final (frame, left) = codexShineAt(after);
    expect(frame, isNull);
    expect((after + left - (const Duration(seconds: 2) + at(5))).inMicroseconds.abs(), lessThan(1000));
  });

  test('빛줄기 띠는 가운데에서 흰색 90%, 띠 밖은 비었다', () {
    List<double> alphas(int frame) => codexShineGradient(frame).colors.map((c) => c.a).toList();
    expect(alphas(8).reduce((a, b) => a > b ? a : b), closeTo(0.9, 0.01), reason: '띠 가운데가 로고 한가운데');
    expect(alphas(3).last, 0, reason: '띠가 왼쪽에 있을 때 오른쪽 끝은 비었다');
  });

  test('순번 변형색 — 데스크톱 accent_variant 사다리', () {
    const base = Color(0xff3b82f6);
    expect(accentVariant(base, 0), base);
    expect(accentVariant(base, 1), Color.lerp(base, Colors.white, 0.45));
    expect(accentVariant(base, 2), Color.lerp(base, const Color(0xff181a22), 0.40));
    const bright = Color(0xffffe066);
    expect(accentVariant(bright, 1), Color.lerp(bright, const Color(0xff181a22), 0.35));
  });

  Widget app(Widget child, {bool still = false}) => MaterialApp(
    theme: buildTheme(Brightness.light),
    builder: (context, c) => MediaQuery(
      data: MediaQuery.of(context).copyWith(disableAnimations: still),
      child: c!,
    ),
    home: Scaffold(body: child),
  );

  testWidgets('같은 하네스 칸이 여럿이면 칸 번호 순으로 색을 가른다', (tester) async {
    await tester.pumpWidget(app(Row(children: [
      StudentFace.of(_agent('%3', 'codex'), size: 30),
      StudentFace.of(_agent('%1', 'codex'), size: 30),
    ])));
    await tester.pump();
    final primary = Theme.of(tester.element(find.byType(Row))).colorScheme.primary;
    ColorFilter? filterOf(int i) => tester.widgetList<SvgPicture>(find.byType(SvgPicture)).elementAt(i).colorFilter;
    expect(find.byType(HarnessLogo), findsNWidgets(2));
    expect(filterOf(1), ColorFilter.mode(primary, BlendMode.srcIn), reason: '%1 이 첫 순번이라 원색');
    expect(filterOf(0), ColorFilter.mode(accentVariant(primary, 1), BlendMode.srcIn), reason: '%3 은 둘째 순번');
  });

  testWidgets('일하는 claude 로고는 90ms 마다 다음 장, 동작 줄이기면 멈춘다', (tester) async {
    var now = Duration.zero;
    logoClock = () => now;
    addTearDown(() => logoClock = () => Duration(microseconds: DateTime.now().microsecondsSinceEpoch));
    final pane = _agent('%1', 'claude', status: 'working');
    await tester.pumpWidget(app(HarnessLogo(pane: pane, size: 30, working: true)));
    expect(find.byKey(const ValueKey('claude-spark-0')), findsOneWidget);
    now += const Duration(milliseconds: 90);
    await tester.pump(const Duration(milliseconds: 90));
    expect(find.byKey(const ValueKey('claude-spark-1')), findsOneWidget);

    await tester.pumpWidget(app(HarnessLogo(pane: pane, size: 30, working: true), still: true));
    expect(find.byKey(const ValueKey('claude-spark-still')), findsOneWidget);
    await tester.pumpWidget(app(HarnessLogo(pane: pane, size: 30)));
    expect(find.byKey(const ValueKey('claude-spark-still')), findsOneWidget);
  });

  testWidgets('일하는 codex 로고 위로 빛줄기가 지나가고, 띠가 로고 밖이면 덧칠이 없다', (tester) async {
    var now = Duration(microseconds: (5 * 2000000 + 26) ~/ 27);
    logoClock = () => now;
    addTearDown(() => logoClock = () => Duration(microseconds: DateTime.now().microsecondsSinceEpoch));
    await tester.pumpWidget(app(HarnessLogo(pane: _agent('%1', 'codex'), size: 30, working: true)));
    expect(find.byKey(const ValueKey('codex-shine-0')), findsOneWidget);
    now = const Duration(seconds: 1, milliseconds: 900);
    await tester.pump(const Duration(milliseconds: 75));
    expect(find.byType(ShaderMask), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });
}
