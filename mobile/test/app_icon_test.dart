import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/app_icon.dart';
import 'package:kasaterm_mobile/relay_account.dart';
import 'package:kasaterm_mobile/screens/settings_app_icon.dart';

import 'relay_account_test.dart' show session;

Map<String, Object> state(int revision, String icon) => {
  'revision': revision,
  'settings': {'app_icon': icon, 'theme': 'graphite'},
  'machines': {},
};
http.Response snapshot(int revision, String icon) =>
    http.Response(jsonEncode(state(revision, icon)), 200);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'receive account icon, retry a conflicting choice, then follow another device',
    () async {
      final applied = <AppIcon>[];
      var revision = 5;
      var remote = 'night';
      var patches = 0;
      final sync = PhoneAppIconSync(
        applyIcon: (icon) async => applied.add(icon),
        apiFactory: (account) => RelayAccountApi(
          account.origin,
          session: account,
          client: MockClient((request) async {
            expect(request.headers['x-kasa-sync-keys'], 'app_icon');
            if (request.method == 'GET') return snapshot(revision, remote);
            final body = jsonDecode(request.body);
            expect(body['settings'], {'app_icon': 'accent'});
            expect(body['machines'], isEmpty);
            expect(body['expected_revision'], revision);
            if (patches++ == 0) {
              remote = 'snow';
              return http.Response(
                jsonEncode({'current': state(++revision, remote)}),
                409,
              );
            }
            remote = 'accent';
            return snapshot(++revision, remote);
          }),
        ),
      );
      addTearDown(sync.unbind);
      await sync.bind(session());
      expect(sync.selected.value, AppIcon.night);
      await sync.choose(AppIcon.accent);
      expect(patches, 2);
      expect(sync.selected.value, AppIcon.accent);
      remote = 'original';
      revision++;
      await sync.refresh();
      expect(applied, [AppIcon.night, AppIcon.accent, AppIcon.original]);
    },
  );

  test(
    'a rejected old-server choice is stored and retried after reopening',
    () async {
      bool legacy = true;
      var remote = 'original';
      PhoneAppIconSync controller() => PhoneAppIconSync(
        applyIcon: (_) async {},
        apiFactory: (account) => RelayAccountApi(
          account.origin,
          session: account,
          client: MockClient((request) async {
            if (request.method == 'GET') return snapshot(1, remote);
            if (legacy) return http.Response('{}', 400);
            remote = jsonDecode(request.body)['settings']['app_icon'] as String;
            return snapshot(2, remote);
          }),
        ),
      );
      final first = controller();
      addTearDown(first.unbind);
      await first.bind(session());
      await first.choose(AppIcon.rainNight);
      expect(first.selected.value, AppIcon.rainNight);
      expect(first.syncNote.value, contains('서버 업데이트'));
      first.unbind();
      legacy = false;
      final second = controller();
      addTearDown(second.unbind);
      await second.bind(session());
      expect(remote, 'rain_night');
      expect(second.selected.value, AppIcon.rainNight);
      expect(second.syncNote.value, isNull);
    },
  );

  test(
    'a late prior-account response is not applied to the next account',
    () async {
      final delayed = Completer<http.Response>();
      final entered = Completer<void>();
      final applied = <AppIcon>[];
      final sync = PhoneAppIconSync(
        applyIcon: (icon) async => applied.add(icon),
        apiFactory: (account) => RelayAccountApi(
          account.origin,
          session: account,
          client: MockClient((_) async {
            if (account.account == 'fixture') {
              entered.complete();
              return delayed.future;
            }
            return snapshot(1, 'sakura');
          }),
        ),
      );
      addTearDown(sync.unbind);
      final old = sync.bind(session());
      await entered.future;
      final next = sync.bind(session(account: 'other'));
      delayed.complete(snapshot(9, 'dark'));
      await old;
      await next;
      expect(applied, [AppIcon.sakura]);
    },
  );

  testWidgets(
    'picker previews and selects the same icon on a phone-width screen',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final sync = PhoneAppIconSync(applyIcon: (_) async {});
      addTearDown(sync.unbind);
      await tester.pumpWidget(
        MaterialApp(home: AppIconSettingsScreen(sync: sync)),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('app-icon-night')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('app-icon-night')));
      await tester.pumpAndSettle();
      expect(sync.selected.value, AppIcon.night);
      await tester.scrollUntilVisible(find.text('강조색 (폰은 파란색)'), 150, scrollable: find.byType(Scrollable).first);
      expect(find.text('강조색 (폰은 파란색)'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}
