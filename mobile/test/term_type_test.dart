import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/grid_canvas.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/settings_terminal.dart';
import 'package:kasaterm_mobile/term_type_prefs.dart';

import 'mobile_terminal_qa_test.dart' show loadFonts;

Finder _less(String name) => find.byTooltip('$name 줄이기');
Finder _more(String name) => find.byTooltip('$name 늘리기');

bool _enabled(WidgetTester tester, Finder tooltip) =>
    tester.widget<IconButton>(find.ancestor(of: tooltip, matching: find.byType(IconButton))).onPressed != null;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(loadFonts);
  tearDown(() => termType.value = TermType.standard);

  group('TermType', () {
    test('저장본을 되읽고, 범위를 벗어난 값은 끝으로, 깨진 값은 기본으로', () {
      const t = TermType(size: 15, spacing: 20);
      expect(TermType.decode(t.encode()), t);
      expect(TermType.decode('{"size": 99, "spacing": -80}'), const TermType(size: TermType.maxSize, spacing: TermType.minSpacing));
      expect(TermType.decode('{"size": null, "spacing": 10}'), const TermType(spacing: 10));
      expect(TermType.decode('not json'), TermType.standard);
      expect(TermType.decode(null), TermType.standard);
      expect(TermType.standard.isStandard, isTrue);
    });

    test('줄 높이는 기본 1.2 에 줄 간격 몫을 곱한다', () {
      expect(TermType.standard.lineHeight, closeTo(1.2, 1e-9));
      expect(const TermType(spacing: 50).lineHeight, closeTo(1.8, 1e-9));
      expect(const TermType(spacing: -10).lineHeight, closeTo(1.08, 1e-9));
    });
  });

  test('폰 화면이 담는 열·줄이 글자 크기와 줄 간격을 따른다', () {
    final (cols, rows) = phoneViewport(402, 600);
    termType.value = const TermType(spacing: 50);
    final (spacedCols, spacedRows) = phoneViewport(402, 600);
    expect(spacedCols, cols, reason: '줄 간격은 열 수를 안 바꾼다');
    expect(spacedRows, lessThan(rows));
    termType.value = const TermType(size: 20);
    final (bigCols, _) = phoneViewport(402, 600);
    expect(bigCols, lessThan(cols));
  });

  test('아이패드의 넓은 칸은 자동 크기를 키우지 않고 열을 더 담는다', () {
    final (phoneCols, _) = phoneViewport(402, 600);
    final (padCols, _) = phoneViewport(1000, 800);
    expect(padCols, greaterThan(phoneCols * 2), reason: '13pt 그대로면 1000pt 에 120열 넘게 든다');
  });

  testWidgets('설정: 자동을 끄면 크기를 고르고, 줄 간격은 끝에서 멈춘다', (tester) async {
    tester.view.physicalSize = const Size(402, 874);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(Brightness.dark), home: const TerminalSettingsScreen()));
    await tester.pumpAndSettle();

    expect(_less('글자 크기'), findsNothing, reason: '자동이면 크기 단추가 없다');
    final preview = find.byKey(const Key('term-type-preview'));
    final autoHeight = tester.getSize(preview).height;

    await tester.tap(find.byKey(const Key('term-font-auto')));
    await tester.pumpAndSettle();
    final start = termType.value.size;
    expect(start, isNotNull);
    expect(find.text('${start!.round()}pt'), findsOneWidget);

    await tester.tap(_more('글자 크기'));
    await tester.pump();
    expect(termType.value.size, start + 1);

    await tester.tap(_more('줄 간격'));
    await tester.pump();
    expect(termType.value.spacing, TermType.spacingStep);
    expect(find.text('+${TermType.spacingStep}%'), findsOneWidget);
    expect(tester.getSize(preview).height, greaterThan(autoHeight), reason: '미리보기가 고른 대로 바뀐다');

    termType.set(termType.value.withSpacing(TermType.maxSpacing));
    await tester.pump();
    expect(_enabled(tester, _more('줄 간격')), isFalse);
    expect(_enabled(tester, _less('줄 간격')), isTrue);

    await tester.tap(find.byKey(const Key('term-font-auto')));
    await tester.pumpAndSettle();
    expect(termType.value.size, isNull);
    expect(_less('글자 크기'), findsNothing);
  });
}
