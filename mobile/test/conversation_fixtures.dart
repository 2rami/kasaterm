import 'dart:convert';

import 'package:kasaterm_mobile/last_screen_disk_stub.dart' show LastScreenDisk;
import 'package:kasaterm_mobile/relay_account.dart';

String message(String type, String text) =>
    '${jsonEncode({
      'type': type,
      'sessionId': 'fixture-session',
      'message': {'role': type, 'content': text},
    })}\n';

AccountSession fixtureAccount([String name = 'alice']) => AccountSession(
  origin: Uri.parse('https://account.invalid'),
  account: name,
  deviceId: 'phone-fixture',
  token: 'fixture-device-token',
);

/// 파일 대신 문자열 — 같은 것을 새 [LastScreens] 에 넘기면 앱을 다시 켠 것과 같다.
class MemoryLastScreenDisk implements LastScreenDisk {
  final files = <(String, String), String>{};
  @override
  Future<String?> read(String scope, String key) async => files[(scope, key)];
  @override
  Future<void> write(String scope, String key, String text) async {
    files.remove((scope, key));
    files[(scope, key)] = text;
  }

  @override
  Future<List<String>> heads(String scope) async => [
    for (final MapEntry(:key, :value) in files.entries.toList().reversed)
      if (key.$1 == scope) value.split('\n').first,
  ];
}
