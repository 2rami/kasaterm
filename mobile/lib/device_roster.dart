import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'kasanet.dart';
import 'kasanet_native.dart';
import 'relay_account.dart';

/// 새 기기 허락과 기기 명단(docs/device-join.md) — 관문 `GET /relay/roster`.
class RosterDevice {
  const RosterDevice({
    required this.id,
    required this.kind,
    required this.label,
    this.machineId,
    this.nodeId,
    this.online = false,
    this.current = false,
    this.lastSeen = 0,
    this.created = 0,
    this.waitingSince,
  });

  final String id;
  final String kind;
  final String label;
  final String? machineId;

  /// 그 기기의 카사넷 id. 옛 버전은 알리지 않는다.
  final String? nodeId;
  final bool online;
  final bool current;
  final int lastSeen;

  /// 이 계정에 들어온 때(유닉스 초).
  final int created;
  final int? waitingSince;

  bool get waiting => waitingSince != null;
  bool get desktop => kind == 'desktop';
  String get name => label.isEmpty ? '이름 없는 기기' : label;
  String get kindName => switch (kind) { 'desktop' => '컴퓨터', 'phone' => '폰·태블릿', _ => '앱' };

  static RosterDevice? fromJson(Object? raw) {
    if (raw is! Map || raw['device_id'] is! String) return null;
    final node = raw['node'];
    return RosterDevice(
      id: raw['device_id'] as String,
      kind: raw['kind'] is String ? raw['kind'] as String : '',
      label: raw['label'] is String ? (raw['label'] as String).trim() : '',
      machineId: raw['machine_id'] is String ? raw['machine_id'] as String : null,
      nodeId: node is Map && node['id'] is String ? node['id'] as String : null,
      online: raw['online'] == true,
      current: raw['current'] == true,
      lastSeen: raw['last_seen'] is int ? raw['last_seen'] as int : 0,
      created: raw['created'] is int ? raw['created'] as int : 0,
      waitingSince: raw['waiting'] is int ? raw['waiting'] as int : null,
    );
  }
}

class DeviceRoster {
  const DeviceRoster({this.waiting = false, this.asked = const [], this.devices = const [], this.homes = false, this.homeId});

  /// 이 폰이 허락을 기다린다.
  final bool waiting;

  /// 기다리는 동안 물어본 기기 이름과 켜져 있는지 — 켜져 있는 것부터.
  final List<(String, bool)> asked;
  final List<RosterDevice> devices;

  /// 본진(docs/home-base.md)을 고를 수 있는 관문인가.
  final bool homes;

  /// 본진의 카사넷 id.
  final String? homeId;

  RosterDevice? get home => homeId == null ? null : devices.where((d) => d.nodeId == homeId).firstOrNull;

  factory DeviceRoster.fromJson(Map<String, dynamic> json) => DeviceRoster(
    waiting: json['state'] == 'waiting',
    homes: json.containsKey('home'),
    homeId: json['home'] is String ? json['home'] as String : null,
    asked: [
      for (final a in json['asked'] is List ? json['asked'] as List : const [])
        if (a is Map && a['label'] is String && (a['label'] as String).isNotEmpty) (a['label'] as String, a['online'] == true),
    ],
    devices: [
      for (final d in json['devices'] is List ? json['devices'] as List : const []) ?RosterDevice.fromJson(d),
    ],
  );
}

/// 방금·N분 전 — 앱의 다른 자리와 같은 말.
String agoText(int at, {DateTime? now}) {
  final minutes = ((now ?? DateTime.now()).millisecondsSinceEpoch ~/ 1000 - at) ~/ 60;
  if (minutes < 1) return '방금';
  if (minutes < 60) return '$minutes분 전';
  return minutes < 1440 ? '${minutes ~/ 60}시간 전' : '${minutes ~/ 1440}일 전';
}

/// 이 폰의 열쇠가 로그인한 계정의 것이라고 관문에 알린다. 전에 허락받은 폰이면 이것만으로 다시 들어간다.
/// 아직 기다려야 하면 true. 열쇠가 없는 곳(웹·시뮬레이터 일부)이면 null.
Future<bool?> introduce(RelayAccountApi api, AccountSession session, KasanetNative? node) async {
  final id = node?.id;
  if (id == null || node is! KasanetSigner) return null;
  final proof = (node as KasanetSigner).prove(session.account, session.deviceId);
  return proof == null ? null : api.reportNode(id, proof);
}

/// 앱이 앞에 있는 동안 들어오려는 기기를 지켜본다. 허락·거절·끊기는 사람이 누른 단추만 부른다.
class DeviceJoins extends ChangeNotifier {
  DeviceJoins({RelayAccountApi Function(AccountSession)? api, KasanetNative? Function()? node, this.every = const Duration(seconds: 20)})
    : _api = api ?? ((session) => RelayAccountApi(session.origin, session: session)),
      _node = node ?? startKasanet;

  static final instance = DeviceJoins();

  final RelayAccountApi Function(AccountSession) _api;
  final KasanetNative? Function() _node;
  final Duration every;
  AccountSession? _session;
  bool _foreground = true;
  Timer? _timer;
  int _gen = 0;
  final Set<String> _announced = {};
  final Set<String> _settled = {};
  DeviceRoster roster = const DeviceRoster();

  /// 들어오려는 기기가 새로 생기면 — 알림 띠를 세우는 자리.
  void Function(RosterDevice)? onNew;

  List<RosterDevice> get waiting => [
    for (final d in roster.devices)
      if (d.waiting && !d.current && !_settled.contains(d.id)) d,
  ];

  void bind(AccountSession? session) {
    if (identical(session, _session)) return;
    _session = session;
    roster = const DeviceRoster();
    KasanetRouter.setHome(null);
    _announced.clear();
    _settled.clear();
    notifyListeners();
    _restart();
  }

  void setForeground(bool foreground) {
    if (_foreground == foreground) return;
    _foreground = foreground;
    _restart();
  }

  void _restart() {
    _timer?.cancel();
    final gen = ++_gen;
    if (_session != null && _foreground) unawaited(_round(gen));
  }

  Future<void> _round(int gen) async {
    final known = await refresh();
    // 이 창구가 없는 관문이면 다음에 앱을 앞으로 가져올 때 다시 묻는다.
    if (gen == _gen && known) _timer = Timer(every, () => unawaited(_round(gen)));
  }

  /// 지금 명단을 한 번 받는다. 관문이 명단을 모르면 false.
  Future<bool> refresh() async {
    final session = _session;
    if (session == null) return false;
    final api = _api(session);
    try {
      final next = await api.roster();
      if (!identical(session, _session)) return false;
      if (next == null) return false;
      roster = next;
      KasanetRouter.setHome(next.home?.machineId);
      notifyListeners();
      for (final d in waiting) {
        if (_announced.add(d.id)) onNew?.call(d);
      }
      return true;
    } on AccountException {
      return true;
    } finally {
      api.close();
    }
  }

  /// 허락(`allow`)하거나 거절·끊는다. 그 기기가 주소를 알렸고 이 폰의 열쇠가 있으면 서명한 줄도 함께 보내, 컴퓨터들이 관문의
  /// 말이 아니라 이 폰의 서명을 보고 믿게 한다.
  Future<void> decide(RosterDevice device, bool allow) async {
    final session = _session;
    if (session == null) throw const AccountException('로그인이 풀렸어요.');
    _settled.add(device.id);
    notifyListeners();
    final api = _api(session);
    try {
      await introduce(api, session, _node()).catchError((Object _) => null);
      await api.decideDevice(device.id, allow, statement: _sign(session, device, allow));
    } catch (_) {
      _settled.remove(device.id);
      notifyListeners();
      rethrow;
    } finally {
      api.close();
    }
    await refresh();
  }

  /// 본진을 고르거나([device]) 거둔다(null).
  Future<void> chooseHome(RosterDevice? device) async {
    final session = _session;
    if (session == null) throw const AccountException('로그인이 풀렸어요.');
    final api = _api(session);
    try {
      await api.chooseHome(device?.nodeId);
    } finally {
      api.close();
    }
    await refresh();
  }

  Map<String, dynamic>? _sign(AccountSession session, RosterDevice device, bool allow) {
    final node = _node();
    if (device.nodeId == null || node is! KasanetSigner) return null;
    final line = (node as KasanetSigner).statement(jsonEncode({
      'account': session.account,
      'act': allow ? 'add' : 'remove',
      'at': DateTime.now().millisecondsSinceEpoch ~/ 1000,
      'subject': {
        'id': device.nodeId,
        'kind': switch (device.kind) { 'desktop' => 'desktop', 'phone' => 'phone', _ => 'viewer' },
        'machine_id': device.machineId,
        'label': device.label,
      },
    }));
    return line == null ? null : jsonDecode(line) as Map<String, dynamic>;
  }

  @override
  void dispose() {
    _timer?.cancel();
    _gen++;
    super.dispose();
  }
}
