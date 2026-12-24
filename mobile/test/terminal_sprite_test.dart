import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/claude_style.dart';
import 'package:kasaterm_mobile/grid.dart';
import 'package:kasaterm_mobile/grid_canvas.dart';
import 'package:kasaterm_mobile/server.dart';

final _walk = File('test/fixtures/walk_kasa_suzu.png').readAsBytesSync();
final _idle = File('../app/kasaterm/assets/students/gif/kasa_suzu.gif').readAsBytesSync();

Grid _grid(List<String> lines) => Grid()
  ..apply({
    'cols': 30,
    'rows': lines.length,
    'dirty': [
      for (final (r, l) in lines.indexed)
        [
          r,
          [
            if (l.isNotEmpty) [l, null, null, 0],
          ],
        ],
    ],
    'cursor': [0, 0],
    'cursorVisible': false,
  });

const _rule = '──────────────────────────────';
final _busy = _grid(['', '✻ Cerebrating… (3s)', '', _rule, '❯ ', _rule, 'Opus ￼￼ main']);
final _rest = _grid(['⏺ 끝났어', '', '', '', _rule, '❯ ', _rule, 'Opus ￼￼ main']);

void main() {
  late List<String> asked;
  late GlobalKey shot;

  /// 받은 그림은 주소마다 1분 쥔다 — 시험끼리 섞이지 않게 기기를 저마다 다르게 둔다.
  Future<void> open(WidgetTester tester, Grid grid, {required String machine, bool gone = false}) async {
    asked = [];
    shot = GlobalKey();
    final server = Server(
      Uri.parse('http://127.0.0.1:1/'),
      client: MockClient((r) async {
        asked.add(r.url.path);
        if (gone) return http.Response('', 404);
        if (r.url.path.endsWith('term/walk/kasa_suzu.png')) {
          return http.Response.bytes(_walk, 200, headers: {'x-kasa-walk-frames': '6', 'x-kasa-walk-ms': '140'});
        }
        if (r.url.path.endsWith('character-sprite')) return http.Response.bytes(_idle, 200);
        return http.Response('', 404);
      }),
    );
    await tester.pumpWidget(MaterialApp(
      theme: ThemeData.dark(),
      home: Center(
        child: SizedBox(
          width: 402,
          height: 260,
          child: RepaintBoundary(
            key: shot,
            child: Builder(
              builder: (context) => WrappedCanvas(
                grid: grid,
                version: 1,
                palette: TerminalPalette.of(context),
                artServer: server,
                artMachine: machine,
                student: const StudentStyle(
                  slug: 'kasa_suzu',
                  name: '스즈',
                  accent: Color(0xffe0715c),
                  bg: Color(0xff101418),
                ),
              ),
            ),
          ),
        ),
      ),
    ));
    // 그림 풀기는 진짜 시간이 있어야 끝난다.
    for (var i = 0; i < 20; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 10));
    }
  }

  /// 그림에만 있는 살구빛(살갗·머리) 점의 수. 글자는 학생색·회색뿐이라 섞이지 않는다.
  Future<int> skin(WidgetTester tester) async => (await tester.runAsync(() async {
    final image = await (shot.currentContext!.findRenderObject()! as RenderRepaintBoundary).toImage(pixelRatio: 3);
    final px = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
    var n = 0;
    for (var i = 0; i < px.lengthInBytes; i += 4) {
      final (r, g, b) = (px.getUint8(i), px.getUint8(i + 1), px.getUint8(i + 2));
      if (r > 235 && g > 200 && g < 235 && b > 180 && b < 222) n++;
    }
    return n;
  }))!;

  testWidgets('번들에 없는 캐릭터도 일하는 동안 스피너 자리에서 걷는다', (tester) async {
    await open(tester, _busy, machine: 'walks');
    expect(asked, contains('/m/walks/term/walk/kasa_suzu.png'));
    expect(await skin(tester), greaterThan(100));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('쉴 때는 입력상자 위에 선다', (tester) async {
    await open(tester, _rest, machine: 'rests');
    expect(asked, contains('/m/rests/character-sprite'));
    expect(await skin(tester), greaterThan(100));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('그림을 못 받으면 스피너 글자가 그대로 남는다', (tester) async {
    await open(tester, _busy, machine: 'gone', gone: true);
    expect(await skin(tester), 0);
    await tester.pumpWidget(const SizedBox());
  });
}
