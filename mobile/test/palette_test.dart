import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/screens/palette.dart';

PaletteItem item(String title, {String? subtitle, String keywords = '', PaletteGroup group = PaletteGroup.action, void Function()? run}) =>
    PaletteItem(group: group, title: title, subtitle: subtitle, keywords: keywords, run: run ?? () {});

void main() {
  final items = [
    item('활동 보기', keywords: '기다림 승인'),
    item('캐릭터 쪽지'),
    item('카사텀 모바일', subtitle: '카사텀 · 맥미니', keywords: '~/Desktop/momewomo/kasaterm', group: PaletteGroup.session),
    item('보기 · 목록만', keywords: '모양'),
    item('카사텀', subtitle: '맥미니', group: PaletteGroup.room),
  ];

  test('빈 검색은 받은 차례 그대로', () {
    expect(paletteFilter(items, '  '), items);
  });

  test('제목이 검색어로 시작 → 제목에 든다 → 다른 말에 든다 차례', () {
    expect(paletteFilter(items, '카사텀').map((i) => i.title), ['카사텀 모바일', '카사텀']);
    expect(paletteFilter(items, '목록').map((i) => i.title), ['보기 · 목록만']);
    expect(paletteFilter(items, '승인').map((i) => i.title), ['활동 보기']);
  });

  test('낱말마다 어딘가에 들어야 하고, 경로로도 찾는다', () {
    expect(paletteFilter(items, '카사텀 맥미니').map((i) => i.title), ['카사텀 모바일', '카사텀']);
    expect(paletteFilter(items, 'momewomo').map((i) => i.title), ['카사텀 모바일']);
    expect(paletteFilter(items, '카사텀 쪽지'), isEmpty);
  });

  test('첫소리만 쳐도 찾는다', () {
    expect(initials('카사텀 mobile'), 'ㅋㅅㅌ mobile');
    expect(paletteFilter(items, 'ㅋㅅㅌ').map((i) => i.title), ['카사텀 모바일', '카사텀']);
    expect(paletteFilter(items, 'ㅉㅈ').map((i) => i.title), ['캐릭터 쪽지']);
  });

  testWidgets('판은 고른 줄을 닫은 뒤에 부르고, Enter 는 맨 위 줄', (tester) async {
    final ran = <String>[];
    PaletteHost.current = _Host([
      item('활동 보기', run: () => ran.add('활동')),
      item('캐릭터 쪽지', run: () => ran.add('쪽지')),
    ]);
    addTearDown(() => PaletteHost.current = null);
    await tester.pumpWidget(MaterialApp(
      home: Builder(
        builder: (context) => TextButton(onPressed: () => showPalette(context), child: const Text('열기')),
      ),
    ));
    await tester.tap(find.text('열기'));
    await tester.pumpAndSettle();
    expect(find.text('동작'), findsOneWidget);
    await tester.tap(find.text('캐릭터 쪽지'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('palette')), findsNothing);
    expect(ran, ['쪽지']);

    await tester.tap(find.text('열기'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('palette-query')), '활동');
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
    expect(ran, ['쪽지', '활동']);
  });

  testWidgets('칸 화면이 내놓은 동작은 그 칸으로 열 때만, 거두면 사라진다', (tester) async {
    PaletteHost.current = _Host([item('활동 보기')]);
    addTearDown(() => PaletteHost.current = null);
    final withdraw = offerPaneCommands('s:["","k1"]', () => [item('터미널로 보기', group: PaletteGroup.pane)]);
    await tester.pumpWidget(MaterialApp(
      home: Builder(
        builder: (context) => Column(children: [
          TextButton(onPressed: () => showPalette(context, paneId: 's:["","k1"]'), child: const Text('칸')),
          TextButton(onPressed: () => showPalette(context), child: const Text('허브')),
        ]),
      ),
    ));
    await tester.tap(find.text('칸'));
    await tester.pumpAndSettle();
    expect(find.text('터미널로 보기'), findsOneWidget);
    expect(find.text('이 칸'), findsOneWidget);
    await tester.tap(find.byTooltip('닫기'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('허브'));
    await tester.pumpAndSettle();
    expect(find.text('터미널로 보기'), findsNothing);
    await tester.tap(find.byTooltip('닫기'));
    await tester.pumpAndSettle();

    withdraw();
    await tester.tap(find.text('칸'));
    await tester.pumpAndSettle();
    expect(find.text('터미널로 보기'), findsNothing);
  });
}

class _Host implements PaletteHost {
  _Host(this.items);
  final List<PaletteItem> items;

  @override
  List<PaletteItem> paletteItems({String? paneKey}) => items;
}
