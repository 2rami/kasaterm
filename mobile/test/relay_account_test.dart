import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/device_shape.dart';
import 'package:kasaterm_mobile/connection_store.dart';
import 'package:kasaterm_mobile/relay_account.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_socket_io.dart';

AccountSession session({String account = 'fixture'}) => AccountSession(
  origin: Uri.parse('https://gateway.invalid'),
  account: account,
  deviceId: 'phone-fixture',
  token: 'test-device-token',
);

class _NativeHttp extends HttpOverrides {}

void main() {
  test('계정 화면 소켓 악수 주소는 기본 포트 관문에서도 같은 출처다', () {
    final ws = Uri.parse(
      'wss://gateway.invalid/relay/account/m/~mini/term/ws?pane=%253&grid=1',
    );
    // dart:io WebSocket.connect 가 openUrl 에 넘기는 모양 그대로.
    final handshake = Uri(
      scheme: 'https',
      userInfo: ws.userInfo,
      host: ws.host,
      port: ws.port,
      path: ws.path,
      query: ws.query,
      fragment: ws.fragment,
    );
    expect(sameOrigin(ws.replace(scheme: 'https'), handshake), isTrue);
    expect(
      sameOrigin(
        Uri.parse('https://gateway.invalid/'),
        Uri.parse('https://gateway.invalid:8443/'),
      ),
      isFalse,
    );
    expect(
      sameOrigin(
        Uri.parse('https://gateway.invalid/'),
        Uri.parse('http://gateway.invalid/'),
      ),
      isFalse,
    );
  });

  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'gateway excludes credentials, paths, query tokens and cleartext remotes',
    () {
      for (final raw in [
        'http://example.com',
        'https://name:secret@example.com',
        'https://example.com/relay/',
        'https://example.com/?token=secret',
        'https://example.com/#token',
        'file:///tmp',
      ]) {
        expect(parseGateway(raw), isNull, reason: raw);
      }
      expect(
        parseGateway('https://example.com/').toString(),
        'https://example.com',
      );
      expect(parseGateway('http://127.0.0.1:8765'), isNotNull);
    },
  );

  test(
    'login is phone kind and password exists only in the request body',
    () async {
      final api = RelayAccountApi(
        session().origin,
        client: MockClient((request) async {
          expect(request.url.path, '/relay/login');
          expect(request.url.query, isEmpty);
          expect(request.followRedirects, isFalse);
          expect(request.headers['authorization'], isNull);
          expect(jsonDecode(request.body), {
            'account': 'fixture',
            'password': 'test-password',
            'kind': 'phone',
            'label': phoneLabel(),
          });
          return http.Response(
            jsonEncode({
              'account': 'fixture',
              'device_id': 'phone-fixture',
              'token': 'test-device-token',
            }),
            200,
          );
        }),
      );
      final value = await api.login(' fixture ', 'test-password');
      expect(jsonEncode(value.toJson()), isNot(contains('password')));
      expect(value.deviceId, 'phone-fixture');
      api.close();
    },
  );

  for (final status in [401, 404, 429, 503]) {
    test(
      'status $status is safe and actionable without echoing response data',
      () async {
        final api = RelayAccountApi(
          session().origin,
          client: MockClient(
            (_) async =>
                http.Response('test-device-token test-password', status),
          ),
        );
        await expectLater(
          api.login('fixture', 'test-password'),
          throwsA(
            isA<AccountException>()
                .having((e) => e.status, 'status', status)
                .having(
                  (e) => e.message,
                  'redaction',
                  isNot(contains('test-')),
                ),
          ),
        );
        api.close();
      },
    );
  }

  test('기준 기기가 「연결 안 됨」으로 내보낸 계정 기기도 관문에 붙어 있으면 ~id 로 닿는다', () async {
    final s = Server.account(
      session(),
      client: MockClient((req) async {
        final body = switch (req.url.path) {
          '/relay/account/machines' => {
            'ok': true,
            'machines': [
              {'label': '나쵸네코', 'route': '~mini', 'online': true, 'panes': []},
              {
                'label': '내 MacBook Pro',
                'route': '내 MacBook Pro',
                'online': false,
                'panes': [],
              },
              {
                'label': '내 데스크탑',
                'route': '내 데스크탑',
                'online': false,
                'panes': [],
              },
            ],
          },
          '/relay/account-machines' => {
            'ok': true,
            'hub': 'home',
            'machines': [
              {'id': 'home', 'machine': '모묘모의 MacBook Pro', 'aliases': []},
              {
                'id': 'work',
                'machine': '맥북',
                'aliases': ['맥북', '내 MacBook Pro'],
              },
              {'id': 'spare', 'machine': '새 맥', 'aliases': []},
            ],
          },
          _ => null,
        };
        return http.Response.bytes(
          utf8.encode(jsonEncode(body)),
          body == null ? 404 : 200,
        );
      }),
    );
    final list = await s.machines();
    expect(
      [for (final m in list) (m.label, m.route, m.online)],
      [
        ('나쵸네코', '~mini', true),
        ('내 MacBook Pro', '~work', true),
        ('내 데스크탑', '내 데스크탑', false),
        ('새 맥', '~spare', true),
      ],
    );
    s.close();

    // 옛 관문(창구 없음)이면 기준 기기의 명부 그대로.
    expect(
      withAccountMachines(list.take(1).toList(), null).single.route,
      '~mini',
    );
  });

  test('관문의 Ad Hoc 버전은 기기 토큰으로만 묻고 설치 주소는 itms-services 만 받는다', () async {
    final seen = <Uri>[];
    final s = Server.account(
      session(),
      client: MockClient((req) async {
        seen.add(req.url);
        expect(req.headers['authorization'], 'Bearer test-device-token');
        return http.Response(
          jsonEncode({
            'ok': true,
            'release': {
              'version': '1.0.0',
              'build': '2610011039',
              'install':
                  'itms-services://?action=download-manifest&url=https%3A%2F%2Fgateway.invalid%2Fm',
            },
          }),
          200,
        );
      }),
    );
    final r = await s.latestRelease();
    expect(
      seen.single.toString(),
      'https://gateway.invalid/relay/install/latest',
    );
    expect(r?.build, '2610011039');
    // 시험 버전은 KASA_BUILD 가 없다 — 개발 설치처럼 새 버전을 알리지 않는다.
    expect(r?.newer, isFalse);
    s.close();

    final odd = Server.account(
      session(),
      client: MockClient(
        (_) async => http.Response(
          '{"ok":true,"release":{"version":"1","build":"2","install":"https://other.invalid/x"}}',
          200,
        ),
      ),
    );
    expect(await odd.latestRelease(), isNull);
    odd.close();
    final denied = Server.account(
      session(),
      client: MockClient((_) async => http.Response('{}', 403)),
    );
    expect(await denied.latestRelease(), isNull);
    denied.close();
    expect(
      await Server(Uri.parse('https://gateway.invalid/u/x/')).latestRelease(),
      isNull,
    );
  });

  test('새 버전 지켜보기는 가진 빌드를 들고 관문에 붙들어 달라고 하고, 붙들어 주는 관문인지 읽는다', () async {
    final seen = <Uri>[];
    final s = Server.account(
      session(),
      client: MockClient((req) async {
        seen.add(req.url);
        return http.Response('{"ok":true,"release":null,"waits":true}', 200);
      }),
    );
    final w = await s.watchRelease(
      have: '2610011039',
      hold: const Duration(seconds: 40),
    );
    expect(
      seen.single.toString(),
      'https://gateway.invalid/relay/install/latest?have=2610011039&wait=40',
    );
    expect((w?.release, w?.waits), (null, true));
    s.close();

    final old = Server.account(
      session(),
      client: MockClient(
        (_) async => http.Response('{"ok":true,"release":null}', 200),
      ),
    );
    expect((await old.watchRelease(have: ''))?.waits, isFalse);
    old.close();
  });

  test(
    'Bearer is origin-bound, redirects disabled, WS token is never a URL',
    () async {
      var requests = 0;
      final value = session();
      final s = Server.account(
        value,
        client: MockClient((request) async {
          requests++;
          expect(request.headers['authorization'], 'Bearer ${value.token}');
          expect(request.followRedirects, isFalse);
          expect(request.url.toString(), isNot(contains(value.token)));
          return http.Response('{"name":"desktop","owner":true}', 200);
        }),
      );
      await s.me();
      expect(s.wsProtocols, [
        'kasa-relay-account',
        'kasa-auth.test-device-token',
      ]);
      expect(
        s.wsUri('term/ws', query: {'pane': '%7'}).toString(),
        isNot(contains(value.token)),
      );
      await expectLater(
        s.imageBytes(Uri.parse('https://other.invalid/image')),
        throwsA(isA<ServerException>()),
      );
      expect(() => s.uri('../outside'), throwsA(isA<ServerException>()));
      expect(requests, 1);
      s.close();
      await expectLater(s.me(), throwsA(isA<ServerException>()));
      expect(requests, 1);
    },
  );

  test('HTTP redirect is not accepted as a valid session', () async {
    final api = RelayAccountApi(
      session().origin,
      session: session(),
      client: MockClient((request) async {
        expect(request.followRedirects, isFalse);
        return http.Response(
          '',
          302,
          headers: {'location': 'https://other.invalid'},
        );
      }),
    );
    await expectLater(api.verify(session()), throwsA(isA<AccountException>()));
    api.close();
  });

  test(
    'late HTTP completion from a closed account cannot populate data',
    () async {
      final response = Completer<http.Response>();
      final s = Server.account(
        session(),
        client: MockClient((_) => response.future),
      );
      final pending = s.me();
      final check = expectLater(pending, throwsA(isA<ServerException>()));
      s.close();
      response.complete(http.Response('{"name":"old","owner":true}', 200));
      await check;
    },
  );

  test(
    'whoami validates account and device_id instead of accepting any 200',
    () async {
      final api = RelayAccountApi(
        session().origin,
        session: session(),
        client: MockClient(
          (_) async => http.Response(
            '{"ok":true,"account":"another","device_id":"phone-fixture","kind":"phone"}',
            200,
          ),
        ),
      );
      await expectLater(
        api.verify(session()),
        throwsA(isA<AccountException>().having((e) => e.status, 'status', 401)),
      );
      api.close();
    },
  );

  test(
    'one secure record persists credentials, logout suppresses legacy restore',
    () async {
      FlutterSecureStorage.setMockInitialValues({
        'root': 'https://old.invalid/u/old/',
      });
      const store = ConnectionStore();
      await store.save(SavedConnection(account: session()));
      final all = await const FlutterSecureStorage().readAll();
      expect(all.keys, [ConnectionStore.key]);
      expect(all.values.single, isNot(contains('password')));
      expect((await store.load())!.account!.account, 'fixture');
      await store.save(const SavedConnection());
      final loggedOut = await store.load();
      expect(loggedOut, isNotNull);
      expect(loggedOut!.account, isNull);
      expect(loggedOut.legacyRoot, isNull);
    },
  );

  test(
    'native WS uses subprotocol auth without redirect credential leakage',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final origin = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final destination = await HttpServer.bind(
        InternetAddress.loopbackIPv4,
        0,
      );
      var leaked = false;
      destination.listen((request) {
        leaked = true;
        request.response.close();
      });
      origin.listen((request) {
        expect(request.uri.queryParameters, {'pane': '%7'});
        expect(
          request.headers.value('sec-websocket-protocol'),
          contains('kasa-auth.test-device-token'),
        );
        request.response.statusCode = 302;
        request.response.headers.set(
          'location',
          'http://127.0.0.1:${destination.port}/',
        );
        request.response.close();
      });
      final channel = connectTermSocket(
        Uri.parse('ws://127.0.0.1:${origin.port}/term/ws?pane=%257'),
        protocols: session().protocols,
      );
      final done = channel.stream.drain<void>().catchError((Object _) {});
      await expectLater(channel.ready, throwsA(anything));
      await done;
      expect(leaked, isFalse);
      await origin.close(force: true);
      await destination.close(force: true);
    }, _NativeHttp()),
  );

  test(
    'native WS successful upgrade remains open after handshake client closes',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final origin = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      origin.listen((request) async {
        final socket = await WebSocketTransformer.upgrade(
          request,
          protocolSelector: (protocols) =>
              protocols.contains('kasa-relay-account')
              ? 'kasa-relay-account'
              : null,
        );
        socket.listen((data) => socket.add(data));
      });
      final channel = connectTermSocket(
        Uri.parse('ws://127.0.0.1:${origin.port}/term/ws'),
        protocols: session().protocols,
      );
      await channel.ready;
      final first = channel.stream.first;
      channel.sink.add('fixture');
      expect(await first, 'fixture');
      await channel.sink.close();
      await origin.close(force: true);
    }, _NativeHttp()),
  );

  group('끊기 신호는 다시 보내는 길에도 따라간다', () {
    final origin = Uri.parse('https://example.test');
    final gateway = Uri.parse(
      'https://example.test/m/~a/term/inline-media/file?id=1111111111111111',
    );

    test('직통이 실패해 관문으로 넘어간 요청도 취소하면 끊긴다', () async {
      final inner = _Flaky(failFirst: 1);
      final direct = Uri.parse(
        'http://10.0.0.5:4040/term/inline-media/file?id=1111111111111111',
      );
      final client = OriginClient(
        origin,
        client: inner,
        direct: (u) => u.host == '10.0.0.5',
        fallback: (_) => gateway,
      );
      final stop = Completer<void>();
      final sent = client.send(
        http.AbortableRequest('GET', direct, abortTrigger: stop.future),
      );
      await pumpEventQueue();
      expect(inner.sent, [direct, gateway]);
      stop.complete();
      await expectLater(
        sent.timeout(const Duration(seconds: 2)),
        throwsA(isA<http.RequestAbortedException>()),
      );
      expect(inner.aborted, 1);
    });

    test('관문 재시도 중에 취소하면 끊긴다', () async {
      final inner = _Flaky(failFirst: 1);
      final client = OriginClient(origin, client: inner);
      final stop = Completer<void>();
      final sent = client.send(
        http.AbortableRequest('GET', gateway, abortTrigger: stop.future),
      );
      await pumpEventQueue();
      expect(inner.sent, [gateway, gateway]);
      stop.complete();
      await expectLater(
        sent.timeout(const Duration(seconds: 2)),
        throwsA(isA<http.RequestAbortedException>()),
      );
      expect(inner.aborted, 1);
    });
  });
}

/// 처음 [failFirst] 번은 망 오류, 그 뒤로는 끊기 신호가 올 때까지 답하지 않는 연결. 신호를 잃은 요청은 영영 매달린다.
class _Flaky extends http.BaseClient {
  _Flaky({required this.failFirst});
  final int failFirst;
  final sent = <Uri>[];
  int aborted = 0;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    sent.add(request.url);
    if (sent.length <= failFirst) {
      throw http.ClientException('network down', request.url);
    }
    if (request case http.Abortable(:final abortTrigger?)) {
      await abortTrigger;
      aborted++;
      throw http.RequestAbortedException(request.url);
    }
    await Completer<void>().future;
    throw StateError('unreachable');
  }
}
