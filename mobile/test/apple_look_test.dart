import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/apple_look.dart';
import 'package:kasaterm_mobile/glass.dart';
import 'package:kasaterm_mobile/glyphs.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/controls.dart';
import 'package:kasaterm_mobile/screens/conversation_view.dart' show ChatComposer;

Widget _confirm(BuildContext context) => ModalLook(
  child: AlertDialog(
    title: const Text('지울까요?'),
    content: const Text('되돌릴 수 없어요.'),
    actions: [
      TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('취소')),
      FilledButton(
        style: FilledButton.styleFrom(backgroundColor: Theme.of(context).colorScheme.error),
        onPressed: () => Navigator.pop(context, true),
        child: const Text('지우기'),
      ),
    ],
  ),
);

Future<void> _open(WidgetTester tester) async {
  await tester.pumpWidget(MaterialApp(theme: buildTheme(Brightness.dark), home: const Scaffold()));
  showAppAlert<bool>(tester.element(find.byType(Scaffold)), builder: _confirm);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('아이폰의 확인 창은 같은 단추를 iOS 경고 창으로 옮긴다', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    try {
      await tester.pumpWidget(MaterialApp(theme: buildTheme(Brightness.dark), home: const Scaffold()));
      final context = tester.element(find.byType(Scaffold));
      bool? answer;
      showAppAlert<bool>(context, builder: _confirm).then((v) => answer = v);
      await tester.pumpAndSettle();

      expect(find.byType(CupertinoAlertDialog), findsOneWidget);
      expect(find.byType(AlertDialog), findsNothing);
      final delete = tester.widget<CupertinoDialogAction>(
        find.ancestor(of: find.text('지우기'), matching: find.byType(CupertinoDialogAction)),
      );
      expect(delete.isDestructiveAction, isTrue);
      expect(delete.isDefaultAction, isTrue);
      final cancel = tester.widget<CupertinoDialogAction>(
        find.ancestor(of: find.text('취소'), matching: find.byType(CupertinoDialogAction)),
      );
      expect(cancel.isDestructiveAction, isFalse);

      await tester.tap(find.text('지우기'));
      await tester.pumpAndSettle();
      expect(answer, isTrue);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('안드로이드는 둥근 판 대화상자 그대로다', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      await _open(tester);
      expect(find.byType(AlertDialog), findsOneWidget);
      expect(find.byType(CupertinoAlertDialog), findsNothing);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('아이폰에서 사진·파일 고르기는 iOS 동작 시트다', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    try {
      await tester.pumpWidget(MaterialApp(theme: buildTheme(Brightness.light), home: const Scaffold()));
      final context = tester.element(find.byType(Scaffold));
      int? picked;
      showActionPicker<int>(
        context,
        actions: const [SheetAct('사진', value: 0), SheetAct('파일', value: 1)],
      ).then((v) => picked = v);
      await tester.pumpAndSettle();
      expect(find.byType(CupertinoActionSheet), findsOneWidget);
      expect(find.text('취소'), findsOneWidget);
      await tester.tap(find.text('파일'));
      await tester.pumpAndSettle();
      expect(picked, 1);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  test('아이콘은 아이폰에서 iOS 아이콘, 안드로이드에서 Material 아이콘이다', () {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    try {
      expect(Glyphs.close, CupertinoIcons.xmark);
      expect(Glyphs.settings_outlined, CupertinoIcons.gear);
      expect(Glyphs.apple, Icons.apple);
    } finally {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
    }
    expect(Glyphs.close, Icons.close);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('아이폰의 하나 고르기 분할은 iOS 분할이다', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    try {
      bool? got;
      await tester.pumpWidget(
        MaterialApp(
          theme: buildTheme(Brightness.light),
          home: Scaffold(
            body: ChoiceSegments<bool>(
              segments: const [
                ButtonSegment(value: true, label: Text('이 기기')),
                ButtonSegment(value: false, label: Text('계정')),
              ],
              selected: true,
              onChanged: (v) => got = v,
            ),
          ),
        ),
      );
      expect(find.byType(CupertinoSlidingSegmentedControl<bool>), findsOneWidget);
      await tester.tap(find.text('계정'));
      await tester.pumpAndSettle();
      expect(got, isFalse);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  Future<void> bar(WidgetTester tester, TargetPlatform platform) async {
    debugDefaultTargetPlatformOverride = platform;
    final field = TextEditingController();
    addTearDown(field.dispose);
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(Brightness.dark),
        home: Scaffold(
          appBar: AppBar(
            actions: [BarButton(tooltip: '칸 정보', onPressed: () {}, icon: const Icon(Icons.info_outline))],
          ),
          bottomNavigationBar: ChatComposer(controller: field, focusNode: focus, enabled: true, onSend: () {}),
        ),
      ),
    );
  }

  testWidgets('아이폰은 앱바 단추가 유리 원이고 입력줄이 떠 있는 유리 카드다(Rex)', (tester) async {
    try {
      await bar(tester, TargetPlatform.iOS);
      final button = find.widgetWithIcon(IconButton, Icons.info_outline);
      expect(tester.widget<IconButton>(button).style?.shape?.resolve({}), isA<CircleBorder>());
      final disc = find.descendant(of: button, matching: find.byType(GlassDisc));
      expect(disc, findsOneWidget);
      expect(tester.getSize(disc), const Size.square(36));
      expect(
        find.descendant(of: disc, matching: find.byType(BackdropFilter)),
        findsOneWidget,
        reason: '뒤를 흐리는 유리',
      );
      expect(tester.getSize(button).width, greaterThanOrEqualTo(44), reason: '원은 36 이어도 누름 영역은 44 넘게');
      expect(find.byType(ComposerCard), findsOneWidget);
      expect(find.descendant(of: find.byType(ComposerCard), matching: find.byType(BackdropFilter)), findsOneWidget);
      final card = tester.getRect(find.byType(ComposerCard));
      final send = tester.getRect(find.byTooltip('보내기'));
      expect(send.top, greaterThan(tester.getRect(find.byType(TextField)).bottom - 1), reason: '보내기는 글칸 아래 줄');
      expect(send.right, lessThan(card.right));
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('안드로이드는 앱바 단추·입력줄이 그대로다', (tester) async {
    try {
      await bar(tester, TargetPlatform.android);
      expect(tester.widget<IconButton>(find.widgetWithIcon(IconButton, Icons.info_outline)).style, isNull);
      expect(find.byType(ComposerCard), findsNothing);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
