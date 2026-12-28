import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/account_prefs.dart';
import 'package:kasaterm_mobile/hub_menu.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/key_bar_prefs.dart';
import 'package:kasaterm_mobile/relay_account.dart';
import 'package:kasaterm_mobile/screens/settings_account.dart';
import 'package:kasaterm_mobile/theme_prefs.dart';
import 'package:kasaterm_mobile/weather/store.dart';

import 'relay_account_test.dart' show session;

/// 관문의 계정 설정 한 벌 — 고침 번호가 어긋나면 409, 옛 관문이면 400.
class Relay {
  int revision = 1;
  Map<String, Object?> settings = {};
  bool legacy = false;
  int patches = 0;

  RelayAccountApi api(AccountSession account) => RelayAccountApi(account.origin, session: account, client: MockClient(_answer));

  Map<String, Object?> get _state => {'revision': revision, 'settings': settings, 'machines': {}};

  Future<http.Response> _answer(http.Request request) async {
    if (request.method == 'GET') return http.Response(jsonEncode(_state), 200);
    patches++;
    if (legacy) return http.Response('{}', 400);
    final body = jsonDecode(request.body) as Map;
    if (body['expected_revision'] != revision) return http.Response(jsonEncode({'current': _state}), 409);
    settings = {...settings, ...(body['settings'] as Map).cast<String, Object?>()};
    revision++;
    return http.Response(jsonEncode(_state), 200);
  }
}

/// 기기 하나의 값.
class Box {
  Object? value;
  int taken = 0;
  SharedPref get pref => SharedPref('phone_rooms', read: () async => value, take: (v) async {
    value = v;
    taken++;
  });
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  AccountPrefs device(Relay relay, Box box) {
    final prefs = AccountPrefs(apiFactory: relay.api, prefs: [box.pref]);
    addTearDown(prefs.unbind);
    return prefs;
  }

  test('한 기기에서 고른 값이 다른 기기로 가고, 손대지 않은 기기는 기본값을 올리지 않는다', () async {
    final relay = Relay();
    final (a, b) = (Box(), Box());
    final (one, two) = (device(relay, a), device(relay, b));
    await two.bind(session());
    expect(relay.patches, 0);
    await one.bind(session());
    a.value = {'fold': true};
    one.changed('phone_rooms');
    await one.refresh();
    expect(relay.settings['phone_rooms'], {'fold': true});
    await two.refresh();
    expect(b.value, {'fold': true});
    await two.refresh();
    expect(b.taken, 1, reason: '같은 값을 다시 입지 않는다');
  });

  test('다른 기기가 먼저 바꿨으면 최신 값 위에 다시 올린다', () async {
    final relay = Relay()..settings = {'phone_rooms': {'fold': false}};
    final a = Box();
    final one = device(relay, a);
    await one.bind(session());
    a.value = {'fold': true};
    relay.settings = {...relay.settings, 'theme': 'ink'};
    final before = relay.revision;
    relay.revision = before + 5;
    one.changed('phone_rooms');
    await one.refresh();
    expect(relay.settings, {'phone_rooms': {'fold': true}, 'theme': 'ink'});
  });

  test('옛 관문이 거부한 값은 남겨 두었다가 관문이 새로워지면 올린다', () async {
    final relay = Relay()..legacy = true;
    final a = Box();
    final one = device(relay, a);
    await one.bind(session());
    a.value = {'fold': true};
    one.changed('phone_rooms');
    await one.refresh();
    expect(relay.settings, isEmpty);
    expect(one.note.value, contains('서버 업데이트'));
    one.unbind();
    relay.legacy = false;
    final again = device(relay, a);
    await again.bind(session());
    expect(relay.settings['phone_rooms'], {'fold': true});
    expect(again.note.value, isNull);
  });

  test('따로 쓰는 묶음은 올리지도 받지도 않고, 다시 맞추면 계정 값을 따른다', () async {
    final relay = Relay()..settings = {'phone_rooms': {'fold': false}};
    final a = Box();
    final one = device(relay, a);
    addTearDown(() async {
      phoneThemeSync.apart = false;
      weather.perDevice.value = false;
    });
    await one.bind(session());
    await one.setShared(SharedGroup.rooms, false);
    a.value = {'fold': true};
    one.changed('phone_rooms');
    await one.refresh();
    expect(relay.settings['phone_rooms'], {'fold': false});
    expect(a.value, {'fold': true});
    await one.setShared(SharedGroup.rooms, true);
    expect(a.value, {'fold': false});
    await one.setShared(SharedGroup.look, false);
    expect(phoneThemeSync.apart, isTrue);
    final reopened = device(relay, a);
    await reopened.load();
    expect(reopened.shared(SharedGroup.look), isFalse, reason: '다시 켜도 기억한다');
    await reopened.setShared(SharedGroup.look, true);
  });

  test('방 화면과 키 줄은 모르는 모양을 기본값으로 읽는다', () async {
    await HubPrefs.takeLook({'menu': {'order': ['settings', 'added_later'], 'hidden': ['find']}, 'device_row': false, 'fold': 'x'});
    final view = await const HubPrefs().load();
    expect(view.menu.order.first, HubMenuItem.settings);
    expect(view.deviceRow, isTrue, reason: '이전 버전은 고르지 않아도 거짓을 적었다');
    expect(HubPrefs.withLook(view, {'devices': 'name'}).deviceRow, isFalse);
    expect(view.fold, isFalse);
    expect(await HubPrefs.readLook(), HubPrefs.lookOf(view));

    final keys = KeyBarPrefs();
    expect(await keys.shared(), isNull);
    await keys.take({'order': ['enter', 'unknown'], 'hidden': ['tab']});
    expect(keys.value.shown.first, isNot(TermKey.tab));
    expect(keys.value.shown.contains(TermKey.tab), isFalse);
    await keys.take('쓰레기');
    expect(keys.value.shown.contains(TermKey.tab), isFalse, reason: '모르는 값은 지금 것을 지키지 못하게 하지 않는다');
  });

  testWidgets('계정 화면의 스위치 셋이 기기끼리 맞추기를 켜고 끈다', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: Scaffold(body: SingleChildScrollView(child: SharedSettingsGroup()))));
    await tester.pumpAndSettle();
    for (final group in SharedGroup.values) {
      expect(tester.widget<Switch>(find.descendant(of: find.byKey(Key('shared-${group.name}')), matching: find.byType(Switch))).value, isTrue);
    }
    await tester.tap(find.descendant(of: find.byKey(const Key('shared-work')), matching: find.byType(Switch)));
    await tester.pumpAndSettle();
    expect(accountPrefs.shared(SharedGroup.work), isFalse);
    expect(weather.perDevice.value, isTrue);
    await tester.tap(find.descendant(of: find.byKey(const Key('shared-work')), matching: find.byType(Switch)));
    await tester.pumpAndSettle();
    expect(weather.perDevice.value, isFalse);
  });
}
