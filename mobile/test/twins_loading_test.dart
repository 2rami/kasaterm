import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/twins_loading.dart';

Widget host({required bool still}) => MaterialApp(
  home: Builder(
    builder: (context) => MediaQuery(
      data: MediaQuery.of(context).copyWith(disableAnimations: still),
      child: const Scaffold(body: TwinsLoading()),
    ),
  ),
);

void main() {
  testWidgets('두 캐릭터와 우산이 한 그림으로 움직이며 확인 중임을 알린다', (tester) async {
    await tester.pumpWidget(host(still: false));
    final image = find.byType(Image);
    expect(image, findsOneWidget);
    expect(find.bySemanticsLabel('계정 확인 중'), findsOneWidget);
    expect(tester.hasRunningAnimations, isTrue);
    final ground = tester.getBottomLeft(image).dy;
    await tester.pump(const Duration(milliseconds: 250));
    expect(tester.getBottomLeft(image).dy, lessThan(ground - 1));
  });

  testWidgets('동작 줄이기면 멈춘 그림', (tester) async {
    await tester.pumpWidget(host(still: true));
    expect(find.byType(Image), findsOneWidget);
    expect(find.bySemanticsLabel('계정 확인 중'), findsOneWidget);
    expect(tester.hasRunningAnimations, isFalse);
  });
}
