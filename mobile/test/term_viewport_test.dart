import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/relay_account.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';

class _NativeHttp extends HttpOverrides {}

/// 원본 칸 흉내 — 악수 `size` 를 보내고, 폰이 보낸 제어(JSON)를 쌓는다.
class _Host {
  _Host(this.http);
  final HttpServer http;
  final control = <Map<String, Object?>>[];
  final asks = <String>[];
  final keys = <String>[];

  /// 제어와 키가 온 순서 그대로 — 쥐는 요청이 그 키보다 먼저 가는지 본다.
  final log = <String>[];
  WebSocket? socket;

  static Future<_Host> start({required bool latest}) async {
    final host = _Host(await HttpServer.bind(InternetAddress.loopbackIPv4, 0));
    host.http.listen((request) async {
      if (!WebSocketTransformer.isUpgradeRequest(request)) {
        request.response.statusCode = 404;
        await request.response.close();
        return;
      }
      final socket = await WebSocketTransformer.upgrade(
        request,
        protocolSelector: (p) =>
            p.contains('kasa-relay-account') ? 'kasa-relay-account' : null,
      );
      host.socket = socket;
      socket.add(
        jsonEncode({
          't': 'size',
          'cols': 24,
          'rows': 15,
          'mirror': true,
          'id': '%3',
          if (latest)
            'capabilities': {'mirror_viewport': 1, 'viewport_latest': 1},
        }),
      );
      socket.listen((m) {
        if (m is List<int>) {
          host.keys.add(utf8.decode(m));
          host.log.add('key');
        }
        if (m is String) {
          final v = (jsonDecode(m) as Map).cast<String, Object?>();
          host.asks.add(v['t'] as String);
          if (v['t'] == 'viewport') {
            host.control.add(v);
            host.log.add('viewport ${v['op']}');
          }
        }
      });
    });
    return host;
  }

  void send(Map<String, Object?> m) => socket!.add(jsonEncode(m));
}

Future<void> _until(bool Function() done) async {
  for (var i = 0; i < 80 && !done(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 25));
  }
}

Future<void> _quiet() => Future<void>.delayed(const Duration(milliseconds: 400));

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  final pane = Pane(
    id: '%3',
    name: '하스',
    title: '',
    status: 'active',
    window: 0,
    cwd: '/',
  );

  Server serverFor(_Host host) => Server.account(
    AccountSession(
      origin: Uri.parse('http://127.0.0.1:${host.http.port}'),
      account: 'fixture',
      deviceId: 'phone-fixture',
      token: 'test-device-token',
    ),
  );

  test(
    '터미널 보기가 떠 있으면 폰 크기를 쥐고, 데스크톱이 되찾으면 폰에서 다시 쓸 때까지 내준다',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final host = await _Host.start(latest: true);
      final s = TermSession(serverFor(host), pane)
        ..holdViewport = true
        ..setViewport(42, 30)
        ..connect();
      await _until(() => host.control.isNotEmpty);
      expect(host.control, [
        {'t': 'viewport', 'op': 'acquire', 'cols': 42, 'rows': 30},
      ], reason: '데스크톱 폭으로 그린 TUI 를 접지 않게 열자마자 폰 폭으로 그리게 한다');

      // 자판이 오르내리는 동안의 중간 크기는 모아서 마지막 하나만.
      s
        ..setViewport(42, 24)
        ..setViewport(42, 18);
      await _until(() => host.control.length > 1);
      await _quiet();
      expect(host.control.skip(1), [
        {'t': 'viewport', 'op': 'resize', 'cols': 42, 'rows': 18},
      ]);

      s.sendText('a');
      await _until(() => host.keys.isNotEmpty);
      await _quiet();
      expect(host.control, hasLength(2), reason: '보는 동안은 시간이 지나도 쥔 채로');

      // 데스크톱에서 그 칸을 만지면 원본이 되찾는다 — 폰이 떠 있다는 것만으로는 도로 빼앗지 않는다.
      host.send({'t': 'viewport', 'granted': false, 'lost': true});
      await _quiet();
      s.setViewport(42, 30);
      await _quiet();
      expect(host.control, hasLength(2));

      host.log.clear();
      s.sendText('b');
      await _until(() => host.control.length > 2);
      expect(host.control.last, {'t': 'viewport', 'op': 'acquire', 'cols': 42, 'rows': 30});
      expect(host.log, ['viewport acquire', 'key'], reason: '친 글은 폰 크기 격자에 들어간다');

      // 자판이 움직이는 중에 친 첫 키는 크기가 멈춘 뒤에 쥔다 — 중간 크기(42×1)를 원본에 주지 않는다.
      host.send({'t': 'viewport', 'granted': false, 'lost': true});
      await _quiet();
      s
        ..setViewport(42, 1)
        ..sendText('d')
        ..setViewport(42, 33);
      await _until(() => host.control.length > 3);
      await _quiet();
      expect(host.control.skip(3), [
        {'t': 'viewport', 'op': 'acquire', 'cols': 42, 'rows': 33},
      ]);

      host.send({'t': 'viewport', 'granted': false, 'lost': true});
      await _quiet();
      await s.replyAfterAttachment('답장');
      await _until(() => host.control.length > 4);
      expect(host.control.last, {'t': 'viewport', 'op': 'acquire', 'cols': 42, 'rows': 33});

      // 대화 보기·명령 묶음으로 가면 놓고, 거기서 쳐도 쥐지 않는다. 터미널로 돌아오면 다시 쥔다.
      s.holdViewport = false;
      await _until(() => host.control.length > 5);
      expect(host.control.last, {'t': 'viewport', 'op': 'release'});
      s.sendText('c');
      await _quiet();
      expect(host.control, hasLength(6));
      s.holdViewport = true;
      await _until(() => host.control.length > 6);
      expect(host.control.last, {'t': 'viewport', 'op': 'acquire', 'cols': 42, 'rows': 33});

      // 내준 뒤 대화 보기에 갔다가 터미널로 돌아오면 다시 보기 시작한 것이다.
      host.send({'t': 'viewport', 'granted': false, 'lost': true});
      await _quiet();
      s.holdViewport = false;
      await _quiet();
      expect(host.control, hasLength(7), reason: '이미 내준 크기는 다시 놓지 않는다');
      s.holdViewport = true;
      await _until(() => host.control.length > 7);
      expect(host.control.last['op'], 'acquire');

      s.dispose();
      await host.http.close(force: true);
    }, _NativeHttp()),
  );

  test(
    '저절로 다시 붙은 것은 내준 크기를 도로 빼앗지 않고, 앱으로 돌아오거나 누르면 되찾는다',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final host = await _Host.start(latest: true);
      final s = TermSession(serverFor(host), pane)
        ..holdViewport = true
        ..setViewport(42, 30)
        ..connect();
      await _until(() => host.control.isNotEmpty);

      // 쥐고 있던 채 끊기면 새 연결에서 다시 쥔다 — 서버가 옛 연결의 임대를 놓았다.
      final first = host.socket;
      await first!.close();
      await _until(() => host.socket != first && host.control.length > 1);
      expect(host.control.last['op'], 'acquire');

      // 데스크톱이 가져간 뒤 망이 바뀌어 저절로 다시 붙은 것은 사람 손이 아니다.
      host.send({'t': 'viewport', 'granted': false, 'lost': true});
      await _quiet();
      final second = host.socket;
      await second!.close();
      await _until(() => host.socket != second && s.state == TermState.connected);
      await _quiet();
      expect(host.control, hasLength(2), reason: '다시 붙었다고 데스크톱에서 쓰는 칸을 도로 빼앗지 않는다');

      s.pause();
      final third = host.socket;
      s.resume();
      await _until(() => host.socket != third && host.control.length > 2);
      expect(host.control.last['op'], 'acquire', reason: '앱으로 돌아와 보는 것도 폰을 쓰는 것이다');

      host.send({'t': 'viewport', 'granted': false, 'lost': true});
      await _quiet();
      s.touch();
      await _until(() => host.control.length > 3);
      expect(host.control.last, {'t': 'viewport', 'op': 'acquire', 'cols': 42, 'rows': 30}, reason: '누른 것도 폰을 쓰는 것이다');

      s.dispose();
      await host.http.close(force: true);
    }, _NativeHttp()),
  );

  test(
    '크기 계약을 모르는 옛 호스트엔 크기를 보내지 않는다',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final host = await _Host.start(latest: false);
      final s = TermSession(serverFor(host), pane)
        ..holdViewport = true
        ..setViewport(42, 30)
        ..connect();
      await _until(() => s.state == TermState.connected);
      s.sendText('a');
      await _until(() => host.keys.isNotEmpty);
      await _quiet();
      expect(host.control, isEmpty);
      s.dispose();
      await host.http.close(force: true);
    }, _NativeHttp()),
  );

  test(
    '앱이 굴리는 화면에 휠을 SGR 로 넘기고, 데스크톱에 내줬던 크기를 되찾는다',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final host = await _Host.start(latest: true);
      final s = TermSession(serverFor(host), pane)
        ..holdViewport = true
        ..setViewport(42, 30)
        ..connect();
      await _until(() => s.state == TermState.connected);
      host.send({
        't': 'grid',
        'cols': 24,
        'rows': 15,
        'dirty': [],
        'alt': true,
        'mouse': true,
        'mouseSgr': true,
      });
      await _until(() => s.scrollsApp && host.control.isNotEmpty);
      host.send({'t': 'viewport', 'granted': false, 'lost': true});
      await _quiet();
      s
        ..wheel(3)
        ..wheel(-1);
      await _until(() => host.keys.length >= 2);
      expect(host.keys, [
        '\x1b[<64;13;8M' * 3,
        '\x1b[<65;13;8M',
      ]);
      expect(host.control.map((c) => c['op']), ['acquire', 'acquire'], reason: '폰에서 굴린 것도 폰을 쓰는 것이다');

      host.send({'t': 'grid', 'alt': false, 'dirty': []});
      await _until(() => !s.scrollsApp);
      s.wheel(2);
      await _quiet();
      expect(host.keys, hasLength(2), reason: '스크롤백이 있는 화면은 폰이 굴린다');

      s.dispose();
      await host.http.close(force: true);
    }, _NativeHttp()),
  );

  test(
    '전체 화면(대체 화면) 동안 지난 줄을 비우고, 나오면 원본의 지난 줄을 다시 받는다',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final host = await _Host.start(latest: false);
      final s = TermSession(serverFor(host), pane)..connect();
      List<List<Object?>> rows(String prefix, int n) => [
        for (var i = 0; i < n; i++)
          [
            ['$prefix $i', null, null, 0],
          ],
      ];
      String last() => s.history.last.map((r) => r.text).join();
      await _until(() => host.asks.contains('history'));
      host.send({'t': 'history', 'rows': rows('셸 줄', 5)});
      host.send({'t': 'grid', 'cols': 24, 'rows': 15, 'dirty': [], 'alt': false});
      await _until(() => s.history.length == 5);

      host.send({'t': 'grid', 'dirty': [], 'alt': true});
      await _until(() => s.grid.alt);
      expect(s.history, isEmpty, reason: '전체 화면 위에 셸 지난 줄이 비치면 안 된다');
      // 원본이 전체 화면을 줄이면 밀려 올라간 윗줄이 지난 줄로 온다 — 옛 머리말이 겹쳐 보였다.
      host
        ..send({'t': 'scrolled', 'rows': rows('Claude Code 머리말', 3)})
        ..send({'t': 'history', 'rows': rows('Claude Code 머리말', 3)});
      await _quiet();
      expect(s.history, isEmpty);

      final before = host.asks.where((t) => t == 'history').length;
      host.send({'t': 'grid', 'dirty': [], 'alt': false});
      await _until(
        () => host.asks.where((t) => t == 'history').length > before,
      );
      host.send({'t': 'history', 'rows': rows('셸 줄', 6)});
      await _until(() => s.history.length == 6);
      expect(last(), '셸 줄 5');

      s.dispose();
      await host.http.close(force: true);
    }, _NativeHttp()),
  );
}
