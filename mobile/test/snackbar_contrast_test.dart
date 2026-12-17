import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/contrast.dart';
import 'package:kasaterm_mobile/main.dart';

// 다크 테마에 onPrimary 가 흰색인 데스크톱 색 — 예전엔 단추 글자가 이 흰색으로 떨어져 밝은 띠에 묻혔다.
final _whiteOnAccentDark = buildThemeFrom(
  brightness: Brightness.dark,
  primary: const Color(0xff4f8cff),
  onPrimary: Colors.white,
  error: const Color(0xffff7a93),
  surface: const Color(0xff1c2330),
  onSurface: const Color(0xffeceef3),
  surfaceHigh: const Color(0xff273040),
  onSurfaceVariant: const Color(0xffa9b3c4),
  outline: const Color(0xff2f3a4c),
  background: const Color(0xff131820),
);

double _ratio(Color a, Color b) => contrastOf(luminance(a), luminance(b));

Color _ink(WidgetTester tester, String text) =>
    tester.renderObject<RenderParagraph>(find.text(text)).text.style!.color!;

void main() {
  final themes = {
    'light': buildTheme(Brightness.light),
    'dark': buildTheme(Brightness.dark),
    'white onAccent dark': _whiteOnAccentDark,
  };

  for (final entry in themes.entries) {
    testWidgets('스낵바 단추·글자는 띠와 4.5:1 — ${entry.key}', (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: entry.value,
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () => ScaffoldMessenger.of(context).showSnackBar(
                  SnackBar(
                    content: const Text('닫았어요'),
                    action: SnackBarAction(label: '되돌리기', onPressed: () {}),
                  ),
                ),
                child: const Text('go'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('go'));
      await tester.pumpAndSettle();
      final band = tester
          .widget<Material>(
            find
                .descendant(of: find.byType(SnackBar), matching: find.byType(Material))
                .first,
          )
          .color!;
      expect(_ratio(_ink(tester, '되돌리기'), band), greaterThanOrEqualTo(4.5));
      expect(_ratio(_ink(tester, '닫았어요'), band), greaterThanOrEqualTo(4.5));
      // 단추는 강조색 계열로 남는다 — 대비만 맞추고 글자색과 같아지면 단추로 안 읽힌다.
      expect(_ink(tester, '되돌리기'), isNot(_ink(tester, '닫았어요')));
    });
  }
}
