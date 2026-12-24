import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'hub_activity.dart';
import 'server.dart';
import 'student_walk.dart';

/// 홈 화면 위젯에 지금 상태를 적어 준다. 위젯은 앱 그룹 폴더만 읽고 데스크톱에 직접 붙지 않으므로, 허브가 새 목록을
/// 받을 때마다(앱이 앞에 있을 때, 캐릭터 알림이 뒤에 있는 앱을 깨울 때) 여기서 넘긴다.
class HomeWidgetFeed {
  HomeWidgetFeed({MethodChannel? channel, WalkSheets? sheets, DateTime Function()? now, this.settle = const Duration(milliseconds: 700)})
      : _channel = channel ?? const MethodChannel('kasaterm/widget'),
        _sheets = sheets ?? walkSheets,
        _now = now ?? DateTime.now;

  static final HomeWidgetFeed instance = HomeWidgetFeed();

  /// 위젯에 서는 자리는 다섯이다 — 숫자를 세려고 나머지 이름도 넘기되 끝없이 싣지는 않는다.
  static const _limit = 30, _faces = 5;

  /// 같은 내용이어도 이만큼 지나면 다시 넘긴다 — 위젯은 45분 묵은 상태에 시각을 붙인다.
  static const _refreshAfter = Duration(minutes: 10);

  final MethodChannel _channel;
  final WalkSheets _sheets;
  final DateTime Function() _now;
  final Duration settle;

  String? _sent;
  DateTime? _sentAt;
  final _art = <String>{};
  Timer? _wait;
  int _run = 0;

  /// 알림이 앱을 깨운 순간 허브 목록을 새로 받는 길 — 허브가 떠 있는 동안만 있다.
  Future<void> Function()? pull;

  void put(Server server, List<ActivityGroup> groups) {
    _wait?.cancel();
    if (defaultTargetPlatform != TargetPlatform.iOS) return;
    _wait = Timer(settle, () => unawaited(_put(server, groups)));
  }

  /// [put] 과 같지만 기다리지 않는다 — 뒤에서 깨어난 앱은 몇 초 안에 끝내야 한다.
  Future<void> putNow(Server server, List<ActivityGroup> groups) {
    _wait?.cancel();
    return _put(server, groups);
  }

  Future<void> _put(Server server, List<ActivityGroup> groups) async {
    if (defaultTargetPlatform != TargetPlatform.iOS || server.isClosed) return;
    List<ActivityRow> rows(ActivityState s) => [
      for (final g in groups)
        if (g.state == s) ...g.rows,
    ];
    final waiting = rows(ActivityState.waiting), working = rows(ActivityState.working);
    final state = {
      'waiting': [for (final r in waiting.take(_limit)) _pane(r)],
      'working': [for (final r in working.take(_limit)) _pane(r)],
    };
    final run = ++_run;
    final art = await _newArt(server, [...waiting, ...working].take(_faces));
    if (run != _run) return;
    final body = jsonEncode(state);
    final now = _now();
    if (art.isEmpty && body == _sent && _sentAt != null && now.difference(_sentAt!) < _refreshAfter) return;
    try {
      await _channel.invokeMethod<void>('put', {
        'state': jsonEncode({'at': now.millisecondsSinceEpoch / 1000, ...state}),
        'art': art,
      });
      _sent = body;
      _sentAt = now;
      _art.addAll(art.keys);
    } on MissingPluginException {
      return;
    } on PlatformException {
      return;
    }
  }

  /// 허브가 닫히면 모으던 것을 버린다 — 닫힌 연결로 그림을 받으러 가지 않는다.
  void drop() => _wait?.cancel();

  /// 로그아웃하면 지난 계정의 칸 이름이 홈 화면에 남지 않게 비운다.
  Future<void> clear() async {
    _wait?.cancel();
    _run++;
    _sent = null;
    _sentAt = null;
    _art.clear();
    if (defaultTargetPlatform != TargetPlatform.iOS) return;
    try {
      await _channel.invokeMethod<void>('clear');
    } on MissingPluginException {
      return;
    } on PlatformException {
      return;
    }
  }

  static Map<String, Object?> _pane(ActivityRow r) => {
    'id': r.pane.viewKey,
    'name': r.pane.displayName,
    'title': (r.state == ActivityState.waiting ? r.preview : null) ?? (r.pane.title.isNotEmpty ? r.pane.title : r.room ?? ''),
    'slug': ?r.pane.slug,
    'machine': ?r.pane.machine,
    'pane': r.pane.id,
    if (r.state == ActivityState.waiting) 'ask': r.pane.kind == 'permission' ? '승인' : '질문',
  };

  /// 아직 안 넘긴 캐릭터의 걷는 그림 한 장씩. 앱을 켤 때마다 한 번 다시 넘겨 바뀐 테마를 따른다.
  Future<Map<String, Uint8List>> _newArt(Server server, Iterable<ActivityRow> rows) async {
    final out = <String, Uint8List>{};
    for (final r in rows) {
      final slug = r.pane.slug;
      if (slug == null || _art.contains(slug) || out.containsKey(slug)) continue;
      final sheet = await _sheets.load(server, slug, r.pane.machine);
      if (sheet == null) continue;
      // 셋째 장이 두 발을 벌린 자세다 — 멈춘 그림 한 장으로도 걷는 중으로 읽힌다.
      final png = await sheet.frames[2 % sheet.frames.length].toByteData(format: ui.ImageByteFormat.png);
      if (png != null) out[slug] = png.buffer.asUint8List();
    }
    return out;
  }
}
