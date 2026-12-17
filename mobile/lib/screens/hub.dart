import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../app_release.dart';
import '../approvals.dart';
import '../connection.dart';
import '../background_grace.dart';
import '../hub_activity.dart';
import '../hub_model.dart';
import '../conversation_cache.dart';
import '../hub_actions.dart';
import '../hub_prefs.dart';
import '../hub_snapshot.dart';
import '../look.dart';
import '../machine_look.dart';
import '../server.dart';
import '../shared_rooms_repository.dart';
import '../status_style.dart';
import '../student_art.dart';
import '../student_walk.dart';
import '../twins_loading.dart';
import '../weather/card.dart';
import '../weather/model.dart';
import '../weather/scene.dart';
import '../wide_layout.dart';
import 'activity_list.dart';
import 'controls.dart';
import 'notes_sheet.dart';
import 'offline_hub.dart';
import 'palette.dart';
import 'pane_actions.dart';
import 'settings.dart';
import 'settings_look.dart';
import 'shared_rooms.dart';
import 'terminal.dart';
import 'desktop_tools.dart';
import 'desktop_controls.dart';
import 'hub_device_drag.dart';
import 'hub_drag.dart';
import 'hub_order.dart';

export '../machine_look.dart' show parseHexColor;

part 'hub_interactions.dart';

/// 첫 화면 — 기계·방별 학생 목록. 기다리는 학생이 맨 위에 선다.
class HubScreen extends StatefulWidget {
  const HubScreen({
    super.key,
    required this.server,
    required this.onChangeAddress,
    this.prefs,
    this.shared,
    this.snapshots,
    this.offline = false,
    this.connection,
  });

  final Server server;
  final Future<void> Function() onChangeAddress;

  /// 닿는 데스크톱이 없다 — 지난 목록만 흐리게 보이고, 학생을 누르면 저장한 대화를 연다. 연결이 서면 새 허브로 바뀐다.
  final bool offline;

  /// 계정 연결 — 끊긴 허브의 띠·계정 시트가 로그인 상태·기기 목록·다시 확인을 여기서 읽는다.
  final ConnectionController? connection;

  /// 지난 목록 저장소. 없으면 앱 전체의 것.
  final HubSnapshots? snapshots;

  /// 계정의 공유방 — 기기 목록과 별도 묶음으로 아래에 선다. 옛 주소 연결이면 없다.
  final SharedRoomsRepository? shared;

  /// 보기 설정 저장소. 없으면(테스트) 고른 것이 이 화면에서만 산다.
  final HubPrefs? prefs;

  /// 새 판을 묻지 못했거나(끊김·관리자 아님) 붙들어 주지 않는 옛 관문이면 이만큼 쉬고 다시 묻는다.
  static const releaseRetry = Duration(seconds: 30);

  /// 새 판 띠를 두는 시간 — 놓쳐도 설정 「앱 판」 줄이 같은 판을 늘 보인다.
  static const releaseOffer = Duration(seconds: 12);

  @override
  State<HubScreen> createState() => _HubScreenState();
}

class _HubScreenState extends State<HubScreen> with HubInteractions implements PaletteHost {
  late final HubModel _model = HubModel(
    widget.server,
    prefs: widget.prefs,
    snapshots: widget.snapshots,
    offline: widget.offline,
  );
  @override
  HubModel get hubModel => _model;

  /// 목록과 기기 색표 — 색표는 관문 기준 기기 설정에서 따로 온다. 승인 요청은 활동 보기의 물음 미리보기 재료.
  late final Listenable _shown = Listenable.merge([_model, machineLooks, ApprovalCenter.instance, newRoomBusy]);

  /// 본문이 지도 대신 활동 묶음 목록이다(design.md 「허브 활동 보기」). 이 화면이 사는 동안만 기억한다.
  bool _activity = false;

  /// 찾기 판에서 방으로 갈 때 굴릴 자리 — 기기 안 방 차례로 잡아 같은 이름 방이 둘이어도 겹치지 않는다.
  final Map<(String, int), GlobalKey> _roomKeys = {};

  @override
  void initState() {
    super.initState();
    PaletteHost.current = this;
    BackgroundGrace.instance.addListener(_graceChanged);
    _model.addListener(_warmConversations);
    _model.start();
    _warmConversations();
    if (!widget.offline) unawaited(_watchReleases());
  }

  void _warmConversations() {
    ConversationCache.of(widget.server).warm([
      for (final section in _model.visible.where((s) => s.online))
        for (final room in section.rooms) ...room.panes,
    ]);
  }

  /// 이 실행에서 이미 알린 빌드 — 앱으로 돌아올 때마다 같은 판을 또 알리지 않는다.
  String? _offered;

  // 앞에 있는 동안 관문의 「판이 바뀌면 곧바로 답하는」 길에 늘 하나 매달려 있다 — 쓰는 중에 올라온 판도 그 순간 알린다.
  /// 지금 도는 지켜보기의 번호 — 뒤로 가면 올려 앞 것을 멈춘다.
  int _releaseRun = 0;
  Timer? _releaseNap;
  Completer<void>? _releaseWake;

  Future<void> _watchReleases() async {
    _stopWatchingReleases();
    final run = ++_releaseRun;
    String? seen;
    while (mounted && run == _releaseRun) {
      final w = await widget.server.watchRelease(have: seen);
      if (!mounted || run != _releaseRun) return;
      if (w != null) {
        seen = w.release?.build ?? '';
        final r = w.release;
        if (r != null) _offerRelease(r);
      }
      if (w == null || !w.waits) {
        final nap = Completer<void>();
        _releaseWake = nap;
        _releaseNap = Timer(HubScreen.releaseRetry, nap.complete);
        await nap.future;
      }
    }
  }

  void _stopWatchingReleases() {
    _releaseRun++;
    _releaseNap?.cancel();
    _releaseNap = null;
    final wake = _releaseWake;
    _releaseWake = null;
    if (wake != null && !wake.isCompleted) wake.complete();
  }

  void _offerRelease(AppRelease r) {
    if (!r.newer || r.build == _offered) return;
    _offered = r.build;
    ScaffoldMessenger.of(context).showSnackBar(releaseBand(
      title: '새 판 ${r.version} 있어요',
      body: '빌드 ${r.build} · 설치하는 동안 앱이 잠깐 비켜서요',
      plain: '나중에',
      primary: '설치',
      duration: HubScreen.releaseOffer,
      onPressed: (label) {
        if (label == '설치' && mounted) unawaited(installRelease(context, r, from: '허브 띠'));
      },
    ));
  }

  @override
  void dispose() {
    if (identical(PaletteHost.current, this)) PaletteHost.current = null;
    BackgroundGrace.instance.removeListener(_graceChanged);
    _stopWatchingReleases();
    _model.removeListener(_warmConversations);
    _model.dispose();
    super.dispose();
  }

  /// 다른 앱에 다녀오는 동안은 목록 받기·롱폴을 그대로 둔다 — 그 시간이 다 됐을 때만 닫는다.
  void _graceChanged() {
    if (BackgroundGrace.instance.live) {
      _model.start();
      if (!widget.offline) unawaited(_watchReleases());
    } else {
      _model.stop();
      _stopWatchingReleases();
    }
  }

  @override
  void _open(Pane pane) {
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => TerminalScreen(server: widget.server, pane: pane),
      ),
    );
  }

  @override
  Future<void> _paneSheet(HubSection s, HubRoom room, Pane p) => showPaneSheet(
    context,
    server: widget.server,
    room: room,
    rooms: s.rooms,
    pane: p,
    machine: s.route,
    onOpen: _open,
    onChanged: _model.refresh,
    onHide: () => _hidePanes([p]),
    onSelect: () => _select([p]),
    onSubagents: () => _showSubagents(p),
  );

  Future<void> _roomSheet(HubSection s, HubRoom room) => showRoomSheet(
    context,
    server: widget.server,
    room: room,
    machine: s.route,
    onChanged: _model.refresh,
    onHide: () => _hidePanes(room.panes),
  );

  Future<void> _newRoom(HubSection s) => newRoom(
    context,
    server: widget.server,
    machine: s.route,
    onChanged: _model.refresh,
    deviceName: _deviceName(s),
    onOpen: _open,
  );

  void _openAccount() {
    final connection = widget.connection;
    if (connection == null) return;
    unawaited(showAccountSheet(context, connection: connection, shared: widget.shared));
  }

  void _openFrozen(Pane pane) => unawaited(openFrozenPane(context, widget.server, pane));

  void _openSettings() {
    final navigator = Navigator.of(context);
    final connection = widget.connection;
    final session = widget.server.account;
    navigator.push(
      MaterialPageRoute<void>(
        builder: (_) => SettingsScreen(
          server: widget.server,
          onChangeAddress: widget.onChangeAddress,
          requestDeletion: connection == null || session == null
              ? null
              : (receipt, password) => connection.requestAccountDeletion(session, receipt, password),
          onAccountDeleted: connection == null || session == null
              ? null
              : (status) async {
                  navigator.popUntil((route) => route.isFirst);
                  await connection.accountDeleted(session, status);
                },
        ),
      ),
    );
  }

  /// 새로 고치는 중 — 앱바 쌍둥이가 뛴다.
  bool _refreshing = false;

  Future<void> _refresh() async {
    setState(() => _refreshing = true);
    try {
      await (widget.offline ? (widget.connection?.retry() ?? Future<void>.value()) : _model.refresh());
    } finally {
      if (mounted) setState(() => _refreshing = false);
    }
  }

  /// 허브 위에 쌓인 화면(칸 화면·설정)을 걷어 허브로 — 찾기 판은 칸 화면에서도 열린다.
  void _toHub() {
    final mine = ModalRoute.of(context);
    if (mine != null && !mine.isCurrent) Navigator.of(context).popUntil((r) => r == mine);
  }

  void _openFromPalette(Pane p, {required bool online}) {
    _toHub();
    online ? _open(p) : _openFrozen(p);
  }

  /// 찾기 판에서 고른 방까지 — 활동 보기면 지도로, 기기 보기에 빠졌거나 접혔으면 펴고 굴린다.
  Future<void> _goToRoom(HubSection s, int index) async {
    final glide = Look.still(context) ? Duration.zero : const Duration(milliseconds: 320);
    _toHub();
    _setActivity(false);
    if (!_model.visible.any((v) => v.layoutKey == s.layoutKey)) {
      await _model.setView(_model.view.copyWith(clearMachine: true));
    }
    if (_model.view.isFolded(s.machine)) await _model.toggleFold(s);
    final rooms = _model.orderedRooms(s);
    if (index < rooms.length && _model.view.isRoomFolded(s.layoutKey, rooms[index].layoutKey)) {
      await _model.toggleRoomFold(s, rooms[index]);
    }
    final spot = _roomKeys.putIfAbsent((s.layoutKey, index), GlobalKey.new);
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || !_hubScroll.hasClients) return;
    // 목록은 보이는 기기 묶음만 짓는다 — 아직 안 지은 방이면 위에서부터 한 화면씩 내려가며 찾는다.
    if (spot.currentContext == null) {
      _hubScroll.jumpTo(0);
      for (var i = 0; i < 40 && mounted && spot.currentContext == null; i++) {
        final pos = _hubScroll.position;
        if (pos.pixels >= pos.maxScrollExtent) break;
        _hubScroll.jumpTo(math.min(pos.pixels + pos.viewportDimension * 0.8, pos.maxScrollExtent));
        await WidgetsBinding.instance.endOfFrame;
      }
    }
    final target = spot.currentContext;
    if (target == null || !target.mounted) return;
    await Scrollable.ensureVisible(
      target,
      alignment: 0.02,
      duration: glide,
      curve: Curves.easeOutCubic,
    );
  }

  /// [key] 는 `Pane.viewKey` — 옛 `Pane.id`(`%N`)도 기기 사이에 하나뿐이면 받는다.
  ({HubSection section, HubRoom? room, Pane pane})? _paneByKey(String key) {
    final byId = <({HubSection section, HubRoom? room, Pane pane})>[];
    for (final s in _model.orderedSections) {
      for (final (room, p) in [
        for (final r in s.rooms) for (final p in r.panes) (r, p),
        for (final p in s.webShells) (null, p),
      ]) {
        if (p.viewKey == key) return (section: s, room: room, pane: p);
        if (p.id == key) byId.add((section: s, room: room, pane: p));
      }
    }
    return byId.length == 1 ? byId.single : null;
  }

  @override
  List<PaletteItem> paletteItems({String? paneKey}) {
    final view = _model.view;
    final hidden = view.hidden;
    final items = <PaletteItem>[];
    final here = paneKey == null ? null : _paneByKey(paneKey);
    if (here != null && here.section.online && here.room != null) {
      final (s, room, p) = (here.section, here.room!, here.pane);
      items.add(PaletteItem(
        group: PaletteGroup.pane,
        title: '칸 메뉴',
        subtitle: '옆에 칸 추가 · 자리 바꾸기 · PC에서 보기 · 닫기',
        keywords: 'pane 분할 옮기기 이동 크기 비율 닫기 에이전트 시작 숨기기',
        icon: Icons.more_horiz,
        run: () => showPaneSheet(
          context,
          server: widget.server,
          room: room,
          rooms: s.rooms,
          pane: p,
          machine: s.route,
          onOpen: (q) => _openFromPalette(q, online: true),
          onChanged: _model.refresh,
          onHide: () => _hidePanes([p]),
          onSubagents: () => _showSubagents(p),
        ),
      ));
    }
    PaletteItem act(String title, IconData icon, FutureOr<void> Function() run,
            {String? subtitle, String keywords = '', bool checked = false}) =>
        PaletteItem(
          group: PaletteGroup.action,
          title: title,
          subtitle: subtitle,
          keywords: keywords,
          icon: icon,
          checked: checked,
          run: run,
        );
    if (!widget.offline) {
      items.add(_activity
          ? act('지도로 돌아가기', Icons.map_outlined, () {
              _toHub();
              _setActivity(false);
            }, keywords: '활동 지도')
          : act('활동 보기', Icons.pending_actions_outlined, () {
              _toHub();
              _setActivity(true);
            }, subtitle: '답을 기다리는 칸 · 일하는 칸 · 안 본 답', keywords: '기다림 승인 질문 하는 중'));
      items.add(act(
        '캐릭터 쪽지',
        Icons.notifications_outlined,
        () => NotesSheet.show(context, model: _model, server: widget.server, onOpen: (q) => _openFromPalette(q, online: true)),
        subtitle: _model.unread > 0 ? '안 읽은 쪽지 ${_model.unread}' : null,
        keywords: '알림 종 끝냄 막힘 답',
      ));
    }
    void setView(HubView next) {
      _toHub();
      _setActivity(false);
      unawaited(_model.setView(next));
    }
    for (final (shape, label, icon) in [
      (HubShape.both, '지도와 목록', Icons.view_quilt_outlined),
      (HubShape.list, '목록만', Icons.view_list_outlined),
      (HubShape.map, '지도만', Icons.map_outlined),
    ]) {
      items.add(act('보기 · $label', icon, () => setView(view.copyWith(shape: shape)),
          keywords: '모양', checked: view.shape == shape));
    }
    items.add(act('기기 보기 · 전체', Icons.devices_outlined, () => setView(view.copyWith(clearMachine: true)),
        keywords: '기기 따라가기', checked: view.machine == null));
    for (final s in _model.orderedSections) {
      final label = s.machine ?? '';
      items.add(act('기기 보기 · ${_deviceName(s)}', Icons.devices_outlined, () => setView(view.copyWith(machine: label)),
          keywords: '기기 따라가기', checked: view.machine == label));
    }
    if (_model.sections.length > 1 || _model.sections.any((s) => s.rooms.length > 1)) {
      items.add(act('목록 순서', Icons.swap_vert, () => HubOrderSheet.show(context, _model), keywords: '정렬 차례 기기 방'));
    }
    if (hidden.isNotEmpty) {
      items.add(act('숨긴 칸 다시 보이기', Icons.visibility_outlined, () {
        _toHub();
        _showHidden();
      }, keywords: '숨김'));
    }
    items.add(act('목록 새로 고침', Icons.refresh, _refresh, keywords: '다시 받기'));
    if (widget.offline) {
      items.add(act('계정·연결', Icons.manage_accounts_outlined, _openAccount, keywords: '로그인 기기 저장한 대화'));
    } else {
      items.add(act('설정', Icons.settings_outlined, _openSettings, keywords: '계정 기기 앱'));
      items.add(act('외형', Icons.palette_outlined, () {
        unawaited(Navigator.of(context).push(MaterialPageRoute<void>(
          builder: (_) => LookSettingsScreen(server: widget.server),
        )));
      }, subtitle: '설정', keywords: '밝기 어둡게 다크 색 강조 모서리 날씨 테마'));
    }
    for (final s in _model.orderedSections.where((s) => s.online)) {
      final name = _deviceName(s);
      items.add(act('$name에 새 방', Icons.add, () => _newRoom(s), keywords: '방 만들기 창'));
      items.add(act('$name PC 기능', Icons.more_horiz, () {
        unawaited(openDesktopTools(context, server: widget.server, machine: s.route, title: name));
      }, keywords: '화면 거울 개발 서버 브라우저'));
    }
    for (final s in _model.orderedSections) {
      final device = _deviceName(s);
      for (final (room, p) in [
        for (final r in _model.orderedRooms(s)) for (final p in r.panes) (roomName(r.title), p),
        for (final p in s.webShells) ('창 밖 셸', p),
      ]) {
        if (p.closed || hidden.contains(p.viewKey)) continue;
        items.add(PaletteItem(
          group: PaletteGroup.session,
          title: p.rowTitle,
          subtitle: [room, device, if (!s.online) '끊김'].join(' · '),
          keywords: [p.displayName, p.mapTitle, p.cwd, ?p.branch, ?p.slug, p.statusWord].join(' '),
          pane: p,
          server: widget.server,
          attention: s.online && p.needsYou,
          run: () => _openFromPalette(p, online: s.online),
        ));
      }
    }
    for (final s in _model.orderedSections) {
      final device = _deviceName(s);
      for (final (i, r) in _model.orderedRooms(s).indexed) {
        final cut = r.title.indexOf(' · ');
        items.add(PaletteItem(
          group: PaletteGroup.room,
          title: roomName(r.title),
          subtitle: [device, if (cut >= 0) r.title.substring(cut + 3)].join(' · '),
          icon: Icons.meeting_room_outlined,
          run: () => _goToRoom(s, i),
        ));
      }
    }
    return items;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _shown,
    builder: (context, _) {
      final theme = Theme.of(context);
      return TwinBackdrop(
        child: Scaffold(
          backgroundColor: Colors.transparent,
          appBar: AppBar(
            backgroundColor: Colors.transparent,
            // 제목 글자 없이 쌍둥이 표 — 목록이 학생이라는 것은 화면이 말한다(2026-10-01).
            title: TwinsMark(
              hopping: _refreshing || _model.showingCached || widget.connection?.phase == ConnectionPhase.checking,
            ),
            actions: [
              // 끊긴 허브엔 데스크톱이 받아야 하는 쪽지를 달지 않는다. 설정 자리는 계정·기기 시트(저장한 대화 입구 포함)다.
              if (widget.offline) ...[
                _ViewMenu(model: _model),
                IconButton(
                  tooltip: '계정·연결',
                  onPressed: _openAccount,
                  icon: const Icon(Icons.manage_accounts_outlined),
                ),
              ] else ...[
              // 종 = 사람에게 간 알림(고를 것·끝냄)의 기록. 배지는 안 읽은 쪽지 수(2026-09-08 지시 —
              // 전엔 기다리는 학생 수만 세고 눌러도 아무것도 없었다).
              IconButton(
                tooltip: '캐릭터 쪽지',
                onPressed: () => NotesSheet.show(
                  context,
                  model: _model,
                  server: widget.server,
                  onOpen: _open,
                ),
                icon: AnimatedSwitcher(
                  duration: const Duration(milliseconds: 280),
                  transitionBuilder: (child, anim) => ScaleTransition(
                    scale: CurvedAnimation(
                      parent: anim,
                      curve: Curves.easeOutBack,
                    ),
                    child: child,
                  ),
                  child: _model.unread > 0
                      ? Badge.count(
                          key: ValueKey(_model.unread),
                          count: _model.unread,
                          backgroundColor: StatusStyle.attention,
                          textColor: Colors.white,
                          child: const Icon(Icons.notifications_rounded),
                        )
                      : const Icon(
                          Icons.notifications_outlined,
                          key: ValueKey(0),
                        ),
                ),
              ),
              _ViewMenu(model: _model),
              IconButton(
                onPressed: _openSettings,
                icon: const Icon(Icons.settings_outlined),
                tooltip: '설정',
              ),
              ],
            ],
          ),
          body: Stack(
            fit: StackFit.expand,
            children: [
              WeatherScene(
                child: Listener(
                  onPointerDown: _devicePointerEvent,
                  onPointerMove: _devicePointerEvent,
                  onPointerUp: _devicePointerEvent,
                  onPointerCancel: _devicePointerEvent,
                  child: _body(theme),
                ),
              ),
              // 지난번 목록을 먼저 그렸다 — 새 목록이 닿을 때까지 위에 얇게 「확인 중」.
              if (_model.showingCached)
                const Positioned(top: 0, left: 0, right: 0, child: TwinBar()),
              if (_manipulating)
                const Positioned(top: 0, left: 0, right: 0, child: LinearProgressIndicator()),
              if (!_actionDock)
                Positioned(
                  right: Look.pagePad,
                  bottom: Look.pagePad,
                  child: SafeArea(
                    child: _HubDock(
                      onSearch: () => unawaited(showPalette(context)),
                      // 끊긴 허브는 지금 일을 모른다 — 찾기만 둔다.
                      onActivity: widget.offline ? null : () => _setActivity(!_activity),
                      activity: _activity,
                      waiting: !widget.offline && anyoneWaiting(_model.visible, _model.view.hidden),
                    ),
                  ),
                ),
              if (_actionDock)
                Positioned(left: 12, right: 12, bottom: 8, child: SafeArea(
                  child: HubActionDock(
                    count: _chosenPanes.length, drag: _dragData, busy: _manipulating,
                    onAction: _dropAction,
                    onCancel: () { _dragEnd(); setState(_chosen.clear); },
                  ),
                )),
            ],
          ),
        ),
      );
    },
  );

  /// 칸을 끌거나 고르는 중 — 아래 동작 판이 떠 있을 자리라 찾기·활동 단추는 비킨다.
  bool get _actionDock => _dragData != null || _chosen.isNotEmpty;

  void _setActivity(bool on) {
    if (on == _activity) return;
    setState(() => _activity = on);
    if (_hubScroll.hasClients) _hubScroll.jumpTo(0);
  }

  String _deviceName(HubSection s) =>
      machineName(s.machine ?? _model.rootName ?? '이 기계', route: s.route, local: s.machine == null);

  /// 그 칸에서 열린 원격 승인 요청의 한 줄 — 활동 줄의 물음 미리보기.
  String? _approvalLine(Pane p) {
    final center = ApprovalCenter.instance;
    for (final a in center.pending) {
      if (!a.isSecret && center.fromPane(a, pane: p.id, machine: p.machine)) return a.headline;
    }
    return null;
  }

  Widget _body(ThemeData theme) {
    final sections = _model.visible;
    final shape = _model.view.shape;
    final children = <Widget>[];
    if (_model.view.hidden.isNotEmpty && !_activity) {
      children.add(TextButton.icon(
        key: const Key('hub-hidden'),
        onPressed: _showHidden, icon: const Icon(Icons.visibility_off_outlined),
        label: Text('숨긴 칸 ${_allHubPanes.where((p) => _model.view.hidden.contains(p.viewKey)).length}개 · 다시 보이기'),
      ));
    }
    if (widget.offline && widget.connection != null) {
      children.add(OfflineBand(connection: widget.connection!, onOpen: _openAccount));
    }
    if (_model.error != null) {
      children.add(ErrorBand(text: _model.error!, onRetry: _refresh));
    }
    if (sections.isEmpty && _model.error == null) {
      children.add(
        const Padding(
          padding: EdgeInsets.only(top: Look.groupGap * 2),
          child: TwinsLoading(label: '캐릭터 목록을 받는 중', size: Look.twinsSmall),
        ),
      );
    }
    if (_activity && !widget.offline && sections.isNotEmpty) {
      children.add(ActivityBoard(
        server: widget.server,
        groups: activityGroups(
          sections,
          notes: _model.notes,
          hidden: _model.view.hidden,
          now: DateTime.now(),
          approvalLine: _approvalLine,
        ),
        deviceName: _deviceName,
        onOpen: _tapPane,
        onBack: () => _setActivity(false),
      ));
    } else {
      for (final s in sections) {
        children.add(_deviceBlock(s, sections, _sectionParts(s, theme, shape)));
      }
      if (widget.shared case final shared?) children.add(_SharedSection(repository: shared));
    }
    // 당기면 쌍둥이가 내려온다 — 머티리얼 빙글이 대신(design.md 「쌍둥이 결」).
    return CustomScrollView(
      key: _scrollViewport,
      controller: _hubScroll,
      physics: twinsScroll,
      slivers: [
        twinsRefreshSliver(_refresh),
        SliverPadding(
          padding: EdgeInsets.fromLTRB(
            Look.pagePad,
            0,
            Look.pagePad,
            hubListBottom(actionDock: _actionDock),
          ),
          sliver: SliverList.list(children: children),
        ),
      ],
    );
  }
  /// 기기 하나 — 머리글·디스크 경고·방 묶음. 접혔으면 머리글까지만.
  List<Widget> _sectionParts(HubSection s, ThemeData theme, HubShape shape) {
    final parts = <Widget>[];
    final title = s.machine ?? _model.rootName ?? '이 기계';
    final tint = machineColor(title, local: s.machine == null);
    final icon = machineIcon(title);
    final folded = _model.view.isFolded(s.machine);
    final name = _deviceName(s);
    final making = newRoomBusy.value.contains(s.route ?? '');
    _SectionHeader header({bool bare = false}) => _SectionHeader(
      title: name,
      icon: icon,
      color: tint,
      root: s.machine == null,
      online: s.online,
      seenAt: s.seenAt,
      checking: widget.offline && widget.connection?.phase == ConnectionPhase.checking,
      folded: folded,
      count: s.studentCount,
      bare: bare,
      onTap: bare ? null : () => _model.toggleFold(s),
      onAdd: s.online && !bare ? () => _newRoom(s) : null,
      adding: making,
      onScreen: s.online && !bare
          ? () => openDesktopTools(context, server: widget.server, machine: s.route, title: name)
          : null,
    );
    parts.add(_dragDevice(s, header(), header(bare: true)));
    final disk = s.online ? _model.diskOf(s.machine == null ? null : s.route) : null;
    if (disk != null) parts.add(_DiskWarning(disk: disk));
    if (folded) return parts;
    if (s.online && s.rooms.isEmpty) {
      parts.add(
        TwinsNotice(
          text: '아직 캐릭터가 없어요',
          action: FilledButton.icon(
            onPressed: making ? null : () => _newRoom(s),
            icon: const Icon(Icons.add, size: Look.iconSize),
            label: const Text('새 방'),
          ),
        ),
      );
    }
    // 아이패드·가로 화면에선 방 상자가 여러 열로 선다 — 한 방이 화면 폭을 다 먹으면
    // 한 칸짜리 방의 지도가 화면 반을 차지한다.
    final rooms = <Widget>[];
    for (final (roomIndex, sourceRoom) in _model.orderedRooms(s).indexed) {
      final roomFolded = _model.view.isRoomFolded(s.layoutKey, sourceRoom.layoutKey);
      final room = sourceRoom.visible(_model.view.hidden);
      if (room.panes.isEmpty && sourceRoom.panes.isNotEmpty) continue;
      final inside = <Widget>[
        _RoomHeader(
          title: room.title,
          icon: icon,
          color: tint,
          folded: roomFolded,
          onFold: () => _model.toggleRoomFold(s, sourceRoom),
          onMenu: s.online ? () => _roomSheet(s, sourceRoom) : () => explainOffline(context, '방을 고칠'),
        ),
      ];
      final hasMap = !roomFolded && room.rects.isNotEmpty && shape != HubShape.list;
      if (hasMap) {
        inside.add(
          _MiniMap(
            server: widget.server,
            room: room,
            // 끊긴 방은 끌기·고르기 없이 누르면 저장한 대화 — 닿지 않는 기기에 화면을 열지 않는다.
            onOpen: !s.online ? _openFrozen : _tapPane,
            wrapPane: s.online ? (p, child) => _wrapPane(p, child, online: true) : null,
            onSubagents: _showSubagents,
          ),
        );
      }
      // 「지도만」이라도 지도를 못 그리는 방(옛 서버)은 목록으로 — 학생이 사라지면 안 된다.
      if (!roomFolded && !(shape == HubShape.map && hasMap)) {
        for (final (i, p) in room.panes.indexed) {
          inside.add(
            Appear(
              key: ValueKey('tile-${p.machine}-${p.id}'),
              delayIndex: i,
              child: s.online
                  ? _wrapPane(p, _PaneTile(server: widget.server, pane: p, onTap: () => _tapPane(p)), online: true)
                  : _PaneTile(server: widget.server, pane: p, online: false, onTap: () => _openFrozen(p)),
            ),
          );
        }
      }
      final content = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: inside,
      );
      rooms.add(
        _RoomBox(
          key: ValueKey((s.layoutKey, sourceRoom.layoutKey)),
          spot: _roomKeys.putIfAbsent((s.layoutKey, roomIndex), GlobalKey.new),
          child: roomFolded ? content : WeatherCard(
            id: 'room:${s.machine ?? ''}|${room.title}',
            mood: moodOf(
              room.panes.map(
                (p) => weatherMood(StatusStyle.of(p, theme.colorScheme).mood),
              ),
            ),
            child: content,
          ),
        ),
      );
    }
    // 웹 터미널·도구가 연 셸은 데스크톱 방 밖에 산다 — 첫 방에 섞으면 정체 모를 「셸」로 보인다.
    final webShells = s.webShells.where((p) => !_model.view.hidden.contains(p.viewKey)).toList();
    if (webShells.isNotEmpty) {
      rooms.add(
        _RoomBox(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _RoomHeader(
                title: '창 밖 셸 · 데스크톱 창에 없는 셸',
                icon: icon,
                color: tint,
              ),
              for (final (i, p) in webShells.indexed)
                Appear(
                  key: ValueKey('web-${p.machine}-${p.id}'),
                  delayIndex: i,
                  child: _PaneTile(
                    server: widget.server,
                    pane: p,
                    onTap: s.online ? () => _open(p) : () => _openFrozen(p),
                  ),
                ),
            ],
          ),
        ),
      );
    }
    if (rooms.isNotEmpty) {
      final board = Masonry(children: rooms);
      parts.add(s.online ? board : Opacity(key: ValueKey('stale-${s.route ?? ''}'), opacity: Look.staleFade, child: board));
    }
    return parts;
  }
}

/// 허브 목록 맨 아래 여백 — 떠 있는 찾기·활동 단추 판(또는 끌기·고르기 동작 판)이 마지막 줄을 가리지 않게.
double hubListBottom({required bool actionDock}) =>
    Look.groupGap + (actionDock ? 160 : Look.dockButton + Look.dockPad * 2 + Look.pagePad);

/// 허브 아래 오른편에 떠 있는 찾기·활동 단추(design.md 「허브 떠 있는 단추」).
class _HubDock extends StatelessWidget {
  const _HubDock({
    required this.onSearch,
    this.onActivity,
    this.activity = false,
    this.waiting = false,
  });

  final VoidCallback onSearch;
  final VoidCallback? onActivity;
  final bool activity;

  /// 답을 기다리는 칸이 있다 — 활동 단추에 주의색 점.
  final bool waiting;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tone = TwinTone.of(context);
    Widget button({
      required Key key,
      required String tip,
      required IconData icon,
      required VoidCallback onPressed,
      bool on = false,
      bool dot = false,
    }) => SizedBox.square(
      dimension: Look.dockButton,
      child: IconButton(
        key: key,
        tooltip: tip,
        isSelected: on,
        onPressed: onPressed,
        style: IconButton.styleFrom(
          backgroundColor: on ? scheme.primary : Colors.transparent,
          foregroundColor: on ? scheme.onPrimary : scheme.onSurface,
        ),
        icon: Stack(
          clipBehavior: Clip.none,
          children: [
            Icon(icon, size: Look.iconSize),
            if (dot)
              Positioned(
                top: -Look.dockDot / 2,
                right: -Look.dockDot / 2,
                child: Container(
                  key: const Key('hub-activity-dot'),
                  width: Look.dockDot + 4,
                  height: Look.dockDot + 4,
                  decoration: BoxDecoration(
                    color: StatusStyle.attention,
                    shape: BoxShape.circle,
                    border: Border.all(color: on ? scheme.primary : tone.card, width: 2),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
    return DecoratedBox(
      decoration: tone.cardBox().copyWith(borderRadius: BorderRadius.circular(Look.dockButton)),
      child: Padding(
        padding: const EdgeInsets.all(Look.dockPad),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            button(key: const Key('hub-search'), tip: '찾기', icon: Icons.search, onPressed: onSearch),
            if (onActivity != null)
              button(
                key: const Key('hub-activity'),
                tip: activity ? '지도로 돌아가기' : (waiting ? '활동 보기 · 답을 기다리는 칸 있음' : '활동 보기'),
                icon: Icons.pending_actions_outlined,
                onPressed: onActivity!,
                on: activity,
                dot: waiting,
              ),
          ],
        ),
      ),
    );
  }
}

/// 앱바의 「보기」 메뉴 — 어느 기기를 따라갈지, 지도·목록 중 무엇을 볼지.
class _ViewMenu extends StatelessWidget {
  const _ViewMenu({required this.model});

  final HubModel model;

  @override
  Widget build(BuildContext context) {
    final view = model.view;
    // 고른 값은 기기 제 이름으로 적어 두고(보기 기억이 이름을 바꿔도 안 풀린다) 계정 이름으로 보인다.
    final machines = [
      for (final s in model.orderedSections)
        if (s.machine != null) (s.machine!, machineName(s.machine!, route: s.route)),
    ];
    final rootName = machineName(model.rootName ?? '이 기계', local: true);
    final current = view.machine == null
        ? '전체'
        : (view.machine!.isEmpty
              ? rootName
              : machines.where((m) => m.$1 == view.machine).firstOrNull?.$2 ?? view.machine!);
    return PopupMenuButton<VoidCallback>(
      tooltip: '보기',
      onSelected: (fn) => fn(),
      icon: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Icon(Icons.devices_outlined),
          const SizedBox(width: 4),
          Text(
            current,
            style: Theme.of(context).textTheme.labelLarge,
            overflow: TextOverflow.ellipsis,
          ),
        ],
      ),
      itemBuilder: (context) => [
        const PopupMenuItem(enabled: false, height: 32, child: Text('기기')),
        _pick('전체', view.machine == null, () {
          model.setView(view.copyWith(clearMachine: true));
        }),
        _pick(rootName, view.machine == '', () {
          model.setView(view.copyWith(machine: ''));
        }),
        for (final (label, name) in machines)
          _pick(name, view.machine == label, () {
            model.setView(view.copyWith(machine: label));
          }),
        const PopupMenuDivider(),
        const PopupMenuItem(enabled: false, height: 32, child: Text('모양')),
        _pick('지도와 목록', view.shape == HubShape.both, () {
          model.setView(view.copyWith(shape: HubShape.both));
        }),
        _pick('목록만', view.shape == HubShape.list, () {
          model.setView(view.copyWith(shape: HubShape.list));
        }),
        _pick('지도만', view.shape == HubShape.map, () {
          model.setView(view.copyWith(shape: HubShape.map));
        }),
        if (model.sections.length > 1 || model.sections.any((s) => s.rooms.length > 1)) ...[
          const PopupMenuDivider(),
          PopupMenuItem<VoidCallback>(
            value: () => HubOrderSheet.show(context, model),
            child: const Text('목록 순서'),
          ),
        ],
      ],
    );
  }

  PopupMenuEntry<VoidCallback> _pick(
    String label,
    bool checked,
    VoidCallback fn,
  ) => CheckedPopupMenuItem<VoidCallback>(
    value: fn,
    checked: checked,
    child: Text(label),
  );
}

/// 기기 머리글 — 기기색 물 동그라미 안 아이콘 · 이름(16/600) · 「기준 기기 · N명」 두 줄과 그 아래 기기색 2px 알약 선.
/// 데스크톱 사이드바 기기 머리(기기색 아이콘 + 굵은 이름 + 사정 한 줄)와 같은 모양이고, 선이 기기 경계다 — 흐린 묶음
/// 제목 한 줄로는 어디서 다른 기기 학생이 시작하는지 안 보였다(2026-10-01 지적). 기준 기기 칸도 같은 머리를 단다.
/// 기기 머리 밑 디스크 경고 — 문턱 아래(주의색)·곧 멈출 만큼(위험색). 캐시·앱 데이터는 지우지 않고 큰 곳만 알린다.
class _DiskWarning extends StatelessWidget {
  const _DiskWarning({required this.disk});

  final DiskStatus disk;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final tone = disk.critical ? scheme.error : StatusStyle.attention;
    final ink = disk.critical ? scheme.error : machineInk(StatusStyle.attention, scheme.surface);
    return Padding(
      padding: const EdgeInsets.only(bottom: Look.cardGap),
      child: Semantics(
        container: true,
        label: '${disk.headline}. ${disk.detail}',
        child: Container(
          padding: const EdgeInsets.all(Look.cardPad),
          decoration: BoxDecoration(
            color: tone.withValues(alpha: 0.10),
            borderRadius: BorderRadius.circular(Look.radius),
            border: Border.all(color: tone.withValues(alpha: 0.55), width: Look.border),
          ),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(Icons.warning_amber_rounded, size: Look.iconSize, color: ink),
              const SizedBox(width: Look.cardGap),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      disk.headline,
                      style: theme.textTheme.titleSmall?.copyWith(
                        fontSize: Look.body,
                        fontWeight: FontWeight.w700,
                        color: ink,
                      ),
                    ),
                    const SizedBox(height: Look.rowGap * 2),
                    Text(
                      disk.detail,
                      style: theme.textTheme.bodySmall?.copyWith(
                        fontSize: Look.sub,
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _SectionHeader extends StatelessWidget {
  const _SectionHeader({
    required this.title,
    required this.icon,
    required this.color,
    this.root = false,
    this.online = true,
    this.folded = false,
    this.count = 0,
    this.onTap,
    this.onAdd,
    this.adding = false,
    this.onScreen,
    this.detail,
    this.seenAt,
    this.checking = false,
    this.addTip = '새 방',
    this.bare = false,
  });

  /// 끌 때 손가락을 따라오는 고스트 — 바깥 여백·누름 없이 머리 모양만.
  final bool bare;

  /// 끊긴 기기를 마지막으로 본 때 — 「끊김 · 15:32」.
  final DateTime? seenAt;

  /// 앱을 켜고 아직 데스크톱을 확인하는 중 — 끊겼다고 단정하지 않고 「확인 중 · 15:32」.
  final bool checking;

  final String title;
  final IconData icon;

  /// 기기가 아닌 묶음(공유방)의 둘째 줄. 없으면 기기 사정을 쓴다.
  final String? detail;
  final String addTip;

  /// 그 기기의 색 — 데스크톱 설정 「기기 색」 그대로.
  final Color color;

  /// 관문이 고른 기준 기기(주소가 가리키는 기기).
  final bool root;
  final bool online;
  final bool folded;
  final int count;

  /// 머리글 자체를 누르면 접고 편다. 「새 방」 단추는 자기 탭을 먼저 먹는다.
  final VoidCallback? onTap;

  /// 「새 방」 — 그 기계에 빈 창 하나. 안 닿는 기계엔 안 단다.
  final VoidCallback? onAdd;

  /// 그 기기에 새 방을 만드는 중 — 데스크톱이 창을 돌려줄 때까지 몇 초 걸려, 「+」를 돌려 두 번 누르지 않게 한다.
  final bool adding;

  /// 「화면 거울」 — 그 기기의 화면을 본다. 안 닿는 기계엔 안 단다.
  final VoidCallback? onScreen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final dim = scheme.onSurfaceVariant;
    final sub = theme.textTheme.bodySmall;
    final line = online ? color : scheme.outline;
    final wash = Color.alphaBlend(
      line.withValues(alpha: 0.16),
      theme.scaffoldBackgroundColor,
    );
    final face = Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              height: Look.row2 * math.max(1, MediaQuery.textScalerOf(context).scale(14) / 14),
              child: Row(
                children: [
                  Container(
                    width: Look.machineBadge,
                    height: Look.machineBadge,
                    decoration: BoxDecoration(
                      color: wash,
                      shape: BoxShape.circle,
                    ),
                    child: Icon(
                      icon,
                      size: Look.iconSize,
                      color: machineInk(line, wash),
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          title,
                          style: theme.textTheme.titleMedium,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                        const SizedBox(height: Look.rowGap),
                        Text.rich(
                          TextSpan(
                            children: [
                              if (detail != null)
                                TextSpan(text: detail)
                              else if (!online) ...[
                                TextSpan(
                                  text: checking ? '확인 중' : '끊김',
                                  style: checking ? null : TextStyle(color: scheme.error),
                                ),
                                TextSpan(text: ' · ${lastSeenLabel(seenAt)}'),
                              ]
                              else
                                TextSpan(
                                  text: '${root ? '기준 기기' : '연결됨'} · 캐릭터 $count',
                                ),
                            ],
                          ),
                          style: sub?.copyWith(color: dim),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ],
                    ),
                  ),
                  if (onScreen != null)
                    IconButton(
                      tooltip: 'PC 기능',
                      onPressed: onScreen,
                      icon: Icon(Icons.more_horiz, color: dim),
                    ),
                  if (onAdd != null)
                    IconButton(
                      key: adding ? const ValueKey('hub-add-busy') : null,
                      tooltip: adding ? '$addTip을 만드는 중' : addTip,
                      onPressed: adding ? null : onAdd,
                      icon: adding && !Look.still(context)
                          ? const SizedBox.square(
                              dimension: Look.iconSize,
                              child: CircularProgressIndicator(strokeWidth: 2),
                            )
                          : Icon(Icons.add, color: adding ? null : dim),
                    ),
                  AnimatedRotation(
                    turns: folded ? -0.25 : 0,
                    duration: const Duration(milliseconds: 160),
                    child: Icon(
                      Icons.expand_more,
                      size: Look.iconSize,
                      color: dim,
                    ),
                  ),
                ],
              ),
            ),
            Container(
              height: Look.twinBarH,
              decoration: BoxDecoration(
                color: line,
                borderRadius: BorderRadius.circular(Look.twinBarH),
              ),
            ),
          ],
        );
    if (bare) return face;
    return Padding(
      padding: EdgeInsets.only(
        top: Look.groupGap,
        bottom: folded ? 0 : Look.cardGap,
      ),
      child: InkWell(
        onTap: onTap,
        borderRadius: Look.corners,
        child: face,
      ),
    );
  }
}

/// 공유방 묶음 — 기기 목록 아래 따로 선다. 방을 보거나 참여해도 셸·창을 만들지 않는다(docs/shared-rooms.md).
class _SharedSection extends StatefulWidget {
  const _SharedSection({required this.repository});
  final SharedRoomsRepository repository;
  @override
  State<_SharedSection> createState() => _SharedSectionState();
}

class _SharedSectionState extends State<_SharedSection> {
  bool _folded = false;

  @override
  Widget build(BuildContext context) => SharedRoomsWatch(
    every: const Duration(seconds: 30),
    onTick: widget.repository.load,
    child: ListenableBuilder(
      listenable: widget.repository,
      builder: (context, _) {
        final repo = widget.repository;
        if (repo.locked) return const SizedBox.shrink();
        final scheme = Theme.of(context).colorScheme;
        final mine = repo.rooms.where((r) => r.owner).length;
        return Column(
          key: const Key('hub-shared-rooms'),
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _SectionHeader(
              title: '공유방',
              icon: Icons.groups_outlined,
              color: scheme.primary,
              folded: _folded,
              detail: repo.loading && repo.rooms.isEmpty ? '받는 중' : '내 방 $mine · 참여 ${repo.rooms.length - mine}',
              onTap: () => setState(() => _folded = !_folded),
              addTip: '새 공유방',
              onAdd: () => createSharedRoom(context, repo),
            ),
            if (!_folded)
              _RoomBox(
                child: Material(
                  type: MaterialType.transparency,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (repo.error != null && repo.rooms.isEmpty)
                        Padding(
                          padding: const EdgeInsets.all(Look.cardPad),
                          child: Text(repo.error!, style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.error)),
                        ),
                      for (final (i, r) in repo.rooms.indexed)
                        SharedRoomRow(tone: i, room: r, onTap: () => openSharedRoom(context, repo, r.id)),
                      SettingsRow(
                        tone: repo.rooms.length,
                        icon: Icons.login,
                        title: '초대 코드로 참여',
                        onTap: () => joinSharedRoom(context, repo),
                      ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    ),
  );
}

/// 방 하나 = 둥근 판 하나(쌍둥이 결). 날씨 유리가 판 모서리 밖으로 안 나가게 같은 모서리로 자른다.
class _RoomBox extends StatelessWidget {
  const _RoomBox({super.key, required this.child, this.spot});

  final Widget child;

  /// 찾기 판이 이 방까지 굴릴 때 잡는 자리.
  final GlobalKey? spot;

  @override
  Widget build(BuildContext context) => Container(
    key: spot,
    margin: const EdgeInsets.only(bottom: Look.cardGap),
    decoration: TwinTone.of(context).cardBox(),
    child: ClipRRect(borderRadius: Look.cardCorners, child: child),
  );
}

/// 방 제목 줄 44 — 기기색 아이콘 · 방 이름 15/600 · 경로 13 흐림. 서버는 「이름 · 경로」 한 줄로 준다.
/// 아이콘은 머리글이 화면 위로 지나간 뒤에도 어느 기기 방인지 말한다.
class _RoomHeader extends StatelessWidget {
  const _RoomHeader({
    required this.title,
    required this.icon,
    required this.color,
    this.onMenu,
    this.onFold,
    this.folded = false,
  });

  final String title;
  final IconData icon;
  final Color color;

  /// 방 메뉴(pane 추가·이름·닫기). 안 닿는 기계엔 안 단다.
  final VoidCallback? onMenu;
  final VoidCallback? onFold;
  final bool folded;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final cut = title.indexOf(' · ');
    final name = cut < 0 ? title : title.substring(0, cut);
    final path = cut < 0 ? '' : title.substring(cut + 3);
    return Container(
      height: Look.roomHeadH,
      padding: const EdgeInsets.only(left: Look.cardPad, right: 4),
      child: Row(
        children: [
          Icon(
            icon,
            size: Look.iconSize,
            color: machineInk(color, TwinTone.of(context).card),
          ),
          const SizedBox(width: 8),
          Flexible(
            child: Text(
              name,
              style: theme.textTheme.titleSmall,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          if (path.isNotEmpty) ...[
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                path,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ] else
            const Spacer(),
          if (onFold != null)
            IconButton(
              tooltip: folded ? '방 펼치기' : '방 접기',
              onPressed: onFold,
              icon: Icon(
                folded ? Icons.chevron_right : Icons.expand_more,
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          if (onMenu != null)
            IconButton(
              tooltip: '방 메뉴',
              onPressed: onMenu,
              icon: Icon(
                Icons.more_horiz,
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
        ],
      ),
    );
  }
}

/// 데스크톱 창을 축소한 지도 — 방 안에서 누가 어디에 어떤 크기로 앉아 있는지.
/// 칸을 누르면 목록의 타일과 같은 화면으로 간다.
class _MiniMap extends StatelessWidget {
  const _MiniMap({
    required this.server,
    required this.room,
    this.onOpen,
    this.wrapPane,
    this.onSubagents,
  });

  final Server server;
  final HubRoom room;
  final void Function(Pane)? onOpen;

  final Widget Function(Pane, Widget)? wrapPane;
  final void Function(Pane)? onSubagents;

  static const _gap = 1.5;

  /// 흔한 데스크톱 창 모양. 서버가 비율을 안 주면 이걸로.
  static const _defaultAspect = 16 / 10;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final hidden = room.unplaced;
    final undocked = room.undocked;
    return Padding(
      padding: const EdgeInsets.fromLTRB(Look.cardGap, 0, Look.cardGap, Look.cardGap),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // 지도가 첫 화면을 먹으면 학생 줄이 화면 절반 아래로 밀린다(475pt) — 높이에 상한.
          LayoutBuilder(
            builder: (context, box) => SizedBox(
              height: math.min(
                box.maxWidth / (room.aspect ?? _defaultAspect).clamp(1.0, 3.2),
                Look.isPad(context) ? Look.mapMaxPad : Look.mapMaxPhone,
              ),
              child: _board(scheme),
            ),
          ),
          for (final pane in room.panes.where((p) => p.hasRunningSubagents))
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Material(
                color: StatusStyle.success.withValues(alpha: .08),
                shape: RoundedRectangleBorder(borderRadius: Look.corners,
                  side: const BorderSide(color: StatusStyle.success)),
                child: ListTile(
                  key: ValueKey('subagents-${pane.viewKey}'),
                  dense: true,
                  leading: Icon(Icons.account_tree_outlined, color: StatusStyle.successText(scheme)),
                  title: Text('${pane.rowTitle} · 하위 작업 ${pane.subagents.length}개'),
                  subtitle: Text(pane.subagents.take(2).join('\n'), maxLines: 3, overflow: TextOverflow.ellipsis),
                  onTap: () => onSubagents?.call(pane),
                ),
              ),
            ),
          if (hidden.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(2, 6, 2, 0),
              child: Row(
                children: [
                  Text(
                    '탭 안',
                    style: Theme.of(context).textTheme.labelSmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: _MiniTabRow(
                      server: server,
                      tabs: hidden,
                      active: null,
                      size: 24,
                      onOpen: onOpen,
                      wrapPane: wrapPane,
                      marks: true,
                    ),
                  ),
                ],
              ),
            ),
          // 별도 OS 창으로 뗀 학생 — 데스크톱 배치도의 점선 칸과 같은 말(점선 테).
          if (undocked.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(2, 6, 2, 0),
              child: Row(
                children: [
                  Icon(Icons.open_in_new, size: 11, color: scheme.onSurfaceVariant),
                  const SizedBox(width: 3),
                  Text(
                    '별도창',
                    style: Theme.of(context).textTheme.labelSmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: _MiniTabRow(
                      server: server,
                      tabs: undocked,
                      active: null,
                      size: 24,
                      onOpen: onOpen,
                      wrapPane: wrapPane,
                      marks: true,
                      dashed: true,
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  Widget _board(ColorScheme scheme) {
    return Container(
      decoration: BoxDecoration(
        color: scheme.surfaceContainerHighest.withValues(alpha: 0.5),
        borderRadius: Look.corners,
      ),
      clipBehavior: Clip.antiAlias,
      child: LayoutBuilder(
        builder: (context, box) {
          final w = box.maxWidth;
          final h = box.maxHeight;
          return Stack(
            children: [
              for (final r in room.rects)
                Positioned(
                  left: r.x / 100 * w + _gap,
                  top: r.y / 100 * h + _gap,
                  width: math.max(0, r.w / 100 * w - _gap * 2),
                  height: math.max(0, r.h / 100 * h - _gap * 2),
                  child: _MiniCell(
                    server: server,
                    pane: room.paneOf(r.surface),
                    // 탭이 둘 이상이면 그 자리의 학생 전부 — 칸 하나에 탭 줄로.
                    tabs: [for (final t in r.tabs) room.paneOf(t)],
                    tabActive: r.tabActive,
                    onOpen: onOpen,
                    wrapPane: wrapPane,
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}

class _MiniCell extends StatefulWidget {
  const _MiniCell({
    required this.server,
    required this.pane,
    this.tabs = const [],
    this.tabActive,
    this.onOpen,
    this.wrapPane,
  });

  final Server server;
  final Pane? pane;

  /// 이 자리의 탭들(순서대로). 데스크톱 pane 머리의 탭 줄과 같은 것 — 탭 안에 있는
  /// 학생도 지도에 보여야 한다(2026-09-08 지시). 빈 목록이면 탭이 하나다.
  final List<Pane?> tabs;
  final int? tabActive;
  final void Function(Pane)? onOpen;
  final Widget Function(Pane, Widget)? wrapPane;

  @override
  State<_MiniCell> createState() => _MiniCellState();
}

/// 탭이 여럿인 칸은 좌우로 넘겨 본다 — 탭마다 작은 얼굴을 줄 세우면 손가락으로 못
/// 집는다(2026-09-08 지적 「터치하기 너무 작잖아」). 한 번에 한 학생, 밑에 점으로 몇째인지.
/// 넘기면 새 학생이 아래에서 올라온다.
class _MiniCellState extends State<_MiniCell> {
  late int _page = _initialPage;

  int get _initialPage {
    final a = widget.tabActive;
    return a != null && a >= 0 && a < widget.tabs.length ? a : 0;
  }

  @override
  void didUpdateWidget(_MiniCell old) {
    super.didUpdateWidget(old);
    // 데스크톱에서 앞 탭이 바뀌면 따라간다 — 손으로 넘겨 둔 자리는 그때만 밀린다.
    if (old.tabActive != widget.tabActive ||
        old.tabs.length != widget.tabs.length) {
      _page = _initialPage;
    }
  }

  void _flip(int dir) {
    final n = widget.tabs.length;
    if (n < 2) return;
    setState(() => _page = (_page + dir + n) % n);
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tabs = widget.tabs;
    final tabbed = tabs.length > 1;
    // 넘겨서 보고 있는 탭이 이 칸의 얼굴 — 자리 pane 은 대개 첫 탭이라, 그대로 두면
    // 뒤에 숨은 학생이 지도에 안 나온다.
    final shown = tabbed && _page < tabs.length ? tabs[_page] : null;
    final p = shown ?? widget.pane;
    final accent = p == null
        ? scheme.outline
        : (parseHexColor(p.color) ?? scheme.primary);
    final st = p == null ? null : StatusStyle.of(p, scheme);
    final waiting = st?.needsYou ?? false;
    final busy = st?.live ?? false;
    final childrenRunning = p?.hasRunningSubagents ?? false;
    // 뒤에서 도는 중 — 이 학생의 백그라운드 일이거나, 같은 칸 뒤 탭의 학생이 일하는 중(데스크톱
    // `bg_tab_busy`). 일하는 중·기다림·서브에이전트 표시가 먼저다.
    final behind = !busy && !waiting && !childrenRunning &&
        ((p?.bgActive ?? false) || tabs.any((t) => t != null && t.id != p?.id && t.isBusy));
    // 칸 바탕은 학생색, 테두리·점은 상태색 — 「누구」와 「어떤 상태」를 다른 채널로.
    final edge = childrenRunning ? StatusStyle.success : waiting ? StatusStyle.attention : accent;
    return LayoutBuilder(
      builder: (context, box) {
        final ch = box.maxHeight;
        final roomy = box.maxWidth >= 64 && ch >= 44;
        final dots = tabbed && ch >= 36;
        final face = math.min((ch - (dots ? 8 : 0)) * 0.55, 30.0);
        Widget portrait(Pane q) {
          final still = StudentFace(
            server: widget.server,
            slug: q.slug,
            url: q.slug == null
                ? null
                : widget.server.avatar(q.slug!, machine: q.machine),
            shell: q.isShell,
            size: face,
          );
          // 하는 중인 학생은 데스크톱 배치도 칸처럼 얼굴과 같은 상자에서 걷는다.
          return busy && q.slug != null && !q.isShell
              ? StudentWalk(
                  server: widget.server,
                  slug: q.slug!,
                  machine: q.machine,
                  size: face,
                  fallback: still,
                )
              : still;
        }
        Widget student(Pane? q) => Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (q == null && face >= 14)
                // 학생이 안 앉은 칸(맨 셸)도 빈 상자로 두지 않는다 — 깨진 칸으로
                // 읽힌다(2026-09-08 폰 실물 점검).
                Icon(
                  Icons.terminal,
                  size: face * 0.6,
                  color: scheme.outline.withValues(alpha: 0.7),
                ),
              if (q != null && face >= 14) portrait(q),
              if (q != null && roomy)
                Padding(
                  padding: const EdgeInsets.only(top: 2),
                  child: Text(
                    q.mapTitle,
                    style: Theme.of(
                      context,
                    ).textTheme.labelSmall?.copyWith(color: scheme.onSurface),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              if (dots) const SizedBox(height: 8),
            ],
          ),
        );
        final front = AnimatedContainer(
          duration: const Duration(milliseconds: 300),
          curve: Curves.easeOut,
          decoration: BoxDecoration(
            color: accent.withValues(alpha: 0.12),
            borderRadius: Look.smallCorners,
            border: waiting || childrenRunning ? Border.all(color: edge, width: childrenRunning ? 2 : 1.5) : null,
          ),
          clipBehavior: Clip.antiAlias,
          child: Material(
            color: Colors.transparent,
            child: InkWell(
              onTap: p == null || widget.onOpen == null
                  ? null
                  : () => widget.onOpen!(p),
              child: Stack(
                children: [
                  // 넘길 때 새 학생이 아래에서 올라온다 — 카드가 위로 올라오는 느낌
                  // (2026-09-08 지시).
                  AnimatedSwitcher(
                    duration: const Duration(milliseconds: 260),
                    switchInCurve: Curves.easeOutCubic,
                    switchOutCurve: Curves.easeIn,
                    transitionBuilder: (child, anim) => FadeTransition(
                      opacity: anim,
                      child: SlideTransition(
                        position: Tween(
                          begin: const Offset(0, 0.35),
                          end: Offset.zero,
                        ).animate(anim),
                        child: child,
                      ),
                    ),
                    child: KeyedSubtree(
                      key: ValueKey('face-${p?.id ?? 'shell'}'),
                      child: student(p),
                    ),
                  ),
                  if (dots)
                    Positioned(
                      left: 0,
                      right: 0,
                      bottom: 3,
                      child: Row(
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                          for (var i = 0; i < tabs.length; i++)
                            Container(
                              width: i == _page ? 6 : 4,
                              height: 4,
                              margin: const EdgeInsets.symmetric(
                                horizontal: 1.5,
                              ),
                              decoration: BoxDecoration(
                                color: i == _page
                                    ? scheme.onSurface
                                    : scheme.onSurface.withValues(alpha: 0.3),
                                borderRadius: BorderRadius.circular(2),
                              ),
                            ),
                        ],
                      ),
                    ),
                  if (waiting)
                    Positioned(
                      top: 3,
                      right: 3,
                      child: Icon(st!.icon, size: 12, color: st.color),
                    ),
                  if (childrenRunning && ch >= 32)
                    Positioned(top: 3, left: 3, child: IgnorePointer(child: Semantics(
                      label: '서브에이전트 ${p!.subagents.length}개 실행 중',
                      child: Container(
                        key: ValueKey('subagent-badge-${p.viewKey}'),
                        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 1),
                        decoration: BoxDecoration(color: scheme.surface, borderRadius: BorderRadius.circular(6)),
                        child: Text('${p.subagents.length}', style: TextStyle(
                          fontSize: 12, fontWeight: FontWeight.w600, color: StatusStyle.successText(scheme))),
                      ),
                    ))),
                ],
              ),
            ),
          ),
        );
        Widget buildEdge(bool raining) => OrbitEdge(
          live: !raining && (busy || childrenRunning || behind),
          dashed: behind,
          color: childrenRunning ? StatusStyle.success : accent,
          radius: Look.smallCorners,
          child: front,
        );
        final cell = p != null && widget.wrapPane != null
            ? WorkWeather(
                key: ValueKey(p.viewKey),
                id: p.viewKey,
                phase: behind ? IndicatorPhase.background : paneIndicatorPhase(p),
                doneUntilMs: p.doneUntilMs,
                radius: Look.smallCorners,
                builder: buildEdge,
              )
            : buildEdge(false);
        Widget wrap(Widget child) => p == null ? child : widget.wrapPane?.call(p, child) ?? child;
        if (!tabbed) return wrap(cell);
        // 좌우로 쓸면 다음·이전 탭. 겹친 뒷장은 두지 않는다 — 몇째인지는 밑의 점이
        // 말하고, 칸이 작아 덱까지 들어가면 얼굴이 밀린다(2026-09-08 지시).
        return wrap(GestureDetector(
          behavior: HitTestBehavior.opaque,
          onHorizontalDragEnd: (d) {
            final v = d.primaryVelocity ?? 0;
            if (v.abs() < 120) return;
            _flip(v < 0 ? 1 : -1);
          },
          child: cell,
        ));
      },
    );
  }
}

/// 칸 위쪽의 탭 줄 — 탭마다 작은 얼굴, 앞에 나온 탭은 테. 누르면 그 탭이 열린다.
/// 데스크톱 pane 머리의 탭 줄을 지도 크기로 줄인 것.
class _MiniTabRow extends StatelessWidget {
  const _MiniTabRow({
    required this.server,
    required this.tabs,
    required this.active,
    required this.size,
    this.onOpen,
    this.wrapPane,
    this.marks = false,
    this.dashed = false,
  });

  final Server server;
  final List<Pane?> tabs;

  /// 테를 점선으로 — 별도 OS 창에 나가 있는 학생(데스크톱 배치도와 같은 표시).
  final bool dashed;
  final int? active;
  final double size;
  final void Function(Pane)? onOpen;
  final Widget Function(Pane, Widget)? wrapPane;

  /// 테를 상태색으로 — 칸 밖에 홀로 선 줄에선 얼굴만으론 「답 기다림」이 안 보인다.
  final bool marks;

  Color _edge(Pane? p, int i, ColorScheme scheme) {
    if (p?.hasRunningSubagents == true) return StatusStyle.success;
    if (marks && p != null) {
      final st = StatusStyle.of(p, scheme);
      if (st.needsYou) return StatusStyle.attention;
      if (st.live) return st.color;
    }
    return i == active
        ? scheme.onSurface
        : scheme.outline.withValues(alpha: 0.35);
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    Widget wrap(int i, Widget child) => tabs[i] == null ? child : wrapPane?.call(tabs[i]!, child) ?? child;
    return Wrap(
      spacing: 3,
      runSpacing: 3,
      children: [
        for (var i = 0; i < tabs.length; i++)
          Padding(
            padding: const EdgeInsets.only(right: 3),
            child: wrap(i, GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: tabs[i] == null || onOpen == null
                  ? null
                  : () => onOpen!(tabs[i]!),
              child: SizedBox(width: 44, height: 44, child: Center(child: Container(
                padding: const EdgeInsets.all(1),
                foregroundDecoration: dashed
                    ? _DashRing(_edge(tabs[i], i, scheme))
                    : null,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  border: dashed
                      ? null
                      : Border.all(
                          color: _edge(tabs[i], i, scheme),
                          width: i == active || (marks && tabs[i] != null)
                              ? 1.4
                              : 0.8,
                        ),
                ),
                child: tabs[i] == null
                    ? SizedBox(
                        width: size,
                        height: size,
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            color: scheme.outlineVariant,
                          ),
                        ),
                      )
                    : StudentFace(
                        server: server,
                        slug: tabs[i]!.slug,
                        url: tabs[i]!.slug == null
                            ? null
                            : server.avatar(
                                tabs[i]!.slug!,
                                machine: tabs[i]!.machine,
                              ),
                        shell: tabs[i]!.isShell,
                        size: size,
                      ),
              ))),
            )),
          ),
      ],
    );
  }
}

/// 점선 원 테 — 패키지 없이 `Path` 를 잘라 긋는다(3px 긋고 2px 쉼).
class _DashRing extends Decoration {
  const _DashRing(this.color);
  final Color color;

  @override
  BoxPainter createBoxPainter([VoidCallback? onChanged]) =>
      _DashRingPainter(color);
}

class _DashRingPainter extends BoxPainter {
  _DashRingPainter(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Offset offset, ImageConfiguration configuration) {
    final size = configuration.size ?? Size.zero;
    if (size.isEmpty) return;
    final rect = (offset & size).deflate(0.7);
    final ring = Path()..addOval(rect);
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.4;
    const on = 3.0;
    const off = 2.0;
    for (final metric in ring.computeMetrics()) {
      var at = 0.0;
      while (at < metric.length) {
        canvas.drawPath(
          metric.extractPath(at, math.min(at + on, metric.length)),
          paint,
        );
        at += on + off;
      }
    }
  }
}

class _PaneTile extends StatelessWidget {
  const _PaneTile({
    required this.server,
    required this.pane,
    this.onTap,
    this.online = true,
  });

  final Server server;
  final Pane pane;
  final VoidCallback? onTap;
  final bool online;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final slug = pane.slug;
    final st = StatusStyle.of(pane, scheme);
    // 왼쪽 알약 띠는 데스크톱 사이드바와 같은 뜻 — 내 차례만 주황. 하는 중은 띠가 아니라 줄 윤곽을 빛
    // 조각이 돈다(지도 칸·데스크톱 목록 줄과 같은 결, 2026-10-07).
    final stripe = st.needsYou ? StatusStyle.attention : null;
    // 글은 세션 이름과 도는 시간뿐 — 데스크톱 사이드바 목록 줄과 같다(2026-10-01). 학생 이름은
    // 얼굴이, 상태는 띠와 도는 윤곽이 말한다.
    final time = st.live ? elapsedLabel(pane.busySecs) : null;
    final behind = !st.live && !st.needsYou && !pane.hasRunningSubagents && pane.bgActive;
    Widget edge(bool raining) => OrbitEdge(
      live: !raining && (st.live || pane.hasRunningSubagents || behind),
      dashed: behind,
      color: pane.hasRunningSubagents ? StatusStyle.success : scheme.primary,
      radius: Look.smallCorners,
      child: InkWell(
        onTap: onTap,
        child: CustomPaint(
          // 줄 사이 선은 글자 시작점부터 — 판 안의 안쪽 선(design.md 「행」).
          painter: InsetLine(scheme.outline, Look.cardPad + Look.face + 12),
          child: Stack(
            children: [
              if (stripe != null)
                Positioned(
                  left: Look.stripeX,
                  top: 0,
                  bottom: 0,
                  child: Center(
                    child: Container(
                      width: Look.stripe,
                      height: Look.stripeH,
                      decoration: BoxDecoration(
                        color: stripe,
                        borderRadius: BorderRadius.circular(Look.stripe),
                      ),
                    ),
                  ),
                ),
              Container(
                constraints: const BoxConstraints(minHeight: Look.row2),
                padding: const EdgeInsets.fromLTRB(
                  Look.cardPad,
                  8,
                  Look.cardPad,
                  8,
                ),
                child: Row(
                  children: [
                    Hero(
                      tag: 'face-${pane.machine}-${pane.id}',
                      child: StudentFace(
                        server: server,
                        slug: slug,
                        url: slug == null
                            ? null
                            : server.avatar(slug, machine: pane.machine),
                        shell: pane.isShell,
                        size: Look.face,
                      ),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Row(
                            children: [
                              Flexible(
                                child: Text(
                                  pane.rowTitle,
                                  style: theme.textTheme.titleSmall,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                              if ((pane.mirrorOf ?? '').isNotEmpty) ...[
                                const SizedBox(width: 6),
                                MirrorTag(pane.mirrorOf!),
                              ],
                            ],
                          ),
                          const SizedBox(height: Look.rowGap),
                          // 둘째 줄 자리는 늘 잡아 둔다 — 일이 시작·끝날 때마다 이름이 위아래로 튀지 않게.
                          SizedBox(
                            height: Look.subLine,
                            child: Row(
                              children: [
                                if (pane.hasRunningSubagents)
                                  Text('하위 작업 ${pane.subagents.length}개', style: theme.textTheme.labelSmall?.copyWith(color: StatusStyle.successText(scheme))),
                                const Spacer(),
                                if (time != null) ...[
                                  const SizedBox(width: 6),
                                  Text(
                                    time,
                                    style: elapsedStyle(pane.busySecs!, theme),
                                  ),
                                ],
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
    return WorkWeather(
      id: pane.viewKey,
      phase: online ? paneIndicatorPhase(pane) : null,
      doneUntilMs: pane.doneUntilMs,
      radius: Look.smallCorners,
      builder: edge,
    );
  }
}
