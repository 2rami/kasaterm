import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/screens/pad_split.dart';
import 'package:kasaterm_mobile/twins_loading.dart';

class _Detail extends StatelessWidget {
  const _Detail();

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(leading: PadSplit.listToggle(context), title: const Text('칸')),
    body: Center(child: TextButton(onPressed: () => Navigator.of(context).pop(), child: const Text('닫기'))),
  );
}

Future<void> _pump(WidgetTester tester, Size size) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      home: PadSplit(
        list: Builder(
          builder: (context) => Scaffold(
            body: Center(
              child: TextButton(
                onPressed: () {
                  if (PadSplit.open('a', (_) => const _Detail())) return;
                  Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => const _Detail()));
                },
                child: const Text('열기'),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

void main() {
  testWidgets('아이패드 폭이면 칸이 목록 옆 판에 열리고, 목록을 접고 펴고, 닫으면 빈 판으로 돌아간다', (tester) async {
    await _pump(tester, const Size(1376, 1032));
    expect(find.text('왼쪽에서 칸을 고르면 여기 열려요'), findsOneWidget);
    await tester.tap(find.text('열기'));
    await tester.pumpAndSettle();
    expect(find.text('칸'), findsOneWidget);
    expect(find.text('열기'), findsOneWidget, reason: '목록은 옆에 그대로');
    expect(tester.getTopLeft(find.text('칸')).dx, greaterThan(340));

    await tester.tap(find.byTooltip('목록 접기'));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.text('열기')).right, lessThanOrEqualTo(0), reason: '접으면 목록이 화면 밖');
    await tester.tap(find.byTooltip('목록 펴기'));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.text('열기')).left, greaterThan(0));

    await tester.tap(find.text('닫기'));
    await tester.pumpAndSettle();
    expect(find.text('칸'), findsNothing);
    expect(find.text('왼쪽에서 칸을 고르면 여기 열려요'), findsOneWidget);
  });

  testWidgets('머리 빛은 화면 전체에 한 번만 그린다 — 목록과 오른쪽 판은 제 빛을 따로 그리지 않는다', (tester) async {
    tester.view.physicalSize = const Size(1194, 834);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const MaterialApp(home: PadSplit(list: TwinBackdrop(child: SizedBox.expand()))));
    PadSplit.open('page', (_) => const TwinBackdrop(child: SizedBox.expand()));
    await tester.pumpAndSettle();
    final glows = find.byWidgetPredicate(
      (w) => w is DecoratedBox && w.decoration is BoxDecoration && (w.decoration as BoxDecoration).gradient is RadialGradient,
    );
    expect(glows, findsNWidgets(2), reason: '하늘·호박 한 벌');
    expect(tester.getSize(glows.first).width, 1194);
  });

  testWidgets('닫고 나면 빈 판에 최근 연 칸이 서고 누르면 다시 열린다', (tester) async {
    tester.view.physicalSize = const Size(1376, 1032);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        home: PadSplit(
          list: Scaffold(
            body: Center(
              child: TextButton(
                onPressed: () => PadSplit.open('b', (_) => const _Detail(), title: '키리', subtitle: 'kasaterm'),
                child: const Text('키리 열기'),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('키리 열기'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('닫기'));
    await tester.pumpAndSettle();
    expect(find.text('최근 연 칸'), findsOneWidget);
    expect(find.text('kasaterm'), findsOneWidget);

    await tester.tap(find.text('키리'));
    await tester.pumpAndSettle();
    expect(find.text('칸'), findsOneWidget, reason: '알약을 누르면 그 칸이 다시 열린다');
  });

  testWidgets('폰 폭이면 예전처럼 위로 밀어 열고 접기 단추가 없다', (tester) async {
    await _pump(tester, const Size(390, 844));
    await tester.tap(find.text('열기'));
    await tester.pumpAndSettle();
    expect(find.text('칸'), findsOneWidget);
    expect(find.text('열기'), findsNothing);
    expect(find.byTooltip('목록 접기'), findsNothing);
  });
}
