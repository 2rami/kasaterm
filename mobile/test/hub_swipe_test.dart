import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/screens/hub_devices.dart';
import 'package:kasaterm_mobile/screens/hub_swipe.dart';

HubDevice _device(String key, String name) =>
    (key: key, name: name, icon: Icons.laptop, color: Colors.pink, online: true, rooms: 1, call: null);

final _devices = [_device('', '회사맥북'), _device('~mini', '맥미니'), _device('~home', '집맥북')];

void main() {
  late String shown;
  late List<String> went;

  Future<void> show(WidgetTester tester, {String at = '', List<HubDevice>? devices}) async {
    shown = at;
    went = [];
    await tester.pumpWidget(
      MaterialApp(
        home: Center(
          child: SizedBox(
            width: 390,
            height: 600,
            child: StatefulBuilder(
              builder: (context, setState) => HubDeviceSwipe(
                devices: devices ?? _devices,
                shown: shown,
                onGo: (key) => setState(() {
                  went.add(key);
                  shown = key;
                }),
                child: ListView(children: [
                  const SizedBox(height: 60, child: Text('기기 줄')),
                  for (var i = 0; i < 40; i++) HubSwipeMoves(child: SizedBox(height: 60, child: Text('$shown 줄 $i'))),
                ]),
              ),
            ),
          ),
        ),
      ),
    );
  }

  testWidgets('왼쪽으로 밀면 다음, 오른쪽으로 밀면 앞 기기다', (tester) async {
    await show(tester);
    await tester.drag(find.byType(ListView), const Offset(-200, 0));
    await tester.pumpAndSettle();
    expect(went, ['~mini']);
    expect(find.text('~mini 줄 0'), findsOneWidget);
    await tester.drag(find.byType(ListView), const Offset(200, 0));
    await tester.pumpAndSettle();
    expect(went, ['~mini', '']);
  });

  testWidgets('조금만 밀거나 끝에서 밀면 그대로다', (tester) async {
    await show(tester);
    await tester.drag(find.byType(ListView), const Offset(-60, 0));
    await tester.pumpAndSettle();
    await tester.drag(find.byType(ListView), const Offset(300, 0));
    await tester.pumpAndSettle();
    expect(went, isEmpty);
    expect(tester.getTopLeft(find.text(' 줄 0')).dx, (800 - 390) / 2, reason: '제자리로 돌아온다');
  });

  testWidgets('짧아도 휙 밀면 넘어가고, 위아래로 굴리는 것은 넘기지 않는다', (tester) async {
    await show(tester, at: '~mini');
    await tester.fling(find.byType(ListView), const Offset(-70, 0), 1400);
    await tester.pumpAndSettle();
    expect(went, ['~home']);
    await tester.drag(find.byType(ListView), const Offset(20, -300));
    await tester.pumpAndSettle();
    expect(went, ['~home']);
    expect(find.text('~home 줄 0'), findsNothing, reason: '목록은 그대로 굴러간다');
  });

  testWidgets('미는 동안 갈 기기의 이름이 서고, 기기가 하나면 밀리지 않는다', (tester) async {
    await show(tester);
    final hand = await tester.startGesture(tester.getCenter(find.byType(ListView)));
    await hand.moveBy(const Offset(-40, 0));
    await hand.moveBy(const Offset(-100, 0));
    await tester.pump();
    expect(find.text('맥미니'), findsOneWidget);
    final left = tester.getTopLeft(find.byType(ListView)).dx;
    expect(tester.getTopLeft(find.text(' 줄 0')).dx, lessThan(left - 60), reason: '방은 손가락을 따라온다');
    expect(tester.getTopLeft(find.text('기기 줄')).dx, left, reason: '기기 줄은 제자리에 선다');
    await hand.up();
    await tester.pumpAndSettle();
    expect(find.text('맥미니'), findsNothing);
    await show(tester, devices: [_devices.first]);
    await tester.drag(find.byType(ListView), const Offset(-300, 0));
    await tester.pumpAndSettle();
    expect(went, isEmpty);
    await tester.pumpWidget(const SizedBox());
    expect(tester.takeException(), isNull, reason: '한 번도 안 민 채 걷혀도 조용하다');
  });
}
