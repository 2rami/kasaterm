import 'dart:convert';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';

/// 허브를 어떤 모양으로 볼지 — 지도(미니맵)와 목록을 함께, 목록만, 지도만.
/// 허브는 목록과 배치도 중 하나만 보인다 — 둘을 겹쳐 보이면 같은 칸이 두 번 선다(2026-12-20 지시).
enum HubShape { list, map }

/// 허브 보기 설정. 기기는 빈 문자열이 주소가 가리키는 기계, 그 외는 다른 기계의 이름, null 은 아직 고르지 않은 것. 주소와 같은 저장소를 쓴다 — 의존성을 하나 더 들이지 않으려고.
class HubView {
  const HubView({
    this.machine,
    this.shape = HubShape.list,
    this.hidden = const {},
    this.openRooms = const {},
    this.deviceOrder = const [],
    this.roomOrders = const {},
  });

  final String? machine;
  final HubShape shape;

  final Set<String> hidden;
  /// 기기마다 펴 둔 방들 — 마지막이 가장 최근에 연 방이다. 빈 목록은 모두 접어 둔 것이고, 없으면 아직 고르지 않았다.
  final Map<String, List<String>> openRooms;
  final List<String> deviceOrder;
  final Map<String, List<String>> roomOrders;

  HubView withOpenRooms(String device, List<String> rooms) => copyWith(openRooms: {...openRooms, device: rooms});

  HubView copyWith({
    String? machine,
    HubShape? shape,
    Set<String>? hidden,
    Map<String, List<String>>? openRooms,
    List<String>? deviceOrder,
    Map<String, List<String>>? roomOrders,
  }) => HubView(
    machine: machine ?? this.machine,
    shape: shape ?? this.shape,
    hidden: hidden ?? this.hidden,
    openRooms: openRooms ?? this.openRooms,
    deviceOrder: deviceOrder ?? this.deviceOrder,
    roomOrders: roomOrders ?? this.roomOrders,
  );
}

class HubPrefs {
  const HubPrefs({this.scope = ''});

  final String scope;
  String _key(String key) => scope.isEmpty ? key : '$key/$scope';

  static const _machineKey = 'hub.machine';
  static const _shapeKey = 'hub.shape';
  static const _hiddenKey = 'hub.hidden';
  static const _arrangementKey = 'hub.arrangement';
  static const _all = '*';
  static const _storage = FlutterSecureStorage();

  Future<HubView> load() async {
    try {
      final m = await _storage.read(key: _key(_machineKey));
      final s = await _storage.read(key: _shapeKey);
      final h = await _storage.read(key: _key(_hiddenKey));
      final arrangement = _arrangement(
        await _storage.read(key: _key(_arrangementKey)),
      );
      final roomOrders = arrangement['room_orders'];
      return HubView(
        machine: m == null || m == _all ? null : m,
        shape: HubShape.values.firstWhere(
          (v) => v.name == s,
          orElse: () => HubShape.list,
        ),
        hidden: decodeHidden(h),
        openRooms: {
          if (arrangement['open_rooms'] case final Map saved)
            for (final MapEntry(:key, :value) in saved.entries)
              // 한 방만 펴던 때는 글자 하나로 적었다.
              if (key is String) key: value is String ? [if (value.isNotEmpty) value] : _strings(value),
        },
        deviceOrder: _strings(arrangement['device_order']),
        roomOrders: {
          if (roomOrders is Map)
            for (final entry in roomOrders.entries)
              if (entry.key is String)
                entry.key as String: _strings(entry.value),
        },
      );
    } catch (_) {
      return const HubView();
    }
  }

  Future<void> save(HubView v) async {
    try {
      await _storage.write(key: _key(_machineKey), value: v.machine ?? _all);
      await _storage.write(key: _shapeKey, value: v.shape.name);
      await _storage.write(
        key: _key(_hiddenKey),
        value: encodeHidden(v.hidden),
      );
      await _storage.write(
        key: _key(_arrangementKey),
        value: jsonEncode({
          'open_rooms': v.openRooms,
          'device_order': v.deviceOrder,
          'room_orders': v.roomOrders,
        }),
      );
    } catch (_) {
      // 저장소가 막혀도 이번 화면은 고른 대로 보인다 — 다음에 다시 고르면 된다.
    }
  }

  static Map<String, dynamic> _arrangement(String? text) {
    try {
      final value = jsonDecode(text ?? '{}');
      return value is Map<String, dynamic> ? value : const {};
    } on FormatException {
      return const {};
    }
  }

  static List<String> _strings(Object? value) =>
      value is List ? value.whereType<String>().toSet().toList() : const [];
}

String encodeHidden(Set<String> keys) =>
    jsonEncode(keys.where((key) => key.startsWith('s:')).take(2000).toList());

Set<String> decodeHidden(String? text) {
  try {
    final value = jsonDecode(text ?? '[]');
    return value is List
        ? value
              .whereType<String>()
              .where((key) => key.startsWith('s:'))
              .take(2000)
              .toSet()
        : {};
  } catch (_) {
    return {};
  }
}
