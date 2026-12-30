import 'dart:convert';
import 'dart:io';

/// 루프백 가짜 계정 관문과 그 뒤 데스크톱 하나 — 허브 목록·방 배치·대화 첫 화면을 준다. 내리면 폰에선 망이 끊긴 것과 같다.
class OfflineHubFixture {
  OfflineHubFixture._(this.http) {
    http.listen(_reply);
  }
  final HttpServer http;
  static const token = 'fixture-phone-token';
  static const machine = '검증 맥북';
  static const room = '오프라인 교실';
  static const session = '끊겨도 보이는 학생';

  /// 배치도 칸에 보이는 글 — 창 이름에서 도는 표시를 뗀 것(`Pane.mapTitle`).
  static const work = '오프라인 허브 확인';
  static const answer = '기기가 끊겨도 이 답변은 폰에서 읽어요.';
  static const desktop = 'fixture-desktop';

  static String _line(String role, String text) =>
      '${jsonEncode({
        'type': role,
        'message': {'role': role, 'content': text},
      })}\n';
  static final raw = _line('user', '끊겨도 허브가 보이나요?') + _line('assistant', answer);

  static final panes = [
    {
      'id': '%1',
      'name': '츠유',
      'title': '◐ $work',
      'status': 'working',
      'window': 0,
      'cwd': '/workspace/offline',
      'slug': 'kasa_tsuyu',
      'harness': 'claude',
      'session': session,
      'surface_key': 'hub-fixture-key',
      'busy_secs': 400,
    },
    {
      'id': '%2',
      'name': '아메',
      'title': '쉬는 칸',
      'status': 'idle',
      'window': 0,
      'cwd': '/workspace/offline',
      'slug': 'kasa_ame',
      'harness': 'claude',
      'session': '쉬는 학생',
      'surface_key': 'hub-fixture-idle',
    },
  ];

  static Future<OfflineHubFixture> start({int port = 0}) async =>
      OfflineHubFixture._(await HttpServer.bind(InternetAddress.loopbackIPv4, port));

  Future<void> _reply(HttpRequest request) async {
    Object reply = {'error': 'fixture_route_missing'};
    var status = 404;
    final path = request.uri.path.replaceFirst('/relay/account/m/~$desktop/', '/relay/account/');
    if (request.headers.value(HttpHeaders.authorizationHeader) != 'Bearer $token') {
      status = 401;
    } else {
      status = 200;
      switch (path) {
        case '/relay/whoami':
          reply = {'ok': true, 'account': 'hub-fixture', 'device_id': 'fixture-phone', 'kind': 'phone'};
        case '/relay/devices':
          reply = {
            'devices': [
              {'device_id': desktop, 'label': machine, 'kind': 'desktop', 'online': true},
            ],
          };
        case '/relay/account-sync':
          reply = {'revision': 0, 'settings': {}};
        case '/relay/account/mobile/me':
          reply = {'name': 'fixture', 'owner': true, 'machine': machine};
        case '/relay/account/version':
          reply = {'machine_id': desktop};
        case '/relay/account/term/panes':
          reply = panes;
        case '/relay/account/sessions':
          reply = {'labels': [room]};
        case '/relay/account/windows':
          reply = {
            'windows': [
              {
                'idx': 0,
                'active': true,
                'aspect': 1.6,
                'name': room,
                'cwd': '~/offline',
                'panes': [
                  {'surface_id': '%1', 'x': 0, 'y': 0, 'w': 60, 'h': 100},
                  {'surface_id': '%2', 'x': 60, 'y': 0, 'w': 40, 'h': 100},
                ],
              },
            ],
          };
        case '/relay/account/machines':
          reply = {'machines': []};
        case '/relay/account/term/notes':
          reply = [];
        case '/relay/account/transcript-raw':
          reply = {'ok': true, 'raw': raw, 'offset': 1000, 'reset': true, 'source': 'hub-fixture.jsonl'};
        default:
          status = 404;
      }
    }
    await request.drain<void>();
    request.response.statusCode = status;
    request.response.headers.contentType = ContentType.json;
    request.response.write(jsonEncode(reply));
    await request.response.close();
  }

  Future<void> close() => http.close(force: true);
}
