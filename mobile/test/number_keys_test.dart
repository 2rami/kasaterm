import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/number_keys.dart';
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_devices.dart';
import 'package:kasaterm_mobile/screens/terminal.dart';

import 'fixtures/hub_interactions.dart';

const _keyboard = MethodChannel('kasaterm/keyboard');

/// 칸을 열면 화면 소켓을 잇는다 — 시험에서는 늘 닿지 않는 길이다.
class _NoNetwork extends HttpOverrides {
  @override
  HttpClient createHttpClient(SecurityContext? context) =>
      super.createHttpClient(context)..connectionFactory = (_, _, _) => Future.error(const SocketException('시험'));
}

void main() {
  late HubFixture f;

  Future<void> flush(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
    KeyboardAttached.instance.value = false;
    final before = HttpOverrides.current;
    HttpOverrides.global = _NoNetwork();
    addTearDown(() => HttpOverrides.global = before);
  });

  Future<void> show(WidgetTester tester) async {
    f = HubFixture();
    // 두 기기가 같은 칸 둘을 방 둘로 답한다 — 어느 기기의 칸인지는 열쇠의 길이 말한다.
    f.rows[1]['window'] = 1;
    f.machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(Brightness.light),
        builder: (context, child) => MediaQuery(data: MediaQuery.of(context).copyWith(disableAnimations: true), child: child!),
        home: HubScreen(
          server: f.server,
          prefs: const HubPrefs(scope: 'fixture'),
          onChangeAddress: () async {},
        ),
      ),
    );
    await flush(tester);
    addTearDown(() async {
      await tester.pumpWidget(const SizedBox());
      f.server.close();
    });
  }

  Future<void> press(WidgetTester tester, LogicalKeyboardKey held, LogicalKeyboardKey digit) async {
    await tester.sendKeyDownEvent(held);
    await tester.sendKeyDownEvent(digit);
    await tester.sendKeyUpEvent(digit);
    await tester.sendKeyUpEvent(held);
    await flush(tester);
  }

  String device(WidgetTester tester) => tester.widget<HubDeviceTabs>(find.byType(HubDeviceTabs, skipOffstage: false)).shown;

  /// 맨 앞의 칸 — (다른 기기인가, 원본 열쇠).
  (bool, String)? front() => switch (TerminalScreen.front) {
    null => null,
    final key => (key.contains('~remote'), key.contains('alpha-key') ? 'alpha' : 'beta'),
  };

  testWidgets('⌥숫자는 기기 줄의 그 번째 기기로 가고, ⌘숫자는 그 기기의 방을 1부터 센다', (tester) async {
    await show(tester);
    final here = device(tester);
    await press(tester, LogicalKeyboardKey.altLeft, LogicalKeyboardKey.digit2);
    expect(device(tester), isNot(here));
    await press(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.digit1);
    expect(front(), (true, 'alpha'), reason: '다른 기기도 첫 방이 ⌘1 이다');

    await press(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.digit2);
    expect(front(), (true, 'beta'), reason: '칸을 보는 중에도 옆 방으로 간다');
    await press(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.digit9);
    expect(front(), (true, 'beta'), reason: '없는 방이면 그대로다');

    await press(tester, LogicalKeyboardKey.altLeft, LogicalKeyboardKey.digit1);
    expect(front(), isNull, reason: '칸을 보던 중이면 목록으로 돌아온다');
    expect(device(tester), here);
    await press(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.digit1);
    expect(front(), (false, 'alpha'));
  });

  testWidgets('방 이름의 ⌘번호는 키보드가 붙어 있을 때만 선다', (tester) async {
    await show(tester);
    expect(find.text('⌘1'), findsNothing);
    await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      _keyboard.name,
      _keyboard.codec.encodeMethodCall(const MethodCall('changed', true)),
      (_) {},
    );
    await tester.pump();
    expect(find.text('⌘1'), findsOneWidget);
    expect(find.text('⌘2'), findsOneWidget);
    await press(tester, LogicalKeyboardKey.altLeft, LogicalKeyboardKey.digit2);
    expect(find.text('⌘1'), findsOneWidget, reason: '기기마다 1부터 센다');
    expect(find.text('⌘3'), findsNothing);
  });

  testWidgets('위에 다른 창이 떠 있으면 듣지 않는다', (tester) async {
    await show(tester);
    final here = device(tester);
    showDialog<void>(
      context: tester.element(find.byType(HubScreen)),
      builder: (_) => const AlertDialog(title: Text('묻는 창')),
    );
    await flush(tester);
    await press(tester, LogicalKeyboardKey.altLeft, LogicalKeyboardKey.digit2);
    expect(device(tester), here);
  });

  test('한글 자판이어도 자리로 읽고, 다른 조합은 흘려보낸다', () {
    NumberKey? at(PhysicalKeyboardKey key, {bool alt = false, bool meta = false, bool ctrl = false, bool shift = false}) =>
        numberKey(key, alt: alt, meta: meta, ctrl: ctrl, shift: shift);
    expect(at(PhysicalKeyboardKey.digit3, alt: true), (target: NumberKeyTarget.device, index: 2));
    expect(at(PhysicalKeyboardKey.numpad3, meta: true), (target: NumberKeyTarget.room, index: 2));
    expect(at(PhysicalKeyboardKey.digit3), isNull);
    expect(at(PhysicalKeyboardKey.digit3, alt: true, meta: true), isNull);
    expect(at(PhysicalKeyboardKey.digit3, ctrl: true, alt: true), isNull);
    expect(at(PhysicalKeyboardKey.digit0, alt: true), isNull);
    expect(at(PhysicalKeyboardKey.keyA, alt: true), isNull);
  });
}
