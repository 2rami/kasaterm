import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'hub_menu.dart';

/// 허브 보기 설정. 기기는 빈 문자열이 주소가 가리키는 기계, 그 외는 다른 기계의 이름, null 은 아직 고르지 않은 것. 주소와 같은 저장소를 쓴다 — 의존성을 하나 더 들이지 않으려고.
class HubView {
  const HubView({
    this.machine,
    this.hidden = const {},
    this.openRooms = const {},
    this.deviceOrder = const [],
    this.roomOrders = const {},
    this.menu = const HubMenu(),
    this.deviceRow = true,
    this.fold = false,
    this.list = false,
  });

  final String? machine;

  final Set<String> hidden;
  /// 기기마다 펴 둔 방들 — 마지막이 가장 최근에 연 방이다. 빈 목록은 모두 접어 둔 것이고, 없으면 아직 고르지 않았다.
  final Map<String, List<String>> openRooms;
  final List<String> deviceOrder;
  final Map<String, List<String>> roomOrders;

  /// 이름 줄에 세울 메뉴.
  final HubMenu menu;

  /// 기기를 이름 뒤에 접지 않고 한 줄로 늘어놓는다.
  final bool deviceRow;

  /// 방을 접고 펴게 한다. 끄면 모든 방의 칸이 늘 보인다.
  final bool fold;

  /// 방의 칸을 나뉜 모양 대신 한 줄씩 이름으로 세운다.
  final bool list;

  HubView withOpenRooms(String device, List<String> rooms) => copyWith(openRooms: {...openRooms, device: rooms});

  HubView copyWith({
    String? machine,
    Set<String>? hidden,
    Map<String, List<String>>? openRooms,
    List<String>? deviceOrder,
    Map<String, List<String>>? roomOrders,
    HubMenu? menu,
    bool? deviceRow,
    bool? fold,
    bool? list,
  }) => HubView(
    machine: machine ?? this.machine,
    hidden: hidden ?? this.hidden,
    openRooms: openRooms ?? this.openRooms,
    deviceOrder: deviceOrder ?? this.deviceOrder,
    roomOrders: roomOrders ?? this.roomOrders,
    menu: menu ?? this.menu,
    deviceRow: deviceRow ?? this.deviceRow,
    fold: fold ?? this.fold,
    list: list ?? this.list,
  );
}

class HubPrefs {
  const HubPrefs({this.scope = ''});

  final String scope;
  String _key(String key) => scope.isEmpty ? key : '$key/$scope';

  static const _machineKey = 'hub.machine';
  static const _lookKey = 'hub.look';
  static const _hiddenKey = 'hub.hidden';
  static const _arrangementKey = 'hub.arrangement';
  static const _all = '*';

  /// 다른 기기에서 온 모양 — 떠 있는 방 화면이 받아 입는다.
  static final arrived = ValueNotifier<Object?>(null);

  static Map<String, Object?> lookOf(HubView v) => {
    'menu': v.menu.toJson(),
    'devices': v.deviceRow ? 'row' : 'name',
    'device_row': v.deviceRow,
    'fold': v.fold,
    'list': v.list,
  };

  /// 기기를 한 줄로 늘어놓나. `device_row` 는 이전 버전만 읽는다 — 고르지 않은 사람에게도 거짓을 적어 두어, 그것을 따르면 기기 줄이 영영 안 선다.
  static bool _deviceRow(Map<dynamic, dynamic> look) => look['devices'] != 'name';

  static HubView withLook(HubView v, Object? look) => look is Map
      ? v.copyWith(menu: HubMenu.fromJson(look['menu']), deviceRow: _deviceRow(look), fold: look['fold'] == true, list: look['list'] == true)
      : v;

  static Future<Object?> readLook() async {
    try {
      final look = _arrangement(await _storage.read(key: _lookKey));
      return look.isEmpty ? null : look;
    } catch (_) {
      return null;
    }
  }

  static Future<void> takeLook(Object? look) async {
    if (look is! Map) return;
    final next = lookOf(withLook(const HubView(), look));
    try {
      await _storage.write(key: _lookKey, value: jsonEncode(next));
    } catch (_) {
      // 저장소가 막혀도 이번 화면은 받은 대로 보인다.
    }
    arrived.value = next;
  }
  static const _storage = FlutterSecureStorage();

  Future<HubView> load() async {
    try {
      final m = await _storage.read(key: _key(_machineKey));
      final look = _arrangement(await _storage.read(key: _lookKey));
      final h = await _storage.read(key: _key(_hiddenKey));
      final arrangement = _arrangement(
        await _storage.read(key: _key(_arrangementKey)),
      );
      final roomOrders = arrangement['room_orders'];
      return HubView(
        machine: m == null || m == _all ? null : m,
        menu: HubMenu.fromJson(look['menu']),
        deviceRow: _deviceRow(look),
        fold: look['fold'] == true,
        list: look['list'] == true,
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
      await _storage.write(key: _lookKey, value: jsonEncode(lookOf(v)));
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
