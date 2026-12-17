import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/apple_look.dart';
import 'package:kasaterm_mobile/glyphs.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/controls.dart';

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
              segments: const [ButtonSegment(value: true, label: Text('이 기기')), ButtonSegment(value: false, label: Text('계정'))],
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
}

