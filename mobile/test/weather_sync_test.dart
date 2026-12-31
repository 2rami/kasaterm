import 'dart:convert';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/relay_account.dart';
import 'package:kasaterm_mobile/weather/model.dart';
import 'package:kasaterm_mobile/weather/store.dart';

/// `weather` 의 칸을 하나하나 검사하는 관문 — 모르는 칸이 있으면 통째로 거부한다.
class _Relay {
  int revision = 1;
  final settings = <String, Object?>{};

  Future<http.Response> answer(http.Request request) async {
    if (request.method == 'PATCH') {
      final patch = (jsonDecode(request.body) as Map)['settings'] as Map<String, dynamic>;
      final weather = patch['weather'];
      if (weather is Map && (weather.containsKey('devices') || weather.containsKey('behind'))) return http.Response('{}', 400);
      for (final MapEntry(:key, :value) in patch.entries) {
        value == null ? settings.remove(key) : settings[key] = value;
      }
      revision++;
    }
    final named = (request.headers['x-kasa-sync-keys'] ?? '').split(',');
    return http.Response(
      jsonEncode({'revision': revision, 'settings': {for (final k in named) if (settings.containsKey(k)) k: settings[k]}, 'machines': {}}),
      200,
      headers: {'content-type': 'application/json; charset=utf-8'},
    );
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  final session = AccountSession(origin: Uri.parse('https://fixture.test'), account: 'fixture', deviceId: 'phone', token: 'a' * 64);

  Future<WeatherStore> phone(_Relay relay) async {
    final store = WeatherStore(apiFactory: (s) => RelayAccountApi(s.origin, session: s, client: MockClient(relay.answer)));
    await store.bind(session);
    return store;
  }

  test('기기마다 고른 날씨가 있어도 작업 표시가 계정으로 오간다', () async {
    final relay = _Relay();
    final a = await phone(relay);
    final mine = WeatherSettings.fromJson({
      'enabled': true,
      'style': 'showers',
      'indicators': {'working': {'weather': null, 'edges': 15}},
      'behind': false,
      'devices': {'id:mini': 'clearNight'},
    });
    await a.set(mine);
    expect(a.syncNote.value, isNull);
    expect((relay.settings['weather']! as Map).containsKey('devices'), isFalse);

    final b = await phone(relay);
    expect(b.settings.value, mine);

    await b.set(WeatherSettings.fromJson({...mine.toJson()}..remove('devices')..remove('behind')));
    expect(relay.settings.containsKey('weather_extra'), isFalse, reason: '비우면 다른 기기에서도 비워진다');
    await a.refresh();
    expect(a.settings.value.devices, isEmpty);
    expect(a.settings.value.behind, isTrue);
  });
}
