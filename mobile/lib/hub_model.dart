import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'account_prefs.dart';
import 'hub_prefs.dart';
import 'hub_snapshot.dart';
import 'machine_look.dart';
import 'push.dart';
import 'server.dart';
import 'weather/store.dart' show weather;

/// 쪽지에서 그 학생에게 보낸 답 — 앱이 도는 동안만 기억한다.
class NoteReply {
  const NoteReply({required this.text, required this.at, required this.after, this.error});
  final String text;
  final DateTime at;

  /// 보낼 때 그 기계에서 본 가장 큰 쪽지 번호. 같은 칸에서 이보다 큰 쪽지가 학생의 다음 답이다 — 쪽지 시각은
  /// 데스크톱 시계라 폰 시계와 견주면 어긋난다.
  final int after;

  /// 못 보낸 까닭. null 이면 보냈다.
  final String? error;
  bool get sent => error == null;
}

/// 종 목록 한 줄 — 쪽지, 그 쪽지에서 보낸 답, 이 쪽지가 이어 받은 앞 쪽지의 답.
typedef NoteLine = ({Note note, NoteReply? sent, NoteReply? before});

class HubRoom {
  const HubRoom({
    required this.title,
    required this.panes,
    this.preferenceKey,
    this.rects = const [],
    this.aspect,
  });
  final String title;
  final String? preferenceKey;
  String get layoutKey => preferenceKey ?? title;
  final List<Pane> panes;

  /// 데스크톱에서의 자리 — 비어 있으면 미니맵 없이 목록만.
  final List<PaneRect> rects;

  /// 데스크톱 창의 가로÷세로 — 미니맵을 그 모양대로 그린다.
  final double? aspect;

  /// [viewKey] 옆의 다른 칸들 — 배치의 자리 차례(위에서 아래, 왼쪽에서 오른쪽), 자리를 모르는 칸은 뒤에. 한 자리의 탭은 앞 탭만 센다.
  List<Pane> mates(String viewKey) {
    final own = panes.where((p) => p.viewKey == viewKey).firstOrNull?.id;
    final byId = {for (final p in panes) p.id: p};
    final placed = {for (final r in rects) ...r.seated};
    final seats = [...rects]..sort((a, b) => a.y != b.y ? a.y.compareTo(b.y) : a.x.compareTo(b.x));
    return [
      ...[for (final r in seats) if (!r.seated.contains(own)) byId[r.front]].nonNulls,
      for (final p in panes) if (p.id != own && !placed.contains(p.id)) p,
    ];
  }

  HubRoom visible(Set<String> hidden) {
    if (!panes.any((pane) => hidden.contains(pane.viewKey))) return this;
    final kept = panes.where((pane) => !hidden.contains(pane.viewKey)).toList();
    final ids = kept.map((pane) => pane.id).toSet();
    bool keepSurface(String id) => paneOf(id) == null || ids.contains(id);
    return HubRoom(
      title: title,
      preferenceKey: preferenceKey,
      panes: kept,
      aspect: aspect,
      rects: [
        for (final rect in rects)
          if (keepSurface(rect.surface) || rect.tabs.any(ids.contains))
            PaneRect(
              surface: keepSurface(rect.surface)
                  ? rect.surface
                  : rect.tabs.firstWhere(ids.contains),
              x: rect.x,
              y: rect.y,
              w: rect.w,
              h: rect.h,
              tabs: rect.tabs.where(ids.contains).toList(),
              tabActive: () {
                final active = rect.tabActive;
                final id =
                    active != null && active >= 0 && active < rect.tabs.length
                    ? rect.tabs[active]
                    : rect.surface;
                final index = rect.tabs
                    .where(ids.contains)
                    .toList()
                    .indexOf(id);
                return index < 0 ? 0 : index;
              }(),
            ),
      ],
    );
  }

  Pane? paneOf(String surface) {
    for (final p in panes) {
      if (p.id == surface) return p;
    }
    return null;
  }

  /// 배치도 어느 칸에도 안 앉은 학생 — 탭 안에 숨어 있는데 서버가 탭 목록을 안 주는
  /// 경우(이전 버전)다. 지도가 그를 빠뜨리면 「답 기다림」도 같이 사라지므로 따로 줄 세운다.
  /// 서버가 탭을 실어 주면 자연히 빈다.
  List<Pane> get unplaced {
    if (rects.isEmpty) return const [];
    final seated = <String>{
      for (final r in rects) ...[r.surface, ...r.tabs],
    };
    return [
      for (final p in panes)
        if (!seated.contains(p.id) && !p.undocked) p,
    ];
  }

  /// 별도 OS 창으로 뗀 학생 — 배치도 칸엔 없고 지도 밑 「별도창」 줄에 선다.
  List<Pane> get undocked => [
    for (final p in panes)
      if (p.undocked) p,
  ];
}

class HubSection {
  const HubSection({
    required this.machine,
    this.route,
    required this.online,
    required this.rooms,
    this.webShells = const [],
    this.seenAt,
  });

  /// null 이면 주소가 가리키는 그 기계.
  final String? machine;

  /// 요청에 쓰는 안정 route. `machine`은 사람에게 보여 줄 이름으로만 남긴다.
  final String? route;
  String get layoutKey => route ?? machine ?? '';

  /// 지금 닿는가. 거짓이면 [rooms] 는 마지막으로 본 모습([Pane.frozen])이고 조작은 마지막으로 본 화면 읽기뿐이다.
  final bool online;

  /// 마지막으로 새 목록을 받은 때 — 끊긴 머리의 「끊김 · 15:32」. 본 적 없으면 null.
  final DateTime? seenAt;
  final List<HubRoom> rooms;

  /// 어느 방에도 없는 셸 — 웹 터미널·도구가 연 셸이라 데스크톱 방 밖에 산다(데스크톱 사이드바의 「창 밖 셸」).
  final List<Pane> webShells;

  /// 학생 수 — 학생이 안 도는 셸은 세지 않는다.
  int get studentCount =>
      rooms.fold(0, (n, r) => n + r.panes.where((p) => !p.isShell).length);
}

/// 허브 한 화면의 상태. 기계마다 따로 받아 받은 것부터 그리고, 서버가 알려 주는
/// 변경 번호(`term/changes` 롱폴)에 매달려 바뀐 기계만 곧바로 다시 읽는다. 폴링은
/// 그 알림이 못 덮는 것(작업 중 도구 이름·이전 버전 서버)을 위한 바닥이다.
class HubModel extends ChangeNotifier {
  HubModel(this.server, {HubPrefs? prefs, HubSnapshots? snapshots, this.offline = false})
    : _prefs = prefs,
      _snapshots = snapshots ?? HubSnapshots.shared {
    _seed();
    HubPrefs.arrived.addListener(_wearLook);
  }

  final Server server;
  final HubPrefs? _prefs;
  final HubSnapshots _snapshots;

  /// 닿는 데스크톱 없이 지난 목록만 보이는 허브 — 묻지 않고, 모든 절이 끊김이다. 연결이 서면 새 허브로 바뀐다.
  final bool offline;

  /// 알림을 못 받는 서버에서의 폴링 박자 — 학생 화면도 같은 박자로 제 줄을 다시 읽는다.
  static const pollEvery = Duration(seconds: 5);

  /// 상태 전이를 알려 주는 서버에서는 도구 이름·컨텍스트 % 만 폴링으로 따라간다 —
  /// [pollEvery] 몇 바퀴에 한 번인가(15초).
  static const quietPollTicks = 3;

  /// 목록 요청 하나의 상한. 관문 왕복이 1초 안팎이라 넉넉하고, 넘으면 그 기계만 직전 것을 둔다.
  static const listTimeout = Duration(seconds: 10);

  /// 주소 기계 목록을 못 받으면 박자를 기다리지 않고 이만큼 뒤 다시 묻고, 못 받을수록 두 배씩 [retryMax] 까지 쉰다.
  static const retryFirst = Duration(seconds: 1);
  static const retryMax = Duration(seconds: 30);

  @visibleForTesting
  static void clearCache() => HubSnapshots.shared.clearMemory();

  List<HubSection> sections = const [];

  /// 어느 기기를 따라갈지·어떤 모양으로 볼지. 배지는 보기와 무관하게 전부 센다 —
  /// 맥미니만 보고 있어도 맥북 학생이 기다리면 알아야 한다.
  HubView view = const HubView();

  /// 주소가 가리키는 기계의 이름(`mobile/me`). 못 받으면 「이 기계」.
  String? rootName;

  /// [rootName] 을 받았을 때의 기준 기기 id. 계정 연결의 기준 기기는 관문이 고르고 쓰는 중에도 바뀐다 —
  /// 이름을 id 와 묶어 두어야 바뀐 기준 칸에 옛 기기 이름이 붙지 않는다(같은 기기 이름이 둘 보였다).
  String? _rootNameOf;
  bool _rootNameLoading = false;

  /// 지금 보기로 거른 목록. 고른 기기가 목록에서 사라졌으면(이름이 바뀌거나 꺼짐)
  /// 빈 화면 대신 전부를 보인다.
  List<HubSection> get orderedSections =>
      _ordered(sections, view.deviceOrder, (section) => section.layoutKey);

  /// 기기 탭에서 펴 둔 기기. 고른 기기가 명부에 없으면 맨 앞 기기다 — 고른 것은 기억해 두어 다시 붙으면 돌아온다.
  HubSection? get shown {
    final all = orderedSections;
    return all.where((s) => (s.machine ?? '') == view.machine).firstOrNull ?? all.firstOrNull;
  }

  Future<void> show(HubSection s) => setView(view.copyWith(machine: s.machine ?? ''));

  List<HubRoom> orderedRooms(HubSection section) => _ordered(
    section.rooms,
    view.roomOrders[section.layoutKey] ?? const [],
    (room) => room.layoutKey,
  );

  static List<T> _ordered<T extends Object>(
    List<T> items,
    List<String> order,
    String Function(T) key,
  ) {
    if (order.isEmpty) return items;
    final remaining = {for (final item in items) key(item): item};
    return [
      for (final id in order) ?remaining.remove(id),
      ...remaining.values,
    ];
  }

  Future<void> orderDevices(List<String> keys) =>
      setView(view.copyWith(deviceOrder: keys));

  Future<void> orderRooms(String device, List<String> keys) =>
      setView(view.copyWith(roomOrders: {...view.roomOrders, device: keys}));

  /// 그 기기에서 펴 둔 방들. 마지막이 가장 최근에 연 방이다. 고른 적이 없거나 펴 둔 방이 다 사라졌으면 맨 앞 방이다.
  List<String> openRoomsOf(HubSection section) {
    final rooms = [for (final r in orderedRooms(section)) r.layoutKey];
    final chosen = view.openRooms[section.layoutKey];
    if (chosen != null && chosen.isEmpty) return const [];
    final live = [...?chosen?.where(rooms.contains)];
    return live.isNotEmpty ? live : [...rooms.take(1)];
  }

  /// 방을 펴거나 접는다. 편 방은 가장 최근에 연 방이 된다.
  Future<void> openRoom(HubSection section, HubRoom room, {bool open = true}) async {
    final now = openRoomsOf(section);
    final next = [...now.where((key) => key != room.layoutKey), if (open) room.layoutKey];
    if (view.openRooms.containsKey(section.layoutKey) && listEquals(next, now)) return;
    await setView(view.withOpenRooms(section.layoutKey, next));
  }

  Future<void> setView(HubView next) async {
    if (_disposed) return;
    final looked = !_sameLook(view, next);
    view = next;
    notifyListeners();
    _saveView = _saveView
        .catchError((Object _) {})
        .then((_) async => _prefs?.save(next));
    await _saveView;
    if (looked) accountPrefs.changed('phone_rooms');
  }

  static bool _sameLook(HubView a, HubView b) => a.menu == b.menu && a.deviceRow == b.deviceRow && a.fold == b.fold;

  void _wearLook() {
    final next = HubPrefs.withLook(view, HubPrefs.arrived.value);
    if (_disposed || _sameLook(view, next)) return;
    view = next;
    notifyListeners();
  }

  Future<void> _saveView = Future.value();

  Future<void> hide(Iterable<Pane> panes, bool hidden) {
    final keys = {...view.hidden};
    for (final pane in panes) {
      if (hidden) {
        keys.add(pane.viewKey);
      } else {
        keys.remove(pane.viewKey);
      }
    }
    return setView(view.copyWith(hidden: keys));
  }

  String? error;
  DateTime? updatedAt;

  /// 주소 기계의 줄이 아직 지난번 기억이다 — 화면이 얇은 진행 막대로 「확인 중」을 말한다.
  bool get showingCached => !offline && _seeded.contains(_rootKey) && error == null;

  /// 지금 사람을 부르는 학생 수(승인·질문) — 상단 배지. 「마지막으로 본 뒤 새로 기다리게 된 수」를
  /// 누적했더니 학생 화면에 머무는 동안 상태가 오락가락한 것까지 쌓여 52 같은 수가
  /// 떴다. 서버가 말하는 지금 수가 늘 맞고, 목록이 길 때 위에서 한눈에 보인다.
  int waiting = 0;

  /// 종 아이콘 목록 — 사람에게 간 알림(고를 것·끝냄)의 기록. 모든 기계 것을 합쳐 최근 것부터.
  List<Note> notes = const [];
  int get unread => notes.where((n) => !n.read).length;

  final Map<String, NoteReply> _replies = {};
  @visibleForTesting
  Map<String, NoteReply> get replies => _replies;

  /// 종 목록에 설 줄 — [noteLines].
  List<NoteLine> get noteList => noteLines(notes, _replies);

  /// 안 읽은 쪽지와 이번에 답한 쪽지. 답한 칸에서 다음 쪽지가 오면 답한 쪽지는 빠지고 새 쪽지가 그 답을 앞에 달아
  /// 한 흐름으로 이어진다 — 같은 학생 줄이 「답한 것」「새로 온 것」 둘로 갈라져 서지 않게.
  @visibleForTesting
  static List<NoteLine> noteLines(List<Note> notes, Map<String, NoteReply> replies) {
    String place(Note n) => '${n.machine ?? ''}|${n.pane}';
    final answeredBy = <String, NoteReply>{};
    final answered = <String>{};
    for (final n in notes) {
      final r = replies[n.key];
      if (r == null || !r.sent) continue;
      Note? next;
      for (final m in notes) {
        if (place(m) == place(n) && m.id > r.after && (next == null || m.id < next.id)) next = m;
      }
      if (next == null) continue;
      answered.add(n.key);
      final had = answeredBy[next.key];
      if (had == null || r.at.isAfter(had.at)) answeredBy[next.key] = r;
    }
    return [
      for (final n in notes)
        if (!answered.contains(n.key) && (!n.read || replies.containsKey(n.key)))
          (note: n, sent: replies[n.key], before: answeredBy[n.key]),
    ];
  }

  /// 쪽지의 기계에 지금 닿는가.
  bool noteOnline(Note n) {
    for (final s in sections) {
      if (s.route == n.machine) return s.online;
    }
    return false;
  }

  /// 쪽지에서 그 학생에게 답한다 — 대화 입력과 같은 `/term/chat-send` 길로, 그 쪽지의 기계에. 보냈으면 쪽지는 읽음.
  Future<NoteReply> replyToNote(Note n, String text) async {
    var after = n.id;
    for (final m in notes) {
      if (m.machine == n.machine && m.id > after) after = m.id;
    }
    String? error;
    try {
      await server.chatSend(n.pane, text, machine: n.machine);
    } on ServerException catch (e) {
      error = e.message;
    }
    final r = NoteReply(text: text, at: DateTime.now(), after: after, error: error);
    if (_disposed) return r;
    _replies[n.key] = r;
    if (r.sent) {
      await markRead(n);
    } else {
      notifyListeners();
    }
    return r;
  }

  // 조각마다 따로 받고 따로 고친다 — 느린 기계 하나가 나머지를 붙잡지 않게.
  static const _rootKey = '';
  List<Pane>? _rootPanes;
  List<String> _rootLabels = const [];
  List<WindowLayout> _rootLayouts = const [];
  List<Machine> _machines = const [];
  final Map<String, List<Pane>> _remotePanes = {};
  final Map<String, List<WindowLayout>> _remoteLayouts = {};
  final Map<String, List<Note>> _notesBy = {};
  final Map<String, DiskStatus> _diskBy = {};
  final Map<String, DateTime> _seenAt = {};

  /// 명부를 잇달아 못 받은 횟수 — 두 번이면 원격 기기가 붙어 있는지도 모르는 것이라 끊김으로 보인다.
  int _rosterFails = 0;

  /// 기억에서 꺼낸 채 아직 새로 못 받은 기계. 전이 진동은 새로 받은 것끼리만 비교한다 —
  /// 허브를 닫아 둔 사이 바뀐 것까지 울리면 「방금 바뀐 것」이라는 뜻이 사라진다.
  final Set<String> _seeded = {};
  final Set<String> _seenNotes = {};
  final Set<String> _markingNotesRead = {};
  final Set<String> _notesPrimed = {};
  Map<String, bool> _lastNeeds = const {};

  bool _running = false;
  bool _disposed = false;
  bool _prefsLoaded = false;
  Timer? _timer;

  /// 주소 기계 목록을 잇달아 못 받은 횟수. 보던 목록이 있으면 한 번은 띠를 안 띄운다 — 관문이 다시 켜지는 몇 초,
  /// 데스크톱 업링크가 다시 붙는 2초(맥북은 20분쯤마다 그런다), 폰이 망을 갈아타는 순간이 그렇다(2026-10-07
  /// 「relay … 닿지 못했다」 제보). 그동안은 [_rootRetry] 가 박자 대신 다시 묻는다.
  int _rootFails = 0;
  Timer? _rootRetry;

  final Map<String, Future<void>> _inflight = {};
  final Set<String> _again = {};

  /// 기계마다 마지막으로 읽기 시작한 차례와, 그 뒤로 지난 폴링 바퀴 수. 벽시계 대신
  /// 바퀴를 센다 — 타이머와 요청 시작이 어긋나 박자가 두 배로 늘어지는 일이 없다.
  final Map<String, int> _startSeq = {};
  int _seq = 0;
  final Map<String, int> _ticksSince = {};

  /// 기계마다 롱폴 한 줄. 값은 그 줄의 번호표 — 멈추거나 새로 걸면 옛 줄은 제 번호가
  /// 사라진 것을 보고 스스로 끝난다(날아가는 요청은 취소할 수 없다).
  final Map<String, int> _watch = {};
  int _watchSeq = 0;
  final Set<String> _watchOk = {};
  final Set<String> _statusAware = {};
  final Set<String> _noChanges = {};
  final Map<Timer, Completer<void>> _sleeps = {};

  void _seed() {
    final c = _snapshots.peek(server.resumeScope);
    if (c == null) return;
    _rootPanes = c.rootPanes;
    _rootLabels = c.rootLabels;
    _rootLayouts = c.rootLayouts;
    _machines = c.machines;
    _remotePanes.addAll(c.remotePanes);
    _remoteLayouts.addAll(c.remoteLayouts);
    _notesBy.addAll(c.notes);
    _seenAt.addAll(c.seenAt);
    // 주소 연결은 기준 기기가 주소로 정해져 이름이 안 바뀐다. 계정 연결은 id 없이 남은 옛 이름을 믿지 않는다.
    if (c.rootId != null || server.account == null) {
      rootName = c.rootName;
      _rootNameOf = c.rootId;
    }
    if (_rootPanes != null) _seeded.add(_rootKey);
    _seeded.addAll(_machines.map((m) => m.route));
    for (final list in _notesBy.values) {
      _seenNotes.addAll(list.map((n) => n.key));
    }
    _compose();
  }

  void start() {
    if (_disposed) return;
    if (offline) {
      if (!_prefsLoaded) {
        _prefsLoaded = true;
        _loadPrefs();
      }
      return;
    }
    _running = true;
    // 앱이 쉬는 사이 서버가 새 버전으로 바뀌었을 수 있다 — 알림 길을 다시 물어본다.
    _noChanges.clear();
    unawaited(refresh());
    _timer ??= Timer.periodic(pollEvery, (_) => _tick());
    _syncWatchers();
    if (!_prefsLoaded) {
      _prefsLoaded = true;
      _loadPrefs();
      _loadRootName();
    }
  }

  Future<void> _loadPrefs() async {
    final p = _prefs;
    if (p == null) return;
    view = await p.load();
    if (!_disposed) notifyListeners();
  }

  /// 기기 색·아이콘은 데스크톱 설정에서 바뀔 때만 바뀐다 — 폴링 박자엔 안 싣고 열 때·당길 때만 읽는다.
  Future<void> _loadLooks() async {
    final looks = await server.machineLooks();
    if (!_disposed) {
      machineLooks.value = looks.copyWith(ids: machineLooks.value.ids);
    }
  }

  /// `~id` 길로 닿는 기계의 이름 → id. 이름만 든 자리(거울 칩)도 계정 이름을 찾는다.
  void _learnIds(List<Machine> list) {
    final ids = {...machineLooks.value.ids};
    for (final m in list) {
      if (m.route.length > 1 && m.route.startsWith('~') && m.label.isNotEmpty) {
        ids[normalizeDevice(m.label)] = m.route.substring(1);
      }
    }
    if (!mapEquals(ids, machineLooks.value.ids)) {
      machineLooks.value = machineLooks.value.copyWith(ids: ids);
    }
  }

  Future<void> _loadRootName() async {
    if (_rootNameLoading) return;
    _rootNameLoading = true;
    try {
      final (me, id) = await (
        server.me(),
        server.machineId().then<String?>((id) => id, onError: (Object _) => null),
      ).wait;
      final m = me.machine;
      if (m != null && m.isNotEmpty && !_disposed) {
        rootName = m;
        _rootNameOf = id;
        weather.homeDevice = id;
        _save();
        notifyListeners();
      }
    } catch (_) {
      // 이름은 꾸밈이다 — 못 받으면 「이 기계」로 둔다.
    } finally {
      _rootNameLoading = false;
    }
  }

  /// 기준 칸이 다른 기기로 넘어갔다 — 옛 이름·기기 표(기준 id·기준 색)를 걷고 다시 받는다.
  void _followRoot(List<Pane> panes) {
    final id = rootIdOf(panes);
    if (id == null || _rootNameOf == null || id == _rootNameOf || _rootNameLoading) return;
    rootName = null;
    _rootNameOf = null;
    unawaited(_loadRootName());
    unawaited(_loadLooks());
  }

  /// 기준 칸 줄이 실어 온 기기 id — 계정 연결은 줄마다 `~id` route 를 단다. 주소 연결·빈 목록이면 모른다.
  @visibleForTesting
  static String? rootIdOf(List<Pane> panes) {
    final route = panes.firstOrNull?.machine;
    return route != null && route.length > 1 && route.startsWith('~') ? route.substring(1) : null;
  }

  void stop() {
    _running = false;
    _timer?.cancel();
    _timer = null;
    _rootRetry?.cancel();
    _rootRetry = null;
    _watch.clear();
    _watchOk.clear();
    for (final e in _sleeps.entries) {
      e.key.cancel();
      if (!e.value.isCompleted) e.value.complete();
    }
    _sleeps.clear();
  }

  /// 전부 한 번 — 당겨서 새로 고침·첫 화면. 명부에 새로 뜬 기계까지 받은 뒤 돌아온다.
  Future<void> refresh() async {
    if (offline) return;
    unawaited(_loadLooks());
    final mark = _seq;
    await Future.wait([
      _refreshSource(_rootKey),
      for (final m in _machines)
        if (m.online) _refreshSource(m.route),
    ]);
    await Future.wait([
      for (final m in _machines)
        if (m.online)
          _inflight[m.route] ??
              ((_startSeq[m.route] ?? -1) <= mark
                  ? _refreshSource(m.route)
                  : Future<void>.value()),
    ]);
  }

  /// 한 기계를 다시 읽는다. 이미 읽는 중이면 끝난 뒤 한 번 더 — 그 사이 바뀐 것을
  /// 놓치지 않으면서 같은 요청을 겹쳐 쏘지 않는다.
  Future<void> _refreshSource(String key) {
    final running = _inflight[key];
    if (running != null) {
      _again.add(key);
      return running;
    }
    final future = () async {
      do {
        _again.remove(key);
        _startSeq[key] = ++_seq;
        _ticksSince[key] = 0;
        try {
          await (key == _rootKey ? _loadRoot() : _loadRemote(key));
        } catch (_) {
          // 조각마다 제 실패를 삼킨다 — 여기까지 오면 다음 바퀴에 맡긴다.
        }
      } while (_again.contains(key) && !_disposed);
    }();
    _inflight[key] = future;
    return future.whenComplete(() => _inflight.remove(key));
  }

  void _tick() {
    for (final key in [
      if (_rootFails == 0) _rootKey,
      for (final m in _machines)
        if (m.online) m.route,
    ]) {
      final ticks = (_ticksSince[key] ?? quietPollTicks) + 1;
      _ticksSince[key] = ticks;
      final pushed = _watchOk.contains(key) && _statusAware.contains(key);
      if (ticks >= (pushed ? quietPollTicks : 1)) {
        unawaited(_refreshSource(key));
      }
    }
  }

  Future<void> _loadRoot() => Future.wait(
      [_loadRootPanes(), _loadMachines(), _loadNotes(null), _loadDisk(null)]);

  Future<void> _loadRootPanes() async {
    try {
      final results = await Future.wait<Object?>([
        server.panes().timeout(listTimeout),
        _orNull(server.sessions()),
        _layoutsOf(null),
      ]);
      if (_disposed) return;
      _rootPanes = results[0] as List<Pane>;
      _followRoot(_rootPanes!);
      _rootLabels = results[1] as List<String>? ?? _rootLabels;
      _rootLayouts = results[2] as List<WindowLayout>? ?? _rootLayouts;
      _seeded.remove(_rootKey);
      error = null;
      updatedAt = DateTime.now();
      _seenAt[_rootKey] = updatedAt!;
      _rootFails = 0;
      _rootRetry?.cancel();
      _rootRetry = null;
    } on ServerException catch (e) {
      _rootFailed(e.message);
    } on TimeoutException {
      _rootFailed('${server.describe()} 응답이 늦다');
    } catch (_) {
      _rootFailed('${server.describe()} 에 닿지 못했다');
    }
    _compose();
  }

  void _rootFailed(String why) {
    if (_disposed) return;
    _rootFails++;
    if (_rootPanes == null || _rootFails > 1) error = '$why — 다시 잇는 중';
    _rootRetry?.cancel();
    _rootRetry = null;
    if (!_running) return;
    final wait = retryFirst * (1 << (_rootFails - 1).clamp(0, 5));
    _rootRetry = Timer(wait > retryMax ? retryMax : wait, () {
      _rootRetry = null;
      unawaited(_refreshSource(_rootKey));
    });
  }

  /// 명부를 받으면 새로 켜졌거나 처음 보는 기계를 바로 읽기 시작한다 — 주소 기계의
  /// 목록을 기다리지 않는다.
  Future<void> _loadMachines() async {
    final List<Machine> list;
    try {
      list = await server.machines().timeout(listTimeout);
    } catch (_) {
      // 명부를 못 받으면 직전 것을 둔다.
      if (!_disposed && ++_rosterFails == 2) _compose();
      return;
    }
    if (_disposed) return;
    _rosterFails = 0;
    final now = DateTime.now();
    final before = {for (final m in _machines) m.route: m.online};
    final routes = {for (final m in list) m.route};
    _remotePanes.removeWhere((r, _) => !routes.contains(r));
    _remoteLayouts.removeWhere((r, _) => !routes.contains(r));
    for (final m in list) {
      // 명부가 실어 온 행도 방금 받은 것이다. 비었으면(관문으로만 붙은 기계) 기억을 둔다.
      if (_seeded.contains(m.route) && m.panes.isNotEmpty) {
        _remotePanes.remove(m.route);
        _seeded.remove(m.route);
      }
      if (m.online && m.panes.isNotEmpty) _seenAt[m.route] = now;
      if (!m.online) _seeded.remove(m.route);
    }
    _machines = list;
    _learnIds(list);
    _compose();
    _syncWatchers();
    for (final m in list) {
      if (m.online &&
          (before[m.route] != true || !_startSeq.containsKey(m.route))) {
        unawaited(_refreshSource(m.route));
      }
    }
  }

  /// 원격 pane 조회만 실패하면 직전 유효 목록을 유지한다. `/machines`가 online이라
  /// 답한 사실까지 이 한 요청의 실패로 뒤집으면 화면이 5초마다 깜빡인다.
  Future<void> _loadRemote(String route) async {
    final results = await Future.wait<Object?>([
      _orNull(server.panes(machine: route)),
      _layoutsOf(route),
      _loadNotes(route),
      _loadDisk(route),
    ]);
    if (_disposed) return;
    final panes = results[0] as List<Pane>?;
    if (panes != null) {
      _remotePanes[route] = panes;
      _seeded.remove(route);
      _seenAt[route] = DateTime.now();
    }
    final layouts = results[1] as List<WindowLayout>?;
    if (layouts != null) _remoteLayouts[route] = layouts;
    _compose();
  }

  /// 배치는 곁들이다 — 못 받아도 학생 목록은 그대로 뜨고, 직전 배치를 둔다.
  Future<List<WindowLayout>?> _layoutsOf(String? machine) =>
      _orNull(server.windows(machine: machine));

  Future<T?> _orNull<T>(Future<T> f) async {
    try {
      return await f.timeout(listTimeout);
    } catch (_) {
      return null;
    }
  }

  /// 그 기기의 디스크 경고 — 문턱 아래일 때만 기기 탭 밑에 선다. 곁들이라 못 받으면 직전 것을 둔다.
  DiskStatus? diskOf(String? route) {
    final d = _diskBy[route ?? _rootKey];
    return d != null && d.warn ? d : null;
  }

  Future<void> _loadDisk(String? machine) async {
    final key = machine ?? _rootKey;
    final DiskStatus? d;
    try {
      d = await server.disk(machine: machine).timeout(listTimeout);
    } catch (_) {
      return;
    }
    if (_disposed) return;
    final before = _diskBy[key];
    if (d == null) {
      _diskBy.remove(key);
    } else {
      _diskBy[key] = d;
    }
    if (before?.warn != d?.warn || before?.headline != d?.headline || before?.detail != d?.detail) {
      notifyListeners();
    }
  }

  /// 쪽지도 곁들이다 — 못 받으면 직전 목록을 둔다. 새로 온 쪽지엔 진동 한 번.
  Future<void> _loadNotes(String? machine) async {
    final key = machine ?? _rootKey;
    final List<Note> list;
    try {
      list = await server.notes(machine: machine).timeout(listTimeout);
    } catch (_) {
      return;
    }
    if (_disposed) return;
    unawaited(PushBridge.withdraw(machine, [for (final note in list) if (note.read) note.id]));
    final fresh = list.where((n) => !n.read && !_seenNotes.contains(n.key));
    if (_notesPrimed.contains(key) && fresh.isNotEmpty) {
      HapticFeedback.lightImpact();
    }
    _seenNotes.addAll(list.map((n) => n.key));
    _notesPrimed.add(key);
    _notesBy[key] = _withNotesRead(list, _markingNotesRead);
    _compose();
  }

  void _syncWatchers() {
    if (!_running || _disposed) return;
    final want = <String>{
      _rootKey,
      for (final m in _machines)
        if (m.online) m.route,
    };
    _watch.removeWhere((k, _) => !want.contains(k));
    _watchOk.removeWhere((k) => !want.contains(k));
    for (final key in want) {
      if (_watch.containsKey(key) || _noChanges.contains(key)) continue;
      final token = ++_watchSeq;
      _watch[key] = token;
      unawaited(_watchLoop(key, token));
    }
  }

  Future<void> _watchLoop(String key, int token) async {
    bool alive() => !_disposed && _watch[key] == token;
    int? since;
    var backoff = 0;
    while (alive()) {
      try {
        final c = await server.changes(
          machine: key == _rootKey ? null : key,
          since: since ?? 0,
        );
        if (!alive()) return;
        backoff = 0;
        _watchOk.add(key);
        if (c.status) {
          _statusAware.add(key);
        } else {
          _statusAware.remove(key);
        }
        // 첫 답은 기준 번호다. 서버가 다시 켜져 번호가 줄어도 「다르다」로 받는다.
        if (since != null && c.epoch != since) unawaited(_refreshSource(key));
        since = c.epoch;
      } on ServerException catch (e) {
        if (!alive()) return;
        _watchOk.remove(key);
        if (e.status == 404) {
          // 알림 길이 없는 이전 버전 — 폴링만으로 간다. 앱이 돌아오면(start) 다시 물어본다.
          _noChanges.add(key);
          _watch.remove(key);
          return;
        }
        backoff = backoff == 0 ? 2 : (backoff * 2).clamp(2, 30);
        await _sleep(Duration(seconds: backoff));
      }
    }
  }

  /// 멈출 때 깨울 수 있는 잠 — `Future.delayed` 는 못 걷어서 화면을 닫아도 타이머가 남는다.
  Future<void> _sleep(Duration d) {
    final done = Completer<void>();
    late final Timer timer;
    timer = Timer(d, () {
      _sleeps.remove(timer);
      if (!done.isCompleted) done.complete();
    });
    _sleeps[timer] = done;
    return done.future;
  }

  void _compose() {
    final root = _rootPanes;
    final rootLive = !offline && error == null;
    final rosterLive = !offline && _rosterFails < 2;
    final next = <HubSection>[
      if (root != null)
        _section(null, null, rootLive, root, _rootLabels, _rootLayouts),
      for (final m in _machines)
        _section(
          m.label,
          m.route,
          rosterLive && m.online,
          _remotePanes[m.route] ?? m.panes,
          const [],
          _remoteLayouts[m.route] ?? const [],
        ),
    ];
    _noteWaiting(next);
    sections = next;
    // 끊긴 기기 것도 둔다 — 답 칸을 쓰던 쪽지가 끊기는 순간 사라지지 않고 「끊겼다」를 말하게. 명부에서 빠진 기기 것만 뺀다.
    final known = {
      if (root != null) _rootKey,
      for (final s in next)
        if (s.route != null) s.route!,
    };
    notes = [
      for (final e in _notesBy.entries)
        if (known.contains(e.key)) ...e.value,
    ]..sort((a, b) => b.when.compareTo(a.when));
    _save();
    if (!_disposed) notifyListeners();
  }

  /// 끊긴 절도 지난 방·배치·이름을 그대로 둔다 — 학생만 지금 일을 뺀 모습([Pane.frozen])으로.
  HubSection _section(
    String? machine,
    String? route,
    bool online,
    List<Pane> panes,
    List<String> labels,
    List<WindowLayout> layouts,
  ) {
    final shown = online ? panes : [for (final p in panes) p.frozen];
    return HubSection(
      machine: machine,
      route: route,
      online: online,
      rooms: rooms(shown, labels, layouts),
      webShells: webShells(shown),
      seenAt: _seenAt[route ?? _rootKey],
    );
  }

  void _save() {
    if (_disposed || server.isClosed || offline) return;
    _snapshots.put(
      server.resumeScope,
      HubSnapshot(
        rootPanes: _rootPanes,
        rootLabels: _rootLabels,
        rootLayouts: _rootLayouts,
        machines: _machines,
        remotePanes: Map.of(_remotePanes),
        remoteLayouts: Map.of(_remoteLayouts),
        notes: Map.of(_notesBy),
        rootName: rootName,
        rootId: _rootNameOf,
        seenAt: Map.of(_seenAt),
      ),
    );
  }

  /// 처음 본 학생은 세지 않는다 — 앱을 켠 순간 이미 기다리던 것은 목록 맨 위에
  /// 보이는 것으로 충분하고, 진동은 「방금 바뀐 것」에만 의미가 있다.
  void _noteWaiting(List<HubSection> next) {
    final needs = <String, bool>{};
    var fresh = 0;
    var now = 0;
    for (final s in next) {
      final seeded = _seeded.contains(s.route ?? _rootKey);
      for (final r in s.rooms) {
        for (final p in r.panes) {
          if (p.needsYou) now++;
          if (seeded) continue;
          final key = '${s.machine ?? ''}|${p.id}';
          needs[key] = p.needsYou;
          if (p.needsYou && _lastNeeds[key] == false) fresh++;
        }
      }
    }
    _lastNeeds = needs;
    waiting = now;
    if (fresh > 0 && !_disposed) HapticFeedback.mediumImpact();
  }

  void _editNotes(List<Note> Function(List<Note>) edit) {
    notes = edit(notes);
    for (final k in _notesBy.keys.toList()) {
      _notesBy[k] = edit(_notesBy[k]!);
    }
    _save();
    if (!_disposed) notifyListeners();
  }

  List<Note> _withNotesRead(List<Note> notes, Set<String> keys) {
    if (keys.isEmpty) return notes;
    return [
      for (final n in notes)
        if (!n.read && keys.contains(n.key)) n.copyWith(read: true) else n,
    ];
  }

  /// 새 알림까지 읽지 않도록 누른 순간 목록에 있던 ID만 해당 기기에 보낸다.
  Future<void> markAllRead(List<Note> shown) async {
    final idsByMachine = <String?, List<int>>{};
    final reading = <String>{};
    for (final n in shown) {
      if (!n.read && _markingNotesRead.add(n.key)) {
        reading.add(n.key);
        (idsByMachine[n.machine] ??= []).add(n.id);
      }
    }
    _replies.clear();
    _editNotes((notes) => _withNotesRead(notes, reading));

    // Polling can still return the old unread flags until these writes finish.
    try {
      await Future.wait([
        for (final entry in idsByMachine.entries)
          Future.wait([
            PushBridge.withdraw(entry.key, entry.value),
            server.markNotesRead(ids: entry.value, machine: entry.key).catchError((Object _) {}),
          ]),
      ]);
    } finally {
      _markingNotesRead.removeAll(reading);
    }
  }

  /// 하나만 읽음 — 눌러서 그 학생 화면으로 갔거나 페이지를 열었을 때.
  Future<void> markRead(Note n) async {
    _editNotes(
      (l) => [for (final x in l) x.key == n.key ? x.copyWith(read: true) : x],
    );
    unawaited(PushBridge.withdraw(n.machine, [n.id]));
    try {
      await server.markNotesRead(ids: [n.id], machine: n.machine);
    } catch (_) {}
  }

  /// 옆으로 밀어 지움. 목록에서 먼저 빼야 Dismissible 이 빈 자리를 안 찾는다 —
  /// 서버가 늦거나 실패하면 다음 폴링에 되돌아온다.
  Future<void> deleteNote(Note n) async {
    _replies.remove(n.key);
    _editNotes(
      (l) => [
        for (final x in l)
          if (x.key != n.key) x,
      ],
    );
    try {
      await server.deleteNotes(ids: [n.id], machine: n.machine);
    } catch (_) {}
  }

  /// 쪽지의 pane 을 지금 목록에서 찾는다 — 닫혔으면 null.
  Pane? paneOfNote(Note n) {
    for (final s in sections) {
      if (s.route != n.machine) continue;
      for (final r in s.rooms) {
        for (final p in r.panes) {
          if (n.matchesPane(p)) return p;
        }
      }
    }
    return null;
  }

  /// 데스크톱 방 안 순서와 같다 — 내 차례 → 하는 중 → 쉬는 중.
  static int _rank(Pane p) => p.needsYou ? 0 : (p.isBusy ? 1 : 2);

  @visibleForTesting
  static List<HubRoom> rooms(
    List<Pane> panes,
    List<String> labels, [
    List<WindowLayout> layouts = const [],
  ]) {
    final byWindow = <int, List<Pane>>{};
    for (final p in panes) {
      // 되살리기 목록의 pane 은 어느 방에도 없다 — 1번방에 끼워 넣지 않는다.
      if (p.closed) continue;
      // 거울(다른 기기 방의 보기 창)은 몸통이 저쪽이라 저쪽 기기 절에 따로 온다 —
      // 여기 실으면 맥북 학생이 맥미니 절에, 맥미니 학생이 맥북 절에 겹쳐 뜬다(09-17).
      if (p.mirrorOf != null && p.mirrorOf!.isNotEmpty) continue;
      // 창 밖 셸은 창 번호가 없어 0 으로 읽힌다 — 첫 방에 섞이지 않게 [webShells] 로 뺀다.
      if (p.isWebShell) continue;
      byWindow.putIfAbsent(p.window, () => []).add(p);
    }
    final layoutOf = {for (final l in layouts) l.idx: l};
    final windows = byWindow.keys.toList()..sort();
    final titles = <String, int>{};
    return windows.map((w) {
      final layout = layoutOf[w];
      final title = switch (layout?.title) {
        final value? when value.isNotEmpty => value,
        _ when w < labels.length && labels[w].isNotEmpty => labels[w],
        _ => '방 ${w + 1}',
      };
      final occurrence = titles.update(title, (count) => count + 1, ifAbsent: () => 0);
      return HubRoom(
        title: title,
        preferenceKey: '$occurrence:$title',
        rects: layout?.rects ?? const [],
        aspect: layout?.aspect,
        panes: byWindow[w]!
          ..sort((a, b) {
            final r = _rank(a).compareTo(_rank(b));
            return r != 0 ? r : a.name.compareTo(b.name);
          }),
      );
    }).toList();
  }

  /// 창 밖 셸 — 방 안 순서처럼 내 차례·하는 중을 앞에.
  @visibleForTesting
  static List<Pane> webShells(List<Pane> panes) => [
    for (final p in panes)
      if (p.isWebShell && !p.closed && (p.mirrorOf ?? '').isEmpty) p,
  ]..sort((a, b) => _rank(a).compareTo(_rank(b)));

  @override
  void dispose() {
    _disposed = true;
    HubPrefs.arrived.removeListener(_wearLook);
    stop();
    super.dispose();
  }
}
